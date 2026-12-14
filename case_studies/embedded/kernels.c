/* The same kernels as kernels.pg, in plain C: no checks. */
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
static int64_t crc16(const int64_t *d, int64_t n) {
    int64_t crc = 65535;
    for (int64_t i = 0; i < n; i++) {
        crc ^= d[i] << 8;
        for (int k = 0; k < 8; k++) crc = (crc & 32768) ? (((crc << 1) ^ 4129) & 65535) : ((crc << 1) & 65535);
    }
    return crc;
}
static int64_t sat_add(int64_t a, int64_t b) { int64_t s = a + b; return s > 32767 ? 32767 : s < -32768 ? -32768 : s; }
typedef struct { int64_t *buf; int64_t n, head, count; } Ring;
static void ring_push(Ring *r, int64_t x) {
    r->buf[(r->head + r->count) % r->n] = x;
    if (r->count < r->n) r->count++; else r->head = (r->head + 1) % r->n;
}
static int64_t ring_mean(const Ring *r) {
    if (r->count == 0) return 0;
    int64_t s = 0;
    for (int64_t k = 0; k < r->count; k++) s += r->buf[(r->head + k) % r->n];
    return s / r->count;
}
static int64_t mx(int64_t a, int64_t b) { return a > b ? a : b; }
static int64_t mn(int64_t a, int64_t b) { return a < b ? a : b; }
static int64_t pi_step(int64_t *integral, int64_t sp, int64_t m) {
    int64_t err = sp - m;
    *integral = mx(-1000000, mn(1000000, *integral + err));
    int64_t u = (300 * err + 20 * *integral) / 256;
    return mx(-32768, mn(32767, u));
}
int main(int argc, char **argv) {
    int64_t rounds = argc > 1 ? atoll(argv[1]) : 1;
    int64_t data[1024];
    for (int i = 0; i < 1024; i++) data[i] = (i * 37 + 11) % 256;
    Ring r = { calloc(64, sizeof(int64_t)), 64, 0, 0 };
    int64_t integral = 0, acc = 0;
    for (int64_t round = 0; round < rounds; round++) {
        acc = (acc + crc16(data, 1024)) % 1000003;
        for (int i = 0; i < 1024; i++) {
            int64_t m = sat_add((data[i] - 128) * 200, round % 7);
            ring_push(&r, m);
            int64_t u = pi_step(&integral, 1000, ring_mean(&r));
            acc = (acc + u + 32768) % 1000003;
        }
    }
    printf("%lld\n", (long long)acc);
    free(r.buf);
}
