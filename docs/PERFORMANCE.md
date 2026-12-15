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

## Where PG is slower than C and Rust, and why

On the array kernels in `bench/` (sieve, nbody, spectral norm, mandelbrot, fannkuch,
binary trees, hashing, sorting, pipelines) PG runs at 0.64x-1.31x the time of C (`fib`'s
0.09x is an artifact of GCC, `notes/FOR_COMPILER_SESSION.md` section 5).

`bench/awfy/` also has idiomatic safe Rust ports (`rustc -C opt-level=3`, overflow checks
off). Instructions executed per iteration (callgrind, deterministic; 2026-12-14), PG / Rust:
`storage` 0.51x, `sieve` 0.53x, `queens` 0.70x, `permute` 0.81x, `list` 0.86x,
`mandelbrot` 0.90x, `richards` 0.97x, `towers` 0.98x, `bounce` 0.996x, `nbody` 1.29x
(LLVM fully unrolls the five bodies, keeps them in registers and computes two pairs at
once with `sqrtpd`; GCC does neither, even on C written that way, and neither does
Clang on C: the C port takes 139M instructions with GCC and 156M with Clang at `-O3`, PG 133M,
Rust 103M). What remains:

- overflow checks, which PG keeps in release builds and Rust drops. The verifier removes
  those whose operands it can bound (inferred parameter, result and field bounds, sums
  of two parameters, loop invariants); it cannot bound a counter bumped in a loop whose
  trip count it does not know (`moves += 1` in `towers`, `holds += 1` in `richards`);
- `nbody` (above): a backend difference that the C PG emits does not change;
- a node taken off one list and put on another is freed and allocated again rather than
  relinked (`towers`; the allocation reuses the freed block at once).

Compiler changes that would remove more of it are proposed in
`notes/FOR_COMPILER_SESSION.md` (sections 6, 8 and 10); the table above gives the
linear forms of the shapes that matter most.

## Costs found in real programs (`apps/`)

- **Stencils and other `a[i + k]` loops are checked once.** In an innermost
  `for i in lo..hi` (exclusive, no invariants) whose indexes are `i`, `i + k` or `i - w`
  with offsets the body does not assign, and whose arrays the body does not replace,
  release builds check the whole range before the loop and run an unchecked copy that
  GCC vectorizes. A push, a nested loop, an index computed from data, or an assignment
  to the offset keeps the checked loop. `apps/sim` `heat`: 1.06x C.
- **Constant tables are free.** An array literal of literals (any `const` array) is built
  once and shared; changing a copy of it copies it first.
- **`split` allocates every field** (except empty and one-character ASCII ones). Parsing
  a line into 11 fields makes up to 11 strings; it is the main reason a log parser is
  1.8x slower than the same program in Rust. When only a few fields matter, `find` and `slice` on the line
  cost less than `split`.
- **`par_map`: give each task its own input.** A program that uses parallelism gets
  atomic reference counts, and work done before the tasks start stays sequential. A log
  parser that split all lines first and passed slices to the tasks ran 1.6x faster on 4
  threads; cutting the text at line ends by byte offset and letting each task split its
  own piece made it 2.7x (`apps/logstat/src/main.pg`, `cuts`).
- **Recursion depth.** `main` runs on a 256 MiB stack (`PG_STACK_MB`), so a plain
  recursive function goes about a million levels deep in debug and release builds. An
  interpreter or parser that recurses on its input should still check a depth limit.

## Checks

`pg build --release` keeps overflow, bounds and contract checks, except those the
verifier proves can never fail (`pg verify FILE.pg` lists them). A `requires` that
states an index range (`requires 0 <= i && i < xs.len()`) lets the verifier remove the
bounds checks inside the function.

An index that a loop keeps inside a table, such as a hash probe
`i = (i + 1) & mask` with `mask = t.len() - 1` and `mask >= 0` checked once before the
loop, or a ring index `(i + 1) % n`, loses its bounds and overflow checks: the verifier
tries `0 <= i` and `i < len` as loop invariants for the integers a small loop uses as an
index. An index that can run past the end (`i += 1` with no wrap) keeps its checks.

A counter that grows by at most one per iteration of a `for` loop (`if p { n += 1 }`) is
bounded by the number of iterations, so its overflow check goes when its start value
leaves room; one that grows by more, or across nested loops, keeps its check. Long
compile times can be traced with `PG_VERIFY_TIMES=100 pg check FILE.pg` (functions whose
verification takes 100 ms or more).
