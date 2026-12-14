#include "common.h"
typedef struct El { int64_t v; struct El *next; } El;
static El *make_list(int64_t n) {
    if (n == 0) return NULL;
    El *e = malloc(sizeof(El)); e->v = n; e->next = make_list(n - 1); return e;
}
static int64_t length(El *l) { int64_t n = 0; while (l) { n++; l = l->next; } return n; }
static bool shorter(El *x, El *y) {
    while (y) { if (!x) return true; x = x->next; y = y->next; }
    return false;
}
static El *tail(El *x, El *y, El *z) {
    if (shorter(y, x)) return tail(tail(x->next, y, z), tail(y->next, z, x), tail(z->next, x, y));
    return z;
}
static void free_list(El *l) { while (l) { El *n = l->next; free(l); l = n; } }
static int64_t benchmark(void) {
    El *a = make_list(15), *b = make_list(10), *c = make_list(6);
    int64_t r = length(tail(a, b, c)); /* the result is a suffix of one of the three */
    free_list(a); free_list(b); free_list(c);
    return r;
}
int main(int argc, char **argv) {
    int64_t n = iterations(argc, argv), r = 0;
    for (int64_t i = 0; i < n; i++) { r = benchmark(); if (r != 10) { printf("wrong: %lld\n", (long long)r); return 0; } }
    printf("%lld\n", (long long)r);
}
