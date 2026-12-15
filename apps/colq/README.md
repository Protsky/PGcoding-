# colq: a small columnar query engine in PG

colq converts CSV files into a compressed, checksummed columnar format and runs SQL
queries over them:

```
colq ingest data.csv data.colq           # infer types, encode, write blocks
colq query data.colq "SELECT category, count(*), avg(price) FROM t
                      WHERE qty > 10 GROUP BY category ORDER BY 2 DESC LIMIT 5"
colq explain data.colq "SQL"              # the plan, without running it
colq info data.colq                       # schema, encodings, sizes, null counts
colq verify data.colq                     # read and check every chunk
```

`query` options:

- `--format csv|tsv|table` (default csv);
- `--null TEXT` (the text for NULL, empty by default; `NULL` in table format);
- `--no-header`;
- `--mem-budget SIZE` (sort memory before spilling, default 256M);
- `--tmpdir DIR` (default /tmp);
- `--stats` (blocks read and skipped, groups, sort runs and spilled bytes, peak RSS, on
  stderr).

`ingest` options: `--block-rows N` (default 65536), `--chunk-bytes N` (CSV read size,
default 1 MiB) and `-q`. Every error is one line starting `colq:`, and the exit code is
then 1. Query errors point at the character:

```
colq: query error at line 1, column 8: unknown column `nme` (did you mean `name`?)
  SELECT nme FROM t
         ^
```

## Supported SQL

- `SELECT [DISTINCT] expr [AS name], ... | *`
- `FROM t [alias]` (the file given on the command line) or `FROM 'path.colq' [alias]`
- `[INNER] JOIN 'other.colq' alias ON a.x = b.y [AND ...]`: an equi hash join; extra
  non-equality conditions become a residual filter
- `WHERE`, `GROUP BY expr|alias|ordinal`, `HAVING`
- `ORDER BY expr|alias|ordinal [ASC|DESC] [NULLS FIRST|LAST], ...`
- `LIMIT n [OFFSET m]`
- Expressions:
  - operators `+ - * / %`, `||`, `= <> != < <= > >=`, `AND OR NOT`;
  - `IS [NOT] NULL`, `[NOT] BETWEEN`, `[NOT] IN (list)`, `[NOT] LIKE` (`%`, `_`);
  - `CASE WHEN ... THEN ... ELSE ... END`, `CAST(x AS INT|FLOAT|TEXT|BOOL)`.
- Aggregates:
  - `count(*)`, `count(x)`, `count(DISTINCT x)`, `sum`, `total`, `min`, `max`, `avg`;
  - `stddev`, `variance` (sample).
- Scalar functions: `upper lower length substr trim ltrim rtrim replace instr abs round
  coalesce ifnull nullif`.

Semantics follow SQLite where both define them:

- NULL handling, three-valued logic;
- division by zero gives NULL;
- NULLs sort first in ascending order;
- `substr`, `instr` and `round` behave as in SQLite;
- integer `/` truncates;
- `count(DISTINCT)` ignores NULL.

Unlike SQLite, columns are statically typed, so mixing types is an error found at plan
time ("`+` needs numbers, found Str and Int"), not a silent conversion. Integer overflow
is an error ("integer overflow: 9223372036854775807 + 10 does not fit in 64 bits"), and
`sum` never overflows (see Numerics).

## Building and testing

```
../../target/release/pg build --release src/main.pg -o colq
../../target/release/pg test src/main.pg            # 58 unit tests (all modules)
./run_tests.sh [ROWS]                               # everything below (default 200000 rows)
SANITIZE=1 ./run_tests.sh 20000                     # the same with ASan + UBSan
python3 bench/bench.py [--rows N] [--runs N]        # the benchmark (needs rustc, cc)
```

`run_tests.sh` (POSIX sh; `PG=${PG:-../../target/release/pg}`) runs these steps:

- **Build:** `pg check`, `pg fmt --check` on every source file, `pg build --release`.
- **Unit tests:** `pg test`.
- **CSV edge cases:** quoted fields with commas and quotes, an embedded newline, CRLF,
  a blank line, NULL against the empty string, a UTF-8 BOM, duplicate and empty header
  names, a header-only file, an empty file, a ragged row, an unterminated quote, invalid
  UTF-8, a missing file, a bad option.
- **Known answers:** 21 checks with exact expected output or error, covering:
  - expressions, every aggregate, HAVING, NULL ordering, OFFSET/LIMIT;
  - joins, including a self join;
  - table and TSV formats, `--stats`, `explain`, `info`;
  - the exact sum beyond 64 bits, and overflow errors.
- **Malformed queries and options:** 12 cases; each must exit 1 with the expected message.
- **Damaged files** (`tests/corrupt.py`):
  - every byte of a small file has two bits flipped (898 variants);
  - truncations and appended junk.
  - Each variant must make `colq verify` fail with a `colq:` message, never crash or
    pass.
