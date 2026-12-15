/* A small C library used by the bindgen test. */
#ifndef GEO_H
#define GEO_H
#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
#include <stdio.h>

#define GEO_VERSION 3
#define GEO_MAX_POINTS (1 << 10)
#define GEO_NAME "geo"

typedef struct { double x, y; } geo_vec2_t;
struct geo_rect { geo_vec2_t min, max; };
typedef struct geo_rect geo_rect;
typedef struct geo_handle geo_handle; /* opaque */

enum geo_shape { GEO_CIRCLE, GEO_SQUARE = 4, GEO_TRIANGLE, GEO_ALL = GEO_CIRCLE | GEO_SQUARE };

geo_vec2_t geo_add(geo_vec2_t a, geo_vec2_t b);
double geo_area(struct geo_rect r);
int geo_sides(enum geo_shape s);
uint8_t geo_checksum(const uint8_t *bytes, size_t len);
int64_t geo_sum(const int64_t *xs, int64_t n);
void geo_scale(double *xs, size_t n, double k);
void geo_bump(int64_t *counter);
size_t geo_fill(uint8_t *buf, size_t len, uint8_t start);
void geo_negate(int32_t *xs, int64_t n);
const char *geo_describe(const char *name, bool loud);
int64_t geo_apply(int64_t (*f)(void *ctx, int64_t v), void *ctx, int64_t v);
extern long geo_ticks(void) __attribute__((nothrow));
static inline int geo_twice(int x) { return 2 * x; }
geo_handle *geo_open(const char *path);
int geo_open_into(geo_handle **out, const char *path);
int64_t geo_handle_id(const geo_handle *h);
void geo_close(geo_handle *h);
int geo_printf(const char *fmt, ...);
float geo_ratio(void);
#endif
