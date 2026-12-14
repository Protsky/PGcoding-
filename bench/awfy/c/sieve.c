#include "common.h"
static int64_t sieve(bool *flags, int64_t size) {
    int64_t count = 0;
    for (int64_t i = 2; i <= size; i++) if (flags[i - 1]) {
        count++;
        for (int64_t k = i + i; k <= size; k += i) flags[k - 1] = false;
    }
    return count;
}
static int64_t benchmark(void) {
    bool *flags = malloc(5000); for (int i = 0; i < 5000; i++) flags[i] = true;
    int64_t r = sieve(flags, 5000); free(flags); return r;
}
int main(int argc, char **argv) {
    int64_t n = iterations(argc, argv), r = 0;
    for (int64_t i = 0; i < n; i++) { r = benchmark(); if (r != 669) { printf("wrong: %lld\n", (long long)r); return 0; } }
    printf("%lld\n", (long long)r);
}