- **External sort:**
  - with a 64 KiB budget (30,000 rows, several runs), the output must be byte-identical
    to the in-memory sort;
  - with a 4 KiB budget and 256-row blocks, it must force more than 64 runs and an extra
    merge pass.
- **Differential test against SQLite** (`tests/diff.py`): random tables with nulls,
  negative numbers, -0.0, duplicates and odd strings. For each, 80 random queries
  (filters, expressions, functions, group-by with every aggregate, joins, ORDER BY with
  multi-key, NULLS FIRST/LAST, DISTINCT, LIMIT/OFFSET) are run through colq and Python's
  sqlite3, and the rows are compared. Floats are compared to 1e-9 relative; stddev and
  variance are checked against Python's `statistics`. 486 queries run per test pass.
- **Stress** on ROWS generated rows (`tests/gen_data.py`): ingest, `verify`, then 8
  queries compared with SQLite (`tests/stress_check.py`).

Gate results on this machine (4-core Xeon at 2.3 GHz, gcc 13.3, Python 3.13, SQLite
3.53.1, rustc 1.97):

- `pg check`: clean. `pg fmt --check`: all 16 sources. `pg build --release`: OK.
- `pg test src/main.pg`: 58 passed, 0 failed.
- `./run_tests.sh 200000`: "all tests passed".
- `SANITIZE=1 ./run_tests.sh 20000` (ASan + UBSan, leak detection on): "all tests
  passed", no sanitizer output.
- Extra differential runs with seeds 20-70 (about 24,800 queries): no mismatch.
- valgrind (`--leak-check=full`, with `PG_NO_SLAB=1`, on ingest of 20,000 rows, a join
  with group-by, count distinct and ORDER BY on a 64 KiB budget, and an external sort):
  - 0 errors, 0 bytes definitely or indirectly lost;
  - only the 288-byte runtime record described in FINDINGS.md #6.

### Coverage

From `pg test src/main.pg --coverage` (lines run at least once by the unit tests):

| module | coverage | module | coverage |
|---|---|---|---|
| ast | 100.0% | ingest | 100.0% |
| bytes | 98.2% | lexer | 97.8% |
| csvin | 97.1% | agg | 97.0% |
| sort | 96.3% | colfile | 96.1% |
| types | 96.1% | parser | 96.0% |
| exec | 94.4% | output | 94.4% |
| plan | 88.2% | eval | 85.7% |
| fileio | 80.8% | main | 58.1% |
| **total** | **92.1% (3777/4101)** | | |

`main.pg` is the command-line layer (argument parsing, printing). It is exercised by
`run_tests.sh` rather than by unit tests. The lines not run in `fileio` are C error
returns (failed seek or close).

## Architecture

