# Validation roadmap: from 8/10 to 9/10

PG is judged here by real programs, not by its own test suite. Each program in `apps/`
is written the way a user would write it, its failures go to [BUGS.md](BUGS.md), the
compiler is fixed at the root, and the program stays as a permanent regression test
(`apps/*/run_tests.sh`, run nightly).

## Definition of done (9/10), and the evidence each point needs

| # | Criterion | Evidence required |
|---|---|---|
| 1 | Reliable compiler across substantial independent applications | 7+ apps of 1500+ lines each building, testing and passing sanitizers on every commit |
| 2 | No known critical compiler or memory-safety bug in the tested scope | BUGS.md: every critical item fixed, with a regression test |
| 3 | Strong regression and fuzzing infrastructure | difftest, soundness oracles, EMI, pgsmith, fuzz tests, apps under ASan, nightly |
| 4 | Competitive performance and memory | bench/RESULTS.md geometric mean within 1.1x of C; apps within 2x of Rust on their hot paths; RSS within 1.5x |
| 5 | Useful, reliable std and packages | every package exercised by at least one app (PROJECTS.md matrix) |
| 6 | Excellent tooling | LSP, fmt, fix, doc, coverage, bench, sanitize, profile, MCP used by the apps' authors without workaround |
| 7 | Several substantial applications developed and maintained | apps rebuilt and re-tested after every compiler change |
| 8 | Clear documentation, predictable semantics | SPEC covers every finding's behaviour; no "surprising" items open |
| 9 | Credible path to a stable release | STABILITY.md, CHANGELOG, v0.6.0 checklist |
| 10 | Developers rarely hit compiler limitations | findings per 1000 lines falling from app to app (PROGRESS.md) |

## Programme

| Phase | Projects | Status |
|---|---|---|
| 0 | lisp (interpreter), ledger (SQLite), logstat (log analysis) | done before this programme: [FINDINGS.md](FINDINGS.md) |
| 1 | A `snap` (backup tool), B `tracker` (SQLite issue tracker), C `kvd` (HTTP KV service), D `colq` (columnar query engine) | done: 18.5k lines, 51 findings, every critical one fixed ([PROGRESS.md](PROGRESS.md)) |
| 2 | E `jobq`: an integrated application using A-D's capabilities (HTTP API, SQLite, threads, processes, config, logging, auth, CLI client) | done: 1.7k lines, 10 findings, 6 fixed at the root, 1 partly ([jobq/FINDINGS.md](jobq/FINDINGS.md)) |
| 3 | F+: a compiler or static analyser written in PG, a concurrent job system, a numerical simulation, a package-manager-like tool | in progress: F1 `kite` (compiler + bytecode VM + fuzzer, 3.5k lines, 8 findings, 6 fixed: [kite/FINDINGS.md](kite/FINDINGS.md)) done; F2 `sim` (simulations with C/Rust references, 1k lines, 8 findings, 1 critical, all fixed or documented: [sim/FINDINGS.md](sim/FINDINGS.md)) done; F3 `pkgm` (package manager, 1.7k lines + a Python reference, 9 findings: a parser bug, missing fixed-width wrapping/rotate and `Map.update`, SHA-256 2.2x C, all fixed: [pkgm/FINDINGS.md](pkgm/FINDINGS.md)) done; F4 `rex` (regex engine + grep, 1.7k lines + a Python oracle, 11 findings: no serious PG bug; code points, raw strings, slow string search and UTF-8 checking, all fixed: [rex/FINDINGS.md](rex/FINDINGS.md)) done |

Each phase ends with: findings fixed at the root, regression tests, all earlier apps
rebuilt and re-run, benchmarks re-measured, this journal updated.
