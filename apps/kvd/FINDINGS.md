# Findings: PG problems met while building kvd

Measured on a shared 4-core Linux VM (other jobs running), with the `target/release/pg`
of 2026-12-15. The compiler was rebuilt several times during the work; findings 1, 2, 3,
7 and 12 and part of 9 are fixed in the current build (each repro was re-run against it),
and kvd was changed to use the new APIs.

| # | kind | severity | summary | repro |
|---|---|---|---|---|
| 1 | runtime bug | high | FIXED: `Str` from `read_file`/`TcpConn.read` could hold invalid UTF-8; `slice` then panicked and `chars()` miscounted | repro/01_str_slice_binary.pg |
| 2 | std bug | critical | FIXED: a `std.http` server crashed on any request body starting with a byte 0x80-0xBF (remote DoS) | repro/02_std_http_binary_body_crash.pg |
| 3 | missing API | high | FIXED: no byte-level TCP I/O and no way to turn received bytes into data without a file round trip | repro/01_str_slice_binary.pg |
| 4 | missing API | high | no shared mutable state between tasks, no poll/select, no dynamic spawn: one connection per task is impossible for a server with shared state; `race` per event is the only multiplexer | repro/04_race_as_poll_cost.pg |
| 5 | performance | high | every task costs mmap+mprotect+munmap of a 1 MiB stack plus rt_sigprocmask per switch (~6 us); with finding 4 each event costs O(open connections) | repro/04_race_as_poll_cost.pg |
| 6 | docs | medium | `race` always picks the first-listed ready task; raced repeatedly, a busy connection starves the others; order is undocumented | repro/05_race_unfair.pg |
| 7 | compiler bug | critical | FIXED: a constant array used several times in a function is expanded inline at every use; a 2048-entry table used 8 times makes `pg build --release` run for minutes | repro/03_const_table_compile_time.pg |
| 8 | performance | low | FIXED: `std.hash.crc32` is ~3x slower than slice-by-8 written in PG and ~6x slower than zlib | repro/06_crc32_slow.pg |
| 9 | missing API | medium | `Fs` can append only `Str` (no `append_bytes`, no file handles); binary log records must be Base64 (rename/fsync/mkdir were added during this work) | repro/10_no_append_bytes.pg |
| 10 | missing API | medium | FIXED: no signal handling: no graceful shutdown on SIGTERM/SIGINT | repro/11_no_signals.pg |
| 11 | missing API (**FIXED**) | low | `tcp_listen` binds 0.0.0.0 with backlog 64; no bind address, socket options or peer address | repro/12_tcp_listen_options.pg |
| 12 | missing API | medium | FIXED: `Clock` had millisecond resolution only; `now_ns` was added during this work | (fixed; no repro kept) |
| 13 | missing API | low | `Map` has no range / lower-bound lookup and `iter()` collects all entries: prefix listing is O(n) without walking internal `MapTree` nodes | repro/13_map_no_range.pg |
| 14 | tooling bug | low | `pg fmt --check` and `pg check` accept exactly one file (extra files are "unknown option") | repro/14_fmt_one_file.pg |
| 15 | missing API | high | no partial or non-blocking write; a cancelled `write_bytes` does not say how much was sent, so one client that stops reading stalls a single-loop server for the whole write timeout | repro/07_no_partial_write.pg |
| 16 | diagnostics | low | FIXED: `io.exit` leaves live values unreleased; `--sanitize` builds then report them as *direct* leaks | repro/08_exit_leak_report.pg |
| 17 | tooling bug | low | Map/Set node slabs are never freed; valgrind reports them as "possibly lost" errors, so valgrind cannot be a clean gate | repro/09_valgrind_node_pool.pg |

## 1. `Str` could hold invalid UTF-8 (runtime bug, high; fixed in the compiler)

`Fs.read_file` and `TcpConn.read` returned the raw bytes as a `Str`, although the spec
says every `Str` is valid UTF-8. Slicing such a string at a continuation byte panicked,
and `chars()` miscounted. Any code that cut a received buffer at a protocol offset (an
HTTP body after the head) crashed on binary data.

