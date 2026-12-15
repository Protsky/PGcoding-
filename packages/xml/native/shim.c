/* A thin layer over expat. C cannot hand PG a tree, so `pgxml_parse` runs expat over the
 * whole document and records what it reports as a flat stream of events in a byte buffer,
 * which PG copies out with `pgxml_copy` and turns into a tree:
 *
 *   'S' name count (attr-name attr-value)*   start of an element
 *   'E'                                       end of an element
 *   'T' text                                  character data (CDATA included; adjacent
 *                                             pieces are merged into one event)
 *
 * where `count` is a 4-byte little-endian number and each string is a 4-byte
 * little-endian length followed by that many bytes of UTF-8 (expat always reports UTF-8).
 * Only `int64_t`, `void *` and byte buffers cross into PG. */
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <limits.h>
#include <expat.h>

/* Elements nested deeper than this are refused, so that building, printing and freeing the
 * tree in PG cannot exhaust the stack. */
#define PGXML_MAX_DEPTH 10000

typedef struct {
    XML_Parser parser;
    uint8_t *buf;
    size_t len, cap;
    size_t text_at; /* offset of the length of the last event if it is text, else 0 */
    int64_t depth;
    const char *error;  /* a message of our own, or NULL for expat's */
    int64_t line, column;
} pgxml_doc;

static int reserve(pgxml_doc *d, size_t more) {
    if (d->len + more <= d->cap) return 1;
    size_t cap = d->cap ? d->cap : 4096;
    while (cap < d->len + more) {
        if (cap > SIZE_MAX / 2) return 0;
        cap *= 2;
    }
    uint8_t *b = realloc(d->buf, cap);
    if (!b) return 0;
    d->buf = b;
    d->cap = cap;
    return 1;
}

static void fail(pgxml_doc *d, const char *msg) {
    if (d->error) return;
    d->error = msg;
    d->line = (int64_t)XML_GetCurrentLineNumber(d->parser);
    d->column = (int64_t)XML_GetCurrentColumnNumber(d->parser) + 1;
    XML_StopParser(d->parser, XML_FALSE);
}

static void put_u32(uint8_t *p, size_t n) {
    p[0] = (uint8_t)n;
    p[1] = (uint8_t)(n >> 8);
    p[2] = (uint8_t)(n >> 16);
    p[3] = (uint8_t)(n >> 24);
}

/* Appends one byte (a tag) then nothing else. */
static int put_tag(pgxml_doc *d, uint8_t tag) {
    if (!reserve(d, 1)) return 0;
    d->buf[d->len++] = tag;
    return 1;
}

static int put_str(pgxml_doc *d, const char *s, size_t n) {
    if (n > UINT32_MAX || !reserve(d, 4 + n)) return 0;
    put_u32(d->buf + d->len, n);
    memcpy(d->buf + d->len + 4, s, n);
    d->len += 4 + n;
    return 1;
}

static void XMLCALL on_start(void *ud, const XML_Char *name, const XML_Char **atts) {
    pgxml_doc *d = ud;
    if (d->error) return;
    d->text_at = 0;
    if (++d->depth > PGXML_MAX_DEPTH) {
        fail(d, "elements nested too deeply (more than 10000 levels)");
        return;
    }
    size_t count = 0;
    while (atts[2 * count]) count++;
    if (!put_tag(d, 'S') || !put_str(d, name, strlen(name)) || !reserve(d, 4)) {
        fail(d, "out of memory");
        return;
    }
    put_u32(d->buf + d->len, count);
    d->len += 4;
    for (size_t i = 0; i < 2 * count; i++) {
        if (!put_str(d, atts[i], strlen(atts[i]))) {
            fail(d, "out of memory");
            return;
        }
    }
}

static void XMLCALL on_end(void *ud, const XML_Char *name) {
    (void)name;
    pgxml_doc *d = ud;
    if (d->error) return;
    d->text_at = 0;
    d->depth--;
    if (!put_tag(d, 'E')) fail(d, "out of memory");
}

