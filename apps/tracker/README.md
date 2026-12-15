# tracker: an issue tracker on SQLite

A command-line issue tracker written in PG: projects, issues with a validated status
workflow, priorities, assignees, many-to-many labels, due dates, comments, and a history
table that records every change. It has versioned schema migrations, search with filters,
sorting and pages, reports (counts, overdue list, cycle-time statistics), exact JSON and
CSV round trips, all-or-nothing bulk operations, safe concurrent writers, and a benchmark
against the same workload in Python's `sqlite3`.

```
tracker --db t.db migrate
tracker --db t.db project add WEB "Web site"
tracker --db t.db new -p WEB -t "Login fails" -l bug -a ann --priority high --due 2027-01-10
tracker --db t.db move 1 in_progress
tracker --db t.db comment 1 "found it"
tracker --db t.db list --status open,in_progress --label bug --sort priority --desc --limit 20
tracker --db t.db report overdue --as-of 2027-01-15
tracker --db t.db export --format csv --out issues.csv
tracker --db t.db bulk changes.json
tracker --db t.db check
tracker help
```

Global options: `--db FILE` (else `$TRACKER_DB`, else `tracker.db`), `--actor USER` (who
the history records; else `$TRACKER_USER`, else `cli`), `--now TIME` (else
`$TRACKER_NOW`, else the clock; used by the tests). Exit status: 0 success, 1 error,
2 bad command line.

## Behaviour

- **Workflow.** `open -> in_progress -> closed | wontfix`; also `open -> wontfix`,
  `in_progress -> open`, and reopening (`closed|wontfix -> open`). Anything else is
  refused with the allowed moves listed. The first move to `in_progress` sets
  `started_at`; finishing sets `closed_at`; reopening clears it.
- **Validation.** Project keys `[A-Z][A-Z0-9]{1,9}`; titles one line, 1-200 characters;
  bodies and comments up to 64 KiB; user names and labels from a small ASCII set; dates
  `YYYY-MM-DD` that exist; control characters (NUL included) refused with their position.
  Unknown bulk keys, unknown CSV columns and malformed files are errors that name the
  item or line.
- **SQL.** Every value is a bound `?` parameter. The only SQL text built at run time is
  the WHERE clause of a search, assembled from fixed fragments, and its ORDER BY, chosen
  from a fixed table. Tests feed quotes, `'; DROP TABLE issues; --`, LIKE wildcards,
  right-to-left and zero-width characters, emoji, U+10FFFF and 200-character titles
  through every path.
- **Migrations.** `schema_migrations` records each applied version. `migrate` applies the
  pending ones inside one `BEGIN IMMEDIATE` transaction (re-reading the version under the
  lock), so a failure leaves the database as it was. Five migrations: 1 projects, issues,
  comments; 2 labels; 3 history; 4 **rebuilds `issues`** (text priorities become 1-4,
  CHECK constraints, new `started_at`/`closed_at` backfilled from the history or
  `updated_at`), with foreign keys off around the transaction and a `foreign_key_check`
  before commit; 5 indexes. A database whose version is newer than the binary, or that
  has tables but no `schema_migrations`, is refused.
- **History.** Every create, field change, status move, label change, comment and delete
  writes a `history` row in the same transaction. A deleted issue keeps its history.
  A JSON import is a restore: it brings back the exported history verbatim. A CSV import
  writes one `import` row per issue.
- **Export / import.** JSON holds everything (projects, issues with labels and comments,
  history) with ids and timestamps; CSV holds the issues. Export, import into an empty
  database, export again: byte-identical files (tested on 100,000 issues and on the
  hostile strings). An import is one transaction: a conflict or a bad row imports nothing.
- **Bulk.** A JSON array of `create`, `update`, `status`, `comment`, `label`, `delete`
  operations applied in one transaction; the first failure rolls back all and names the
  item (`item 6 (status): issue 2 cannot move from open to closed ...`).
- **Concurrency.** WAL mode, `busy_timeout` 5 s, write transactions with `BEGIN
  IMMEDIATE`, and a retry with backoff (up to 50 times) when SQLite still reports a
  lock. `tracker stress comments ID --count N [--threads T]` adds comments, each in its
  own transaction that reads the current count and writes `seq <count+1>`;
  `stress verify` checks that the numbers are exactly 1..N, so any lost update or
  interleaving would show as a duplicate.
