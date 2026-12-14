# Proposals for the compiler (from the parallel tooling work)

Found by the tools on branch `claude/elegant-maxwell-o8h1i8` (`evals/`, `tools/`).
They need changes in the parser, checker or diagnostics, which this branch does not
touch. Each item gives the evidence; the reproducers are inline.

One correctness bug was found, in module loading (§13, item 0 below). The code
generator and verifier showed none (difftest, 480 random programs in 8 configurations,
800 verifier oracles: no false proof). Everything else below is about completeness,
speed and diagnostics. Ordered by measured impact:

| # | Change | Evidence |
|---|---|---|
| 0 | Module prefixes collide: `a/b.pg` and `a_b.pg` are both `a_b`, the second import silently binds the first module (§13). **Fixed on this branch** (`check_origin` in `src/main.rs`, E0002; `tests/modules_ext.rs`): please merge, and consider an E0002 note in `docs/ERRORS.md` | was wrong output, no diagnostic: `notes/repros/module_prefix_collision/` |
| 1 | Fix edits for the "PG calls this X" hints and the habits of §1 (`let mut`, `impl[T]`, `str(x)`, `Map()`, `json.Bool`) | `pg fix` recovered 0 tasks in every condition. The prototype `tools/habits/fix_habits.py`, which applies exactly these edits from the JSON diagnostics, takes the no-documentation condition from 2/20 to 20/20 (easy) and from 11/20 to 17/20 (hard): `evals/RESULTS.md`. On solutions written after the rules were frozen (Haiku, no documentation) it gives 2/20 -> 13/20 (hard) and 3/15 -> 14/15 (held-out). The misses need hints first: `Map::new()` (message names the rule, no edit), `format("{:.2}", x)` -> `x.to_fixed(2)`, `|x| e` -> `fn(x) { e }`, `xs[a..b]` -> `xs.slice(a, b)` (E0316 help names `range`), `ord(c)` -> `c.byte_at(0)`-style. Also: the existing fix for `Map()` offers `map`, a wrong edit |
| 2 | Move out of a place that is overwritten before it is read again (§10) | 4 quadratic idioms (21-28x for 4x input); towers' `rc == 1` path never fires |
| 3 | `ensures` over `inout` parameters and struct fields (§12.1) | never proved today, not even `x += 1`; blocks every stateful kernel |
| 4 | Borrowed parameters for read-only walks (§6) | list 4.5x C, 56% of instructions are retain/release |
| 5 | Congruence: `xs[a] == xs[b]` when `a == b`; substitute equalities into products (§11.2, §11.3) | max-of-array not provable; cost 2 of 15 PG-Vericoding tasks, forced workarounds for both models with tools |
| 6 | Bool loop invariants (§11.1) | `invariant ok` never preserved |
| 7 | Houdini candidates from `forall` bounds and the loop index (§7) | 1 in 5 true array claims proved |
| 8 | Front pop through `[x, ..rest]` (§8) | quadratic; 35% of Richards |
| 9 | `&`, `^`, `<<`, `min`, `max` in the verifier (§12.2, §12.3) | CRC and saturation kernels unprovable |
| 10 | `Map.remove` rebalancing (§4), the `fib` row (§5), release pass in `run_programs` (§3) | small |

## 1. Diagnostics for habits from other languages (evidence: `evals/RESULTS.md`)

An agent writing PG without documentation failed 18 of 20 tasks, 18 of them only
because of `let mut`. With a fix for the five patterns below, `pg fix` alone would
have taken it from 10% to about 90%.

- `let mut t = 0` → E0100 `expected '=', found identifier 't'` with no help and no
  fix. Wanted: help "PG writes `var t = ...` for a mutable binding" and a
  machine-applicable fix replacing `let mut` with `var`.
- `str(i)` → E0309 `unknown name 'str'`. Wanted: "use `i.to_str()`", with a fix.
- `float(n)` / `int(x)` → E0309. Wanted: `n.to_float()` / `x.to_int()`, with a fix.
- `Map()`, `HashMap()`, `Set()` → E0309 with "did you mean `map`?" (misleading).
  Wanted: `Map.new()`, with a fix.
