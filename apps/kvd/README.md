# kvd: an HTTP/1.1 key-value server in PG, and kvload

`kvd` stores binary values under string keys and serves them over HTTP/1.1 with
keep-alive and pipelining. Every write goes to an append-only log that is compacted in
the background and recovered after a crash, including a torn last record. `kvload` is a
load generator that drives kvd over N concurrent connections, reports throughput and
latency percentiles, and in `--check` mode verifies every response against a local model
of the store.

Everything is PG (about 4,250 lines in `src/`, of which ~260 are a generated CRC table);
the tests drivers and baselines are Python, Rust and sh. Problems found in PG along the
way are in [FINDINGS.md](FINDINGS.md), with repros in `repro/`.

## Build and run

```sh
PG=../../target/release/pg
$PG build --release src/main.pg -o kvd
$PG build --release src/kvload.pg -o kvload
mkdir -p data && ./kvd --dir data --port 8080
./kvload --port 8080 -c 8 -n 100000 --mix 80:15:5 --size-min 16 --size-max 4096
./kvload --port 8080 -c 8 -n 20000 --check --binary     # correctness mode
```

`kvd --help` lists the options: `--dir` (must exist), `--port` (0 = any free port),
`--host` (127.0.0.1: this machine only; `0.0.0.0` or `::` for every interface),
`--port-file F` (written once listening), `--max-body` (64 MiB), `--max-header-bytes`
(16 KiB), `--max-headers` (100), `--max-conns` (256), `--idle-timeout-ms` (30 s),
`--header-timeout-ms` (10 s), `--body-timeout-ms` (10 s, longest gap while a body
arrives), `--write-timeout-ms` (10 s), `--compact-min-bytes` (16 MiB), `--sync` (fsync
after every write), `--repair`, `--verbose`. Exit status 2 for usage errors, 1 if it
cannot start (bad log, port in use).

kvload exits 0 if every request succeeded (and, with `--check`, matched the model), 1 if
requests failed or a check failed, 2 if the server could not be reached at all.

## API

| request | answer |
|---|---|
| `PUT /kv/{key}` body = value | 201 new / 200 replaced, `ETag: "<version>"`; `X-TTL: <seconds>` sets an expiry; `If-Match` / `If-None-Match` (incl. `*`) give 412 when they fail |
| `GET /kv/{key}`, `HEAD /kv/{key}` | 200 `application/octet-stream` with `ETag` (and `X-Expires-At` if it expires), 404; `If-None-Match` gives 304 |
| `DELETE /kv/{key}` | 204, 404; `If-Match` honoured |
| `GET /kv?prefix=p&after=k&limit=n` | JSON `{"keys":[{"key","size","etag"}...],"count","truncated","next_after"}` in key order, at most `limit` (default 100, max 10000) |
| `POST /batch` | JSON array of `{"op":"put","key","value"|"value_b64","ttl","if_match","if_none_match"}`, `{"op":"delete",...}`, `{"op":"check",...}`; all applied or none (412 with the failing `index`), logged as one record |
| `GET /health`, `GET /stats` | status; counters (requests by status, connections, timeouts, bytes, log generation and size, recovery result, open fds) |
| `POST /admin/shutdown`, `POST /admin/compact` | graceful shutdown (requests in flight finish, then exit 0; SIGTERM and Ctrl-C do the same, a second signal kills); compaction now |

Keys are percent-decoded from the path, must be non-empty valid UTF-8 and at most 1024
bytes. Values are arbitrary bytes, up to `--max-body` (tested with 16 MiB).
Protocol errors are answered and the connection closed: 400 (malformed request line or
header, bare LF, missing Host, CL+TE, conflicting or negative Content-Length, bad chunk,
non-UTF-8 head), 413 (body or Content-Length over the limit, refused before it is sent),
414 (URI over 8 KiB), 431 (head over 16 KiB or more than 100 headers), 417, 501, 505, and
408 when a head or body stops arriving.

## Tests

```sh
./run_tests.sh            # about 30 s; ./run_tests.sh 500 for a quicker stress size
```

`run_tests.sh` (POSIX sh) runs `pg check` and `pg fmt --check` on every source file, the
unit tests of every module, builds both programs with `--release`, checks command-line
error exits, then runs `tests/integration.py`, which starts kvd on free ports in a temp
directory and talks to it over raw sockets (103 checks):

* CRUD, binary values (all 256 byte values, keys with escapes), 16 MiB values round
  trip, HEAD, ETag/If-Match/If-None-Match, 304, TTL expiry, listing with paging, batches
  (atomic failure, Base64 values, malformed JSON and non-UTF-8 bodies);
* Expect: 100-continue, chunked uploads, 200 pipelined requests in one write, a request
  sent one byte at a time;
