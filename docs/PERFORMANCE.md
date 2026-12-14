# Writing fast PG

PG has value semantics: assigning or passing a value never lets two names see each
other's changes. The compiler makes that cheap with reference counting, copy-on-write,
moves at a variable's last use and in-place reuse of unique values. Most ordinary code
therefore runs in linear time with no copying. A few shapes still copy on every
iteration, which makes them quadratic. Each has a linear form that does the same thing.

Every number below comes from `tools/perfprobe/perfprobe.py` (each loop run in release at
N and 4N; linear code grows about 4x) or `bench/awfy/run.py`, on 2026-12-14.

## Quadratic shapes and their linear forms

| Quadratic (time for 4x the input) | Linear form (time for 4x the input) |
|---|---|
| Grouping through a copy: `var g = m.get_or(k, []); g.push(x); m.set(k, g)` (22-28x) | `m.update(k, [], fn(g) { var a = g; a.push(x); a })` (3.3x), or `var g = m.remove(k).unwrap_or([])`, push, `m.set(k, g)` (2.1x) |
| Copy, change, store back: `var b = bs[i]; b.items.push(x); bs[i] = b` (21x) | change in place: `bs[i].items.push(x)` (1.8x) |
| The same through an `Option` field: `match h.opt { Some(a) => { var b = a; b.push(x); h.opt = Some(b) } ... }` (23x) | empty the field first: `let cur = h.opt; h.opt = None; match cur { ... }` (1.5x) |
| A queue popped from the front: `while let [x, ..rest] = q { ...; q = rest }` (15-18x) | an index: `var head = 0; while head < q.len() { let x = q[head]; head += 1 ... }`; popping from the back, `while let [..rest, x] = q { q = rest }`, is linear (2.4x) |

The rule behind the first three: a value read out of a *place* (an array element, a
field, a map entry) is shared with that place, so the first change copies it. A local
variable is moved at its last use instead. Change the place itself, or empty the place
before changing the copy.

## Shapes that are already linear

Measured linear, so there is no need to work around them: `s = s + x` and `s += x` on
strings, `xs = xs + [x]`, `xs.push(x)` on a local, a field, an `inout` parameter or a
nested array (`g[i].push(x)`), returning a changed array from a by-value function
(`fn with(xs: [Int], x: Int) -> [Int] { var ys = xs; ys.push(x); ys }`), `fold` with an
array accumulator, `map`/`filter` chains, `range_iter(...).map(...).filter(...).fold(...)`
(fused, no intermediate arrays), `HashMap.update`, `Map` and `HashMap` get and set, `Set.insert`,
`sort`/`sorted`, `split`/`join`/`lines`/`chars`, `StrBuilder`, `json.parse` and
`stringify`, building and walking enum lists.

## Where PG is slower than C, and why

On the array kernels in `bench/` (sieve, nbody, spectral norm, mandelbrot, fannkuch,
binary trees, hashing, sorting, pipelines) PG runs at 0.64x-1.31x the time of C (`fib`'s
0.09x is an artifact of GCC, `notes/FOR_COMPILER_SESSION.md` section 5). On the Are-We-Fast-Yet
benchmarks in `bench/awfy/`, PG matches C on Float arithmetic (`mandelbrot` 1.02x, `nbody`
1.06x). On the ones that use linked structures and small objects it is 1.2x-4.9x slower
than hand-written C (gcc -O2): `storage` 1.17x, `queens` 1.33x, `sieve` 1.35x,
`bounce` 1.49x, `permute` 2.48x, `towers` 4.12x, `richards` 4.33x, `list` 4.88x (one
run on 2026-12-14; earlier runs differ by up to 10%). The cost is reference counting on structures that are read or walked
(retain and release for each node visited), bounds and overflow checks in tight
recursion, and, in `richards`, the front pop of short queues. Compiler changes that
would remove most of it are proposed in (`notes/FOR_COMPILER_SESSION.md` sections 6, 8 and 10), not
something to code around, except where the table above gives a linear form.

## Costs found in real programs (`apps/`)

- **A `const` array is built again at every use.** `const TABLE: [Int] = [...]` read in a
  loop allocates and fills the array on each read (214 ns for 32 elements). Until the
  compiler stores it once, keep such a table in a `let` outside the loop or in a field of
  your state (`apps/lisp` got 2.8x faster this way).
- **`split` allocates every field.** Parsing a line into 11 fields makes 11 strings; on a
  log parser that was a third of the run and the main reason it is 1.9x slower than the
  same program in Rust. When only a few fields matter, `find` and `slice` on the line
  cost less than `split`.
- **`par_map` pays for sharing.** A program that uses parallelism gets atomic reference
  counts everywhere, and workers that allocate compete for `malloc`: 16 equal chunks of a
  log parser ran 1.6x faster on 4 threads, not 4x. It pays most on work that computes
  more than it allocates (numeric kernels, per-item searches).
- **Deep recursion has half the room in debug builds.** `pg run` (tcc) uses larger stack
  frames than `pg build --release`: an interpreter recursing per nested call overflowed
  near 2800 levels in debug and 4000+ in release. Make recursion depth a checked limit,
  or turn it into a loop, rather than relying on the release figure.

## Checks

`pg build --release` keeps overflow, bounds and contract checks, except those the
verifier proves can never fail (`pg verify FILE.pg` lists them). A `requires` that
states an index range (`requires 0 <= i && i < xs.len()`) lets the verifier remove the
bounds checks inside the function.
