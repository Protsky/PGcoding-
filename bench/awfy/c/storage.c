#include "common.h"
typedef struct Tree { int leaf; int64_t len; void *items; } Tree;
static int64_t count;
static Tree *build(int depth, Rand *r) {
    count++;
    Tree *t = malloc(sizeof(Tree));
    if (depth == 1) { t->leaf = 1; t->len = rand_next(r) % 10 + 1; t->items = calloc(t->len, sizeof(int64_t)); }
    else {
        t->leaf = 0; t->len = 4; Tree **kids = malloc(4 * sizeof(Tree *));
        for (int i = 0; i < 4; i++) kids[i] = build(depth - 1, r);
        t->items = kids;
    }
    return t;
}
static void drop(Tree *t) {
    if (!t->leaf) for (int i = 0; i < 4; i++) drop(((Tree **)t->items)[i]);
    free(t->items); free(t);
}
static int64_t benchmark(void) { Rand r = {74755}; count = 0; Tree *t = build(7, &r); drop(t); return count; }
int main(int argc, char **argv) {
    int64_t n = iterations(argc, argv), r = 0;
    for (int64_t i = 0; i < n; i++) { r = benchmark(); if (r != 5461) { printf("wrong: %lld\n", (long long)r); return 0; } }
    printf("%lld\n", (long long)r);
}