- **Damage.** A missing file, a directory, random bytes, a truncated file and a file with
  an overwritten page are each reported with a message and exit status 1;
  `tracker check` runs `integrity_check`, `foreign_key_check` and the tracker's own
  invariants.

## Architecture

```
main.pg      command line: global options, one std.cli spec per command, output (text/JSON)
  |
  +-- issues.pg    projects, issues, labels, comments, delete; every change + history row
  +-- search.pg    Filter -> WHERE clause with bound parameters, ORDER BY whitelist, pages
  +-- report.pg    counts by status/assignee, overdue, lead/cycle time (packages/stats)
  +-- transfer.pg  JSON (@derive(Json) records) and CSV (std.csv) export/import, validation
  +-- bulk.pg      JSON operations -> Op enum -> applied in the caller's transaction
  +-- health.pg    integrity_check, foreign keys, invariant queries
  +-- stress.pg    concurrent writers (processes, or par_map_io threads)
  +-- bench.pg     generated data, timed queries with and without indexes, workload JSON
  |
schema.pg    migrations, version checks
model.pg     Status, priorities, Issue, validation of every user input (no database)
store.pg     open (busy timeout, foreign keys, damage detection), tx[T] with retry,
             typed column access
packages/sqlite (path dependency, grants unsafe + fs), packages/stats
```

Data flow of a write: `main` parses and validates the arguments into model values, then
`write(io, ctx, fn(db) {...})` opens the database, checks the schema version and runs the
closure inside `store.tx`, where `issues`/`transfer`/`bulk` issue parameterized
statements and history rows; any `Err` rolls back.

## Build and test

```
pg build --release src/main.pg -o tracker     # needs libsqlite3-dev
./run_tests.sh [N]                             # N: comments per writer (default 50)
SANITIZE=1 ./run_tests.sh                      # the same with ASan + UBSan
pg test src/main.pg                            # all test blocks of every module
```

`run_tests.sh` (POSIX sh) checks formatting and types, runs the unit tests, builds, and
makes 120 checks end to end: command-line errors, migrations (including an old-format
database upgraded by migration 4, and a newer one refused), the workflow, hostile
strings, every filter and sort, pages, reports, JSON and CSV round trips, malformed
JSON/CSV/bulk input, a non-UTF-8 file, bulk rollback (export before and after a failing
bulk file must be identical), damaged database files, 4 processes plus 4 threads
writing N comments each (final count must be 8N, sequence complete), and an import of
max(20N, 20000) issues killed with `kill -9` while it writes (the database must pass
`check` and export exactly as before; the same import uncut must round-trip exactly).

Results (2026-12-15, this container):

- `./run_tests.sh`: all 120 checks pass; `./run_tests.sh 500` (4,000 concurrent comments,
  20,000-issue interrupted import): all pass, 62 s.
- `SANITIZE=1 SKIP_UNIT=1 ./run_tests.sh 50`: all 119 checks pass (the unit-test check is
  skipped), no sanitizer report in the log.
- valgrind `--leak-check=full` on importing 2,000 issues, on a search, on a report, and on
  3 threads adding 60 comments: no invalid accesses, 0 bytes definitely lost; "possibly
  lost" blocks from PG's runtime allocator and main thread (FINDINGS #7).
- `pg check`, `pg fmt --check` on every file, `pg build --release`: clean.

### Coverage

Two measurements: `pg test --coverage src/main.pg` (65 tests: the tracker's test blocks
plus property tests of the contracts), and `COVERAGE=1 ./run_tests.sh`, which builds the
binary with `pg build --coverage`, runs the 120 end-to-end checks against it and reports
with `pg coverage` (test blocks are not counted there, since a build does not run them):

| module | `pg test --coverage` (test blocks) | `COVERAGE=1 ./run_tests.sh` (built binary, end to end) |
|---|---|---|
| main.pg | 517/566 (91.3%) | 438/485 (90.3%) |
| issues.pg | 276/283 (97.5%) | 188/206 (91.3%) |
| transfer.pg | 296/309 (95.8%) | 201/250 (80.4%) |
| search.pg | 177/177 (100%) | 84/114 (73.7%) |
| report.pg | 121/121 (100%) | 62/86 (72.1%) |
| model.pg | 243/245 (99.2%) | 158/169 (93.5%) |
| schema.pg | 125/128 (97.7%) | 65/68 (95.6%) |
| store.pg | 131/147 (89.1%) | 75/100 (75.0%) |
| bulk.pg | 138/144 (95.8%) | 93/104 (89.4%) |
| bench.pg | 138/148 (93.2%) | 110/121 (90.9%) |
| health.pg | 37/38 (97.4%) | 21/22 (95.5%) |
| stress.pg | 46/48 (95.8%) | 25/27 (92.6%) |
| **tracker total** | **2245/2354 (95.4%)** | **1520/1752 (86.8%)** |

