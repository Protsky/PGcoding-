# Benchmarks of the validation programme

Micro-benchmarks against C, C++, Rust and Zig live in [bench/RESULTS.md](../bench/RESULTS.md)
(`python3 bench/run.py --write`). This file records application-level measurements:
each app's README has the method; numbers here are copied from there with the date and
the machine (4 cores, Linux 6.18, GCC, release builds).

## Baseline (2026-12-15, before phase 1)

| Suite | Result |
|---|---|
| bench/RESULTS.md (2026-12-14) | geometric mean PG/C 0.97x over 9 programs; worst rows hashmap 1.22x, strings 1.22x, mandelbrot 1.10x |
| apps/lisp, logstat, ledger `run_tests.sh` | all pass |

## Phase 1

(filled in as the apps report)
