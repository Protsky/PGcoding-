# Validation projects

| App | Kind | PG lines | Uses | Tests | Status |
|---|---|---|---|---|---|
| [lisp](lisp/) | interpreter | 812 | std, recursion, maps, checked arithmetic | `run_tests.sh` (scheme test files) | maintained |
| [ledger](ledger/) | double-entry bookkeeping on SQLite | 1654 | C shim, sqlite3, csv | `run_tests.sh N` vs Python model | maintained |
| [logstat](logstat/) | log analyser | 192 | split, maps, `par_map` | `run_tests.sh N` vs Python | maintained |
| [snap](snap/) | content-addressed backup tool | 3212 | fs, crypto (SHA-256), zlib, `par_map`, json, toml, glob, log | 73 unit tests, `run_tests.sh [KB]` (23 checks, damage/gc/excludes), ASan, valgrind, 97.9% coverage | done (phase 1) |
| [tracker](tracker/) | issue tracker on SQLite | 4317 | sqlite package, migrations, transactions, processes + threads, json, csv, stats | 63 unit tests, `run_tests.sh [N]` (120 checks, kill -9, corrupt files), ASan, valgrind, 95.9% coverage | done (phase 1) |
| [kvd](kvd/) | HTTP/1.1 key-value service + load generator | | net, threads, http, binary buffers | | phase 1, in progress |
| [colq](colq/) | columnar CSV query engine with SQL | 6744 | parsing, hash join/aggregation, external merge sort, checksummed binary format, BigInt, C shim | 58 unit tests, `run_tests.sh` (52 checks, 898 damaged files, ~24.8k random queries vs SQLite), ASan, valgrind, 92.1% coverage | done (phase 1) |

Every app has `run_tests.sh`; the nightly workflow runs them.
