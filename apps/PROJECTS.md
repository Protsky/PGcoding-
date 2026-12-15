# Validation projects

| App | Kind | PG lines | Uses | Tests | Status |
|---|---|---|---|---|---|
| [lisp](lisp/) | interpreter | 812 | std, recursion, maps, checked arithmetic | `run_tests.sh` (scheme test files) | maintained |
| [ledger](ledger/) | double-entry bookkeeping on SQLite | 1654 | C shim, sqlite3, csv | `run_tests.sh N` vs Python model | maintained |
| [logstat](logstat/) | log analyser | 192 | split, maps, `par_map` | `run_tests.sh N` vs Python | maintained |
| [snap](snap/) | content-addressed backup tool | | fs, hash, compress, json, toml, glob, log | | phase 1, in progress |
| [tracker](tracker/) | issue tracker on SQLite | | sqlite package, migrations, transactions, processes | | phase 1, in progress |
| [kvd](kvd/) | HTTP/1.1 key-value service + load generator | | net, threads, http, binary buffers | | phase 1, in progress |
| [colq](colq/) | columnar CSV query engine | | parsing, hashing, external sort, binary formats | | phase 1, in progress |

Every app has `run_tests.sh`; the nightly workflow runs them.
