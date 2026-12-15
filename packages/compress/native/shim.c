/* A thin layer over liblzma (the .xz format) and libbzip2 with 64-bit lengths, so the
 * PG declarations need no size_t or unsigned types. Every function returns a length
 * (>= 0) or a negative error code; `pgcx_xz_error` and `pgcx_bz2_error` name the codes. */
#include <stdint.h>
#include <limits.h>
#include <lzma.h>
#include <bzlib.h>

/* The decoder may use at most this much memory (the dictionary of `xz -9` is 64 MiB). */
#define PGCX_XZ_MEMLIMIT ((uint64_t)512 << 20)

/* Returned when the output buffer is too small, for both formats. */
#define PGCX_FULL (-1000)
/* Returned when the input is too large for the library's length type. */
#define PGCX_TOO_LARGE (-1001)
/* Returned for a stream followed by bytes that are not part of it. */
#define PGCX_TRAILING (-1002)
/* Returned when the input ends before the end of the stream. */
#define PGCX_TRUNCATED (-1003)

static uint8_t pgcx_empty[1];

int64_t pgcx_xz_bound(int64_t n) {
    if (n < 0) return PGCX_TOO_LARGE;
    size_t b = lzma_stream_buffer_bound((size_t)n);
    return b == 0 || b > (size_t)INT64_MAX ? PGCX_TOO_LARGE : (int64_t)b;
}

int64_t pgcx_xz_compress(uint8_t *out, int64_t cap, const uint8_t *in, int64_t n, int64_t preset) {
    if (n < 0 || cap < 0) return PGCX_TOO_LARGE;
    if (preset < 0 || preset > 9) return -(int64_t)LZMA_OPTIONS_ERROR;
    size_t pos = 0;
    lzma_ret r = lzma_easy_buffer_encode((uint32_t)preset, LZMA_CHECK_CRC64, NULL,
                                         n ? in : pgcx_empty, (size_t)n,
                                         cap ? out : pgcx_empty, &pos, (size_t)cap);
    if (r == LZMA_OK) return (int64_t)pos;
    if (r == LZMA_BUF_ERROR) return PGCX_FULL;
    return -(int64_t)r;
}

/* Decompresses with the streaming decoder rather than lzma_stream_buffer_decode, which
 * reports a truncated input as LZMA_BUF_ERROR, the same code as a full output buffer, so
 * a caller that grows its buffer on that code would grow it up to its limit for every
 * truncated file. Concatenated streams and stream padding are accepted, as by `xz -d`. */
int64_t pgcx_xz_decompress(uint8_t *out, int64_t cap, const uint8_t *in, int64_t n) {
    if (n < 0 || cap < 0) return PGCX_TOO_LARGE;
    lzma_stream s = LZMA_STREAM_INIT;
    lzma_ret r = lzma_stream_decoder(&s, PGCX_XZ_MEMLIMIT, LZMA_CONCATENATED);
    if (r != LZMA_OK) return -(int64_t)r;
    s.next_in = n ? in : pgcx_empty;
    s.avail_in = (size_t)n;
    s.next_out = cap ? out : pgcx_empty;
    s.avail_out = (size_t)cap;
    int64_t result;
    for (;;) {
        r = lzma_code(&s, LZMA_FINISH);
        if (r == LZMA_OK && s.avail_out == 0) {
            result = PGCX_FULL;
            break;
        }
        if (r == LZMA_OK) continue; /* the next call ends or reports no progress */
        if (r == LZMA_STREAM_END) result = (int64_t)s.total_out;
        else if (r == LZMA_BUF_ERROR) result = s.avail_out == 0 ? PGCX_FULL : PGCX_TRUNCATED;
        else result = -(int64_t)r;
        break;
    }
    lzma_end(&s);
    return result;
}

const char *pgcx_xz_error(int64_t code) {
    switch (code) {
    case PGCX_FULL: return "output buffer too small";
    case PGCX_TOO_LARGE: return "input too large";
    case PGCX_TRAILING: return "trailing data after the xz stream";
    case PGCX_TRUNCATED: return "truncated data";
    case -(int64_t)LZMA_MEM_ERROR: return "out of memory";
    case -(int64_t)LZMA_MEMLIMIT_ERROR: return "the decoder would need more than 512 MiB of memory";
    case -(int64_t)LZMA_FORMAT_ERROR: return "not xz data (bad magic bytes)";
    case -(int64_t)LZMA_OPTIONS_ERROR: return "unsupported options";
    case -(int64_t)LZMA_DATA_ERROR: return "corrupt data";
    case -(int64_t)LZMA_UNSUPPORTED_CHECK: return "unsupported integrity check";
    case -(int64_t)LZMA_PROG_ERROR: return "invalid arguments";
    default: return "unknown error";
    }
}

