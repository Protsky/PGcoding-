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

## Phase 1 (2026-12-15, shared 4-core VM, medians; method in each app's README)

| App | Workload | PG | Python | Rust / other | Peak RSS PG |
|---|---|---|---|---|---|
| snap | backup 195 MiB, 3447 files, 4 threads | 3.16 s (62 MiB/s) | - | `tar \| gzip -6` 5.70 s | 197-211 MiB |
| snap | restore | 0.63 s (310 MiB/s) | - | `gunzip \| tar` 1.07 s | 150 MiB |
| tracker | 100k issues inserted (300k INSERTs), whole run | 12.29 s | 11.67 s (same SQLite) | - | 14.2 MB (Python 22.8) |
| tracker | key lookup (repro 09) | 2.5 us, **0.61 us** after the statement cache | 1.26 us (cached) | - | - |
| tracker | parse 54 MB JSON | 311 ms | 446 ms | - | - |
| kvd | small GET, 8 connections | 11,280 req/s | 10,498 | Rust 50,890 | 2.9 MB (Python 18.6) |
| kvd | small PUT, 8 connections | 10,389 req/s | 10,065 | Rust 46,838 | 3.0 MB |
| kvd | 1 MiB half GET / half PUT | 379 req/s | 1,159 | Rust 1,095 | 34.8 MB |
| kvd | `race` per event over 64 connections (repro 04) | 417 us, **44 us** after the stack pool and context switch | - | - | - |
| colq | scan + filter, 2M rows | 0.214 s | sqlite 0.144 s | Rust 0.126 s | 6.4 MiB |
| colq | group by, 100k groups | 0.358 s | sqlite 1.09 s, plain 4.08 s | Rust 0.219 s | 28 MiB (Rust 14) |
| colq | external sort, 32 MiB budget | 2.42 s | sqlite 4.02 s | Rust 2.49 s | 63 MiB (Rust 100) |
| colq | ingest 153 MB CSV | 6.43 s | sqlite load 4.74 s | - | 41 MiB |
| runtime | `Float.to_str`, 17-digit values | ~975 ns, **46 ns** with Ryu | - | Rust ~100 ns (colq's figure) | - |

Bold figures were measured after this iteration's fixes; the rest are the apps' own
measurements, taken before them. Weak spots: kvd throughput (single loop, a task per
event; re-measure after the task-switch fix), colq ingest (a string per field), colq
filter/group-by 1.6-1.7x Rust.
