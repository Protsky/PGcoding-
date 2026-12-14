# What three real programs found in PG

Three programs were written to use PG the way a user would, not the way its tests do:
`lisp/` (an interpreter), `ledger/` (a double-entry bookkeeping tool on SQLite) and
`logstat/` (a log analyzer measured against Python and C). Every bug, slowdown and
friction met while writing them is listed here, with a reproducer.

| # | Program | Kind | Finding |
|---|---|---|---|
| 1 | lisp | performance (compiler) | Reading a `const` array rebuilds it at every use |
| 2 | lisp | behaviour differs by build | Deep recursion overflows the C stack ~2x sooner in debug builds |
| 3 | lisp | missing API | No checked integer arithmetic |
| 4 | ledger | **bug (fixed on this branch)** | `--link -lsqlite3` was placed before a package's `link` files, so linking failed |
| 5 | ledger | missing feature | A manifest cannot name a system library (`link = ["-lsqlite3"]` is refused) |
| 6 | ledger | verifier gap | Constants of 2^60 and above are never used: `requires c > Int.MIN` is never proved |
| 7 | ledger | verifier gap | Calls on literal arguments are not evaluated: `char_count("0") == 1` is not proved |

## 1. Reading a `const` array rebuilds it at every use

`const PRIMS: [Str] = [...]` (43 names) made every builtin call of the interpreter push
43 strings into a fresh array: the checker substitutes the constant's value as a
literal at each use (`src/check/consts.rs`, `check_const_use`) and codegen emits the
array literal again. Moving the array into the interpreter's state made the
interpreter 2.8x faster (`fib` 384 -> 136 ms).

```pg
const TABLE: [Int] = [1, 2, 3, ..., 32]
for i in 0..n { s += TABLE[i % 32] }     // 214 ns per iteration: 32 pushes each time
```

Fix: emit a constant array (and string) once, as a static value with an immortal
reference count, and make uses read it.

## 2. Deep recursion: the debug build overflows the stack first

The interpreter recurses once per nested Lisp call. Built with `pg build --release` it
reaches 4000 levels; run with `pg run` (tcc, debug) it dies with "segmentation fault
(most likely a stack overflow)" near 2800, because tcc's frames are larger. The message
and the stack trace are good, but a program cannot know its stack budget or ask for a
bigger one (no `spawn` with a stack size), so the interpreter now stops at 2000 levels
with a Lisp error, and a quicksort of 3000 elements written with non-tail `filter`
cannot run.

## 3. No checked integer arithmetic

Overflow panics, which is right for most code, but an interpreter must report it as an
error of the interpreted program. Without `checked_add`/`checked_mul` (returning
`Option[Int]`) the interpreter carries 25 lines of hand-written range checks
(`lisp/src/interp.pg`, `add`/`sub`/`mul`). `wrapping_*` exist; `checked_*` would be
the natural companion.

## 4. `--link -lNAME` came before the package's own C files (fixed)

A package that declares `link = ["native/sqlite_shim.c"]` and is built with
`--link -lsqlite3` failed to link: "undefined reference to `sqlite3_bind_text`".
`src/main.rs` appended the package's files after the command-line entries, so the
linker saw `-lsqlite3` before the object that needs it and, with `--as-needed`, dropped
it. This branch puts files first and `-l`/`-L` flags after them. Every `pg test` of the
package failed the same way, even for modules that never touch SQLite.

## 5. A manifest cannot name a system library

`link` entries must be paths inside the package (`src/pkg.rs`), which is right for a
dependency, but the root package of an application that uses SQLite must then be built
with `--link -lsqlite3` on every `pg run`, `pg build` and `pg test`. A `libs = ["sqlite3"]`
key (allowed for the root package, or for dependencies granted `unsafe`) would let
`pg test` work with no flags.

## 6. The verifier ignores constants of 2^60 and above

`format_amount(c: Int) requires c > Int.MIN` (so that `c.abs()` cannot overflow) is never
proved, not even for `format_amount(5)`. `src/verify.rs` drops any constant beyond
`BIG = 1 << 60`; `c > -1000` is proved, `c > -(2^60)` is not. `Int.MIN` and `Int.MAX`
are the constants that overflow contracts naturally use; the solver's `i128` has room
for them if products are checked.

## 7. Pure calls on literal arguments are not evaluated

`(7).to_str().pad_left_with(3, "0")` leaves `requires char_count(fill) == 1` to run time:
the verifier does not evaluate `char_count("0")`. Folding pure prelude functions on
literal arguments would remove such checks wherever a literal is passed.

## What worked well (ledger)

- The whole package type-checked on the first try; the bindings `pg bindgen` wrote for
  sqlite3.h needed no edits.
- Results were right on the first run against the Python reference, including quoted
  CSV fields, thousands separators and the posting that balances the rest; a failed
  import left the database untouched.
- `pg test` turned the contract of `format_amount` into 100 generated test cases with no
  extra code.

## What worked well (lisp)

- The interpreter compiled after two errors, both correct and useful: E0304
  "unreachable code" after `io.exit(...)` and after a `while true` loop.
- Patterns on another module's enum (`value.Sym(s) =>`), `?` through mutual
  recursion, and `inout` state across modules behaved as expected; every test program
  gave the right output on the first run.
- The panic message for a stack overflow names the recursion and prints the PG stack.