* 21 malformed requests (TLS bytes, bare LF, HTTP/2.0, invalid UTF-8 and NUL in headers,
  negative / overflowing / conflicting Content-Length, CL+TE, bad chunks, 9000-byte URI,
  20 KB header, 150 headers, 200 MB Content-Length, unknown Expect) each answered with
  the right status and a close, then 200 random byte strings; the server stays up;
* slowloris (50 connections dribbling a head) get 408 at the header timeout while other
  clients are served; a stalled body gets 408; idle keep-alive connections are closed;
  a client that never reads its responses delays others by at most the write timeout;
* 50 clients that reset mid-upload; STRESS*5 (10,000) connections opened and closed with
  the open fds of the server checked in `/proc/PID/fd` before and after;
* RSS sampled every 250 ms during a 6 s kvload run (must not grow);
* kvload `--check` with binary values (STRESS*10 requests) and with 70 KB values;
  kvload against a closed port (exit 2), against a server killed mid-run (exit 1, no
  hang), against a listener that resets every connection (errors counted, exit 1);
* kill -9 then restart (values, deletes and batches survive); a torn last record
  (truncated log) is dropped and reported; a damaged record in the middle stops the
  start unless `--repair`, which keeps the records before it;
* compaction under a small `--compact-min-bytes`, old generations removed, data intact
  after a restart; graceful shutdown with an idle connection open and a request in
  flight (which completes and is persisted).

