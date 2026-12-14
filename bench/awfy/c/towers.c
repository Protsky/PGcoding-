#include "common.h"
typedef struct Disk { int64_t size; struct Disk *next; } Disk;
static Disk *piles[3]; static int64_t moves;
static void push_disk(Disk *d, int p) {
    Disk *top = piles[p];
    if (top && d->size >= top->size) { fprintf(stderr, "cannot put a big disk on a smaller one\n"); exit(1); }
    d->next = top; piles[p] = d;
}
static Disk *pop_disk(int p) {
    Disk *top = piles[p];
    if (!top) { fprintf(stderr, "attempting to remove a disk from an empty pile\n"); exit(1); }
    piles[p] = top->next; top->next = NULL; return top;
}
static void move_top(int from, int to) { push_disk(pop_disk(from), to); moves++; }
static void move_disks(int disks, int from, int to) {
    if (disks == 1) move_top(from, to);
    else { int other = 3 - from - to; move_disks(disks - 1, from, other); move_top(from, to); move_disks(disks - 1, other, to); }
}
static int64_t benchmark(void) {
    piles[0] = piles[1] = piles[2] = NULL;
    for (int i = 12; i >= 0; i--) { Disk *d = malloc(sizeof(Disk)); d->size = i; d->next = NULL; push_disk(d, 0); }
    moves = 0; move_disks(13, 0, 1);
    for (int p = 0; p < 3; p++) while (piles[p]) free(pop_disk(p));
    return moves;
}
int main(int argc, char **argv) {
    int64_t n = iterations(argc, argv), r = 0;
    for (int64_t i = 0; i < n; i++) { r = benchmark(); if (r != 8191) { printf("wrong: %lld\n", (long long)r); return 0; } }
    printf("%lld\n", (long long)r);
}
