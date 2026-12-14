# What three real programs found in PG

Three programs were written to use PG the way a user would, not the way its tests do:
`lisp/` (an interpreter), `ledger/` (a double-entry bookkeeping tool on SQLite) and
`logstat/` (a log analyzer measured against Python and C). Every bug, slowdown and
friction met while writing them is listed here, with a reproducer.

| # | Program | Kind | Finding |
|---|---|---|---|
| 1 | lisp | performance (compiler, **fixed**) | Reading a `const` array rebuilds it at every use |
| 2 | lisp | behaviour differs by build (**fixed**) | Deep recursion overflows the C stack ~2x sooner in debug builds |
| 3 | lisp | missing API (**fixed**) | No checked integer arithmetic |
| 4 | ledger | **bug (fixed)** | `--link -lsqlite3` was placed before a package's `link` files, so linking failed |
| 5 | ledger | missing feature (**fixed**) | A manifest cannot name a system library (`link = ["-lsqlite3"]` is refused) |
| 6 | ledger | verifier gap (**fixed**) | Constants of 2^60 and above are never used: `requires c > Int.MIN` is never proved |
| 7 | ledger | verifier gap (**fixed**) | Calls on literal arguments are not evaluated: `char_count("0") == 1` is not proved |
| 8 | logstat | performance (runtime, **improved**) | `split` copies every field: 1.9x slower than Rust on string-heavy work |
| 9 | logstat | performance (runtime, **fixed**) | `par_map` gives 1.6x on 4 threads for an evenly divided job |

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

**Fixed:** an array literal whose elements are all literals (every such `const`, and
inline tables like `[1, 2, 3, 4]` in a loop) is built once on first use and shared, with
a pinned reference count; copy-on-write gives a copy to whoever changes it. The loop
above went from about 2 s to 9 ms for 10 million reads. Test:
`tests/run/const_array_shared.pg` (copies, `inout`, `+`, threads).

## 2. Deep recursion: the debug build overflows the stack first

The interpreter recurses once per nested Lisp call. Built with `pg build --release` it
reaches 4000 levels; run with `pg run` (tcc, debug) it dies with "segmentation fault
(most likely a stack overflow)" near 2800, because tcc's frames are larger. The message
and the stack trace are good, but a program cannot know its stack budget or ask for a
bigger one (no `spawn` with a stack size), so the interpreter now stops at 2000 levels
with a Lisp error, and a quicksort of 3000 elements written with non-tail `filter`
cannot run.

**Fixed:** a program's `main` now runs on a thread with a 256 MiB stack (reserved,
committed as touched; `PG_STACK_MB` changes it), as the compiler already did for itself.
A plain recursive function reaches 1,000,000 levels in debug and release; the
interpreter's limit went from 2000 to 50,000 nested calls, and a runaway recursion still
ends with the stack-overflow message and trace.

## 3. No checked integer arithmetic

Overflow panics, which is right for most code, but an interpreter must report it as an
error of the interpreted program. Without `checked_add`/`checked_mul` (returning
`Option[Int]`) the interpreter carries 25 lines of hand-written range checks
(`lisp/src/interp.pg`, `add`/`sub`/`mul`). `wrapping_*` exist; `checked_*` would be
the natural companion.

