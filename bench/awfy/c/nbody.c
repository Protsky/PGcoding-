#include "common.h"
#include <math.h>
typedef struct { double x, y, z, vx, vy, vz, mass; } Body;
#define PI 3.141592653589793
#define SOLAR_MASS (4 * PI * PI)
#define DAYS 365.24
static Body body(double x, double y, double z, double vx, double vy, double vz, double mass) {
    return (Body){x, y, z, vx * DAYS, vy * DAYS, vz * DAYS, mass * SOLAR_MASS};
}
static Body *create_bodies(void) {
    Body *bs = malloc(5 * sizeof(Body));
    bs[0] = body(0, 0, 0, 0, 0, 0, 1);
    bs[1] = body(4.84143144246472090e+00, -1.16032004402742839e+00, -1.03622044471123109e-01,
                 1.66007664274403694e-03, 7.69901118419740425e-03, -6.90460016972063023e-05, 9.54791938424326609e-04);
    bs[2] = body(8.34336671824457987e+00, 4.12479856412430479e+00, -4.03523417114321381e-01,
                 -2.76742510726862411e-03, 4.99852801234917238e-03, 2.30417297573763929e-05, 2.85885980666130812e-04);
    bs[3] = body(1.28943695621391310e+01, -1.51111514016986312e+01, -2.23307578892655734e-01,
                 2.96460137564761618e-03, 2.37847173959480950e-03, -2.96589568540237556e-05, 4.36624404335156298e-05);
    bs[4] = body(1.53796971148509165e+01, -2.59193146099879641e+01, 1.79258772950371181e-01,
                 2.68067772490389322e-03, 1.62824170038242295e-03, -9.51592254519715870e-05, 5.15138902046611451e-05);
    double px = 0, py = 0, pz = 0;
    for (int i = 0; i < 5; i++) { px += bs[i].vx * bs[i].mass; py += bs[i].vy * bs[i].mass; pz += bs[i].vz * bs[i].mass; }
    bs[0].vx = 0.0 - (px / SOLAR_MASS); bs[0].vy = 0.0 - (py / SOLAR_MASS); bs[0].vz = 0.0 - (pz / SOLAR_MASS);
    return bs;
}
static void advance(Body *bs, int n, double dt) {
    for (int i = 0; i < n; i++) {
        Body *a = &bs[i];
        for (int j = i + 1; j < n; j++) {
            Body *b = &bs[j];
            double dx = a->x - b->x, dy = a->y - b->y, dz = a->z - b->z;
            double d2 = dx * dx + dy * dy + dz * dz;
            double distance = sqrt(d2);
            double mag = dt / (d2 * distance);
            a->vx = a->vx - (dx * b->mass * mag); a->vy = a->vy - (dy * b->mass * mag); a->vz = a->vz - (dz * b->mass * mag);
            b->vx = b->vx + (dx * a->mass * mag); b->vy = b->vy + (dy * a->mass * mag); b->vz = b->vz + (dz * a->mass * mag);
        }
    }
    for (int i = 0; i < n; i++) { bs[i].x += dt * bs[i].vx; bs[i].y += dt * bs[i].vy; bs[i].z += dt * bs[i].vz; }
}
static double energy(Body *bs, int n) {
    double e = 0.0;
    for (int i = 0; i < n; i++) {
        Body *a = &bs[i];
        e += 0.5 * a->mass * (a->vx * a->vx + a->vy * a->vy + a->vz * a->vz);
        for (int j = i + 1; j < n; j++) {
            Body *b = &bs[j];
            double dx = a->x - b->x, dy = a->y - b->y, dz = a->z - b->z;
            e -= (a->mass * b->mass) / sqrt(dx * dx + dy * dy + dz * dz);
        }
    }
    return e;
}
int main(int argc, char **argv) {
    int64_t n = iterations(argc, argv), ok = 0;
    for (int64_t k = 0; k < n; k++) {
        Body *bs = create_bodies();
        for (int s = 0; s < 250000; s++) advance(bs, 5, 0.01);
        double e = energy(bs, 5);
        free(bs);
        if (e != -0.1690859889909308) { printf("wrong: %.17g\n", e); return 0; }
        ok++;
    }
    printf("%lld\n", (long long)ok);
}