Unit tests (42 `test` blocks over 8 modules; `pg test src/X.pg` runs a module's tests and those of the modules it imports): the parser
split at every byte, pipelining, adversarial heads, a 3000-round mutation fuzz of
requests, response parsing, chunked bodies; store versions/expiry/listing; log records
round trip, every truncation of a record is "torn", damage in the middle refused, batch
atomicity, recovery from unfinished compactions; the HTTP handlers; the event loop over
real sockets (pipelining, split requests, 100-continue, malformed input, header
timeout, client close, graceful shutdown); the client against refused ports, silent
servers, garbage and early close; kvload's options and a checked run against an
in-process kvd.

### Coverage

`pg test --coverage src/kvload.pg` (runs the tests of every module it imports):

| module | lines run |
|---|---|
| bytes.pg | 56/56 (100%) |
| client.pg | 65/65 (100%) |
| store.pg | 136/136 (100%) |
| wal.pg | 363/377 (96.3%) |
| proto.pg | 625/653 (95.7%) |
| server.pg | 601/649 (92.6%) |
| kvload.pg | 246/278 (88.5%) |
| total | 2113/2235 (94.5%) |

`main.pg` (argument handling) has no unit tests (0/66); the integration tests run it.
Uncovered lines are mostly error branches for failing file system calls and the
`--verbose` / accept-error paths.

### Memory safety

* `pg build --sanitize` (ASan + UBSan) builds of kvd and kvload ran the whole integration
  suite (stress 2000): 103 checks passed, no sanitizer report in any server's stderr.
  The first run reported one "direct leak" on the damaged-log error path, caused by
  `io.exit` with a live string (FINDINGS.md 16); `main` was restructured and the report
  is gone.
* `valgrind --leak-check=full` on kvd serving a 3000-request kvload `--check` run with
  binary values, a 300 KB value, a malformed request, a listing, a batch, a compaction
  and a graceful shutdown: 0 invalid reads/writes, 0 bytes definitely or indirectly
  lost; 147,744 bytes "possibly lost" in 4 blocks, all process-lifetime runtime
  allocations (two Map node slabs, the 16 KiB constant CRC table, the entry thread's
  TLS; FINDINGS.md 17).
* No fd leak after 10,000 connections (4 fds before, 4 after); RSS flat over a 6 s
  load run (65,352 KB at the first quarter, 65,388 KB at the end; the server's peak,
  after the 16 MiB values, was 80.5 MB).

## Architecture

```
src/main.pg    options, startup (wal.open, listen, port file), exit status
src/server.pg  the event loop, connections, timeouts, handlers, stats
src/proto.pg   incremental HTTP/1.1 request parser, response serializer,
               client-side request builder and response parser
src/store.pg   Map[Str, Entry] with versions, expiry and ordered prefix listing
src/wal.pg     the append-only log: record format, replay, compaction, recovery
src/bytes.pg   byte-buffer helpers (CRLF search, slices as UTF-8)
src/client.pg  one keep-alive client connection (used by kvload and the tests)
src/kvload.pg  the load generator
```

**Data flow.** `server.run` owns everything: the store, the log, the listener and a map
of connections. PG gives tasks copies of what they capture and has no poll/select
(FINDINGS.md 4), so each loop round `race`s one task per connection (a `read_bytes`),
one accept task and one timer task that sleeps until the next deadline; the first to
finish is the event, the rest are cancelled (a cancelled read has read nothing).
Connections are listed least-recently-served first, because `race` favours the first
ready task (FINDINGS.md 6).

Bytes from a connection are appended to its buffer and `on_data` parses as many
complete requests as the buffer holds: `proto.parse_head` (nothing is consumed until a
whole head is there; limits are checked on partial input, so an endless header line is
refused early), then `proto.read_body` for Content-Length or chunked bodies (chunk state
is kept between reads). Each request goes to `server.handle`; a write first appends a
record to the log (`wal.append`), then changes the store, then the response is
serialized. Responses to pipelined requests are collected and written with one
`write_bytes` under `with_timeout(--write-timeout-ms)`, flushed every 1 MiB. Deadlines
(idle, header, body) are checked after every event; once a second the loop sweeps
expired keys and compacts the log when it is over `--compact-min-bytes` and more than
twice the live data.

**Log.** `<dir>/kv-<generation>.log` starts with `KVDLOG 2`, a snapshot of the store as
put records, an `S` marker, then the records appended since. A record is a text header
`@<op> <seq> <expires> <klen> <enc> <vlen> <crc32>` and the key and value bytes as they
are (`enc` is `r`; logs written before `Fs` had file handles also hold `t` and Base64 `b`
records, which are still read; FINDINGS.md 9). The current generation stays open as a
`File`: an append is one `write`.
Compaction writes generation g+1, fsyncs it and the directory, then removes g. Recovery
takes the newest generation whose snapshot is complete (an unfinished compaction falls
back to the older one), replays it, drops a torn or damaged *last* record (a crash during
a write) and rewrites the good prefix as a new generation; damage followed by more data
is refused unless `--repair`. Without `--sync`, a write acknowledged to the client
survives a crash of kvd (it is in the kernel) but not necessarily of the machine.

**kvload** runs `-c` tasks with `concurrently`, each with its own keep-alive connection
and a seeded random mix of GET/PUT/DELETE over `--keys` keys. With `--check` each task
uses its own keys and keeps a model (`HashMap` of what it wrote, plus the set of keys
whose state it knows), so any lost, stale or corrupted value is a mismatch. Latencies
are measured with `Clock.now_ns` and reported as microsecond percentiles (nearest rank).
Connection failures are retried with back-off (`--retries`); a request that gets no
answer in `--timeout-ms` counts as an error and the connection is reopened.

## Performance

`bench/bench.py` starts each server fresh and drives it with kvload (`--json`); 3 runs
per cell, median shown with the range. Baselines with the same GET/PUT/DELETE API, in
memory only (no log, no persistence): `bench/py_kv.py` (Python 3.13
`ThreadingHTTPServer`, HTTP/1.1 keep-alive, Nagle off) and `bench/rust_kv.rs` (Rust
1.97 std only, `rustc -O`, a thread per connection and a `Mutex<HashMap>`). Peak RSS is
the server's `VmHWM` from `/proc` at the end of the run (`/usr/bin/time` is not
installed). Shared 4-core VM, load average 2-3 from other jobs during the runs, all on
localhost; client and server share the CPUs.

| workload | server | req/s (median, range) | p50 us | p99 us | peak RSS MB |
|---|---|---|---|---|---|
| small GET (8 conns, 20k GETs, 100 B) | kvd | 11,280 (10,746-11,350) | 686 | 1,352 | 2.9 |
| | python | 10,498 (10,288-10,893) | 598 | 2,073 | 18.6 |
| | rust | 50,890 (50,377-51,546) | 136 | 294 | 2.6 |
| small PUT (8 conns, 20k PUTs, 100 B) | kvd | 10,389 (10,235-10,400) | 731 | 1,386 | 3.0 |
| | kvd --sync | 4,968 (4,909-5,031) | 1,543 | 2,784 | 3.0 |
| | python | 10,065 (9,474-10,277) | 457 | 3,368 | 18.8 |
| | rust | 46,838 (44,543-47,281) | 147 | 351 | 2.7 |
| 1 MiB values (4 conns, 400 req, 50% GET / 50% PUT, 16 keys) | kvd | 379 (344-401) | 4,987 | 51,228 | 34.8 |
| | kvd --sync | 300 (286-333) | 6,908 | 66,411 | 33.0 |
| | python | 1,159 (1,139-1,290) | 2,190 | 5,207 | 46.2 |
| | rust | 1,095 (1,055-1,454) | 2,336 | 6,361 | 33.2 |