16 modules, 6744 lines of PG, plus an 80-line C file for file I/O (see FINDINGS.md #1).

```
             CSV ──► csvin ──► ingest ──► colfile.Writer ──► .colq file
                   (streaming   (pass 1: infer types,      (blocks of column chunks,
                    RFC 4180)    pass 2: convert + encode)   footer with stats + CRCs)

 SQL ──► lexer ──► parser ──► ast ──► plan ──► exec ──────────────────► output
        (tokens,  (recursive   (Query)  (bind     │ scan: colfile.Table    (csv/tsv/
         located   descent)             names,    │   skip blocks (min/max)  table,
         errors)                        types,    │   read needed chunks     OFFSET/
                                        pushdown) │ filter: eval            LIMIT)
                                                  │ join: hash build/probe
                                                  │ aggregate: agg
                                                  │ sort: sort (external)
```

| module | role |
|---|---|
| `types` | `Ty`, `Val`, typed column vectors `Col` (ints/floats/strings + null mask), `Batch` |
| `bytes` | binary writer/reader: little-endian ints, varints, zigzag, floats, strings; the reader never panics on bad input |
| `fileio` | file handles, positional reads, temp files, float bits, peak RSS (over `native/fileio.c`) |
| `csvin` | streaming CSV reader: 1 MiB windows cut at the last newline, quotes across windows, line numbers in errors |
| `ingest` | two-pass conversion (types, then encoding), one block of rows in memory at a time |
| `colfile` | the file format: chunk encoders/decoders, writer, reader with CRC and structural checks |
| `lexer`, `parser`, `ast` | SQL text to an AST, with error positions |
| `plan` | binds names and types, checks GROUP BY rules, splits WHERE into conjuncts and pushes each to the table it uses, extracts join keys, resolves ORDER BY by alias, ordinal or hidden column; `explain` |
| `eval` | vectorized expression evaluation over a `Batch` (one loop per operator per block) |
| `agg` | hash aggregation: group ids from typed key maps, accumulators per aggregate |
| `sort` | multi-key sort, external merge sort with spilled runs and a heap merge |
| `exec` | the pipeline driver, block skipping, the hash join, `verify` and `info` |
| `output` | CSV (RFC 4180 quoting), TSV, aligned tables |
| `main` | command line (std.cli) |

### Why a block-at-a-time vectorized executor

The file is columnar, so a block is naturally decoded into one typed array per needed
column. The executor passes `Batch`es of up to one block (65,536 rows) between stages,
and `eval` runs each operator as a tight loop over whole columns. Type dispatch happens
once per operator per block, not once per row.

A row-at-a-time iterator (Volcano) would rebuild rows from columns only to take them
apart again, and would pay interpretation overhead per row. Full materialization
would break the memory bounds.

This design also suits PG: arrays are values with copy-on-write, so a stage can filter
or gather a batch without aliasing concerns. Memory is bounded by:

- a block;
- the hash tables (join build side, groups);
- the sort budget.

A query without ORDER BY or aggregation stops reading as soon as LIMIT is satisfied.

The planner does three things beyond binding:

- **Pushdown:** WHERE is split into conjuncts. A conjunct on one table filters that
  table's blocks before the join; one that needs both tables runs after the probe.
- **Block skipping:** a conjunct of the form `col op literal` (also BETWEEN, IN and
  IS NULL) is checked against each chunk's min/max and null count. A block that cannot
  match is not read at all.
- **Projection pruning:** only the columns a query uses are read.

The join reads the right-hand table whole (after its filters), builds a hash table on
the key columns, then probes it block by block with the left table. Joins are inner
only, and the right-hand side must fit in memory.

### File format

```
"COLQ" 01 00 00 00 | u32 len, header, u32 crc32 | chunks ... | footer | i64 footer offset, u32 crc32(footer), "CQND"
```

- **Header:** block_rows, then the column names and types.
- **Chunk:** encoding, rows, null count, a validity bitmap when there are nulls, then
  the non-null values.
- **Encodings:**
  - ints: zigzag varints, plain or as deltas from the previous value (the writer keeps
    the smaller);
  - floats: raw IEEE doubles;
  - strings: length-prefixed, or a dictionary plus varint codes when a chunk has at most
    max(1, n/2) distinct values (up to 65,536);
  - booleans: bits;
  - a column that is entirely NULL: no payload.
- **Footer:** per block, the row count. Per chunk:
  - offset, length, encoding and null count;
  - min and max (strings only up to 128 bytes; floats only without NaN);
  - a CRC-32 of the chunk.

The reader checks the header and footer CRCs, the magic numbers, every offset and length
against the file size, each chunk's CRC, and the decoded row and null counts. `verify`
also checks that each recorded min/max bounds its values. On the 2M-row benchmark
table the file is 63.7 MB, against 153 MB of CSV and a 136.9 MB SQLite database.

### Numerics

- **Integer sums:** `sum` over Int adds with `checked_add`. On the first overflow, that
  group switches to `std.bigint`, so the result is exact; it is an error only if the
  final sum does not fit in 64 bits, and the message gives the exact value (tested
  with sums past 2^64).
- **Float sums:** Neumaier (improved Kahan) compensation is used for `sum` and `total`
  of floats and for `avg`.
- **Spread:** `stddev` and `variance` use Welford's online algorithm (sample, n-1).
- **Formatting:** floats print as the shortest decimal that reads back to the same
  double (`Float.to_str`); integral floats keep `.0`. NaN and -0.0 are ordered totally
  in sorts and grouping (-0.0 and 0.0 form one group).

### External sort

The sorter buffers projected rows until their estimated size passes `--mem-budget`. It
then sorts the buffer (a stable sort of row indices with a precomputed per-key
comparator) and spills it as a run of 64 KiB row-major pages to an unlinked temporary
file. At the end, runs are merged with a binary heap. With more than 64 runs, groups of
64 are first merged into longer runs (extra passes). The merge keeps one page per run in
memory.

## Performance

Measured with `python3 bench/bench.py --rows 2000000 --runs 5` on the machine above.

- **Data:** 2,000,000 rows, 153.0 MB of CSV, 10 columns: Int ×4, Str ×3, Float ×2,
  Bool. It includes quoted notes, embedded newlines, CRLF lines and NULLs. A users table
  has 89,976 rows.
- **Method:** each command runs 5 times in a fresh process. The tables show the median
  and the min-max spread. Peak RSS is `ru_maxrss` from `wait4`, through a small C runner
  (`bench/measure.c`); a Python parent would add its own RSS to the child's, because
  Linux carries the high-water mark across exec.
- **Correctness:** every result was checked: colq and Rust byte for byte, colq against
  SQLite and plain Python as rows with floats to 1e-9.
- **Baselines:**
  - **Rust:** `bench/rust/src/main.rs` re-implements the group-by, filter and sort
    pipelines with std only and the same algorithms. It reads the same `.colq` files with
    CRC checks, uses the same hash-aggregation layout and Neumaier sums, the same sort
    with the same memory estimate, page spilling and heap merge, and the same output
    format. It is built with `rustc -O`.
  - **sqlite3:** queries a database loaded beforehand, without indexes.
  - **Plain Python:** has no storage format, so every operation includes parsing the CSV
    with the `csv` module. The "parse" row shows that cost alone.

| operation | colq | Rust (same algorithm) | Python sqlite3 | plain Python |
|---|---|---|---|---|
| ingest / load (153 MB CSV) | 6.43 s (5.15-8.46), 41 MiB | — | 4.74 s (4.51-5.08), 16 MiB | parse only: 2.29 s, 13 MiB |
| scan+filter `price > 450 AND qty < 10` (18,639 rows out) | 0.214 s, 6.4 MiB | 0.126 s, 4.6 MiB | 0.144 s, 15 MiB | 1.78 s, 13 MiB |
| filter with block skipping, ts range (30 of 31 blocks skipped) | 0.011 s, 5.5 MiB | — | 0.114 s, 16 MiB | — |
| group-by user_id, 100,000 groups: count, sum, avg | 0.358 s, 28 MiB | 0.219 s, 14 MiB | 1.09 s, 18 MiB | 4.08 s, 129 MiB |
| join with users (89,976-row build side) + group-by region | 0.279 s, 14 MiB | — | 1.19 s, 21 MiB | 2.24 s, 27 MiB |
| sort 2M rows by `category, score DESC`, budget 32 MiB: 4 runs, 40 MB spilled | 2.42 s, 63 MiB | 2.49 s, 100 MiB | 4.02 s, 18 MiB | 8.27 s, 520 MiB |

Observations:

- **Ingest** runs at 23.8 MB/s (311K rows/s). It is the slowest part: slower than
  loading SQLite through Python's C csv module, and 2.8x the cost of a csv-module parse.
  - Profiling (`pg run --profile`): 44% of ingest is the CSV scanner, which runs twice
    (two passes), and most of that is materializing one `Str` per field. Slicing and
    dropping a field costs about 7 ns, while keeping it in a column array costs about
    45 ns.
  - A pass 1 that classifies fields in place, without making strings, would remove most
    of a pass. That is the obvious next optimization.
  - colq's run-to-run variance is large (5.2-8.5 s), while Python's is not. The user CPU
    time itself varies, so this is not I/O. The cause is not established.
- **Queries:** colq is 1.6-1.7x slower than the Rust version on filter and group-by,
  and on par with it on the external sort.
  - In the group-by, 22% of the time is float formatting of the averages: PG's
    `Float.to_str` costs about 1 µs per value (FINDINGS.md #8).
  - CRC-32 is 12-31% of query time, the same in Rust; std's table-driven CRC runs at
    the same speed as Rust's identical loop (about 470 MB/s).
- **Against SQLite** (a row store without indexes): colq is 3-4x faster on aggregation
  and joins, and 10x faster with block skipping. On the plain filter, SQLite is faster
  (0.144 s against 0.214 s): colq decodes and checksums three whole columns.
- **Memory:**
  - The sort budget bounds the buffered rows, not the process: decoded blocks, the
    index array, and output and page buffers come on top, which gives 63 MiB of peak RSS
    at a 32 MiB budget.
  - With the default 256M budget, the same 2M-row sort runs in memory: 2.6 s, 110 MiB
    peak RSS (one run).
  - The plain-Python sort needs 520 MiB.

## Limitations

- **Typing:** columns are statically typed. A column with one non-numeric value is a
  string column, and comparing it with a number is a plan-time error.
- **Errors in branches:** CASE, COALESCE, AND and OR evaluate all their operands over
  the whole block (vectorized). An integer overflow in a branch that no row takes is
  still an error, where SQLite would not evaluate it.
- **Literals only:** `IN` takes a list of literals, the `LIKE` pattern must be a literal,
  and there are no subqueries.
- **Joins:** one inner equi-join per query; the build side (right table) must fit in
  memory.
- **Ingest:** reads the CSV twice (to infer types first). Input must be UTF-8 with a
  header line, and an unquoted empty field is NULL.
- **Statistics:** strings longer than 128 bytes get no min/max, so blocks are not
  skipped on them.
- **Size:** at 6744 lines, colq is above the typical 1500-4000 line range. The planner
  (903 lines) and the file format with its validation (783 lines) are the largest
  modules.

See FINDINGS.md for the PG problems met on the way (8 findings, with repros in
`repro/`).
