# Validation projects

| App | Kind | PG lines | Uses | Tests | Status |
|---|---|---|---|---|---|
| [lisp](lisp/) | interpreter | 812 | std, recursion, maps, checked arithmetic | `run_tests.sh` (scheme test files) | maintained |
| [ledger](ledger/) | double-entry bookkeeping on SQLite | 1654 | C shim, sqlite3, csv | `run_tests.sh N` vs Python model | maintained |
| [logstat](logstat/) | log analyser | 192 | split, maps, `par_map` | `run_tests.sh N` vs Python | maintained |
| [snap](snap/) | content-addressed backup tool | 3212 | fs, crypto (SHA-256), zlib, `par_map`, json, toml, glob, log | 73 unit tests, `run_tests.sh [KB]` (23 checks, damage/gc/excludes), ASan, valgrind, 97.9% coverage | done (phase 1) |
| [tracker](tracker/) | issue tracker on SQLite | 4317 | sqlite package, migrations, transactions, processes + threads, json, csv, stats | 63 unit tests, `run_tests.sh [N]` (120 checks, kill -9, corrupt files), ASan, valgrind, 95.9% coverage | done (phase 1) |
| [kvd](kvd/) | HTTP/1.1 key-value service with a write-ahead log + load generator | 4257 | TCP bytes, tasks/`race` event loop, WAL with CRC and recovery, `now_ns`, fsync | 42 unit tests, `tests/integration.py` (103 checks: malformed input, slowloris, 10k connections, kill -9, damaged log), ASan, valgrind, 94.5% coverage | done (phase 1) |
| [colq](colq/) | columnar CSV query engine with SQL | 6744 | parsing, hash join/aggregation, external merge sort, checksummed binary format, BigInt, C shim | 58 unit tests, `run_tests.sh` (52 checks, 898 damaged files, ~24.8k random queries vs SQLite), ASan, valgrind, 92.1% coverage | done (phase 1) |
| [jobq](jobq/) | job queue: HTTP API + worker threads on SQLite | 1786 | sqlite (BLOB), web, log, crypto (HMAC, SHA-256), zlib, `threads_io`, `Proc.spawn`/`Child`, `accept_now` on 4 HTTP threads, `http.handle_within`, toml, cli, signals | 48 unit tests, `run_tests.sh [N]` (89 checks: auth, validation, timeouts, retries, priorities, cancelling a running job, SIGTERM/SIGKILL recovery, stalled client, stress with exactly-once check), ASan, 88.9% coverage | done (phase 2) |
| [kite](kite/) | compiler for a small typed language: lexer, parser, type checker, tree interpreter, constant folding, bytecode compiler with fused instructions, VM, formatter, random-program generator | 3463 | enums with payloads, recursion, `match`, checked arithmetic, `truncate`, in-place append, `std.random` | 14 unit tests, `run_tests.sh [N]` (18 programs on both engines, fmt fixpoint, CLI, differential fuzz: interpreter vs VM vs optimised VM, step limits), 200,000 fuzz programs with 0 disagreements, ASan+UBSan, mutation testing (all mutants caught) | done (phase 3, F1) |

Every app has `run_tests.sh`; the nightly workflow runs them.
