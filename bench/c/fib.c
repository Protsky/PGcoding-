#include <stdio.h>
#include <stdint.h>
static int64_t fib(int64_t n) { return n < 2 ? n : fib(n - 1) + fib(n - 2); }
/* 35 with no arguments: an input the compiler cannot see */
int main(int argc, char **argv) { (void)argv; printf("%lld\n", (long long)fib(35 + argc - 1)); return 0; }
