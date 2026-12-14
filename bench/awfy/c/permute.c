#include "common.h"
static int64_t count;
static int64_t *v;
static void swap(int64_t i, int64_t j) { int64_t t = v[i]; v[i] = v[j]; v[j] = t; }
static void permute(int64_t n) {
    count++;
    if (n != 0) {
        int64_t n1 = n - 1;
        permute(n1);
        for (int64_t i = n1; i >= 0; i--) { swap(n1, i); permute(n1); swap(n1, i); }
    }
}
static int64_t benchmark(void) {
    count = 0; v = calloc(6, sizeof(int64_t));
    permute(6);
    free(v);
    return count;
}
int main(int argc, char **argv) {
    int64_t n = iterations(argc, argv), r = 0;
    for (int64_t i = 0; i < n; i++) { r = benchmark(); if (r != 8660) { printf("wrong: %lld\n", (long long)r); return 0; } }
    printf("%lld\n", (long long)r);
}
