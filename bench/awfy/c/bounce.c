#include "common.h"
typedef struct { int64_t x, y, xv, yv; } Ball;
static int64_t iabs(int64_t v) { return v < 0 ? -v : v; }
static bool bounce(Ball *b) {
    int64_t limit = 500; bool bounced = false;
    b->x += b->xv; b->y += b->yv;
    if (b->x > limit) { b->x = limit; b->xv = 0 - iabs(b->xv); bounced = true; }
    if (b->x < 0) { b->x = 0; b->xv = iabs(b->xv); bounced = true; }
    if (b->y > limit) { b->y = limit; b->yv = 0 - iabs(b->yv); bounced = true; }
    if (b->y < 0) { b->y = 0; b->yv = iabs(b->yv); bounced = true; }
    return bounced;
}
static int64_t benchmark(void) {
    Rand r = {74755};
    Ball *balls = malloc(100 * sizeof(Ball));
    for (int i = 0; i < 100; i++) {
        balls[i].x = rand_next(&r) % 500; balls[i].y = rand_next(&r) % 500;
        balls[i].xv = (rand_next(&r) % 300) - 150; balls[i].yv = (rand_next(&r) % 300) - 150;
    }
    int64_t bounces = 0;
    for (int i = 0; i < 50; i++) for (int j = 0; j < 100; j++) if (bounce(&balls[j])) bounces++;
    free(balls);
    return bounces;
}
int main(int argc, char **argv) {
    int64_t n = iterations(argc, argv), r = 0;
    for (int64_t i = 0; i < n; i++) { r = benchmark(); if (r != 1331) { printf("wrong: %lld\n", (long long)r); return 0; } }
    printf("%lld\n", (long long)r);
}
