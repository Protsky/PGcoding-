/* A thin layer over libyaml's event parser. C cannot hand PG a tree, so `pgyaml_parse`
 * runs the parser over the whole stream and records its events in a byte buffer, which PG
 * copies out with `pgyaml_copy` and composes into values (resolving tags and aliases).
 * Every event is a tag byte and the 1-based line where it starts (4 bytes), then:
 *
 *   'D'                                   document start
 *   'd'                                   document end
 *   'A' anchor                            alias (`*anchor`)
 *   'S' anchor tag value style            scalar; style 1 plain, 2 single-quoted,
 *                                         3 double-quoted, 4 literal, 5 folded
 *   'Q' anchor tag   /  'q'               sequence start / end
 *   'M' anchor tag   /  'm'               mapping start / end
 *
 * Numbers are 4 bytes little-endian; a string is its length (4 bytes) and that many bytes
 * of UTF-8 (`""` for a missing anchor or tag). Only `int64_t`, `void *` and byte buffers
 * cross into PG. */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <yaml.h>

/* Collections nested deeper than this are refused, so that building, printing and freeing
 * the values in PG cannot exhaust the stack. */
#define PGYAML_MAX_DEPTH 10000

typedef struct {
    uint8_t *buf;
    size_t len, cap;
    char error[512];
} pgyaml_doc;

static int reserve(pgyaml_doc *d, size_t more) {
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

static int put_u32(pgyaml_doc *d, size_t n) {
    if (n > UINT32_MAX || !reserve(d, 4)) return 0;
    uint8_t *p = d->buf + d->len;
    p[0] = (uint8_t)n;
    p[1] = (uint8_t)(n >> 8);
    p[2] = (uint8_t)(n >> 16);
    p[3] = (uint8_t)(n >> 24);
    d->len += 4;
    return 1;
}

static int put_head(pgyaml_doc *d, uint8_t tag, yaml_mark_t mark) {
    if (!reserve(d, 1)) return 0;
    d->buf[d->len++] = tag;
    return put_u32(d, mark.line + 1);
}

static int put_str(pgyaml_doc *d, const unsigned char *s, size_t n) {
    if (!put_u32(d, s ? n : 0) || !reserve(d, n)) return 0;
    if (s && n) memcpy(d->buf + d->len, s, n);
    d->len += s ? n : 0;
    return 1;
}

static int put_cstr(pgyaml_doc *d, const unsigned char *s) {
    return put_str(d, s, s ? strlen((const char *)s) : 0);
}

/* Parses the YAML stream of `n` bytes at `text` (UTF-8, or UTF-16 with a byte order mark).
 * Returns 0 on success or 1 on an error; either way `*out` is set to a handle (unless
 * memory ran out, when it stays NULL and the result is 2) that `pgyaml_free` releases. */
int64_t pgyaml_parse(const uint8_t *text, int64_t n, void **out) {
    *out = NULL;
    if (n < 0) return 2;
    pgyaml_doc *d = calloc(1, sizeof *d);
    if (!d) return 2;
    *out = d;
    yaml_parser_t p;
    if (!yaml_parser_initialize(&p)) {
        snprintf(d->error, sizeof d->error, "out of memory");
        return 1;
    }
    yaml_parser_set_input_string(&p, n ? text : (const unsigned char *)"", (size_t)n);
    int64_t depth = 0, rc = 0;
    for (;;) {
        yaml_event_t e;
        if (!yaml_parser_parse(&p, &e)) {
            if (p.error == YAML_MEMORY_ERROR || !p.problem) {
                snprintf(d->error, sizeof d->error, "out of memory");
            } else if (p.context) {
                snprintf(d->error, sizeof d->error, "line %lu, column %lu: %s (%s at line %lu, column %lu)",
                         (unsigned long)p.problem_mark.line + 1, (unsigned long)p.problem_mark.column + 1,
                         p.problem, p.context, (unsigned long)p.context_mark.line + 1,
                         (unsigned long)p.context_mark.column + 1);
            } else {
                snprintf(d->error, sizeof d->error, "line %lu, column %lu: %s",
                         (unsigned long)p.problem_mark.line + 1, (unsigned long)p.problem_mark.column + 1,
                         p.problem);
            }
            rc = 1;
            break;
        }
        int ok = 1, end = 0;
        switch (e.type) {
        case YAML_STREAM_END_EVENT: end = 1; break;
        case YAML_DOCUMENT_START_EVENT: ok = put_head(d, 'D', e.start_mark); break;
        case YAML_DOCUMENT_END_EVENT: ok = put_head(d, 'd', e.start_mark); break;
        case YAML_ALIAS_EVENT:
            ok = put_head(d, 'A', e.start_mark) && put_cstr(d, e.data.alias.anchor);
            break;
        case YAML_SCALAR_EVENT:
            ok = put_head(d, 'S', e.start_mark) && put_cstr(d, e.data.scalar.anchor) &&
                 put_cstr(d, e.data.scalar.tag) &&
                 put_str(d, e.data.scalar.value, e.data.scalar.length) && put_u32(d, e.data.scalar.style);
            break;
        case YAML_SEQUENCE_START_EVENT:
        case YAML_MAPPING_START_EVENT: {
            int seq = e.type == YAML_SEQUENCE_START_EVENT;
            if (++depth > PGYAML_MAX_DEPTH) {
                snprintf(d->error, sizeof d->error, "line %lu: collections nested too deeply (more than %d levels)",
                         (unsigned long)e.start_mark.line + 1, PGYAML_MAX_DEPTH);
                rc = 1;
                end = 1;
                break;
            }
            ok = put_head(d, seq ? 'Q' : 'M', e.start_mark) &&
                 put_cstr(d, seq ? e.data.sequence_start.anchor : e.data.mapping_start.anchor) &&
                 put_cstr(d, seq ? e.data.sequence_start.tag : e.data.mapping_start.tag);
            break;
        }
        case YAML_SEQUENCE_END_EVENT:
            depth--;
            ok = put_head(d, 'q', e.start_mark);
            break;
        case YAML_MAPPING_END_EVENT:
            depth--;
            ok = put_head(d, 'm', e.start_mark);
            break;
        default: break;
        }
        yaml_event_delete(&e);
        if (!ok) {
            snprintf(d->error, sizeof d->error, "out of memory");
            rc = 1;
            break;
        }
        if (end) break;
    }
    yaml_parser_delete(&p);
    return rc;
}

/* The number of bytes of events. */
int64_t pgyaml_len(void *h) { return (int64_t)((pgyaml_doc *)h)->len; }

/* Copies the events into `out`; the number of bytes copied (at most `cap`). */
int64_t pgyaml_copy(void *h, uint8_t *out, int64_t cap) {
    pgyaml_doc *d = h;
    size_t n = d->len < (size_t)cap ? d->len : (size_t)cap;
    if (n) memcpy(out, d->buf, n);
    return (int64_t)n;
}

const char *pgyaml_error(void *h) { return ((pgyaml_doc *)h)->error; }

void pgyaml_free(void *h) {
    pgyaml_doc *d = h;
    if (!d) return;
    free(d->buf);
    free(d);
}

const char *pgyaml_version(void) { return yaml_get_version_string(); }
