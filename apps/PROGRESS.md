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

**Still open:** shared mutable state between tasks and dynamic spawn (kvd #4); a B-tree
`Map`. (colq #4, bindgen of `uint8_t *` + length, and snap #9, non-UTF-8 file names, are
fixed.)

## Iteration 3 (2026-12-15): leftovers of phase 1, then phase 2 (jobq)

**Closed from phase 1** (BUGS #63-#69): bindgen binds `T *` + length as `inout [T]`
(colq #4); Rust-style conversion names get a suggestion; non-UTF-8 file names, arguments
and environment values round-trip (snap #9, with two bugs found testing it: a compiler
panic on such an argument and an escape range that changed U+10FFFF); TCP_NODELAY and
socket buffer sizes (kvd #11); the verifier bounds lengths by 2^57 and proves sums within
±2^62, which removes the overflow checks of indexed loops (crc32 13 -> 9 ms per 16 MiB).

**Built.** `jobq` (phase 2, project E): a job queue with an HTTP API (bearer tokens
signed with HMAC-SHA256, per-user ownership, admins), SQLite storage in WAL mode with an
atomic claim and crash recovery, worker threads that run commands with timeouts, retries
with back-off and output limits, zlib-compressed output with SHA-256, a TOML
configuration, structured logs, SIGTERM handling and a CLI client. 1,665 lines of PG in
9 modules plus a 440-line end-to-end test; it uses 5 packages (sqlite, web, log, crypto,
zlib) and 6 std modules.

**Found** 10 findings (FINDINGS.md), **fixed at the root** (BUGS #70-#75):

- sqlite had no BLOB (#70): `Value.Blob`;
- `Proc.run` lost bytes that are not UTF-8 and had no timeout (#71): `Proc.exec` with a
  process group per child, SIGKILL to the group past the timeout, byte I/O, cwd, env and
  an output cap. The first runner's workaround (`timeout -s KILL`) left a `sh -c` job's
  children running, which the new integration test checks;
- `par_map_io` never runs more threads than cores, so a server with an accept loop and N
  workers lost workers on a small machine and ran no job on one core (#72): `threads_io`;
- `http.handle` waited forever for a client that sent nothing (#73): `handle_within`,
  with a deadline and an `Exchange` for access logs;
- `Str.strip_prefix` & co. (#74); `pg fmt` in method chains (#75).

Then (BUGS #76-#78): `Proc.spawn` and a `Child` resource closed jobq #3, and jobq now
cancels running jobs (202; the worker polls a `cancel_requested` column between
`wait_for` steps and kills the process group; schema v2 with a migration). Building it
found two high-severity bugs: `File` was forgeable outside std, so a function with no
capability could do I/O (#76, the spec already said it was a resource), and pipes were
not close-on-exec, so threads starting programs at once held each other's pipes open
(#77, a 1-in-1 reproduction with four threads).

Making jobq's HTTP side concurrent found the next one (#79): copies of a `File` or socket
kept a closed descriptor number, so a stale copy wrote into the next file opened.
Resources are now generation-checked handles (every copy sees a close; a close wakes a
call blocked in another thread), sockets are close-on-exec (#80), and
`TcpListener.accept_now` (#81) lets jobq answer on 4 threads sharing one listener: a
stalled client no longer delays anyone.

Open: no raw strings; text-only HTTP bodies.

**Measured.** jobq drains 300 queued `true` jobs at 494 jobs/s with 1 worker and 818
with 3 (595 with 6 on 4 cores); submitting runs at 850-1,280 requests/s over fresh
connections. `Proc.exec("true")` costs 1.08-1.15 ms per run, Python's `subprocess.run`
1.11-1.17 ms and Rust's `Command::output` 0.97-1.06 ms on the same VM (process creation
dominates). The server's RSS stays at ~10 MB through 400 jobs and 400 extra requests,
with no descriptor growth.

**Gates.** jobq: 47 unit tests, 84 end-to-end checks (release, ASan+UBSan, coverage
build), reproducible release build, line coverage of its own sources 88.9%. Full Rust
suite green (10 test binaries). tracker 120/120 and snap 24/24 after the sqlite and
runtime changes; kvd, colq, lisp, ledger, logstat and every package's tests re-run (see
the commit). `tests/run/proc_exec.pg` passes under tcc, gcc -O0, `--release` and
`--sanitize`; the runtime compiles with mingw-w64.

## Iteration 4 (2026-12-15): phase 3, F1 `kite` (a compiler in PG)

**Built.** `kite` (3,463 lines): a small statically typed language with a lexer, parser,
type checker, tree-walking interpreter, constant folder, bytecode compiler (fused
compare-and-jump, increment, constant-operand and append instructions), a VM, a
formatter and a random well-typed program generator. The fuzzer runs every generated
program on the interpreter, the plain VM and the optimised VM (and again with a step
limit) and compares output, errors and exit codes; it also checks that printing and
re-parsing is a fixpoint.

**Found (PG, BUGS #84-#89).** A silent trap: `["{", "}"]`-style arrays where a string
literal's `{...}` interpolated another literal (#84, now E0004). Two codegen performance
bugs: the overflow-checked arithmetic of the prelude was an out-of-line call per use
(#87, now inline), and `let t = s + x` copied `s` even at its last use (#88, now in
place: 0.44 s -> 0.0065 s on the regression test). Plus `truncate` (#85), an E0300 hint
(#86) and the `-o DIR` message (#89). Two by-design notes went to KNOWN_LIMITATIONS
(match scrutinee lifetime, `pg fmt` writes in place).

**Found (kite itself).** K1 (fuzzer seed 4490: a fused compare assumed ints), K2 (string
doubling exhausted memory: 1 MiB string limit), K3 (mutation testing: the two engines
counted loop steps at different points, which hid differences near the step limit).

**Process failure, recorded.** A formatting loop written as `pg fmt f > tmp && cp tmp f`
emptied every kite source (pg fmt writes in place and prints nothing). The sources were
rebuilt by replaying the commands that wrote them and verified byte-for-byte against a
saved copy and by identical fuzz statistics.

**Measured.** kite's VM against CPython 3 on the same programs: fib 0.12 s vs 0.12 s,
loop 0.27 vs 0.52-0.65, sieve 0.53-0.70 vs 0.36-0.50, strings 0.044 vs 0.05-0.06
(noisy shared VM). Before #87/#88 and the VM work: fib 0.19, loop 1.2-1.5, sieve 2.0,
strings 0.23.

**Gates.** `run_tests.sh 3000` and `SANITIZE=1 run_tests.sh 1000` pass; 200,000 fuzz
programs with 0 disagreements; every mutant in kite/FINDINGS.md caught. Full Rust suite
re-run after the compiler changes; earlier apps re-run (see the commit).

## Iteration 5 (2026-12-15): phase 3, F2 `sim` (numerical simulations) and vectorization

**Goal.** Close the gap to C on numeric array code (2.8x on a stencil) and keep building
apps until one finds no serious bug.

**Built.** `sim` (985 lines): Barnes-Hut gravity, the heat equation (sequential and with
`par_map`), an M/M/c queue. Every result is checked against a known answer, and against
C and safe-Rust references that print the same bits (a 64-bit hash of all state).

**Found (PG, BUGS #90-#94).** A critical runtime bug: `par_map` in a loop leaked a slab
per worker per call and slowed down quadratically (#91). 64-bit hex constants were
rejected (#90). Three performance bugs: no way to drop per-index checks in stencil
loops (#92, loop versioning), a vectorizer cost model too cheap to version for aliasing
(#93), and `pop` copying through `memcpy` (#94). Missing `Deque` added. Two notes to
KNOWN_LIMITATIONS (`__catch_panic` leak, `cli` has no `float`).

**Measured** (best of 5, shared 4-core VM). `heat 500 2000`: PG 0.35 s, C 0.33, Rust
0.50 (PG 1.1 s before). `bh 20000 20`: 1.46 / 1.10 / 1.18 (2.5 before).
`queue 4.5 1 5 4000000`: 0.31 / 0.21 / 0.22. What is left on `bh` and `queue` is PG's
model: bounds checks on data-dependent indexes, copy-on-write uniqueness checks,
overflow checks kept in release builds (callgrind: 152M instructions vs Rust's 107M on
`queue`).

**Gates.** Full Rust suite green; 400 random loop programs, new vs previous compiler,
0 differences; `sim/run_tests.sh` and `SANITIZE=1` pass; every earlier app's suite
re-run (lisp, logstat, ledger, snap, tracker, colq, kvd, jobq, kite); 274 doc blocks.

## Iteration 6 (2026-12-15): phase 3, F3 `pkgm` (a package manager) and the last C gaps

**Goal.** Bring the benchmarks to within about 1.2x of C, and keep building apps until
one finds no serious bug.

**Built.** `pkgm` (1.7k lines): semantic versions and ranges, a backtracking resolver
with a lock file, content-addressed archives, atomic installs, refusal of hostile
archives. Checked against an independent Python semver implementation (140k cases), a
brute-force resolver (2k registries), 250k damaged archives and 24 end-to-end checks.

**Found (PG, BUGS #99-#104).** A parser bug (`for (k, v) in xs` as a match arm, #99),
two API gaps (`Map.update`, #100; no wrapping arithmetic or rotations on fixed-width
integers, #103) and three performance problems (const tables retained per use, #101;
SHA-256 2.2x C, #102; const tables built on first use, #104). All fixed with tests.

**The C gap** (BUGS #95, #105, #106). `bench/run.py` showed sieve and hashmap at 1.23x.
Sieve compiles to the same instructions as C (the medians on this VM are noise).
Hashmap was a real 1.35x: probe loops kept a bounds and an overflow check at every
probe, and `set` hashed twice. A new verifier invariant (an index stays below a length
known before the loop, kept only if true on entry) and a cheaper `HashMap` give 1.02x.
SHA-256 now matches portable C.

**Gates.** Full Rust suite green; 600 random probe loops and 600 random counter loops,
release vs `--no-contracts`, 0 differences; soundness oracle; every app's suite
(lisp, logstat, ledger, snap, tracker, colq, kvd, jobq, kite, sim, pkgm); doc blocks.

## Iteration 7 (2026-12-15): phase 3, F4 `rex` (regular expressions and grep)

**Goal.** Keep building apps until one finds no serious bug in PG; then prepare a beta.

**Built.** `rex` (1.7k lines): Python's regular-expression syntax on a Pike VM (linear
time, Python's leftmost-first matches and groups), `sub`, and a `grep` on a DFA built on
demand. It is checked against Python's `re` on random patterns, flags, texts and
templates: 12k cases per run, and over 45k with 0 differences, comparing every match,
every group, the `sub` output and which patterns are refused. On every case the DFA is
checked against the Pike VM. The command line is checked against GNU grep.

**Found (PG, BUGS #107-#110).** No serious bug. The compiler, checker and verifier
produced correct programs throughout, under ASan + UBSan too. Two features were missing:
code points (#107) and raw strings (#108; every regex needed `\\` and `\{ \}`). Two
runtime functions were slow: `Str.find`/`contains`/`replace` compared at every offset
(#109), and UTF-8 was checked a byte at a time (#110). Together these took a 28 MB
`lines()` + `contains` scan from 80 to 45 ms. All four are fixed, with tests. The
serious bugs were in the app (Pike VM duplicate detection inside loops, found by the
oracle) and in the oracle itself. See [rex/FINDINGS.md](rex/FINDINGS.md).

**Performance.** `grep -c` on 28 MB: 1.3-2.3x GNU grep and 1.5-15x faster than Python
(the alternation pattern went from 3.4 s to 118 ms with the DFA).

**Stopping rule.** This is the first app since the start of phase 3 that found no
serious PG bug (kite: a silent string-literal trap and quadratic appends; sim: a
critical `par_map` leak; pkgm: a parser bug). The app-building loop ends here, and work
moves to the beta.

**Gates.** Full Rust suite green (10 of 10); soundness oracle, 300 programs, 0 issues;
every app's suite (lisp, logstat, ledger, snap, tracker, colq, kvd, jobq, kite, sim, pkgm,
rex) and rex's under ASan + UBSan; doc blocks (275, 0 failures); the new string tests in
tcc, release and ASan builds.

**Beta preparation started.** The website's Markdown now renders `*emphasis*`. A static
copy of the site (GitHub Pages: `.github/workflows/pages.yml`, by hand or on a release
tag) shows each playground example's recorded output on Run instead of a server error.
A release tag with a suffix (`v0.6.0-beta.1`) becomes a GitHub pre-release.

**Beta prepared (not tagged).** The version is `0.6.0-beta.1` (`Cargo.toml`; the VS Code
extension is `0.6.0` because `vsce` refuses pre-release versions). The benchmarks were
re-run with C and C++ at `-O3`, the level of PG's release builds (they were at `-O2`,
which flattered PG): the worst row is fannkuch at 1.11x of C, the geometric mean
0.82x. The README has a beta notice, a performance table and the list of apps;
`docs/releases/v0.6.0-beta.1.md` is the release text, which `release.yml` now uses
for a tag that has one. Gates on this commit: `cargo test --release` (10 suites ok),
doctest (275 blocks), website e2e. The tag `v0.6.0-beta.1` publishes the pre-release
and the website; it waits for the owner's approval.

**CI has not run since 14 December, about 01:00 UTC.** GitHub refuses to start the jobs
("recent account payments have failed or your spending limit needs to be increased"),
so every later commit was checked only here, on Linux x86-64. The last run that started
failed one Windows test (`mcp_server`: an absolute `C:/...` path where `main.pg` was
expected); commit `b22db72`, an hour later, addresses it, but no Windows machine has run
it. Checks done here instead: `tools/crossplat/crossplat.py` (debug and release) built
and ran all 151 test programs on aarch64 under qemu and built them as Windows
executables, with 0 failures. The compiler cross-builds for `x86_64-pc-windows-gnu`, and
`cargo check` passes for `aarch64-apple-darwin`, with no warnings; Wine does not start
in this container, so the Windows compiler was not run. `release.yml` and `pages.yml`
need Actions too: the beta cannot be published until billing is fixed or the
repository is public (public repositories get Actions minutes and Pages free).

**CI runs again (the repository is public).** Its first runs found four bugs that the
local gates could not see (BUGS #111-#114): `pg bench` did not build with GCC 14, no
program built for WASI (`<fcntl.h>`) or for WASI threads, and, the serious one, a WASI
stack deeper than 64 KB silently overwrote the program's data, which one `read_file`
was enough to cause. The WASI SDK and wasmtime that CI uses are now installed here too;
with them every test program was run on the three WASI targets, and those that use
what WASI lacks (networking, processes other than `Proc.run`, catching a panic, file
modes, threads outside `wasm32-wasi-threads`) are listed as native-only in the e2e
suite with the reason. `clock_ns.pg` assumed a monotonic clock is past 1 ms at start,
which WASI's is not; it now measures a 2 ms sleep. The e2e suite kills a test program
after 180 s and names it, so that a program that hangs (as on macOS and Windows in the
first runs) no longer stops the whole job without saying which one.

**macOS and Windows.** With each hung program now named, CI showed `resource_copies.pg`
hanging on both (#115) and seven Windows differences: three real bugs (#116-#118), and
programs that use what Windows does not have yet (`Proc.spawn`/`exec`, symbolic links,
Unix file modes). Those programs now start with `// not on windows: REASON`, which the
e2e suite reads; the `Proc.spawn` part of `resource_copies.pg` moved to
`resource_inheritance.pg` so that the rest still runs on Windows. The Windows fixes were
compiled here with MinGW but can only be run in CI.

**First nightly run.** The nightly robustness workflow ran for the first time on a CI
machine (Ubuntu 26.04, GCC 15) and failed three steps. (1) `fields.py` found that debug
and release builds could report different panics when two operands both fail (#121): C
leaves the order of a call's arguments open. Fixed in the code generator; the rule
(left to right, in every build) is now in the spec. (2) The `bh` cross-language digest
differed. Removing `sin`/`cos` from the starting positions (#120) was not enough: CI's
GCC targets x86-64-v3 and fused `a * b + c` into FMAs, in PG's output and in the C
reference, while Rust never fuses (#123). PG now asks gcc and clang for each operation
to be rounded on its own, which also made ARM64 builds agree with x86-64 (they always
fused). (3) In
three release configurations of `difftest`, the panic messages of
`tests/run/loop_versioning.pg` came out empty. It did not reproduce here with GCC 13,
14 or 15, so `difftest` got `--keep`, which saves the C file and the program of a failing
configuration as a CI artifact. The program built in CI failed here too, and Ubuntu
26.04's own GCC 15 (run here with its glibc) reproduced it from the saved C: GCC 15
drops the header stores of a string made with `malloc` right where `setjmp` returns
(#125); the CI paths made the messages long enough to need `malloc`. Running the suite
also showed a race in the shared build cache (#124), and a Windows test that depended
on one process start being fast (#122).