- `parse_int(s)` → E0309 with "did you mean `parse_ints`?". Wanted: "`parse_int` is
  a method: `s.parse_int()`". The same holds for every free-function call whose name
  is a method of the argument's type (`len(xs)` is already handled).

- `impl[T] Stack[T] { ... }` (Rust syntax) → E0100 `expected type or trait name,
  found '['`, no help. Every model in the hard set wrote it (3 of 3, even with the
  card). Wanted: "PG declares the type parameters on the type: `impl Stack[T]`", with
  a fix that deletes `[T]` after `impl`.
- A bare variant of an imported enum (`Array(items)` in a match on `json.Json`) →
  E0344 `unknown variant 'Array'` whose help lists `Array` among the variants, which
  reads as a contradiction. Wanted: "variants of `std.json` are written `json.Array`",
  with a fix.
- `format_float(x, 2)` → E0309 with no help. Wanted: `x.to_fixed(2)`.
- `pg query members` on the result of `json.parse(text)` answers "no variable or field
  here" (reported by the agent in condition C): members of a call's result type would
  have answered its question about `json.Object`.

- **Make the "PG calls this X" hints machine-applicable.** Measured: `pg fix` recovered
  0 tasks in every PG-Eval condition, because these hints (E0333 "PG calls this
  `words`", E0344's list of variants) have `"fixes": []`. A fix edit that renames the
  method or variant would have solved 2 of 3 failures of the no-documentation condition
  on the held-out set. Wanted for E0344 in particular: the closest variant
  (`json.Bool` → `json.Boolean`, `Arr` → `Array`) as a fix.
- E0304 "unreachable code" after a `while true` loop that only exits by `return`
  (`while true { match cur { Nil => return t, ... } }` then `t`): an error whose help
  speaks of code after `return`/`break`. Agents wrote this twice. Wanted: say that the
  loop never ends without `break`, and offer the removal as a fix (or make it a warning).

## 2. Small diagnostic gaps seen while writing the task references

- E0004 "unterminated string in interpolation" for `"{"` knows the fix (its help
  says to write `\{`) but has `"fixes": []`.
- `n.to_int()` on an `Int` (e.g. `"a".byte_at(0).to_int()`) → E0333 "no method
  `to_int` on type `Int`". Wanted: "`n` is already an `Int`", with a fix that
  removes the call.

## 3. Test coverage

`tests/e2e.rs` runs `tests/run` only in the default debug configuration.
`tools/difftest/difftest.py` runs the same programs in release, with clang, with
`--no-moves`, in 4 C units, without contracts and under ASan+UBSan: all 84 agree
today (2026-12-14). Adding a release pass to `run_programs` would keep it so.

## 4. Performance: `Map.remove` is 5-8x slower than `Map.set`

`tools/perfprobe/perfprobe.py` (32 idiomatic loops, each run at N and 4N in release)
finds no super-linear case today: every probe grows by 0.9-4.7x for a 4x input. One
absolute outlier: `Map[Int, Int]`, N keys inserted in scrambled order, then N/2 removed.

| N | set phase | remove phase (N/2 removals) | per removal |
|---|---|---|---|
| 200 000 | 0.14 s | 0.24 s | 2.4 µs |
| 800 000 | 0.41 s | 1.58 s | 4.0 µs |

Insertion costs ~0.5 µs per key. `MapTree.del` calls `rebalance()` at every level of
the path, and `rebalance` rebuilds the node through `skew`, `skew_right2`, `split`,
`split_right` even when the levels are already right: about six node constructions
per level, ~20 levels. Suggestion: return the node unchanged when the child's level did
not drop (compare `level()` before and after the recursive `del`), as the textbook AA
delete does; and take the successor with a single `del_min` that returns it, instead
of `r.first()` followed by `r.del(sk, ...)` (two walks).

## 5. `bench/RESULTS.md`: the `fib` row (PG/C 0.09x) is a GCC artifact

PG's `fib` is not faster than C because of anything PG does. The emitted C is the
same recursion with `pg_add_i` (`__builtin_add_overflow`) on the sum. GCC 13.3 at -O2
happens to optimize that shape about 4x better than the plain `a + b` of
`bench/c/fib.c`:

| program (GCC 13.3 -O2, 3 runs) | ms |
|---|---|
| `bench/c/fib.c` | 23, 36, 27 |
| the same C with `__builtin_add_overflow` + `abort()` | 7, 11, 7 |
| PG `--release` | 7 |

With clang -O2 the order flips: `bench/c/fib.c` 44 ms, PG's emitted C 60 ms, the
overflow-checked C 56 ms. Suggestion: say so under the table (or add the checked C
variant as a second C column for `fib`), so the 0.09x is not quoted as a PG result.

## 6. Linked structures cost 1.2-4.4x C: reference counting on read-only walks

`bench/awfy/` ports seven Are-We-Fast-Yet benchmarks (Marr et al., DLS 2016) to PG and to
hand-written C (heap nodes, malloc/free). First run, GCC 13.3 -O2, machine shared with
other jobs (ratios more reliable than seconds):

| benchmark | PG / C (gcc) | instructions PG / C (callgrind) |
|---|---|---|
| bounce | 1.42x | |
| list | 3.55x | 188.7M / 35.0M = 5.4x |
| permute | 2.51x | |
| queens | 1.63x | |
| sieve | 1.59x | |
| storage | 1.19x | |
| towers | 4.41x | 274.5M / 47.2M = 5.8x |

Where the instructions go (line-level callgrind on the emitted C, `-O2 -g`):

- **list**: `rl_main_List` 31.9% + `rt_main_List` 24.2% of all instructions, nearly
  all in `is_shorter_than(x: List, y: List)`, which only walks its two arguments
  (`while let Cons(_, yr) = yt { ... yt = yr }`). Parameters are owned: the caller
  retains, the callee releases, and each step of the walk retains the next node and
  releases the current one. A read-only walk over a parameter needs no count at all.
  Suggestion: borrowed parameters with inference, as in Lean 4 (Ullrich & de Moura,
  "Counting Immutable Beans", IFL 2019): a parameter that is only read, matched and
  walked (never stored, returned or passed to an owning position) is borrowed; the
  caller does not retain it, the callee does not release it, and a local cursor
  initialised from it and reassigned only to its own fields is borrowed too.
  Removing the two functions' share would leave ~83M instructions, 2.4x C instead of 5.4x.
- **towers**: `rl` 17.9% + `rt` 8.9%. `match t.piles[pile] { Disk(s, rest) => { t.piles[pile] = rest ... } }`
  retains the scrutinee (count 2), so the `rc == 1` fast path that takes `rest` never
  fires: `rest` is retained, the slot's old value released, then the node released and
  freed; `push_disk` then allocates a new node. Suggestion: when an `inout` place is
  matched and every arm overwrites that same place before reading it again, move the
  value out of the place (leave it empty) instead of retaining it; the node is then
  unique and its fields are taken without counts. (Writing it by hand,
  `let top = t.piles[pile]; t.piles[pile] = Empty; match top { ... }`, is not faster
  today: 1081 ms vs 906 ms.)
- **permute**: no counting; 18.5% bounds checks in `swap(inout v: [Int], i, j)` (4 per
  swap) plus the copy-on-write test of `pg_arr_mut_ix`, and the overflow check on
  `count += 1`. This one is the price of the checks, as in Rust; the verifier could
  remove them only with a `requires 0 <= i && i < v.len()` on `swap`.

Splitting `rl_*` into an inline fast path and an out-of-line slow path (tried on the
emitted C) changes nothing measurable: the cost is the count traffic itself, not the
call.

## 7. Verifier on arrays: sound, but proves 1 in 5 true claims

`tools/soundness/arrays.py` generates functions over `xs: [Int]` with
`requires xs.len() <= N` and `requires forall i in 0..xs.len(): LO <= xs[i] && xs[i] <= HI`,
loops (`for i in 0..xs.len()`, `for x in xs`, `while` with an explicit invariant) and an
`ensures` near the true bound, and runs each on the extreme and random arrays with
`--no-contracts`. 100 programs (seeds 1-40 and 100-159), 500 functions: **no false
claim proved, no wrong refutation** (E0360/E0361 on the `ensures`, E0362 on a false
invariant, all checked against the inputs).

Completeness, seeds 100-159 (true claims only, proved / left to run time):

| shape | proved | run time | what a proof needs |
|---|---|---|---|
| `count` (`if x > T { k += 1 }` over `for x in xs`) | 0 | 22 | `0 <= k && k <= i` and `N`: the count is bounded by the length |
| `sum_pos` (`if x > T { s += x - T } else { s += C }`) | 0 | 28 | `s >= min(0, C) * i`-style bounds from the branch |
| `max` (`m = xs[0]`, `if xs[i] > m { m = xs[i] }`) | 8 | 19 | `LO <= m && m <= HI` from the `forall`; `result <= HI` proved 2 of 13 |
| `sum` without invariant | 4 | 15 | `LO * i <= s && s <= HI * i`; `result >= LO * xs.len()` never proved |
| `sum` with the right explicit invariant | 9 | 6 | |
| `while` with an explicit invariant | 7 | 20 | |
| `scaled` (`s += xs[i] * A + C`) | 5 | 19 | as `sum` |

The pattern: Houdini does not seem to propose candidates that use the `forall` bounds
(`LO <= xs[i] <= HI` instantiated at the loop index) or the loop index (`k <= i`,
`s <= HI * i`), and `for x in xs` loops get no index at all. Adding those candidate
templates (each bound of the `forall` times the index, and `0 <= acc <= i` for
counters) would cover most of the table; every candidate is still checked, so this
cannot make the verifier unsound.

## 8. `while let [x, ..rest] = q { q = rest }` is quadratic (front pop copies)

The slice-pattern buffer takeover makes popping from the back O(1)
(`while let [..rest, top] = st { st = rest }`: perfprobe `stack_slice_pattern`, 2.4x for
4x the input). Popping from the front copies the rest every time:

| `q = range(0, n)`, `while let [x, ..rest] = q { t += x; q = rest }` | n = 20 000 | n = 80 000 |
|---|---|---|
| local `var q` | 46 ms | 654 ms (14x) |
| field `s.items` | 52 ms | 616 ms (12x) |

This is how a FIFO queue (BFS, a work list, a scheduler) comes out when written with
patterns, and the prelude has no deque. It also dominates `bench/awfy` Richards
(3.9x C): `pg_arr_slice` + `pg_arr_new` + `memcpy` + `pg_arr_release` are 35% of its
instructions there, although its queues hold at most three packets: each dequeue
allocates a new array. Suggestion: take the buffer over from the front as well, when
the scrutinee is unique and `rest` replaces it: move the element out and advance a start
offset (or `memmove` in place, which is still O(n) but allocation-free); or add a
`Deque[T]` to the prelude and name it in the docs. `tools/perfprobe` now has the probe
`queue_front_slice` (flagged SUPERLINEAR today). The index idiom
(`var head = 0; while head < q.len() { let x = q[head]; head += 1 }`) is linear today.

## 9. `var g = m.get_or(k, []); g.push(x); m.set(k, g)` is quadratic

The usual way to group values in a map copies the group on every push, because the
array returned by `get_or` is still held by the map:

| probe (perfprobe) | n | 4n | growth |
|---|---|---|---|
| `hashmap_get_push_set` | 23.6 ms | 533 ms | 22.6x |
| `map_get_push_set` (ordered `Map`) | 22.0 ms | 538 ms | 24.4x |
| `hashmap_remove_push_set` (`m.remove(k).unwrap_or([])`, push, set) | 2.6 ms | 5.3 ms | 2.1x |
| `hashmap_group_arrays` (`m.update(k, [], fn(g) { ... })`) | 7.4 ms | 24.5 ms | 3.3x |

The card now steers agents to `update`. A compiler-side remedy: when a `var` is
initialised from `m.get_or(k, ...)`/`m.get(k)` and the same block ends with
`m.set(k, var)` with no other use of `m` between, take the value out of the map (as
`remove` does) instead of sharing it; or a `pg check` hint that names `update`.

## 10. One optimization behind §6 (towers), §8 and §9: move out of a place that is overwritten

Last-use moves cover locals. A value read out of a *place* (an array element, a field,
a payload matched in place) is retained, so the place and the copy share it, and the
first change copies it. When the code writes the place back, that is a full copy per
iteration:

| probe | idiom | 4x input |
|---|---|---|
| `array_elem_copy_modify_store` | `var b = bs[i]; b.items.push(x); bs[i] = b` | 21.0x |
| `option_field_modify` | `match h.opt { Some(a) => { var b = a; b.push(x); h.opt = Some(b) } ... }` | 23.1x |
| `array_elem_take` | same, but `bs[i] = Bag { ... }` right after the read | 1.5x |
| `option_field_take` | same, but `let cur = h.opt; h.opt = None; match cur { ... }` | 1.5x |
| `array_of_struct_field_push` | `bs[i].items.push(x)` | 1.8x |

Emptying the place by hand makes it linear (about 600x faster at 4n = 80 000 for the
array element, 1800x for the option field). The rule the compiler could apply: when a
place `P` (a path of fields and indexes rooted at a local or an `inout` parameter, with
index expressions that do not change in between) is read into a binding or a match
scrutinee, and on every path `P` is assigned before it is read again and nothing reads
it in between, move out of `P` instead of retaining it (leave a placeholder that is
never observed). It would also give the `rc == 1` fast path in towers' `pop_disk`, and
it is the in-place counterpart of what `get_or`/`set` needs in §9.

## 11. Two verifier gaps that block textbook proofs (repros in `notes/repros/`)

Found while writing reference solutions for verified-code tasks (no false proof in
either case; both leave the check at run time).

1. **A `Bool` loop invariant is never preserved.** `verify_bool_invariant.pg`:
   `var ok = true; for i in 0..n invariant ok { if i < 0 { ok = false } }; ok` with
   `ensures result`: on entry proved, after an iteration `runtime`, also for
   `ok = ok && i >= 0`. The same loop with `var bad = 0 ... bad = 1` and
   `invariant bad == 0` is proved, and the `Bool` version without a loop (`e1`) too.
   So the invariant `ok` seems not to be assumed at the start of the iteration when it is
   a bare `Bool` variable. Agents write "all elements satisfy P" exactly this way.
2. **Reads of the same array at equal indexes are not known to be equal.**
   `verify_array_read_congruence.pg`: `requires j == 0`, `ensures xs[j] <= result` with
   body `xs[0]` is not proved; nor is `ensures forall j in 0..1: xs[j] <= result`. This
   is why the invariant `forall j in 0..i: xs[j] <= m` of max-of-array (`m = xs[0]`,
   `i = 1`) fails on entry, and why the max-of-array proof does not go through at all
   (`max_w` in the same family: entry and preservation both `runtime`). Wanted: treat
   `xs[a]` and `xs[b]` as the same term when `a == b` is known (congruence over reads of
   an unchanged array), and after `xs[i] = v`, `xs[j] == v` for `j == i` and unchanged
   for `j != i`.
3. **An equality is not substituted into a product.** `verify_exit_substitution.pg`:
   the invariant `lo <= i && i <= hi && 2 * s == (i - lo) * (lo + i - 1)` is proved, but
   at the loop exit (`i == hi`) the `ensures 2 * result == (hi - lo) * (lo + hi - 1)` is
   not. The same shape with a literal bound (`for i in 0..n + 1`, `sum_to`) is proved.
   It is the congruence of item 2 for multiplication: from `i == hi`, `i * x == hi * x`.
   Measured cost (PG-Vericoding, `evals/RESULTS.md`): it failed 2 of 15 correct
   solutions without tools, and Sonnet and Haiku with the compiler both had to rewrite
   `sum_to` and `sum_odd` to count down to get the proof through.

## 12. Embedded kernels: three gaps leave 16 of 26 obligations at run time

`case_studies/embedded/` (CRC-16, saturating add, a ring buffer, a fixed-point PI
controller, each with the contract a safety review would want) runs 3.6x slower than the
same C (2.1x the instructions), almost all of it checks the verifier could not remove.
Repros:

1. **No `ensures` over an `inout` parameter, or over a field of a struct result, is
   ever proved** (`notes/repros/verify_inout_ensures.pg`): `fn g1(inout x: Int) requires
   x >= 0 ensures x >= 1 { x += 1 }` stays at run time, as do `ensures r.h == 0` after
   `r.h = 0` and `ensures 0 <= result.h && result.h < result.n` on a by-value struct.
   The run-time checks read the final values and pass. For code that mutates through
   `inout` (every ring buffer, state machine and controller), this is the gap that
   matters most.
2. **`&`, `^`, `<<` are not modelled** (`notes/repros/verify_bitops_minmax.pg`): not even
   `ensures 0 <= result && result <= 65535` for `a & 65535`. Sound, simple rules would
   cover the usual cases: `0 <= (a & m) <= m` for `m >= 0`; `a ^ b` within `0..2^k - 1`
   when both are; `a << k` = `a * 2^k` for a constant `k` (with the overflow check as for
   `*`).
3. **`min` and `max` are not modelled** (same file): `max(-5, min(5, a))` is not known to
   be in `-5..5`, for the free functions or the methods.

The run-time cost of what stays unproved is also worth knowing: an unproved `forall`
precondition is a loop over the array on every call, and an unproved invariant is
evaluated on every iteration (with overflow-checked arithmetic).

## 13. Module loading and `pg bindgen` (evidence: `case_studies/ffi/`)

### 13.1 Module prefixes collide (a miscompilation)

`src/main.rs` builds a module's prefix with `parts.join("_")`, so `import a.b` (file
`a/b.pg`) and `import a_b` (file `a_b.pg`) both get `a_b`. The second is then taken as
already loaded, and `a_b.f()` calls `a/b.pg`'s `f`:

    notes/repros/module_prefix_collision/main.pg   # expected `1 2`, prints `1 1`

