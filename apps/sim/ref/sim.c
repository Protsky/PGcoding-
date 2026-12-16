/* The C reference for sim: the same algorithms with the same floating-point operations
 * in the same order, so that the digests printed are bit-identical to PG's.
 *   cc -O3 -o sim_c ref/sim.c -lm
 *   sim_c bh N STEPS [theta dt eps seed]   sim_c heat N STEPS [r]   sim_c queue LAMBDA MU C CUSTOMERS [seed]
 * (positional only; defaults as in PG). */
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static double now_s(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec * 1e-9;
}

/* splitmix64 */
static uint64_t rng_state;
static uint64_t rng_next(void) {
    rng_state += 0x9E3779B97F4A7C15ull;
    uint64_t z = rng_state;
    z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ull;
    z = (z ^ (z >> 27)) * 0x94D049BB133111EBull;
    return z ^ (z >> 31);
}
static double rng_unit(void) { return (double)(int64_t)(rng_next() >> 11) * 1.1102230246251565e-16; }

static uint64_t fnv(uint64_t h, double v) {
    uint64_t b;
    memcpy(&b, &v, 8);
    return (h ^ b) * 0x100000001b3ull;
}

/* ---------------------------------------------------------------- Barnes-Hut */
enum { EMPTY = -1, MAX_DEPTH = 40 };
static int n;
static double *bx, *by, *bvx, *bvy, *bax, *bay, *bm;
static int cap, nn;
static double *tcx, *tcy, *thalf, *tmass, *tmx, *tmy;
static int *tfirst, *thead, *tdepth, *tnext, *stack;

