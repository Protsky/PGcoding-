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
| kvd | small GET, 8 connections | 11,280 req/s (0.22x Rust), **41,928 (0.50x Rust)** after the task fixes | 10,498 / **11,154** | Rust 50,890 / **83,333** | 2.6 MB (Python 18.7) |
| kvd | small PUT, 8 connections | 10,389 req/s (0.22x Rust), **34,782 (0.50x Rust)**, **40,080 (0.63x)** with the `File` log | 10,065 / **9,813** / **10,934** | Rust 46,838 / **69,444** / **64,102** | 2.7 MB |
| kvd | 1 MiB half GET / half PUT | 379 req/s, **437**, **527** with the `File` log | 1,159 / **1,413** / **1,398** | Rust 1,095 / **1,454** / **1,324** | 30.7 MB |
| kvd | `race` per event over 64 connections (repro 04) | 417 us, **44 us** after the stack pool and context switch | - | - | - |
| colq | scan + filter, 2M rows | 0.214 s | sqlite 0.144 s | Rust 0.126 s | 6.4 MiB |
| colq | group by, 100k groups | 0.358 s | sqlite 1.09 s, plain 4.08 s | Rust 0.219 s | 28 MiB (Rust 14) |
| colq | external sort, 32 MiB budget | 2.42 s | sqlite 4.02 s | Rust 2.49 s | 63 MiB (Rust 100) |
| colq | ingest 153 MB CSV | 6.43 s | sqlite load 4.74 s | - | 41 MiB |
| runtime | `Float.to_str`, 17-digit values | ~975 ns, **46 ns** with Ryu | - | Rust ~100 ns (colq's figure) | - |

Bold figures were measured after this iteration's fixes; the rest are the apps' own
measurements, taken before them. The kvd rows were run again the same day
under a lower machine load, so compare each server with Rust measured in the same run:
kvd went from 0.22x to 0.50x of Rust on small requests (3.8x Python). Weak spots: kvd
1 MiB PUTs (log compaction on the single loop), colq ingest (a string per field), colq
filter/group-by 1.6-1.7x Rust.

## Phase 2 (2026-12-15, shared 4-core VM)

| App | Workload | PG | Python | Rust | Note |
|---|---|---|---|---|---|
| jobq | drain 300 queued `true` jobs | 494 jobs/s (1 worker), 818 (3), 595 (6) | - | - | each job: claim, fork/exec, compress, SHA-256, record |
| jobq | `POST /jobs`, one connection per request | 850-1,280 req/s | - | - | single HTTP thread |
| runtime | run `true` and collect its output | `Proc.exec` 1.08-1.15 ms | `subprocess.run` 1.11-1.17 ms | `Command::output` 0.97-1.06 ms | 2000 runs x 3; process creation dominates |
| jobq | RSS of the server through 400 jobs + 400 requests | 9.9 -> 10.0 MB | - | - | no descriptor growth |
| jobq | drain 300 `true` jobs, 1 worker, after `Proc.spawn` + cancel polling | 422-456 jobs/s (404-428 before, same session) | - | - | unchanged within noise |
| jobq | 8 concurrent clients, `POST /jobs` / `GET /jobs/1` | 2,624-2,851 / 3,133-3,344 req/s with 4 HTTP threads; 2,486-2,746 / 3,038-3,280 with 1 | - | - | the Python clients are the limit; the threads remove the stalled-client delay |
| runtime | resource handle per call (#79) | 1-byte `File.write` 392-430 ns (368-399 before); `position()` 174-188 ns (133-142) | - | - | one lock-free acquire/release pair per call |


## Phase 3 (2026-12-15, shared 4-core VM; kite)

| Workload | kite VM (PG) | CPython 3 | Note |
|---|---|---|---|
| fib(27), recursive | 0.12 s | 0.12 s | ~2.7 M calls |
| counting loop with arithmetic | 0.27 s (1.2-1.5 before) | 0.52-0.65 s | BUGS #87 inline `checked_*`, fused instructions |
| sieve | 0.53-0.70 s (2.0 before) | 0.36-0.50 s | array bounds checks ~14% of instructions |
| string building | 0.044 s (0.23 before) | 0.05-0.06 s | BUGS #88 in-place append |
| `tests/run/append_last_use.pg` | 0.0065 s (0.44 s with the previous compiler) | - | `let t = s + x` at the last use of `s` |

## Phase 3, F2 (2026-12-15, shared 4-core VM, best of 5; sim)

Same floating-point operations in the same order: all three print the same bits.

| Workload | PG | C `-O3` | Rust `opt-level=3` | PG before #91-#94 |
|---|---|---|---|---|
| `heat 500 2000` (stencil) | 0.35 s | 0.33 s | 0.50 s | 1.1 s |
| `bh 20000 20` (Barnes-Hut) | 1.46 s | 1.10 s | 1.18 s | 2.5 s |
| `queue 4.5 1 5 4000000` (events) | 0.31 s | 0.21 s | 0.22 s | - |
| `heat 200 1000 -j 4` | 0.1 s | - | - | 14.7 s (#91) |

Vectorizer cost model (`bench/pg`, `very-cheap` -> `-O3` default): sieve 0.15 -> 0.105 s,
pipeline 0.107 -> 0.077 s, binarytrees 0.72 -> 0.65 s, the others equal within noise.

## Phase 3, F3 (2026-12-15, shared 4-core VM; pkgm and the C gap)

The time measurements on this VM vary by up to 30% between runs, so each gap below was
also checked with callgrind (instruction counts are exact) and with interleaved runs (PG
and C alternating, best of 15).

| Workload | PG | C `-O3` | Instructions PG / C | Before |
|---|---|---|---|---|
| SHA-256 of 50 MB (`std.hash` vs portable C) | ~210 ms | ~210 ms | 339M / 316M (5 MB) | 395 ms vs 179 ms, 575M instructions (#102-#104) |
| `pkgm publish` / `install` / `verify`, 50 MB | 0.30 / 0.28 / 0.28 s | - | - | 1.23 / 1.32 / 1.38 s |
| `bench` hashmap (1M inserts, 2M lookups) | 139 ms | 136 ms | 268M / 180M | 158 ms, 325M (#105-#106) |
| `bench` sieve (20M) | 88 ms | 84 ms | 306.7M / 306.6M | same code as C; the 1.2x in `bench/run.py`'s medians is noise (same instructions, same page faults, same CPU time) |

`bench/run.py --runs 5 --langs pg,c,rust` before the hashmap change (#105-#106): geometric
mean 0.84x C (without fib and binarytrees); the two rows at 1.23x (sieve, hashmap) are the
ones checked above. After it, and after F4's string changes, `--runs 7`: every row at or below
1.12x C, geometric mean 0.76x C. That run compiled C at `-O2` while PG's release builds
use `-O3`, which flattered PG. `bench/run.py` now builds C and C++ at `-O3` too
(`bench/RESULTS.md`, 2026-12-15). Every row is at most 1.11x C (fannkuch 1.11x, sieve
1.07x, the rest 0.23-0.98x), and the geometric mean is 0.82x C.

## Phase 3, F4 (2026-12-15, shared 4-core VM, best of 5; rex)

`grep -c` on a generated 28 MB, 400,000-line log; the line counts are the same in all three.

| pattern | rex (PG) | GNU grep -E | Python `re` |
|---|---:|---:|---:|
| `ERROR` | 46 ms | 20 ms | 147 ms |
| `timeout response` | 44 ms | 23 ms | 110 ms |
| `[0-9]+\.[0-9]+\.[0-9]+\.25[0-5]` | 48 ms | 27 ms | 489 ms |
| `(admin\|user) (request\|response)` | 118 ms | 64 ms | 247 ms |
| `[a-z]+[0-9]+@example\.com` | 43 ms | 21 ms | 650 ms |
| `^2026-12-0[1-3] (WARN\|ERROR)` | 70 ms | 30 ms | 103 ms |
| `\bdelta\b.*\btimeout$` | 75 ms | 57 ms | 312 ms |

Before the DFA and BUGS #109-#110, the alternation row took 3,414 ms and `ERROR` took 250 ms.
A PG loop over `text.lines()` with `contains` on the same file went 80 -> 45 ms
(callgrind on 5 MB: 163M -> 25M instructions). Patterns that make backtracking explode
(`(a*)*b` on 30,000 `a`s) take 13-22 ms.
