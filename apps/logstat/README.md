# logstat

A log analyzer for web access logs (combined format plus a latency field), written to
measure PG against Python and Rust on the same job with the same output.

```
logstat FILE.log [--par]
```

It prints the line count, malformed lines, total bytes, status counts, the 10 busiest
paths (numeric segments folded to `:id`, query strings dropped) and IPs, traffic by hour,
and latency percentiles (p50, p90, p99, max; nearest rank). `--par` cuts the text into
16 pieces at line ends, and each `par_map` task splits and parses its own piece; the
results are merged.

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
| PG, sequential | 816 ms | 192 |
| PG, `--par` (4 threads) | 302 ms | 192 |
| Rust, sequential (`ref/logstat.rs`) | 455 ms | 71 |

(First measured at 1150 / 1006 ms for PG sequential / `--par`, before the runtime fixes
listed in `../FINDINGS.md` §8 and §9; best of 9 runs on a quieter machine.)

PG is 3.9x faster than Python and 1.8x slower than Rust on one thread; with `--par` it is
2.7x faster than its own sequential run and 1.5x faster than sequential Rust. What is
left on one thread is the per-field string allocation of `split` (see FINDINGS §8).

The first `--par` split all lines on the main thread and handed slices of that array to
the tasks: only 1.6x, because the split (a fifth of the run) stayed sequential and every
line string was shared between threads. Cutting the text by byte offsets and letting
each task split its own piece, plus a typed sort for `[Float]` (the latencies), gives
2.7x.

See `../FINDINGS.md` for what this program found in PG.