static int add_node(double cx, double cy, double half, int depth) {
    if (nn == cap) {
        cap = cap ? cap * 2 : 1024;
#define G(p) p = realloc(p, sizeof(*p) * cap)
        G(tcx); G(tcy); G(thalf); G(tmass); G(tmx); G(tmy); G(tfirst); G(thead); G(tdepth);
        stack = realloc(stack, sizeof(int) * cap);
    }
    tcx[nn] = cx; tcy[nn] = cy; thalf[nn] = half; tmass[nn] = 0.0; tmx[nn] = 0.0; tmy[nn] = 0.0;
    tfirst[nn] = EMPTY; thead[nn] = EMPTY; tdepth[nn] = depth;
    return nn++;
}
static int quadrant(int node, double x, double y) {
    int q = 0;
    if (x >= tcx[node]) q = 1;
    if (y >= tcy[node]) q += 2;
    return q;
}
static void split(int node) {
    double h = thalf[node] * 0.5, cx = tcx[node], cy = tcy[node];
    int d = tdepth[node] + 1;
    int f = add_node(cx - h, cy - h, h, d);
    add_node(cx + h, cy - h, h, d);
    add_node(cx - h, cy + h, h, d);
    add_node(cx + h, cy + h, h, d);
    tfirst[node] = f;
}
static void insert(int i) {
    int node = 0;
    for (;;) {
        if (tfirst[node] != EMPTY) {
            node = tfirst[node] + quadrant(node, bx[i], by[i]);
        } else if (thead[node] == EMPTY || tdepth[node] >= MAX_DEPTH) {
            tnext[i] = thead[node];
            thead[node] = i;
            return;
        } else {
            int j = thead[node];
            thead[node] = EMPTY;
            split(node);
            int c = tfirst[node] + quadrant(node, bx[j], by[j]);
            tnext[j] = EMPTY;
            thead[c] = j;
        }
    }
}
static void build(void) {
    nn = 0;
    double lox = bx[0], hix = bx[0], loy = by[0], hiy = by[0];
    for (int i = 1; i < n; i++) {
        double x = bx[i], y = by[i];
        if (x < lox) lox = x;
        if (x > hix) hix = x;
        if (y < loy) loy = y;
        if (y > hiy) hiy = y;
    }
    double half = (hix - lox) * 0.5;
    if (hiy - loy > hix - lox) half = (hiy - loy) * 0.5;
    half = half * 1.0001 + 1e-9;
    add_node((lox + hix) * 0.5, (loy + hiy) * 0.5, half, 0);
    for (int i = 0; i < n; i++) insert(i);
    for (int k = nn - 1; k >= 0; k--) {
        double m = 0.0, sx = 0.0, sy = 0.0;
        int f = tfirst[k];
        if (f == EMPTY) {
            for (int j = thead[k]; j != EMPTY; j = tnext[j]) {
                m += bm[j];
                sx += bm[j] * bx[j];
                sy += bm[j] * by[j];
            }
        } else {
            for (int c = f; c < f + 4; c++) {
                m += tmass[c];
                sx += tmass[c] * tmx[c];
                sy += tmass[c] * tmy[c];
            }
        }
        tmass[k] = m;
        if (m > 0.0) { tmx[k] = sx / m; tmy[k] = sy / m; }
    }
}
static void accelerate(double theta, double eps) {
    double eps2 = eps * eps, th2 = theta * theta;
    for (int i = 0; i < n; i++) {
        double xi = bx[i], yi = by[i], ax = 0.0, ay = 0.0;
        int sp = 0;
        stack[sp++] = 0;
        while (sp > 0) {
            int node = stack[--sp];
            if (tmass[node] == 0.0) continue;
            int f = tfirst[node];
            if (f == EMPTY) {
                for (int j = thead[node]; j != EMPTY; j = tnext[j]) {
                    if (j != i) {
                        double dx = bx[j] - xi, dy = by[j] - yi;
                        double r2 = dx * dx + dy * dy + eps2;
                        double inv = bm[j] / (r2 * sqrt(r2));
                        ax += dx * inv;
                        ay += dy * inv;
                    }
                }
            } else {
                double dx = tmx[node] - xi, dy = tmy[node] - yi;
                double d2 = dx * dx + dy * dy;
                double s = 2.0 * thalf[node];
                if (s * s < th2 * d2) {
                    double r2 = d2 + eps2;
                    double inv = tmass[node] / (r2 * sqrt(r2));
                    ax += dx * inv;
                    ay += dy * inv;
                } else {
                    stack[sp++] = f + 3;
                    stack[sp++] = f + 2;
                    stack[sp++] = f + 1;
                    stack[sp++] = f;
                }
            }
        }
        bax[i] = ax;
        bay[i] = ay;
    }
}
static void step(double dt, double theta, double eps) {
    double h = dt * 0.5;
    for (int i = 0; i < n; i++) {
        bvx[i] += h * bax[i];
        bvy[i] += h * bay[i];
        bx[i] += dt * bvx[i];
        by[i] += dt * bvy[i];
    }
    build();
    accelerate(theta, eps);
    for (int i = 0; i < n; i++) {
        bvx[i] += h * bax[i];
        bvy[i] += h * bay[i];
    }
}
static void disc(int count, int64_t seed) {
    n = count;
    rng_state = (uint64_t)seed;
#define A(p) p = malloc(sizeof(double) * n)
    A(bx); A(by); A(bvx); A(bvy); A(bax); A(bay); A(bm);
    tnext = malloc(sizeof(int) * n);
    double m = 1.0 / (double)n;
    for (int i = 0; i < n; i++) {
        double rad = sqrt(rng_unit());
        /* a direction from a point of the unit disc: + - * / and sqrt only, which IEEE
         * rounds the same everywhere (libm's sin and cos differ between CPUs) */
        double ux, uy, s2;
        do {
            ux = 2.0 * rng_unit() - 1.0;
            uy = 2.0 * rng_unit() - 1.0;
            s2 = ux * ux + uy * uy;
        } while (s2 > 1.0 || s2 < 1e-6);
        double c = ux / sqrt(s2), sn = uy / sqrt(s2);
        double x = rad * c, y = rad * sn;
        double v = sqrt(rad + 0.05);
        double jx = (rng_unit() - 0.5) * 0.1;
        double jy = (rng_unit() - 0.5) * 0.1;
        bx[i] = x; by[i] = y;
        bvx[i] = -v * sn + jx;
        bvy[i] = v * c + jy;
        bax[i] = 0.0; bay[i] = 0.0; bm[i] = m;
    }
}
static double energy(double eps) {
    double e = 0.0;
    for (int i = 0; i < n; i++) {
        e += 0.5 * bm[i] * (bvx[i] * bvx[i] + bvy[i] * bvy[i]);
        for (int j = i + 1; j < n; j++) {
            double dx = bx[j] - bx[i], dy = by[j] - by[i];
            e -= bm[i] * bm[j] / sqrt(dx * dx + dy * dy + eps * eps);
        }
    }
    return e;
}
static void momentum(double *px, double *py) {
    *px = 0.0; *py = 0.0;
    for (int i = 0; i < n; i++) { *px += bm[i] * bvx[i]; *py += bm[i] * bvy[i]; }
}
static int run_bh(int count, int steps, double theta, double dt, double eps, int64_t seed, int en) {
    disc(count, seed);
    double e0 = en ? energy(eps) : 0.0, px0, py0, px, py;
    momentum(&px0, &py0);
    double t0 = now_s();
    build();
    accelerate(theta, eps);
    for (int s = 0; s < steps; s++) step(dt, theta, eps);
    fprintf(stderr, "bh: %.3f s\n", now_s() - t0);
    momentum(&px, &py);
    printf("nodes %d\n", nn);
    printf("momentum change %.15f %.15f\n", fabs(px - px0), fabs(py - py0));
    uint64_t h = 0xcbf29ce484222325ull;
    for (int i = 0; i < n; i++) { h = fnv(h, bx[i]); h = fnv(h, by[i]); h = fnv(h, bvx[i]); h = fnv(h, bvy[i]); }
    printf("digest %lld\n", (long long)h);
    if (en) {
        double drift = fabs((energy(eps) - e0) / e0);
        printf("relative energy drift %.9f\n", drift);
        return drift < 0.01 ? 0 : 1;
    }
    return 0;
}

