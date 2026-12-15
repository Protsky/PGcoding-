# sim: findings

| # | Kind | Severity | Finding | Fix / regression test |
|---|---|---|---|---|
| 1 | runtime (memory, concurrency) | critical | `par_map` called in a loop leaked memory and slowed down quadratically: each worker thread took a new 64 KB slab, and the shared free lists were walked end to end at every thread exit. `heat 200 1000 -j 4` took 14.7 s (0.1 s sequential) and grew 110 KB per step | spare slab regions are reused and free lists are pushed and popped as whole chains (BUGS #91); e2e `par_map_loop_memory_flat` (194 MB over 3000 calls before, flat now) |
| 2 | language (literals) | medium | 64-bit hex constants (`0x9E3779B97F4A7C15`, splitmix64; `0xcbf29ce484222325`, FNV) were rejected: even `std.random` wrote them as negative decimals | hex and binary literals are 64-bit patterns (BUGS #90); `tests/run/hex_bit_pattern.pg`, `tests/errors/hex_too_wide.pg` |
| 3 | missing API | medium | no double-ended queue for the FIFO of waiting customers | `collections.Deque[T]`, tested against an array model over 5000 random operations |
| 4 | performance (codegen) | high | stencil loops kept a bounds check and an overflow check at every index: 2.8x C on `heat` | loop versioning: one check before an innermost loop whose indexes are the counter plus an unchanging offset, then an unchecked copy (BUGS #92); `tests/run/loop_versioning.pg`; 1.06x C |
| 5 | performance (build flags) | medium | `-fvect-cost-model=very-cheap` kept GCC from vectorizing loops that need an aliasing check | GCC's `-O3` cost model (BUGS #93): sieve 0.15 -> 0.105 s, pipeline 0.107 -> 0.077 s |
| 6 | performance (runtime) | medium | `xs.pop()` copied its element with a call of `memcpy` (the size was read from the array's descriptor): 18% of `bh`'s instructions | the size is a constant at each call, so the copy is a move (BUGS #94) |
| 7 | library (by design) | low | `cli.Args.get` reads positionals only and `value` options only; there is `int` for options but no `float` | worked around in `main.pg` (`text`) |
| 8 | tooling (pre-existing) | low | a panic caught by the internal `__catch_panic` does not release the locals of the frame that panicked (ASan reports them as leaks) | documented in KNOWN_LIMITATIONS; tests allocate outside panicking closures |
