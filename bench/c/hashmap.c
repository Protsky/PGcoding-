/* C has no standard hash map: open addressing with linear probing and a 64-bit mix,
 * growing at 50% load, insertion order not kept (the others keep or do not, as their
 * standard maps do). */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
typedef struct { int64_t *keys, *vals; uint8_t *used; size_t cap, len; } Map;
static uint64_t mix(uint64_t x) { x ^= x >> 33; x *= 0xff51afd7ed558ccdULL; x ^= x >> 33; return x; }
static void put(Map *m, int64_t k, int64_t v);
static void grow(Map *m) {
    Map o = *m;
    m->cap = o.cap ? o.cap * 2 : 16; m->len = 0;
    m->keys = malloc(m->cap * 8); m->vals = malloc(m->cap * 8); m->used = calloc(m->cap, 1);
    for (size_t i = 0; i < o.cap; i++) if (o.used[i]) put(m, o.keys[i], o.vals[i]);
    free(o.keys); free(o.vals); free(o.used);
}
static void put(Map *m, int64_t k, int64_t v) {
    if ((m->len + 1) * 2 > m->cap) grow(m);
    size_t i = mix((uint64_t)k) & (m->cap - 1);
    while (m->used[i] && m->keys[i] != k) i = (i + 1) & (m->cap - 1);
    if (!m->used[i]) { m->used[i] = 1; m->keys[i] = k; m->len++; }
    m->vals[i] = v;
}
static int get(const Map *m, int64_t k, int64_t *v) {
    size_t i = mix((uint64_t)k) & (m->cap - 1);
    while (m->used[i]) { if (m->keys[i] == k) { *v = m->vals[i]; return 1; } i = (i + 1) & (m->cap - 1); }
    return 0;
}
int main(void) {
    int64_t n = 1000000, seed = 42, hits = 0, sum = 0, v;
    Map m = {0};
    for (int64_t i = 0; i < n; i++) { seed = (seed * 1103515245 + 12345) % 2147483648; put(&m, seed % (n * 2), i); }
    for (int64_t i = 0; i < n * 2; i++) if (get(&m, i, &v)) { hits++; sum += v % 1000; }
    printf("%zu %lld %lld\n", m.len, (long long)hits, (long long)sum);
}