/* ---------------------------------------------------------------- heat */
static const double PI = 3.141592653589793;
static void sweep(int g, double r, const double *src, double *dst) {
    int w = g + 2;
    for (int i = 1; i < g + 1; i++) {
        int row = i * w;
        for (int j = row + 1; j < row + g + 1; j++) {
            double c = src[j];
            dst[j] = c + r * (src[j - 1] + src[j + 1] + src[j - w] + src[j + w] - 4.0 * c);
        }
    }
}
static double *heat_initial(int g) {
    int w = g + 2;
    double h = 1.0 / (double)(g + 1);
    double *u = calloc((size_t)w * w, sizeof(double));
    for (int i = 1; i < g + 1; i++) {
        double sx = sin(PI * (double)i * h);
        for (int j = 1; j < g + 1; j++) u[i * w + j] = sx * sin(PI * (double)j * h);
    }
    return u;
}
static double max_error(int g, const double *u, double factor) {
    double *s = heat_initial(g), worst = 0.0;
    for (int k = 0; k < (g + 2) * (g + 2); k++) {
        double d = fabs(u[k] - factor * s[k]);
        if (d > worst) worst = d;
    }
    free(s);
    return worst;
}
static int run_heat(int g, int steps, double r) {
    double *a = heat_initial(g);
    double *b = malloc(sizeof(double) * (g + 2) * (g + 2));
    memcpy(b, a, sizeof(double) * (g + 2) * (g + 2));
    double t0 = now_s();
    int k = 0;
    while (k + 1 < steps) {
        sweep(g, r, a, b);
        sweep(g, r, b, a);
        k += 2;
    }
    if (k < steps) {
        sweep(g, r, a, b);
        double *t = a; a = b; b = t;
    }
    fprintf(stderr, "heat: %.3f s\n", now_s() - t0);
    double sum = 0.0;
    uint64_t hh = 0xcbf29ce484222325ull;
    for (int i = 0; i < (g + 2) * (g + 2); i++) { sum += a[i]; hh = fnv(hh, a[i]); }
    double hs = 1.0 / (double)(g + 1);
    double s = sin(PI * hs * 0.5);
    double fd = pow(1.0 - 8.0 * r * s * s, (double)steps);
    double fc = exp(-2.0 * PI * PI * (double)steps * r * hs * hs);
    double ed = max_error(g, a, fd), ec = max_error(g, a, fc);
    printf("sum %.12f\n", sum);
    printf("digest %lld\n", (long long)hh);
    printf("error vs the scheme's factor %.15f\n", ed);
    printf("error vs the continuous solution %.9f\n", ec);
    return ed < 1e-12 ? 0 : 1;
}

