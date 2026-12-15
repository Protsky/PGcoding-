# sim: simulations with checked results

Phase 3, project F2 of the validation programme ([../ROADMAP.md](../ROADMAP.md)): numerical
code in PG, checked against known answers and against C and Rust references that must
print **the same bits**.

| Command | What it simulates | How the result is checked |
|---|---|---|
| `sim bh N STEPS` | gravity of a rotating disc of N bodies: Barnes-Hut quadtree (flat arrays, rebuilt each step without allocating), leapfrog integrator | `theta = 0` equals the direct sum; the force error falls with `theta` (< 0.5% at 0.3); momentum kept to 1e-12 and energy to 1e-4 over 200 steps (`--energy`) |
| `sim heat N STEPS` | the heat equation on the unit square, explicit five-point scheme (`-j T` splits each step over T threads with `par_map`) | the grid equals the scheme's exact factor to 1e-13; the error against the continuous solution falls 4x when h halves; the parallel run is bit-identical |
| `sim queue LAMBDA MU C N` | an M/M/c queue by discrete events (`collections.Heap`, `collections.Deque`) | the mean wait agrees with the Erlang C formula within 4 standard errors (20 batch means); utilisation within 0.02 |

```sh
pg build --release src/main.pg -o sim
./sim bh 2000 50 --energy
./sim heat 200 1000 -j 4
./sim queue 4.5 1 5 1000000
pg test src/main.pg            # 10 unit tests
./run_tests.sh                 # unit tests, checks, and the C and Rust references
```

Exit status: 0 ok, 1 a check failed, 2 usage.

## Same bits as C and Rust

`ref/sim.c` and `ref/sim.rs` (safe Rust: bounds-checked indexing, `Vec` as the stack,
`BinaryHeap`, `VecDeque`) do the same floating-point operations in the same order, with
the same generator (splitmix64). Every line PG prints, including a 64-bit FNV hash of
every position and velocity, is identical to theirs on x86-64 (the C library's `sin`,
`cos`, `log`, `exp`, `pow` are shared; GCC does not contract to FMA without `-march`).

## Performance (shared 4-core VM, best of 5)

| Workload | PG | C (`-O3`) | Rust (`-C opt-level=3`) |
|---|---|---|---|
| `bh 20000 20` | 1.46 s | 1.10 s | 1.18 s |
| `heat 500 2000` | 0.35 s | 0.33 s | 0.50 s |
| `queue 4.5 1 5 4000000` | 0.31 s | 0.21 s | 0.22 s |

Before the compiler work this app caused (BUGS #91-#94): `bh` 2.5 s, `heat` 1.1 s,
`queue` 0.50 s, and `heat -j 4` took 14.7 s (a memory leak in `par_map`, now 0.1 s).
What remains against Rust is PG's model, measured with callgrind: copy-on-write
uniqueness checks on every array write and push, and overflow checks (Rust drops them in
release builds). Bounds checks on data-dependent indexes (tree nodes) are paid by both.

## Findings

See [FINDINGS.md](FINDINGS.md).