static void XMLCALL on_text(void *ud, const XML_Char *s, int n) {
    pgxml_doc *d = ud;
    if (d->error || n <= 0) return;
    if (d->text_at) {
        /* extend the previous text event */
        uint8_t *p = d->buf + d->text_at;
        size_t old = (size_t)p[0] | (size_t)p[1] << 8 | (size_t)p[2] << 16 | (size_t)p[3] << 24;
        if (old + (size_t)n > UINT32_MAX || !reserve(d, (size_t)n)) {
            fail(d, "out of memory");
            return;
        }
        memcpy(d->buf + d->len, s, (size_t)n);
        d->len += (size_t)n;
        put_u32(d->buf + d->text_at, old + (size_t)n);
        return;
    }
    if (!put_tag(d, 'T')) {
        fail(d, "out of memory");
        return;
    }
    d->text_at = d->len;
    if (!put_str(d, s, (size_t)n)) fail(d, "out of memory");
}

/* Parses `n` bytes at `text`. `encoding` is "" to detect the encoding from a byte order
 * mark or the XML declaration (UTF-8 by default), or a name such as "UTF-8" that
 * overrides the declaration. Returns 0 on success or 1 on an error; either way `*out` is
 * set to a handle (unless memory ran out, when it stays NULL and the result is 2) that
 * `pgxml_free` releases. */
int64_t pgxml_parse(const uint8_t *text, int64_t n, const char *encoding, void **out) {
    *out = NULL;
    if (n < 0) return 2;
    pgxml_doc *d = calloc(1, sizeof *d);
    if (!d) return 2;
    d->parser = XML_ParserCreate(encoding[0] ? encoding : NULL);
    if (!d->parser) {
        free(d);
        return 2;
    }
    *out = d;
    XML_SetUserData(d->parser, d);
    XML_SetElementHandler(d->parser, on_start, on_end);
    XML_SetCharacterDataHandler(d->parser, on_text);
    /* external entities and DTDs are never loaded (expat's default); expat also limits
     * the amplification of internal entities ("billion laughs") */
    int64_t done = 0;
    do {
        int64_t chunk = n - done > (1 << 30) ? (1 << 30) : n - done;
        int final = done + chunk == n;
        const char *at = n ? (const char *)text + done : "";
        if (XML_Parse(d->parser, at, (int)chunk, final) != XML_STATUS_OK) {
            if (!d->error) {
                d->error = XML_ErrorString(XML_GetErrorCode(d->parser));
                d->line = (int64_t)XML_GetCurrentLineNumber(d->parser);
                d->column = (int64_t)XML_GetCurrentColumnNumber(d->parser) + 1;
            }
            return 1;
        }
        done += chunk;
    } while (done < n);
    return d->error ? 1 : 0;
}

/* The number of bytes of events. */
int64_t pgxml_len(void *h) { return (int64_t)((pgxml_doc *)h)->len; }

/* Copies the events into `out`; the number of bytes copied (at most `cap`). */
int64_t pgxml_copy(void *h, uint8_t *out, int64_t cap) {
    pgxml_doc *d = h;
    size_t n = d->len < (size_t)cap ? d->len : (size_t)cap;
    if (n) memcpy(out, d->buf, n);
    return (int64_t)n;
}

const char *pgxml_error(void *h) {
    pgxml_doc *d = h;
    return d->error ? d->error : "unknown error";
}
int64_t pgxml_error_line(void *h) { return ((pgxml_doc *)h)->line; }
int64_t pgxml_error_column(void *h) { return ((pgxml_doc *)h)->column; }

void pgxml_free(void *h) {
    pgxml_doc *d = h;
    if (!d) return;
    XML_ParserFree(d->parser);
    free(d->buf);
    free(d);
}

const char *pgxml_version(void) { return XML_ExpatVersion(); }