The same holds across packages (dependency `a` with submodule `b` against a local
`a_b.pg`). The smallest fix is a map from prefix to file path that rejects a second,
different path with E0002 ("`a.b` and `a_b` map to the same C name; rename one"); an
injective mangling (escape `_` in segments) removes the limit. `pg audit` shows the
same lossy prefix: it prints module `my_mod` as `my.mod` (`replace('_', ".")` in
`src/tools.rs`).

### 13.2 `pg audit` called extern modules pure (changed on this branch)

A module whose only items are `unsafe extern` functions was reported as
"pure: cannot touch files, network, clock or console", although C code can do all of
that (`unsafe extern fn c_remove(path: Str) -> Int32 = "remove"` deletes files). This
branch changes the line for such modules in `src/tools.rs` and adds
`tests/audit_ext.rs`. Worth checking `pg facts` and the change review for the same
assumption.

### 13.3 What `pg bindgen` cannot express on zlib, SQLite and math.h

Counts and programs in `case_studies/ffi/README.md`. In order of what they unblock:

1. `inout [UInt8]` (output byte buffers) is E0209; every API that fills a caller's
   buffer (`compress`, `read`, `recv`) needs a C shim.
2. `const unsigned char *` results (`sqlite3_column_text`) are `CPtr`, unreadable from
   PG; `const char *` results are copied `Str`.