Root cause (guess): the runtime built `PgStr` from `recv`/`read` buffers without
validation, while `slice` checked character boundaries.

Workaround used at the time: a byte table built from a file round trip and a
split-based cut. Fixed upstream during this work: `read_file` returns `Err` for
non-UTF-8, `TcpConn.read` replaces invalid bytes with U+FFFD and never splits a
character, and `read_bytes`/`write_bytes` exist. kvd now does all protocol work on
`[UInt8]` and converts only header lines with `.utf8()`.

## 2. `std.http` server crash on binary bodies (std bug, critical; fixed in the compiler)

`std.http`'s request parser sliced the received text at the end of the head; a body
starting with 0x80-0xBF made that slice panic and took the whole server down. Any
client could stop a std.http server with one request. Root cause: finding 1. Fixed
upstream: the server reads bytes and answers 415 to a non-UTF-8 body (the repro now
prints `HTTP/1.1 415 Unsupported Media Type`). kvd never used std.http (it needs binary
values, keep-alive and incremental parsing), so no workaround was needed in kvd.

## 3. No byte-level TCP I/O (missing API, high; fixed in the compiler)

There was no way to send or receive bytes that are not UTF-8 over TCP, so binary values
(the spec's `application/octet-stream`) could not be served correctly. Fixed upstream with
`TcpConn.read_bytes(max)` and `TcpConn.write_bytes(bs)`, which kvd and kvload use.

## 4. No shared state between tasks, no poll, no dynamic spawn (missing API, high)

Tasks get copies of what they capture, `concurrently` takes a fixed list, and there is
no readiness API. A server whose connections share one store therefore cannot run one
task per connection. The only multiplexer is `race` over one reading task per open
connection (plus an accept task and a timer task), rebuilt for every event.

Root cause: the concurrency model is structured and value-based by design; there is no
channel, mutex or `select` to fill the gap.

Consequences in kvd: everything happens on one loop; a compaction (rewriting the log)
or a large write blocks all clients for its duration (visible as the p99 of the 1 MB
benchmark); the event cost grows with the number of connections (finding 5).

## 5. Per-task cost makes `race` O(connections) per event (performance, high)

Each task gets a fresh 1 MiB stack (mmap + mprotect + munmap) and, with glibc's
`swapcontext`, several `rt_sigprocmask` calls per switch. strace of the repro with 64
connections and 2000 rounds: 651,884 rt_sigprocmask, 128,005 munmap, 128,078 mprotect,
128,012 mmap for 4,000 send/recv. Rounds cost 12 us with 1 connection, 55 us with 8, 426
us with 64 on the current compiler (an earlier run: 11 / 58 / 432 / 1988 us for 1 / 8 /
64 / 256).
Building with `-DPG_ASM_CTX` removed the sigprocmask calls (~12% faster), the stack
mapping remains.

Guess: a stack pool (reuse instead of munmap) and an assembly context switch by default
would remove most of it. kvd's throughput (about 11k req/s with 8 connections against
50k for a thread-per-connection Rust server) is bounded by this.

## 6. `race` is unfair and its order is undocumented (docs, medium)

A task whose socket is already readable finishes before later tasks even start, so the
first listed ready task always wins: in the repro, `wins: a=2000 b=0`. With `race` as the
multiplexer, a busy connection starves the others; before the fix, 4 kvload connections
saw requests wait up to 376 ms while p99 was 1 ms. Workaround: kvd orders the
connections least-recently-served first (`turn`); the maximum dropped to ~10 ms. The
docs should state the order or `race` should rotate.

## 7. Constant arrays expanded at every use (compiler bug, critical; fixed in the compiler)

A `const T: [Int] = [...]` of 2048 entries used 8 times in one function is emitted as 8
inline copies of 2048 `pg_arr_push` calls behind a lazy-init check: the C is 2.9 MB for a
290-line program, and `gcc -O3` ran for more than 5 minutes of CPU before it was stopped
(`timeout 100`); a single use builds in 1.3 s. A release build that never finishes is a
hang from the user's point of view.

