# Proposals for the compiler (from the parallel tooling work)

Found by the tools on branch `claude/elegant-maxwell-o8h1i8` (`evals/`, `tools/`).
They need changes in the parser, checker or diagnostics, which this branch does not
touch. Each item gives the evidence; the reproducers are inline.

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