Run again after the task-switch fixes (task stack pool, assembly context switch, no
signal-mask system calls; FINDINGS.md 4-5), same script, same day, lower machine load
(load average ~1). Then once more after the log moved to a `File` handle with raw
values (FINDINGS.md 9): small PUT 40,080 req/s (38,759-40,899; Rust 64,102 in that run,
so 0.63x), 1 MiB mix 527 (486-570; Rust 1,324), `--sync` PUT 9,324; GETs unchanged.

| workload | server | req/s (median, range) | p50 us | p99 us | peak RSS MB |
|---|---|---|---|---|---|
| small GET | kvd | 41,928 (40,899-43,196) | 188 | 230 | 2.6 |
| | python | 11,154 (10,504-11,527) | 612 | 1,467 | 18.7 |
| | rust | 83,333 (76,628-84,745) | 82 | 178 | 2.6 |
| small PUT | kvd | 34,782 (33,613-34,904) | 224 | 274 | 2.7 |
| | kvd --sync | 9,070 (8,605-9,242) | 868 | 1,322 | 2.7 |
| | python | 9,813 (9,629-11,990) | 479 | 3,160 | 18.8 |
| | rust | 69,444 (63,897-73,800) | 98 | 211 | 2.7 |
| 1 MiB mix | kvd | 437 (434-453) | 4,054 | 46,889 | 32.3 |
| | kvd --sync | 361 (353-371) | 5,568 | 61,618 | 31.3 |
| | python | 1,413 (1,384-1,438) | 1,666 | 5,619 | 46.2 |
| | rust | 1,454 (1,454-1,492) | 1,527 | 3,924 | 36.5 |

The machine was less loaded than for the first table, so compare within a table: on
small requests kvd went from 0.22x to 0.50x of the Rust server and is now 3.8x Python,
with the same memory as Rust. The rest of the gap is the design (one event loop for
all connections, a log append per PUT) against a thread per connection with no disk.
The 1 MiB case is unchanged: compaction on the loop.

Later, two changes for the 1 MiB case, each measured A/B in one session (median of 3
runs; that machine was slower, Rust at ~1,100 req/s): TCP_NODELAY on every connection
(`TcpConn.set_nodelay`), 359 -> 425 req/s with p99 64 -> 41 ms; then a compiler that
drops the overflow checks on loop index arithmetic, which made `hash.crc32` 1.4x faster
(CRC-32 was 52% of kvd's CPU here, compaction most of the rest), 432 -> 477 req/s. Small
requests moved within the noise. kvd is still ~2.4x behind the Rust baseline on 1 MiB
values, which checksums and stores nothing on disk.

What the first table said:

* Small requests: kvd is level with Python's threaded server (and does more: every PUT
  is checksummed and appended to the log) and 4.5x behind a thread-per-connection Rust
  server. The bound is the event loop: every event builds a `race` over all open
  connections, and each task costs a fresh 1 MiB stack mapping plus signal-mask system
  calls (FINDINGS.md 4 and 5; ~55 us per round with 8 connections in
  repro/04). With one connection kvd does 15-17k req/s (p50 57-62 us, p99 102-138 us,
  default 80:15:5 mix of 16-256 B values, 3 runs).
* 1 MiB values: GETs alone run at ~1,300 req/s (p50 0.6 ms with one connection), on par
  with the baselines; PUTs alone at ~200 req/s. A PUT is received in up to 1 MiB reads,
  checksummed, appended to the log, and with 16 MiB of live data the log is compacted
  every ~16 PUTs: 12 compactions for 216 PUTs, each rewriting and fsyncing ~16 MiB on the
  single loop, which blocks all clients (the p99 of ~50 ms). The baselines keep nothing
  on disk. `--sync` adds an fsync per write.
* Memory: 3 MB for small workloads (Python 19 MB); with 16 values of 1 MiB the peak is
  33-35 MB, like Rust's.
* A 16 MiB PUT takes ~200-240 ms end to end and its GET ~50-70 ms (integration test
  output); restart with a 107 MB log (4,000 PUTs of 20 KB binary values,
  2,200 live keys, Base64 in the log) took 1.0 s to listening, with a peak RSS of 163 MB:
  recovery reads the whole log into memory (`Fs.read_range`, added during this work, would
  allow streaming it; not done).

## Limitations (honest list)

* One event loop: a compaction, a 16 MiB request or a client that stops reading delays
  everyone else (the last for at most `--write-timeout-ms`; FINDINGS.md 15).
* No authentication: it listens on 127.0.0.1 by default (`--host` changes that;
  FINDINGS.md 11), so do not expose it.
* Without `--sync`, acknowledged writes can be lost if the machine (not kvd) crashes.
* `kvload` imports the server module for its in-process unit test, so its binary
  contains server code it never runs.