3. A destructor callback with no `void *` context (`sqlite3_bind_text`'s
   `SQLITE_TRANSIENT`) makes the function unbindable, which leaves building SQL strings
   as the only way to pass text: an injection risk the language could avoid.
4. `int *` out-parameters are `CPtr` (`inout` takes `Int`, not `Int32`).
5. `pg bindgen math.h` writes constants only (the functions are in
   `bits/mathcalls.h`) and says nothing about `--also`.

Also seen: there is no `^=` (or `<<=`, `>>=`), and `x ^= 3` is the parse error
"expected expression, found `=`" with no hint.

### 13.4 Documentation blocks (`tools/doctest/doctest.py`)

Of the 210 `pg` blocks of README, SPEC, PRELUDE and CARD, one does not compile in any
form: `docs/SPEC.md` "if let Some(user) = find(id)" (section on `if let`) calls the
prelude's `find`, which takes 2 arguments (E0331); a name like `find_user` avoids it.
Eight more use names defined only in the prose (`shape`, `groups`, `releases`, `NAME`)
and five are `{ ... }` sketches; a `pg,ignore` or `pg,fragment` fence would let a
checker tell those apart from code meant to compile.

### 13.5 An instruction-count gate for CI (`tools/perfci/perfci.py`)

`python3 tools/perfci/perfci.py --compare tools/perfci/baseline.json` counts the
instructions of the 10 AWFY programs under cachegrind in 14 s and fails if one grew by
more than 1%. The counts repeated exactly between runs, so a CI step (`ci.yml` is
yours) would catch regressions that wall-clock timing on shared runners cannot see;
`--write` records a new baseline after an intended change.


