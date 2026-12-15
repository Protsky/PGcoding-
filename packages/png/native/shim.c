/* A thin layer over libpng's simplified API (png_image_*) reading from and writing to
 * memory, with 64-bit sizes and `uint8_t` buffers, so the PG declarations need no libpng
 * types. Pixels are always 8-bit RGBA, rows top to bottom with no padding. Every function
 * checks its buffer sizes. On failure the functions return -1 and write libpng's
 * explanation, NUL-terminated and truncated to fit, into the caller's `err` buffer. */
#include <stdint.h>
#include <string.h>
#include <stdio.h>
#include <png.h>

/* Write the message into err[0..cap) (always NUL-terminated when cap > 0). */
#define SAY(...) ((err && errcap > 0) ? (void)snprintf((char *)err, (size_t)errcap, __VA_ARGS__) : (void)0)

static int64_t fail(png_image *img, const char *what, uint8_t *err, int64_t errcap) {
    SAY("%s: %s", what, img->message[0] ? img->message : "unknown error");
    png_image_free(img);
    return -1;
}

/* Read the header of the PNG in `data`: 0 with the size in *w and *h, or -1. */
int64_t pgpng_info(const uint8_t *data, int64_t n, int64_t *w, int64_t *h, uint8_t *err, int64_t errcap) {
    png_image img;
    memset(&img, 0, sizeof img);
    img.version = PNG_IMAGE_VERSION;
    *w = 0;
    *h = 0;
    if (!data || n < 8) {
        SAY("not a PNG file (%lld bytes)", (long long)n);
        return -1;
    }
    if (!png_image_begin_read_from_memory(&img, data, (size_t)n)) return fail(&img, "cannot read PNG", err, errcap);
    *w = img.width;
    *h = img.height;
    png_image_free(&img);
    return 0;
}

/* Decode the PNG in `data` into `out`, which must hold exactly w * h * 4 bytes for the
 * width and height that pgpng_info reported: 0, or -1. */
int64_t pgpng_decode(const uint8_t *data, int64_t n, uint8_t *out, int64_t cap, int64_t w, int64_t h,
                     uint8_t *err, int64_t errcap) {
    png_image img;
    memset(&img, 0, sizeof img);
    img.version = PNG_IMAGE_VERSION;
    if (!data || n < 8) {
        SAY("not a PNG file (%lld bytes)", (long long)n);
        return -1;
    }
    if (!png_image_begin_read_from_memory(&img, data, (size_t)n)) return fail(&img, "cannot read PNG", err, errcap);
    img.format = PNG_FORMAT_RGBA;
    if ((int64_t)img.width != w || (int64_t)img.height != h || w <= 0 || h <= 0 ||
        w > INT64_MAX / 4 / h || cap != w * h * 4 || (int64_t)PNG_IMAGE_SIZE(img) != cap) {
        png_image_free(&img);
        SAY("PNG size does not match the buffer");
        return -1;
    }
    /* finish_read frees the image's internal state, on success and on failure. */
    if (!png_image_finish_read(&img, NULL, out, 0, NULL)) {
        SAY("cannot decode PNG: %s", img.message[0] ? img.message : "unknown error");
        png_image_free(&img);
        return -1;
    }
    return 0;
}

/* Encode the w x h RGBA `pixels` as a PNG into `out`: the PNG's length if it fits in
 * `cap` bytes; if not, the length needed (larger than `cap`), with `out` untouched
 * beyond `cap`; -1 on error. */
int64_t pgpng_encode(uint8_t *out, int64_t cap, const uint8_t *pixels, int64_t n, int64_t w, int64_t h,
                     uint8_t *err, int64_t errcap) {
    if (w <= 0 || h <= 0 || w > 0x7fffffff / 4 || h > 0x7fffffff || n != w * h * 4 || !pixels) {
        SAY("pixel buffer does not match the image size");
        return -1;
    }
    png_image img;
    memset(&img, 0, sizeof img);
    img.version = PNG_IMAGE_VERSION;
    img.width = (png_uint_32)w;
    img.height = (png_uint_32)h;
    img.format = PNG_FORMAT_RGBA;
    png_alloc_size_t size = cap > 0 ? (png_alloc_size_t)cap : 0;
    int ok = png_image_write_to_memory(&img, cap > 0 ? out : NULL, &size, 0, pixels, 0, NULL);
    int64_t result;
    if (ok) {
        result = (int64_t)size;
    } else if (size != 0 && (int64_t)size > cap) {
        result = (int64_t)size; /* the buffer was too small: this is the size needed */
    } else {
        SAY("cannot encode PNG: %s", img.message[0] ? img.message : "unknown error");
        result = -1;
    }
    png_image_free(&img);
    return result;
}

const char *pgpng_version(void) { return png_get_libpng_ver(NULL); }
