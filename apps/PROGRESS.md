# Progress journal

One entry per iteration: what was built, found, fixed and measured. Commits are on
`claude/funny-dirac-zu5dke`.

## Iteration 0 (2026-12-15): baseline and tooling

- Baseline: full Rust test suite green (e2e 44, pkg_libs 28, mcp_ext, verify_ext,
  modules, deep_stack, fuzz); apps lisp/logstat/ledger pass.
- Added `--sanitize` / `--sanitize=thread` (6978329) so every app can be run under
  ASan+UBSan or TSan with one flag; e2e `sanitize_flag` checks that an overflow in
  linked C code is caught.
- `pg fmt` no longer touches or passes unparsable files (BUGS #3).
- Constants may hold struct literals (BUGS #4, c6de7cd).
- Started phase 1: four apps (snap, tracker, kvd, colq) written independently, each
  reporting findings with reproducers.

## Iteration 1 (2026-12-15): phase 1, four applications

**Built.** Four apps written independently from a brief, each with unit tests, an
end-to-end script, a sanitizer run, valgrind, coverage, a benchmark against Python and/or
Rust, and a FINDINGS.md with one reproducer per finding:

| App | PG lines | Tests | Coverage | Findings |
|---|---|---|---|---|
| snap (backup) | 3212 | 73 unit, 23 e2e checks | 97.9% | 14 |
| tracker (SQLite) | 4317 | 63 unit, 120 e2e checks | 95.9% | 12 |
| kvd (HTTP KV + WAL) | 4257 | 42 unit, 103 integration checks | 94.5% | 17 |
| colq (SQL on columns) | 6744 | 58 unit, 52 checks, ~24.8k random queries vs SQLite | 92.1% | 8 |

18,530 lines, 51 findings, about 2.8 per 1000 lines.

**Found and fixed at the root** (BUGS #11-#39), each with a regression test:
- compiler: a last-use move into the first of two closures (critical: NULL string,
  segfault; hit independently by snap and tracker); a constant table expanded at every
  use (critical: minutes of `gcc`); externs clashing with libc declarations;
- runtime: `Str` holding non-UTF-8 bytes (critical, broke a language guarantee); a remote
  crash of `std.http` (critical); write errors reported as `Ok` (silent data loss);
  directory reads as empty files; a profiler crash; `Float.to_str` 20x slower than
  needed and, found while replacing it, not the shortest text for 46 powers of two;
  task switches 9x slower than needed; a latent GCC 14 build break of every program;
- tooling: a crash in one test ended the whole `pg test` run; coverage with same-named C
  files; valgrind "possibly lost" on every program; false leaks under `--sanitize`;
- API: `Fs` directory/rename/stat/fsync/partial reads; `Clock.now_ns`; `iso_ms`;
  `TcpConn` bytes; sqlite error codes, busy timeout, statement cache (4x faster lookups).

**Gates after the fixes.** Full Rust suite green (e2e 54); all seven apps pass
`run_tests.sh`; `pg test --sanitize` passes on snap, tracker, colq and kvd's modules;
nightly runs all seven apps.

**Still open** (see KNOWN_LIMITATIONS.md and BUGS.md "open"): no poll/select or dynamic
spawn for servers (kvd #4), no partial writes (kvd #15), no signals (kvd #10), no file
handles / byte append (kvd #9, colq #1), `Map` range queries (kvd #13), `std.cli`
subcommands, a TOML writer, `Float.to_bits`, wrapping shifts, a heap with a comparator,
`pg fmt` continuation after `|`, `pg fmt`/`check` on several files.

**Assessment.** Criterion 2 (no known critical bug in the tested scope) holds after this
iteration: all 6 critical findings are fixed with tests. Criterion 1 has 7 apps but only
4 above 1500 lines with full gates (phase 0 apps are smaller). Criterion 4 is not met for
servers: kvd is level with Python and 4.5x behind Rust on small requests (measured before
the task-switch fix; to be re-measured).