## 14. Three real programs (`apps/`): what they found, by priority

Full write-ups with reproducers in `apps/FINDINGS.md`. The ones that need your files:

1. **`const` arrays are rebuilt at every use** (`src/check/consts.rs` substitutes the
   literal; codegen re-emits it). 214 ns per read of a 32-element table; the Lisp
   interpreter got 2.8x faster by moving its table into a struct. Emit constant arrays
   once with an immortal count.
2. **Verifier: constants of 2^60 and above are dropped** (`BIG = 1 << 60` in
   `src/verify.rs`), so `requires c > Int.MIN` (the natural guard before `abs`) is never
   proved, not even at `f(5)`.
3. **Verifier: pure calls on literals are not folded**: `char_count("0") == 1` stays at
   run time for every `pad_left_with(3, "0")`.
4. **`split` copies every field**: a third of a log parser's time; the Rust version that
   borrows slices is 1.9x faster. A view-returning `split` or a non-allocating `fields`
   iterator.
5. **`par_map` gives 1.6x on 4 threads** for 16 equal chunks of allocation-heavy work
   (each worker runs the same instruction count); a per-thread malloc arena is the
   first thing to try.
6. **Manifests cannot name system libraries**: an SQLite application needs
   `--link -lsqlite3` on every `pg run/build/test`.
