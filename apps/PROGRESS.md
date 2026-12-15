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

## Iteration 2 (2026-12-15): closing the phase 1 findings

**Fixed at the root** (BUGS #40-#56), each with a regression test, in the order the apps
needed them:
- servers (kvd): `Net.poll` and `TcpConn.write_some` (#40); `tcp_listen_on` and
  `TcpConn.peer` (#53, security: kvd now listens on 127.0.0.1 by default);
  `io.watch_stop` / `io.stop_requested` (#55: `kill` and Ctrl-C shut kvd down like
  `POST /admin/shutdown`). Writing #55 found two more: signals landed on the thread that
  only waits for the program's big-stack thread, and stdout to a pipe was flushed only at
  exit (#56);
- files: `File` handles with positioned reads and writes, seek, size, sync, truncate
  (#42); kvd's log keeps its file open and stores raw bytes. The test for it found
  `read_range` returning 4 bytes when asked for fewer (#43, wrong result);
- library: `Map.first/last/floor/ceil/range/iter_from` and a lazy `iter()` (#41:
  10-key range on 1M keys 271 ns; full walk 52-60 ns per entry, was 103); `std.cli`
  subcommands with did-you-mean (#44); `Float.to_bits/from_bits`, wrapping and logical
  shifts, bit counts (#48, #49; colq dropped its C helpers); `collections.HeapBy` (#50);
- tooling: `pg fmt` continuation after `|`/`&` and closure bodies in array literals
  (#46, #47; 490 tracked files re-checked, 6 reformatted); `pg fmt`/`pg check` on several
  files and directories (#52); `pg emit-c | head` no longer panics (#54); std types shown
  as `std.cli.Spec` (#45); a help for `import a.b.{X}` (#51).

**Measured.** kvd, median of 3 runs against the Rust and Python servers in the same run
(BENCHMARKS.md): small GET 0.50x Rust (3.8x Python), small PUT 0.63x Rust with the `File`
log (was 0.22x before the task fixes), 1 MiB mix 0.40x Rust; peak RSS 2.6-2.8 MB on
small requests (Rust 2.6-2.7, Python 18). Adding the stop watcher to every `race` changed
nothing beyond run-to-run noise (GET 42.0k vs 40.1k, PUT 36.4k vs 37.8k req/s,
same-machine runs of the binaries before and after).

**Gates.** Full Rust suite green after every commit (e2e 57 with `stop_signal`); kvd
`run_tests.sh`: 112 integration checks, 0 failed; snap 23/23 e2e and 73 unit tests;
tracker, colq (5000 random queries against SQLite), lisp, ledger, logstat pass. The new
runtime code runs under ASan and TSan (file handles, poll, listen_on, signals) and
compiles with mingw-w64; IPv6 and Windows behaviour are not run here.

**Still open:** shared mutable state between tasks and dynamic spawn (kvd #4); `std.hash.
crc32` 3x slower than slice-by-8 (kvd #8); `io.exit` leak reports (kvd #16); non-UTF-8 file
names (snap #9); a TOML writer (snap #14); `pg build --coverage` (tracker #11); bindgen of
`uint8_t *` + length (colq #4); a B-tree `Map`.
