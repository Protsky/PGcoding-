/* A thin layer over zlib with 64-bit lengths on every platform (zlib's `uLong` is 32
 * bits on Windows), so the PG declarations need no per-platform types. */
#include <stdint.h>
#include <zlib.h>

int64_t pgz_bound(int64_t n) { return (int64_t)compressBound((uLong)n); }

/* Compress `in` into `out`: the compressed length, or a negative zlib error code. */
int64_t pgz_compress(uint8_t *out, int64_t cap, const uint8_t *in, int64_t n, int64_t level) {
    uLongf len = (uLongf)cap;
    int r = compress2(out, &len, in, (uLong)n, (int)level);
    return r == Z_OK ? (int64_t)len : (int64_t)r;
}

/* Decompress `in` into `out`: the length, Z_BUF_ERROR (-5) if `out` is too small, or
 * another negative zlib error code. */
int64_t pgz_uncompress(uint8_t *out, int64_t cap, const uint8_t *in, int64_t n) {
    uLongf len = (uLongf)cap;
    int r = uncompress(out, &len, in, (uLong)n);
    return r == Z_OK ? (int64_t)len : (int64_t)r;
}

int64_t pgz_crc32(const uint8_t *in, int64_t n) {
    return (int64_t)crc32(crc32(0L, Z_NULL, 0), in, (uInt)n);
}

int64_t pgz_adler32(const uint8_t *in, int64_t n) {
    return (int64_t)adler32(adler32(0L, Z_NULL, 0), in, (uInt)n);
}

const char *pgz_version(void) { return zlibVersion(); }