7. No `checked_add`/`checked_mul`; the debug build overflows the C stack ~2x sooner than
   release (frames are larger under tcc) and a program cannot ask for a bigger stack.

Also: **E0002 has two meanings.** `docs/ERRORS.md` says "unexpected character" (and an
unknown `std` module), but `src/main.rs` also uses it for "imported twice" and module
path errors, and my prefix-collision fix followed that local convention. Before
`STABILITY.md` (draft at the repository root) promises that a code keeps its meaning,
the module-loading errors deserve a code of their own, e.g. E0006 "conflicting
imports", with an ERRORS.md entry.

## 15. Approved by the owner: STABILITY.md, CHANGELOG.md, MIT licence

`STABILITY.md` and `CHANGELOG.md` are no longer drafts, `LICENSE` is MIT and
`Cargo.toml` says `license = "MIT"`. In your files: a "License: MIT" line in README,
CHANGELOG entries for your future changes, and the E0002 split of §14, since the policy
now promises that an error code keeps its meaning.

## 16. §14 is done (2026-12-14, on the single branch)

All seven gaps of §14 are fixed or improved, each with a test; details and numbers in
`apps/FINDINGS.md`:

1. Constant array literals are built once and shared (`const_array` in `src/codegen.rs`,
   `PG_RC_PINNED` in the runtime); test `tests/run/const_array_shared.pg`.