**Fixed:** `checked_add`, `checked_sub`, `checked_mul` and `checked_pow` return
`Option[Int]` (checked against Python's integers on 500 cases, every edge included); the
interpreter's three hand-written overflow checks became one line each.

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

**Fixed:** `libs = ["sqlite3"]` under `[package]` passes `-lsqlite3` after the package's
files (a dependency needs the `unsafe` grant, E0601); `apps/ledger` now builds and tests
with no flags. A link failure in a program with `unsafe extern` functions now says to
link the library instead of calling it a compiler bug. Test: `tests/pkg_libs.rs`.

## 6. The verifier ignores constants of 2^60 and above

`format_amount(c: Int) requires c > Int.MIN` (so that `c.abs()` cannot overflow) is never
proved, not even for `format_amount(5)`. `src/verify.rs` drops any constant beyond
`BIG = 1 << 60`; `c > -1000` is proved, `c > -(2^60)` is not. `Int.MIN` and `Int.MAX`
are the constants that overflow contracts naturally use; the solver's `i128` has room
for them if products are checked.

**Fixed:** the bound is now 2^66, which holds every 64-bit constant and their sums and
differences; every operation on coefficients was already checked in `i128`, so a
combination that grows past it is "unknown", not a wrong proof. `format_amount(5)` and
`format_amount(-123456)` are now proved; `c > Int.MIN` for an arbitrary sum stays at run
time, as it should. False claims at the edges (`result > Int.MIN` for any `x`,
`result == Int.MAX` from `x >= Int.MAX - 1`) are still not proved.

## 7. Pure calls on literal arguments are not evaluated

`(7).to_str().pad_left_with(3, "0")` leaves `requires char_count(fill) == 1` to run time:
the verifier does not evaluate `char_count("0")`. Folding pure prelude functions on
literal arguments would remove such checks wherever a literal is passed.

**Fixed:** string literals are known values to the verifier, and `char_count` and
`len` of a literal are evaluated: `pad_left_with(3, "0")` proves its precondition, and a
call that can never meet one (`pad_left_with(3, "00")`) is now the compile-time error
E0360 instead of a run-time panic. Multi-byte characters count right (`"é"`: length 2,
one character).

## 8. `split` copies every field

Profiled on 100k lines, a third of logstat's time is `split` (each line becomes 11 new
strings) and most of the rest is `pg_str_new`, `memcpy` and array growth. The Rust
version of the same program borrows slices and runs 1.9x faster. A `split` that
returns views into the original string (it is immutable and reference-counted, so a
view can keep it alive), or a `fields(sep)` iterator that does not allocate, would close
most of the gap for parsers, which are the common case.

**Improved:** `split` and `lines` store pieces directly while the array has room (it
starts at 16), skip the byte comparison for one-byte separators, and return the shared
immortal strings for empty and one-character ASCII pieces. A split-heavy benchmark (1M
lines split into fields three times) went from 807 to 601 ms, logstat from 853 to 790 ms
(Rust: 461 ms). Two attempts measured slower and were dropped: counting the pieces first
to allocate once, and plain byte loops instead of `memchr`. What remains is one
allocation and copy per field; closing it needs strings that can point into another
string (a `PgStr` layout change across the runtime).

## 9. `par_map` scales poorly on an allocation-heavy job

16 equal chunks over 4 threads: each worker runs the same number of instructions
(callgrind with `--separate-threads`), yet the run is only 1.6x faster (1180 -> 740 ms;
user time rises from 1.0 to 1.16 s). Of the rest, about 14% is the sequential read and
split; the remaining loss looks like contention in `malloc` and on the reference counts
of the line strings, which every chunk shares with the main thread (a program that uses
parallelism gets atomic reference counts everywhere, `runtime/pg_runtime.h` line 110).
A per-thread allocation arena in the runtime would be the first thing to try.

**Fixed:** most of the loss was the program's own design, with one runtime gap. The
split of 1M lines ran on the main thread before any task started (156 ms of 460), and
the line strings were shared across threads. Now each task cuts its own piece of the
text by byte offsets and splits it (`apps/logstat/src/main.pg`), and `[Float]` sorts
with a typed merge sort like `[Int]` (it used a generic comparator; the latency
percentiles sort 1M floats on the main thread). `--par` now takes 302 ms against 816 ms
sequential: 2.7x on 4 threads, 1.5x faster than sequential Rust. The pattern, cut the
input, not a shared array, is in `docs/PERFORMANCE.md`.

## What worked well (logstat)

- `top[K: Hash + Ord]` was first written with one bound; the error named the missing
  `Ord` bound and the line that needed it.
- The parallel version is three lines more than the sequential one and gave the same
  output on the first run: the type checker knows a task sees copies, so there was no
  data race to think about.
- 2% malformed lines in five different ways were all counted the same as by Python.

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
