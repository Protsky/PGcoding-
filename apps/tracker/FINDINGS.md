# What building `tracker` found in PG

`tracker` (an issue tracker on SQLite, about 4,300 lines of PG) was written as a real user
would, using `packages/sqlite`, `packages/stats` and std (`cli`, `json`, `csv`, `time`,
`text`). Every problem met is listed here with a reproducer in `repro/`. Run the
reproducers from `apps/tracker` (those that import `sqlite` need the project's
`pg.toml`). "Compiler of 04:33" and "rebuilt compiler" refer to `target/release/pg` as
built at 04:33 and at 05:00/05:06 UTC on 2026-12-15; the coordinator rebuilt it while this
work went on.

| # | Kind | Severity | Finding | Repro |
|---|---|---|---|---|
| 1 | std bug (package `sqlite`) | medium | Text containing U+0000 is silently cut at the NUL when bound | `repro/01_sqlite_nul_truncation.pg` |
| 2 | missing API (package `sqlite`) | medium | Errors are message text only: no result codes, so busy/constraint/corrupt must be told apart by matching strings | `repro/02_sqlite_no_error_codes.pg` |
| 3 | diagnostics | low | `exists` / `forall` are reserved, but the errors never say so ("expected bound variable, found `(`") | `repro/03_exists_keyword.pg` |
| 4 | compiler bug | critical (**fixed** in the rebuilt compiler) | A local used in `return "{x}"` and then captured by two closures (or one in a loop) was moved into the first: NULL string, segfault | `repro/04_closure_capture_after_interp_return.pg` |
| 5 | runtime bug | medium (**fixed** in the rebuilt compiler) | `Fs.read_file` returned a `Str` holding invalid UTF-8 | `repro/05_read_file_invalid_utf8.pg` |
| 6 | missing API | low | No sub-millisecond clock: single fast queries cannot be timed | `repro/06_no_subms_clock.pg` |
| 7 | tooling / runtime | low | Every PG program has "possibly lost" blocks under valgrind (main thread TLS, allocator slabs), so `--error-exitcode` always fails | `repro/07_valgrind_possibly_lost.pg` |
| 8 | std (`std.time`) | low | `DateTime.iso()` drops a zero millisecond part, so its strings do not sort in time order as text | `repro/08_datetime_iso_not_sortable.pg` |
| 9 | performance / missing API (package `sqlite`) | medium | Every call prepares and finalizes its statement; no reuse or cache: a key lookup costs 2.5 us vs 1.6 us in Python | `repro/09_sqlite_no_statement_reuse.pg` |
| 10 | tooling | medium | A crash (SIGSEGV) in one `test` block ends the whole `pg test` run: later tests never run, no summary | `repro/10_crash_aborts_test_run.pg` |
| 11 | tooling | low | FIXED: No coverage for a built binary: `pg build --coverage` is refused, so an integration script's coverage cannot be measured | `repro/11_no_coverage_for_built_cli.pg` |
| 12 | missing API (`std.cli`) | low | No subcommands or global options in `std.cli` | `repro/12_cli_no_subcommands.pg` |

## 1. NUL in text is truncated silently by the sqlite package

A PG `Str` may contain U+0000 (`chr(0)`, or `"\u0000"` decoded by `std.json`). The
package's shim binds text with `sqlite3_bind_text(st, i, v, -1, SQLITE_TRANSIENT)`, and
the PG `Str` crosses the FFI as a NUL-terminated `const char *`, so `"a\0b"` is stored as
`"a"` with no error. Root cause: the extern `Str` mapping carries no length, and the
shim uses `-1`. Fix: pass the length (a `[UInt8]` parameter, or a `Str` + `len`) and bind
with it, or refuse NUL with an error.
**Workaround:** `model.check_text` refuses control characters (NUL included) in every
user-supplied text, and the JSON import test checks that `"\u0000"` is refused.

## 2. sqlite errors carry no result code

