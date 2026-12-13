#include <stdio.h>
#include <stdlib.h>
typedef struct Node { struct Node *l, *r; } Node;
static Node *make(int d) {
    Node *n = malloc(sizeof *n);
    if (d == 0) { n->l = n->r = NULL; } else { n->l = make(d - 1); n->r = make(d - 1); }
    return n;
}
/* a leaf-less node stands for Node(Leaf, Leaf) */
static long check(const Node *t) { return t->l ? 1 + check(t->l) + check(t->r) : 1; }
static void drop(Node *t) { if (t->l) { drop(t->l); drop(t->r); } free(t); }
int main(void) {
    int max_depth = 18;
    Node *s = make(max_depth + 1);
    printf("stretch %ld\n", check(s));
    drop(s);
    Node *long_lived = make(max_depth);
    for (int d = 4; d <= max_depth; d += 2) {
        long iters = 1L << (max_depth - d + 4), total = 0;
        for (long i = 0; i < iters; i++) { Node *t = make(d); total += check(t); drop(t); }
        printf("%ld trees of depth %d check %ld\n", iters, d, total);
    }
    printf("long lived %ld\n", check(long_lived));
    drop(long_lived);
}