Root cause (guess): const references are lowered by inlining the initializer instead of
referring to one static (or one lazily built global).

Workaround: `let t = T` once per function, then index `t` (src/crc.pg; kept, harmless).
Fixed upstream during this work (CHANGELOG: "A constant array literal is built by one
function per distinct literal ... now 180 KB and 0.25 s"); the repro now builds in under
a second.

## 8. `std.hash.crc32` is slow (performance, low)

One byte per step through a bounds-checked table, and `crc32(s: Str)` copies the string
into a `[UInt8]` first. Per 16 MB: std 36 ms, slice-by-8 in PG 12 ms on the current
compiler (a loaded run: 84-95 / 18-25 ms), zlib 5.6 ms. Before the change, the CRC was 79% of a 16 MB PUT
in `pg run --profile`. Workaround: src/crc.pg (slice-by-8, table generated by a Python
one-liner, checked against `std.hash.crc32_bytes` in its test).

Fixed upstream (BUGS.md 57): `std.hash` uses slice-by-8 itself, `crc32(s)` reads the
string in place, and `crc32_update_range(crc, data, from, to)` hashes part of an array
without copying it. Per 16 MB: `crc32` 11-12 ms (was 36), the same as the PG slice-by-8;
zlib 5-7 ms in the same session. The verifier removes every bounds check of the loop.
kvd's `src/crc.pg` is gone; the log uses `hash.crc32_update`.

## 9. `Fs` appends only text; no file handles (missing API, medium)

`append_file(p, s: Str)` is the only way to append, and there are no file handles.
kvd's log stores values that are not UTF-8 in Base64, a third larger on disk plus the
encoding time; every append opens and closes the file. When this work started `Fs` also
had no rename, fsync, mkdir or stat, so the log was designed around generations (write
g+1, then remove g) instead of rename. Those were added during the work (CHANGELOG:
"Fs: create_dir, ..., rename, stat, ..., sync, truncate"); kvd now fsyncs each new
generation and its directory, offers `--sync` (fsync after every write), and the tests
create directories with `create_dir_all` instead of running `mkdir`.

Fixed upstream: `File` handles (`fs.open`, `create`, `append_to`, `open_rw`; `read`,
`read_at`, `write`, `write_at`, `seek`, `size`, `sync`, `truncate`, `close`). kvd keeps
the current generation open and writes records as bytes with raw values (`enc` `r`; old
`t`/`b` records are still read): small PUTs went from 34.8k to 40.1k req/s, the 1 MiB mix
from 437 to 527. Writing these tests found a bug in `Fs.read_range` (BUGS.md 43).

## 10. No signal handling (missing API, medium)

There is no way to observe SIGTERM or SIGINT, so a server cannot finish its requests and
close its files on `kill` or Ctrl-C; it dies (exit status 143 in the repro). kvd offers
`POST /admin/shutdown` for graceful shutdown and relies on log recovery for kills.

Fixed upstream (BUGS.md 55): `io.watch_stop()` turns the first SIGINT or SIGTERM into a
flag (`io.stop_requested()`) that also makes every `net.poll` return at once; a second
signal ends the program. kvd calls it before serving and races a stop watcher
(`net.poll([], [], [], -1)`) with its accepts and reads, so `kill` behaves like
`POST /admin/shutdown`: no new connections, requests in flight finish, the log is
closed, exit status 0 (`test_signals`). The work also fixed stdout to a pipe being
flushed only at exit (BUGS.md 56) and the runtime delivering signals to a thread that
only waits.

## 11. `tcp_listen` has no options (missing API, low)

`tcp_listen(port)` always binds 0.0.0.0 with a backlog of 64 (runtime: `INADDR_ANY`,
`listen(fd, 64)`). There is no bind address (a local service is reachable from the
network), no TCP_NODELAY or buffer sizes, and no peer address for logs or per-client
limits. kvd listens on all interfaces; the README says so.

Fixed upstream (in part): `net.tcp_listen_on(host, port)` (IPv4 or IPv6, backlog 128)
and `TcpConn.peer()`; kvd now listens on 127.0.0.1 unless `--host` says otherwise. Then
`TcpConn.set_nodelay` and buffer sizes (`set_recv_buffer`, `set_send_buffer` and their
getters; `tests/run/tcp_options.pg`). kvd turns Nagle off on each connection. A/B on the
same machine, same session (bench.py, median of 3 runs; the machine was noisy, Rust's own
small GET varied 50-63k): 1 MiB mix 359 -> 425 req/s, p99 64 -> 41 ms; small GET
26.2k -> 30.3k and small PUT 25.3k -> 27.7k, within the run-to-run noise. The IPv6 path could not be run here (the
container's kernel has no IPv6: `Address family not supported`).

## 12. Millisecond clock only (missing API, medium; fixed in the compiler)

`Clock` offered only `now_ms`, so kvload's latency percentiles were whole milliseconds
(p50 "1 ms" for requests that take 100-700 us). `Clock.now_ns` was added during this work
and kvload now reports microseconds.

## 13. `Map` has no range lookup (missing API, low)

`Map` is an ordered tree, but there is no `range_from`/`lower_bound`, and `iter()` first
collects every entry. A prefix listing with a limit would cost O(map size). Workaround:
src/store.pg walks the `MapTree` nodes (`MapLeaf`/`MapBranch`) directly, which works
only because those internals are public.

Fixed upstream: `Map.first last floor ceil range iter_from`, and `iter()` is lazy;
`Store.list` now loops over `iter_from(from)` and stops at the first key past the prefix.

## 14. `pg fmt` / `pg check` take one file (tooling bug, low)

`pg fmt --check a.pg b.pg` fails with "unknown option `b.pg`" and prints the whole usage
text; a directory is "Is a directory". run_tests.sh loops over the files.

Fixed upstream: `pg fmt --check src` and `pg check a.pg b.pg` work (e2e
`fmt_check_several_files`).

## 15. No partial write (missing API, high)

`write_bytes` sends everything or fails; cancelled by `race`/`with_timeout` it returns
`Err("cancelled")` without the number of bytes already sent (runtime: `pg_tcp_send`
discards `off`). There is no non-blocking or partial write either. A single-loop server
therefore cannot interleave a large response to a slow reader with other work: it must
block in the write until it completes or times out. In kvd one client that stops
reading stalls every other client for up to `--write-timeout-ms` (default 10 s; the
integration test measures ~840 ms with a 1 s timeout). Pipelined output is flushed every
1 MiB so memory stays bounded.

Guess at a fix: `write_some(bs) -> Result[Int, Str]` (send what fits, never block), or
report the count in the cancelled error.

## 16. `io.exit` and leak reports (diagnostics, low)

`io.exit` ends the process without releasing live values; in a `--sanitize` build
LeakSanitizer reports such a value (here the error string bound by `if let Err(e)`) as a
*direct* leak, the kind that normally means a real bug. This appeared in kvd's sanitizer
run on the "damaged log" error path. Workaround: `main` calls a function that returns the
exit status, so nothing is live when `io.exit` runs; the sanitizer run is then clean.

Fixed upstream (BUGS.md 58): `io.exit` releases what the exiting function owns before
`exit`, as a `return` would; the repro and an e2e case (`sanitize_flag`: an exit after
`if let Err(e)`, from a callee, in a loop, inside an expression) report no leak. An exit
from inside a task still reports the values outside the task (the leak checker does not
scan the stack the task was started from).

## 17. valgrind reports node slabs as lost (tooling bug, low)

The runtime keeps Map/Set nodes in 64 KiB slabs that are never freed, and at exit only
interior pointers reach them, so `valgrind --leak-check=full` reports each slab as
"possibly lost" and counts it as an error. kvd under valgrind: 0 bytes definitely or
indirectly lost, 0 invalid reads or writes, but 147,744 bytes "possibly lost" (two node
slabs, the lazily built 16 KiB constant CRC table and the entry thread's TLS), so
`--error-exitcode` fails. A suppression file or freeing the slabs at exit would fix it.
