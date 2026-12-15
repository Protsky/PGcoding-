#include "geo.h"
#include <ctype.h>
#include <string.h>
geo_vec2_t geo_add(geo_vec2_t a, geo_vec2_t b) { return (geo_vec2_t){ a.x + b.x, a.y + b.y }; }
double geo_area(struct geo_rect r) { return (r.max.x - r.min.x) * (r.max.y - r.min.y); }
int geo_sides(enum geo_shape s) { return s == GEO_CIRCLE ? 0 : s == GEO_SQUARE ? 4 : 3; }
uint8_t geo_checksum(const uint8_t *b, size_t n) { uint8_t c = 0; for (size_t i = 0; i < n; i++) c ^= b[i]; return c; }
int64_t geo_sum(const int64_t *xs, int64_t n) { int64_t s = 0; for (int64_t i = 0; i < n; i++) s += xs[i]; return s; }
void geo_scale(double *xs, size_t n, double k) { for (size_t i = 0; i < n; i++) xs[i] *= k; }
void geo_bump(int64_t *c) { (*c)++; }
const char *geo_describe(const char *name, bool loud) {
    static char buf[64];
    snprintf(buf, sizeof buf, "%s%s", name, loud ? "!" : ".");
    return buf;
}
int64_t geo_apply(int64_t (*f)(void *, int64_t), void *ctx, int64_t v) { return f(ctx, f(ctx, v)); }
long geo_ticks(void) { return 42; }
#include <stdlib.h>
struct geo_handle { int64_t id; };
geo_handle *geo_open(const char *path) { geo_handle *h = malloc(sizeof *h); h->id = (int64_t)strlen(path); return h; }
int geo_open_into(geo_handle **out, const char *path) { *out = geo_open(path); return 0; }
int64_t geo_handle_id(const geo_handle *h) { return h ? h->id : -1; }
void geo_close(geo_handle *h) { free(h); }
int geo_printf(const char *fmt, ...) { (void)fmt; return 0; }
float geo_ratio(void) { return 0.5f; }
size_t geo_fill(uint8_t *buf, size_t len, uint8_t start) { for (size_t i = 0; i < len; i++) buf[i] = (uint8_t)(start + i); return len; }
void geo_negate(int32_t *xs, int64_t n) { for (int64_t i = 0; i < n; i++) xs[i] = -xs[i]; }
