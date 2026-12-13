#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(void) {
    long n = 300000, cap = 64, len = 0;
    char *text = malloc(cap);
    char line[96];
    for (long i = 0; i < n; i++) {
        int k = snprintf(line, sizeof line, "item%ld,%ld,name_%ld\n", i, i * 7 % 1000, i % 97);
        if (len + k + 1 > cap) { while (len + k + 1 > cap) cap *= 2; text = realloc(text, cap); }
        memcpy(text + len, line, k);
        len += k;
    }
    text[len] = 0;
    long total = 0, long_names = 0;
    for (char *p = text; *p;) {
        char *end = strchr(p, '\n');
        char *f1 = memchr(p, ',', end - p) + 1;
        char *f2 = memchr(f1, ',', end - f1) + 1;
        total += strtol(f1, NULL, 10);
        if (end - f2 > 6) long_names++;
        p = end + 1;
    }
    printf("%ld %ld %ld\n", len, total, long_names);
}