The lines the unit tests do not run are mostly the retry paths taken only under real
lock contention; the end-to-end run reaches those, and misses mostly error paths that
only the unit tests provoke. The unit-test figures were 2257/2354 (95.9%) before
BUGS.md 62: coverage used to count a function's last branch as run whenever the function
returned.

## Performance

`tracker --db F bench --issues 100000 --batch 1000 --reps 20` creates a database,
inserts 100,000 generated issues (with 0-2 labels each and a history row: 300,178
INSERTs) in transactions of 1,000, runs `ANALYZE`, times 10 searches (each at least 20
times and at least 200 ms), drops the 8 indexes of migration 5, times them again.
`bench/bench.py` does the same with Python's `sqlite3`: the same schema (`tracker
migrate`), the same rows from the same generator (both print the same checksum:
`100000,249805,83069,66661,3016919,4824009,100178,30049`), and the same SQL, read from the
JSON that `tracker bench --workload FILE` writes. Python is `/usr/bin/python3` (3.13.18),
whose `sqlite3` uses the same system SQLite 3.45.1 as the PG build (the default
`python3` here bundles SQLite 3.53.1, a different library). Each side ran 5 times,
alternating; `bench/measure.py` gives wall time and peak RSS (`ru_maxrss` from `wait4`).

| | PG (`--release`) | Python 3.13 |
|---|---|---|
| whole run, wall (median of 5) | 12.29 s (11.27-12.50) | 11.67 s (11.26-13.52) |
| insert 100,000 issues (median of 5) | 4,487 ms | 4,447 ms |
| peak RSS | 14.2 MB (14,148-14,220 KiB) | 22.8 MB (22,504-22,900 KiB) |

Query latency, ms per query, median of the 5 runs:

| query | rows | PG indexed | Python indexed | PG no index | Python no index |
|---|---|---|---|---|---|
| get by id | 1 | 0.010 | 0.004 | 0.009 | 0.004 |
| count by status | 1 | 8.870 | 8.423 | 8.500 | 9.286 |
| page: assignee+status by priority | 50 | 2.913 | 2.517 | 10.950 | 11.226 |
| count: label | 1 | 29.200 | 29.522 | 33.500 | 32.256 |
| page: label+status by id | 50 | 0.339 | 0.316 | 0.601 | 0.604 |
| count: text search (LIKE) | 1 | 45.150 | 44.834 | 17.150 | 16.327 |
| page: due range by due | 50 | 0.952 | 0.972 | 8.826 | 8.821 |
| page: created range by created | 50 | 0.067 | 0.071 | 11.000 | 9.313 |
| report: by status | 4 | 38.150 | 40.068 | 30.800 | 28.383 |
| report: overdue (all rows) | 3186 | 9.619 | 12.158 | 15.200 | 15.881 |

Reading the numbers: inserting is SQLite's work and takes the same time in both.
Queries that do real work are equal within the run-to-run spread. The one clear gap is
the microsecond-scale lookup (10 us vs 4 us): the sqlite package prepares every statement
again, while Python caches them (FINDINGS #9; with the cache off Python is slower than
PG). The indexes make the selective page queries 1.8-164x faster; for the text search and the
status report the planner's index choice makes the indexed run slower than a scan (same
in both languages, so it is SQLite's plan, not PG). PG uses about 38% less memory.

Other measurements: exporting 100,000 issues to JSON (54 MB) and importing them into a
new database takes 5.2 s for the import (one run); of the validation pass (1.4 s for the file),
`std.json.parse` takes 311 ms (Python's `json.loads`: 446 ms on the same file).

## Files

- `src/*.pg`: the program (4,317 lines with tests).
- `run_tests.sh`: the integration tests. `bench/bench.py`, `bench/measure.py`: the
  Python benchmark and the wall-time/RSS harness.
- `FINDINGS.md`, `repro/`: what PG got wrong or lacked, with reproducers.
