#include "common.h"
static bool *rows, *maxs, *mins; static int64_t *queen;
static bool get(int r, int c) { return rows[r] && maxs[c + r] && mins[c - r + 7]; }
static void set(int r, int c, bool v) { rows[r] = v; maxs[c + r] = v; mins[c - r + 7] = v; }
static bool place(int c) {
    for (int r = 0; r < 8; r++) if (get(r, c)) {
        queen[r] = c; set(r, c, false);
        if (c == 7) return true;
        if (place(c + 1)) return true;
        set(r, c, true);
    }
    return false;
}
static bool queens(void) {
    rows = malloc(8); maxs = malloc(16); mins = malloc(16); queen = malloc(8 * sizeof(int64_t));
    for (int i = 0; i < 8; i++) { rows[i] = true; queen[i] = -1; }
    for (int i = 0; i < 16; i++) { maxs[i] = true; mins[i] = true; }
    bool ok = place(0);
    free(rows); free(maxs); free(mins); free(queen);
    return ok;
}
static bool benchmark(void) { bool ok = true; for (int i = 0; i < 10; i++) ok = ok && queens(); return ok; }
int main(int argc, char **argv) {
    int64_t n = iterations(argc, argv); bool r = false;
    for (int64_t i = 0; i < n; i++) { r = benchmark(); if (!r) { printf("wrong\n"); return 0; } }
    printf("%s\n", r ? "true" : "false");
}
