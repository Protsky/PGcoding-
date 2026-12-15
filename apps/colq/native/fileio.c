/* colq native shim: buffered binary file I/O that PG's Fs capability does not offer
   (open a file and read or write it in pieces, seek, temporary files), and the bit
   pattern of a Float. See FINDINGS.md #1 and #2. */
#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <errno.h>

/* mode: 0 read, 1 write (truncate). NULL on failure (errno kept for colq_last_error). */
void *colq_open(const char *path, int64_t mode) {
    FILE *f = fopen(path, mode == 0 ? "rb" : "wb");
    if (f) setvbuf(f, NULL, _IOFBF, 1 << 16);
    return f;
}

const char *colq_last_error(void) { return strerror(errno); }

/* Reads up to min(want, len) bytes into buf; returns the count (0 at end), -1 on error. */
int64_t colq_read(void *f, uint8_t *buf, int64_t len, int64_t want) {
    if (want > len) want = len;
    if (want <= 0) return 0;
    size_t n = fread(buf, 1, (size_t)want, (FILE *)f);
    if (n == 0 && ferror((FILE *)f)) return -1;
    return (int64_t)n;
}

/* Writes the first `count` bytes of buf; returns 0 or -1. */
int64_t colq_write(void *f, uint8_t *buf, int64_t len, int64_t count) {
    if (count > len || count < 0) return -1;
    if (count == 0) return 0;
    return fwrite(buf, 1, (size_t)count, (FILE *)f) == (size_t)count ? 0 : -1;
}

int64_t colq_seek(void *f, int64_t off) { return fseeko((FILE *)f, (off_t)off, SEEK_SET) == 0 ? 0 : -1; }

int64_t colq_size(void *f) {
    FILE *fp = (FILE *)f;
    off_t cur = ftello(fp);
    if (fseeko(fp, 0, SEEK_END) != 0) return -1;
    off_t end = ftello(fp);
    if (fseeko(fp, cur, SEEK_SET) != 0) return -1;
    return (int64_t)end;
}

int64_t colq_close(void *f) { return f && fclose((FILE *)f) == 0 ? 0 : -1; }

/* A read-write temporary file in `dir`, already unlinked (gone when closed). */
void *colq_tmpfile(const char *dir) {
    size_t n = strlen(dir) + 32;
    char *p = malloc(n);
    if (!p) return NULL;
    snprintf(p, n, "%s/colq-run-XXXXXX", dir);
    int fd = mkstemp(p);
    if (fd < 0) { free(p); return NULL; }
    unlink(p);
    free(p);
    FILE *f = fdopen(fd, "w+b");
    if (!f) { close(fd); return NULL; }
    setvbuf(f, NULL, _IOFBF, 1 << 16);
    return f;
}

int64_t colq_f64_bits(double x) { int64_t b; memcpy(&b, &x, 8); return b; }
double colq_f64_from_bits(int64_t b) { double x; memcpy(&x, &b, 8); return x; }

/* Peak resident set size of this process in KiB (VmHWM), -1 if unknown. */
int64_t colq_peak_rss_kb(void) {
    FILE *f = fopen("/proc/self/status", "r");
    if (!f) return -1;
    char line[256];
    int64_t kb = -1;
    while (fgets(line, sizeof line, f)) {
        if (strncmp(line, "VmHWM:", 6) == 0) { kb = strtoll(line + 6, NULL, 10); break; }
    }
    fclose(f);
    return kb;
}