/* ---------------------------------------------------------------- M/M/c */
static double *hp;
static int hn, hcap;
static void hpush(double x) {
    if (hn == hcap) { hcap = hcap ? hcap * 2 : 64; hp = realloc(hp, sizeof(double) * hcap); }
    int i = hn++;
    hp[i] = x;
    while (i > 0) {
        int p = (i - 1) / 2;
        if (hp[i] >= hp[p]) break;
        double t = hp[i]; hp[i] = hp[p]; hp[p] = t;
        i = p;
    }
}
static void hpop(void) {
    hp[0] = hp[--hn];
    int i = 0;
    for (;;) {
        int l = 2 * i + 1;
        if (l >= hn) break;
        int r = l + 1, c = (r < hn && hp[r] < hp[l]) ? r : l;
        if (hp[c] >= hp[i]) break;
        double t = hp[i]; hp[i] = hp[c]; hp[c] = t;
        i = c;
    }
}
static double expo(double rate) { return -log(1.0 - rng_unit()) / rate; }
static int run_queue(double lambda, double mu, int c, int customers, int64_t seed) {
    int warmup = customers / 20;
    double t0 = now_s();
    rng_state = (uint64_t)seed;
    double *q = malloc(sizeof(double) * 16);
    long qcap = 16, qh = 0, qt = 0;
    int nfree = c;
    double now = 0.0, next_arrival = expo(lambda);
    long arrived = 0, total = customers + warmup, batch = customers / 20, batch_n = 0, counted = 0, started = 0, max_queue = 0;
    double batch_sum = 0.0, sum = 0.0, busy_time = 0.0, start_measure = 0.0;
    double batches[64];
    int nb = 0;
    while (started < total) {
        int dep = hn > 0 && (arrived == total || hp[0] <= next_arrival);
        double t_next = dep ? hp[0] : next_arrival;
        if (started >= warmup) busy_time += (double)(c - nfree) * (t_next - now);
        now = t_next;
        if (dep) {
            hpop();
            if (qt > qh) {
                double arrival = q[qh++];
                if (started >= warmup) {
                    double w = now - arrival;
                    sum += w; counted++; batch_sum += w; batch_n++;
                    if (batch_n == batch) { batches[nb++] = batch_sum / (double)batch; batch_sum = 0.0; batch_n = 0; }
                }
                started++;
                if (started == warmup) start_measure = now;
                hpush(now + expo(mu));
            } else {
                nfree++;
            }
        } else {
            arrived++;
            if (arrived < total) next_arrival = now + expo(lambda);
            if (nfree > 0) {
                nfree--;
                if (started >= warmup) {
                    counted++; batch_n++;
                    if (batch_n == batch) { batches[nb++] = batch_sum / (double)batch; batch_sum = 0.0; batch_n = 0; }
                }
                started++;
                if (started == warmup) start_measure = now;
                hpush(now + expo(mu));
            } else {
                if (qt == qcap) {
                    if (qh > 0) { memmove(q, q + qh, sizeof(double) * (qt - qh)); qt -= qh; qh = 0; }
                    if (qt == qcap) { qcap *= 2; q = realloc(q, sizeof(double) * qcap); }
                }
                q[qt++] = now;
                if (qt - qh > max_queue) max_queue = qt - qh;
            }
        }
    }
    double m = 0.0;
    for (int i = 0; i < nb; i++) m += batches[i];
    m = m / (double)nb;
    double v = 0.0;
    for (int i = 0; i < nb; i++) v += (batches[i] - m) * (batches[i] - m);
    double k = (double)nb, se = sqrt(v / (k - 1.0) / k);
    double mean = sum / (double)counted, util = busy_time / (now - start_measure) / (double)c;
    fprintf(stderr, "queue: %.3f s\n", now_s() - t0);
    double a = lambda / mu, term = 1.0, s = 0.0;
    for (int i = 0; i < c; i++) { s += term; term = term * a / (double)(i + 1); }
    double cf = (double)c, top = term * cf / (cf - a), want = top / (s + top) / (cf * mu - lambda);
    double z = (mean - want) / se;
    printf("served %ld, longest queue %ld\n", counted, max_queue);
    printf("mean wait %.6f (Erlang C %.6f, standard error %.6f, z %.2f)\n", mean, want, se, z);
    printf("utilisation %.4f (expected %.4f)\n", util, lambda / mu / (double)c);
    return fabs(z) < 4.0 ? 0 : 1;
}

int main(int argc, char **argv) {
    if (argc >= 4 && !strcmp(argv[1], "bh"))
        return run_bh(atoi(argv[2]), atoi(argv[3]), argc > 4 ? atof(argv[4]) : 0.5, argc > 5 ? atof(argv[5]) : 0.001,
                      argc > 6 ? atof(argv[6]) : 0.01, argc > 7 ? atoll(argv[7]) : 1, 0);
    if (argc >= 4 && !strcmp(argv[1], "heat")) return run_heat(atoi(argv[2]), atoi(argv[3]), argc > 4 ? atof(argv[4]) : 0.25);
    if (argc >= 6 && !strcmp(argv[1], "queue"))
        return run_queue(atof(argv[2]), atof(argv[3]), atoi(argv[4]), atoi(argv[5]), argc > 6 ? atoll(argv[6]) : 1);
    fprintf(stderr, "usage: sim_c bh N STEPS | heat N STEPS | queue LAMBDA MU C CUSTOMERS\n");
    return 2;
}