`query`, `execute` and `exec` return `Err(Str)` with SQLite's message. A program that
retries on lock contention (SQLITE_BUSY) or reports a damaged file (SQLITE_CORRUPT,
SQLITE_NOTADB) has to match message text. The package also has no `busy_timeout`, no
transaction helper, no blob type, and `query` materializes every row (no stepping
through a large result).
**Workaround:** `store.is_busy` and `store.explain` match "database is locked", "file is
not a database" and "malformed"; `PRAGMA busy_timeout = 5000` is set at open; `store.tx`
is the app's own transaction-with-retry helper (BEGIN IMMEDIATE, rollback on any error,
retry with backoff on busy).

## 3. Reserved words `exists` / `forall` are not named as such

`fn exists(...)` gives `expected function name, found `exists``; calling it gives
`expected bound variable, found `(``. Nothing says the word is reserved for contract
quantifiers, and std itself has a method `Fs.exists`, so the name looks available. In a
file that both defines and calls it, only the first error is reported. Fix: a dedicated
diagnostic ("`exists` is a keyword (contract quantifier); rename it").
**Workaround:** renamed to `issue_exists`.

## 4. Closure capture after an interpolated early return (fixed)

With the compiler of 04:33:

```pg
fn check(id: Int) -> Str {
    let at = "item {id}"
    if id < 1 { return "{at}" }
    let f = fn(e: Str) -> Str { at + e }
    let g = fn(e: Str) -> Str { at + e }
    f("x") + g("y")
}
```

segfaulted in debug and `--release` (fine with `--no-moves`). The generated C for the
first capture was `PgStr* t12 = at_1; at_1 = (PgStr*){0};`: the last-use analysis treated
the first capture as the last use of `at`, so the second capture retained NULL. The same
happened with a single closure created inside a loop (the second iteration captured
NULL). `return at` instead of `return "{at}"` did not trigger it. The crash was reported as
"most likely a stack overflow from too deep recursion". In `tracker` it hit
`transfer.check_issue` (two `map_err` closures over `at`) and `transfer.parse_csv` (a
closure in the row loop), and because of #10 it also hid every later test of the module.
**Status:** fixed by the rebuild at 05:00 (src/codegen.rs and src/tir.rs changed at 04:59);
both cases in the reproducer now pass, and the crash message now distinguishes a stack
overflow from other segfaults. The workaround (a helper function instead of the closures)
was removed; the code uses the closures again and its tests pass.

## 5. `Fs.read_file` accepted invalid UTF-8 (fixed)

With the compiler of 04:33, reading a file containing byte 0xFF returned `Ok` with a `Str`
whose `bytes().utf8()` was `None`, breaking the "every Str is valid UTF-8" rule; the
tracker stored such a byte in SQLite and printed it back raw. (Command-line arguments
were already converted with U+FFFD.)
**Status:** fixed by the rebuild: `read_file` now returns `Err("... is not valid UTF-8
text (byte 1); read it with read_bytes")`. The temporary workaround (read bytes, check
`utf8()`) was removed; `run_tests.sh` checks that a CSV with a 0xFF byte is refused.

## 6. No sub-millisecond clock

`Clock` offers `now_ms` and `unix_ms` only. A primary-key query takes about 10 us, so it
reads as 0 ms. **Workaround:** `bench.time_query` runs each query at least `--reps` times
and until 200 ms have passed, and divides (`bench/bench.py` uses the same procedure, with
`perf_counter`).

## 7. valgrind always reports "possibly lost" memory

Even a 15-line program ends with `possibly lost: 65,824 bytes in 2 blocks`: the 288-byte
TLS block of the thread `main` runs on (`pthread_create` in `pg_run_entry`) and the node
allocator's 64 KiB slabs, reachable only through interior pointers at exit. For the
tracker: 0 bytes definitely lost in every run; "possibly lost" 197 KB (search, report,
threaded stress) to 4.3 MB (importing 2,000 issues), all in `pg_node_alloc_slow` slabs
and that TLS block. No invalid reads or writes, no uninitialised values. Fix: free the
slabs at exit or ship a valgrind suppression file. **Workaround:** none needed for
correctness; the README reports the numbers.

## 8. `DateTime.iso()` is not fixed-width

`iso()` writes `10:00:00Z` for a whole second and `10:00:00.500Z` otherwise, so the
earlier time sorts later as text. Stored timestamps are compared as text in SQL
(`ORDER BY created_at`, `created_at >= ?`), so this would misorder rows.
**Workaround:** `model.stamp` uses `format("YYYY-MM-DDThh:mm:ss.SSSZ")`, and the import
refuses timestamps not in that form (so round trips stay exact).

## 9. No prepared-statement reuse in the sqlite package

`Db.query` prepares, binds, steps and finalizes on every call. On 200,000 primary-key
lookups (`repro/09`): PG 2.4-2.6 us per query (3 runs), Python's sqlite3 1.5-1.6 us
with its default statement cache, and 3.0-3.3 us with `cached_statements=0`, so PG's
per-call path is faster than Python's and the gap is the cache. In the full benchmark
the same shows on "get by id": 10 us in PG vs 4 us in Python. On queries that do real
work (milliseconds), the two are equal within noise (README). Fix: a `Stmt` type
(prepare once, `run(params)`), or an LRU statement cache inside `Db`.
`pg run --profile` attributes all of it to `sqlite.Db.query`: time spent in C is not
broken down.

## 10. A crash ends the whole `pg test` run

SPEC §10 says each test runs in isolation and a panic fails that test only. A SIGSEGV
(from `unsafe extern` code, or from a compiler bug such as #4) ends the run: the
remaining tests do not run and no summary is printed (exit status 101). During this
work it made a whole module's tests disappear behind one crash. Fix: run each test in a
child process (fork), or catch the signal per test and report it as a failure.

## 11. No coverage of a built binary

`run_tests.sh` drives the built `tracker` 120 times; that coverage cannot be measured
because `pg build --coverage` is refused and each `pg run --coverage` recompiles and
reports a single run. **Workaround:** a `test "commands end to end"` block in
`src/main.pg` drives `dispatch` through every command, so `pg test --coverage` covers
`main.pg` (92%).

Fixed upstream (BUGS.md 61): `pg build --coverage` keeps the objects next to the binary
and every run adds to the counts; `pg coverage DIR` reports them. `COVERAGE=1
./run_tests.sh` now measures the end-to-end checks (README "Coverage"). Testing it found
that coverage counted a function's last branch as run (BUGS.md 62).

## 12. `std.cli` has no subcommands

A `cli.Spec` has flags, options, positionals and a rest list, but no subcommands and no
options shared between commands. **Workaround:** `main.globals` parses `--db`, `--actor`
and `--now` by hand; each command has its own `cli.app` spec.

Fixed upstream: `std.cli` subcommands with shared options and nested commands
(`tracker user add`); snap uses them. tracker still has its own dispatch (not rewritten).

## Notes (not counted as findings)

- What worked well: generics with closures (`store.tx[T]`), `@derive(Json)` for the
  export records (exact round trip of 100,000 issues, 54 MB), `par_map_io` with one SQLite
  connection per thread, `?` converting `Str` errors into the CLI's error enum, and
  `pg test FILE` running the test blocks of every imported module (one command runs all
  63 tests: 52 of the tracker, the rest from the packages). `std.json.parse` read the 54 MB export in 311 ms, faster than Python's
  `json.loads` (446 ms) on the same file.
- Once, right after a compiler rebuild, `pg test --coverage src/main.pg` failed to link
  (`undefined reference to pgsq_column_text`); three reruns a minute later succeeded, so
  it was most likely the compiler being replaced mid-run. Not reproducible.
- Closures cannot change captured variables, so the benchmark generates a batch of rows
  before the transaction closure that writes it. That is by design, not a defect.
