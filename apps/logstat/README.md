# logstat

A log analyzer for web access logs (combined format plus a latency field), written to
measure PG against Python and Rust on the same job with the same output.

```
logstat FILE.log [--par]
```

It prints the line count, malformed lines, total bytes, status counts, the 10 busiest
paths (numeric segments folded to `:id`, query strings dropped) and IPs, traffic by hour,
and latency percentiles (p50, p90, p99, max; nearest rank). `--par` splits the lines into
16 chunks, computes the statistics of each with `par_map`, and merges them.

## Correctness

`ref/logstat.py` defines the output. `ref/logstat.rs` is the same program in Rust.

```
./run_tests.sh [N]     # generates N lines (2% malformed), compares sequential and --par with Python
../../target/release/pg test src/parse.pg
```

On 20k and on 1M generated lines the PG output (sequential and `--par`), the Rust output
and the Python output are byte-identical.

## Performance

1M lines, 91.5 MB, 4 CPUs, best of several runs; PG and Rust built for release
(`pg build --release`, `rustc -O`).

| Version | Time | Lines of code |
|---|---|---|
| Python 3 (`ref/logstat.py`) | 3180 ms | 65 |
| PG, sequential | 1150 ms | 180 |
| PG, `--par` (4 threads) | 740 ms | 180 |
| Rust, sequential (`ref/logstat.rs`) | 600 ms | 71 |

PG is 2.8x faster than Python and 1.9x slower than Rust on one thread. A profile
(callgrind, 100k lines) puts the time in building strings: `split` on each line
allocates 11 strings (35% of the run), `memcpy` 11%, `pg_str_new` 8%, array pushes 7%;
the Rust version borrows `&str` slices instead.

`--par` gives 1.6x on 4 threads. The work divides evenly (each worker runs about the same
number of instructions), but reading the file and splitting it into lines (about 14% of
the instructions) and merging and sorting the latencies stay on one thread, and the
workers compete for the allocator.

See `../FINDINGS.md` for what this program found in PG.