2. Verifier `BIG` is 2^66: `Int.MIN`/`Int.MAX` take part in proofs (`tests/verify_ext.rs`).
3. String literals are known to the verifier; `char_count`/`len` of a literal fold. A
   literal that can never meet a `requires` is now E0360 at compile time.
4. `split`/`lines` ~25% faster. Not done: string views (needs a `PgStr` layout change).
5. Typed `[Float]` sort; the logstat `--par` design fixed (2.7x on 4 threads).
6. `libs = ["sqlite3"]` in `pg.toml` (`tests/pkg_libs.rs`); a link failure in a program
   with `unsafe extern` functions no longer says "bug in the PG compiler".
7. `checked_add/sub/mul/pow`; `main` runs on a 256 MiB stack (`PG_STACK_MB`, test
   `tests/deep_stack.rs`).

E0002's two meanings are split: import errors are E0006 (`docs/ERRORS.md`,
`tests/modules_ext.rs`).

## 17. Toward 9/10 (2026-12-14)

- Verifier: integer type ranges (`tyax` in `src/verify.rs`). Every integer value created
  with a known type (parameters, opaque results, pattern bindings) gets `MIN..=MAX` of its
  type; `x.to_uint8()` adds the range of its argument to `st.defs` (path-sensitive), and
  fixed-width `+ - * /` add the result's range there too. Both are used only on the retry
  after a goal fails, like unfolded definitions. Non-linear atoms (`x*y`) get no range:
  that would "prove" their own overflow check. Tests in `tests/verify_ext.rs`.
