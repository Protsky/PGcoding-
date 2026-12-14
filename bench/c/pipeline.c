#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
/* 5M elements with no arguments: an input the compiler cannot see */
int main(int argc, char **argv) {
    (void)argv;
    int64_t n = 5000000 + argc - 1;
    int64_t *xs = malloc(sizeof *xs * n);
    for (int64_t i = 0; i < n; i++) xs[i] = i;
    int64_t total = 0;
    for (int64_t r = 0; r < 10; r++) {
        int64_t acc = 0;
        for (int64_t i = 0; i < n; i++) {
            int64_t y = xs[i] * 3 + r;
            if (y % 2 == 0) acc += y;
        }
        total += acc;
    }
    printf("%lld\n", (long long)total);
    free(xs);
    return 0;
}
