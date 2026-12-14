/* shared by the AWFY C references: iterations from argv[1], the AWFY random generator */
#include <stdio.h>
#include <stdlib.h>
#include <stdint.h>
#include <stdbool.h>
static int64_t iterations(int argc, char **argv) { return argc > 1 ? atoll(argv[1]) : 1; }
typedef struct { int64_t seed; } Rand;
static inline int64_t rand_next(Rand *r) { r->seed = ((r->seed * 1309) + 13849) & 65535; return r->seed; }