const char *pgcx_xz_version(void) { return lzma_version_string(); }

int64_t pgcx_bz2_compress(uint8_t *out, int64_t cap, const uint8_t *in, int64_t n, int64_t level) {
    if (n < 0 || n > (int64_t)UINT_MAX || cap < 0) return PGCX_TOO_LARGE;
    unsigned int len = cap > (int64_t)UINT_MAX ? UINT_MAX : (unsigned int)cap;
    int r = BZ2_bzBuffToBuffCompress((char *)(cap ? out : pgcx_empty), &len,
                                     (char *)(n ? in : pgcx_empty), (unsigned int)n,
                                     (int)level, 0, 0);
    if (r == BZ_OK) return (int64_t)len;
    if (r == BZ_OUTBUFF_FULL) return PGCX_FULL;
    return (int64_t)r;
}

/* Decompresses with the streaming API rather than BZ2_bzBuffToBuffDecompress, which reads
 * only the first of several concatenated streams (as `pbzip2` writes them) and ignores
 * what follows it. Concatenated streams are decoded in turn, as by `bzip2 -d`; other
 * bytes after a stream are an error. */
int64_t pgcx_bz2_decompress(uint8_t *out, int64_t cap, const uint8_t *in, int64_t n) {
    if (n < 0 || n > (int64_t)UINT_MAX || cap < 0) return PGCX_TOO_LARGE;
    unsigned int out_cap = cap > (int64_t)UINT_MAX ? UINT_MAX : (unsigned int)cap;
    unsigned int in_left = (unsigned int)n, out_left = out_cap;
    const uint8_t *next_in = n ? in : pgcx_empty;
    uint8_t *next_out = cap ? out : pgcx_empty;
    int first = 1;
    for (;;) {
        if (!first && in_left == 0) return (int64_t)(out_cap - out_left);
        if (!first && (in_left < 3 || next_in[0] != 'B' || next_in[1] != 'Z' || next_in[2] != 'h'))
            return PGCX_TRAILING;
        first = 0;
        bz_stream s;
        s.bzalloc = 0;
        s.bzfree = 0;
        s.opaque = 0;
        int r = BZ2_bzDecompressInit(&s, 0, 0);
        if (r != BZ_OK) return (int64_t)r;
        s.next_in = (char *)next_in;
        s.avail_in = in_left;
        s.next_out = (char *)next_out;
        s.avail_out = out_left;
        for (;;) {
            r = BZ2_bzDecompress(&s);
            if (r != BZ_OK) break;
            if (s.avail_out == 0 || s.avail_in == 0) break;
        }
        unsigned int avail_out = s.avail_out;
        next_in = (const uint8_t *)s.next_in;
        in_left = s.avail_in;
        next_out = (uint8_t *)s.next_out;
        out_left = s.avail_out;
        BZ2_bzDecompressEnd(&s);
        if (r == BZ_OK) return avail_out == 0 ? PGCX_FULL : PGCX_TRUNCATED;
        if (r != BZ_STREAM_END) return (int64_t)r;
    }
}

const char *pgcx_bz2_error(int64_t code) {
    switch (code) {
    case PGCX_FULL: return "output buffer too small";
    case PGCX_TOO_LARGE: return "input larger than 4 GiB";
    case BZ_PARAM_ERROR: return "invalid arguments";
    case BZ_MEM_ERROR: return "out of memory";
    case BZ_DATA_ERROR: return "corrupt data";
    case BZ_DATA_ERROR_MAGIC: return "not bzip2 data (bad magic bytes)";
    case BZ_UNEXPECTED_EOF: return "truncated data";
    case PGCX_TRUNCATED: return "truncated data";
    case PGCX_TRAILING: return "trailing data after the bzip2 stream";
    case BZ_CONFIG_ERROR: return "libbz2 was built for another platform";
    default: return "unknown error";
    }
}

const char *pgcx_bz2_version(void) { return BZ2_bzlibVersion(); }
