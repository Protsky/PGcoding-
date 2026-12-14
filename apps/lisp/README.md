# lisp: a Scheme-like interpreter in PG

A tree-walking interpreter for a small Scheme: integers, booleans, strings, symbols,
lists, `define`, `lambda` (with rest parameters), `if`, `cond`, `let`, `begin`, `set!`,
`and`, `or`, `quote`, 43 builtins, and `map`/`filter`/`foldl`/`range` written in Lisp.

    pg run src/main.pg tests/basics.scm
    pg run src/main.pg -e "(+ 1 2)"
    ./run_tests.sh                       # 4 programs against their expected output

What it exercises in PG: a recursive enum with an array payload, three modules, a large
state struct passed `inout` through mutual recursion, `Result` and `?` on every path,
`HashMap`, string processing, and code written for constant memory under value
semantics: environments live in an arena of frames indexed by `Int` (closures hold a
frame index, so a recursive `define` sees itself), and a frame no closure captured is
freed when its call returns or makes a tail call. A tail-recursive loop of 1,000,000
iterations runs with at most 12 live frames (`--stats`). Integer overflow is a Lisp
error, not a panic (checked by hand: PG has no `checked_add`).

## Speed against the same design in Python (`bench/lisp.py`)

| Benchmark | PG (`--release`) | Python 3 | PG faster by |
|---|---|---|---|
| `fib.scm`: (fib 25) | 136 ms | 944 ms | 6.9x |
| `loop.scm`: 3,000,000 tail calls | 2.24 s | 12.9 s | 5.8x |
| `sort.scm`: quicksort of 1500 numbers, 20 times | 2.32 s | 6.46 s | 2.8x |

Before one workaround, the PG build was 2.8x slower on the first two: reading the
`const` array of builtin names rebuilt the 43-element array at every builtin call
(`apps/FINDINGS.md`). `sort` spends its time copying lists (`cdr` is a slice: lists are
arrays), with a retain and a release per element, as Python's does.
