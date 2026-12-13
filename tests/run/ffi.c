/* Native helpers for ffi.pg: plain C, no PG headers needed. */
#include <stdint.h>
#include <stdbool.h>
#include <string.h>
#include <ctype.h>

typedef struct { double x, y; } Vec2;
typedef struct { Vec2 min, max; } Rect;

Vec2 vec2_add(Vec2 a, Vec2 b) { return (Vec2){ a.x + b.x, a.y + b.y }; }
double rect_area(Rect r) { return (r.max.x - r.min.x) * (r.max.y - r.min.y); }

int64_t count_vowels(const char *s) {
    int64_t n = 0;
    for (; *s; s++) n += strchr("aeiouAEIOU", *s) != NULL;
    return n;
}

const char *shout(const char *s) {
    static char buf[256];
    size_t i = 0;
    for (; s[i] && i < sizeof buf - 2; i++) buf[i] = (char)toupper((unsigned char)s[i]);
    buf[i++] = '!';
    buf[i] = 0;
    return buf;
}

int64_t sum_ints(const int64_t *xs, int64_t n) {
    int64_t s = 0;
    for (int64_t i = 0; i < n; i++) s += xs[i];
    return s;
}

double dot(const double *a, int64_t n, const double *b, int64_t m) {
    double s = 0;
    for (int64_t i = 0; i < n && i < m; i++) s += a[i] * b[i];
    return s;
}

void scale(double *xs, int64_t n, double k) {
    for (int64_t i = 0; i < n; i++) xs[i] *= k;
}

void bump(int64_t *n) { (*n)++; }

/* callbacks arrive as a function pointer and a context pointer to pass back */
int64_t apply_n(int64_t (*f)(void *, int64_t), void *ctx, int64_t n, int64_t x) {
    for (int64_t i = 0; i < n; i++) x = f(ctx, x);
    return x;
}

void each(void (*f)(void *, int64_t), void *ctx, int64_t n) {
    for (int64_t i = 0; i < n; i++) f(ctx, i);
}