- Not done: string views for `split` (see §16.4). `PgStr` keeps its data inline and ~50
  runtime functions rely on the NUL terminator (`strtod`, `fopen`, `%s`); a view type
  would have to be copied to a terminated buffer at each of them. The cost/benefit was
  not worth the risk now: `split` is ~25% faster already, and logstat `--par` beats Rust.

## 18. Performance cycles against Rust (2026-12-14)

Measured in instructions per iteration (callgrind; the machine's wall clock varies by
more than the differences). `bench/awfy/rust/` holds idiomatic safe Rust ports of all ten
AWFY programs; `bench/awfy/run.py` has a Rust column.

Done (see the changelog for the list): borrowed cursors; `match` as an `if` chain; inline
release fast path; slot pointer reuse; drop specialization; cold copy-on-write and
free-list paths; typed inline `push`; `pg_hdr_int` (array header counts that `Int` stores
cannot alias); `inline` for small functions (up to 12 statements, no loop); uniqueness
through `inout` (`src/uniqfn.rs`); owned parameters for consumed match bindings; radix
sort for `[Int]`. Measured and next: an `inline` limit of 40 statements (towers 1.54x ->
1.24x of Rust, list 1.28x -> 1.21x) and exact slice patterns (`[x]`) that take the
elements of a unique array over.

Tried and dropped:

- Houdini preconditions (Flanagan and Leino, FME 2001): candidate bounds on the `Int`
  parameters of directly called functions, dropped until every call satisfies them, so
  overflow checks on parameters can be proved. Sound as built (every evaluation of a
  call checks the candidates, quiet ones included; functions called from contracts and
  quantifiers excluded), but: permute -3%, towers -1%, queens +9% (GCC allocates the loop
  differently once the checks go), and `pg check` on `apps/lisp` 5.6x slower (the
  verifier runs up to six times). Worth revisiting with a cheaper interval analysis for
  the candidates instead of whole verifier runs.
- clang instead of gcc for release builds: towers -9%, list -13%, permute -8%, but queens
  +43%; no clear win.
- `-fno-math-errno`: nbody -1.6%; PG already equals C on nbody (the Rust port is better
  compiled by LLVM).

What remains (PG / Rust): `richards` 2.5x (packet queues as arrays matched with
`[x, ..rest]` while the array stays in place: retain, slice, copy-on-write copy; a
`Deque` or a lazily built `rest` would remove it), `queens` 1.7x (overflow checks on
`c + r`, which Rust does not do), `towers` 1.5x, `nbody` 1.5x (LLVM), `bounce` 1.3x,
`permute` 1.3x, `list` 1.3x.
