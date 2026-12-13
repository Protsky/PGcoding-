#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
static int cmp(const void *a, const void *b) {
    int64_t x = *(const int64_t *)a, y = *(const int64_t *)b;
    return (x > y) - (x < y);
}
int main(void) {
    long n = 3000000;
    int64_t *xs = malloc(n * sizeof *xs), seed = 7, check = 0;
    for (long i = 0; i < n; i++) { seed = (seed * 1103515245 + 12345) % 2147483648; xs[i] = seed; }
    qsort(xs, n, sizeof *xs, cmp);
    for (long i = 0; i < n; i += 1000) check = (check + xs[i]) % 1000000007;
    printf("%lld %lld %lld\n", (long long)xs[0], (long long)xs[n - 1], (long long)check);
}
