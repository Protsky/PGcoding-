# Findings: PG problems met while building jobq

jobq is the integrated application of phase 2: it was written to see what breaks when the
pieces the earlier apps tested one at a time meet in one program (HTTP server, SQLite,
threads, child processes, signals, TOML, logs, HMAC, zlib, SHA-256, a CLI client).
Measured on a shared 4-core Linux VM with the `target/release/pg` of 2026-12-15. Every
fixed finding has a regression test in the compiler's suite; each repro was re-run
against the current build.

| # | kind | severity | summary | repro / test |
|---|---|---|---|---|
| 1 | missing API | high | FIXED: the sqlite package had no BLOB values: compressed output could only be stored as base64 text | `packages/sqlite` test "blobs keep every byte" |
| 2 | missing API | high | FIXED: `Proc.run` gave output as text (non-UTF-8 bytes became U+FFFD) and had no timeout, working directory, environment or output limit; a timed-out `sh -c` left its children running | repro/02_proc_text_no_timeout.pg, tests/run/proc_exec.pg |
| 3 | missing API | medium | FIXED: a running child could not be stopped while the thread waited for it (no process handle), so `POST /jobs/:id/cancel` worked only for queued jobs | tests/run/proc_spawn.pg, tests/run/proc_spawn_threads.pg |
| 4 | runtime limit | high | FIXED: `par_map_io` starts at most one thread per core; with more long-running tasks than cores (an accept loop and N workers) the extra ones never start, and on one core the server never runs a job | repro/01_long_tasks_beyond_cores.pg, tests/run/threads_io.pg |
| 5 | language (by design) | low | a closure cannot capture a capability, not even `Clock`, so a `fn(Request) -> Response` handler cannot read the time; the app is rebuilt per request with the time as an `Int` | repro/03_closure_cannot_capture_clock.pg |
| 6 | std limit | medium | FIXED: `http.handle` waited forever for a client that stopped sending, and said nothing an access log could use; `http.handle_within` bounds the wait and returns an `Exchange`. The server answered one connection at a time; it now answers on `http_threads` threads sharing the listener (`accept_now`) | repro/04_http_one_connection_at_a_time.pg, tests/run/http_handle_within.pg, tests/run/net_accept_now.pg |
| 7 | missing API | low | FIXED: no `strip_prefix`, `strip_suffix`, `trim_start_matches`, `trim_end_matches` on `Str` | repro/06_strip_suffix.pg, tests/run/str_strip.pg |
| 8 | tooling bug | low | FIXED: `pg fmt` indented an argument list opened at the end of a method-chain line one level too little (and the closing `)` two) | tests/run/fmt_chain_args.pg |
| 9 | language | low | no raw string literals: JSON in tests needs every brace escaped (`\{ \}`) | repro/05_raw_json_in_strings.pg |
| 10 | std limit | low | `std.http` bodies are text only, so binary job output goes over the API base64-encoded | (design) |
| 11 | capability soundness | high | FIXED: `File { fd: 1 }` could be written outside std, so a function given no capability could read and write any open descriptor; `TcpConn` and `TcpListener` were already unforgeable | tests/errors/file_forged.pg, tests/errors/file_fd_read.pg |
| 12 | concurrency bug (runtime) | high | FIXED: `Proc.run` and `spawn` made their pipes without close-on-exec, so a child started by one thread inherited the pipe ends of a child another thread was starting; the second reader then saw end-of-file only when the first child exited (a `cat` that should end at once waited for a 1 s `sleep`) | tests/run/proc_pipes_threads.pg |
| 13 | resource safety (runtime) | high | FIXED: a copy of a `File`, `TcpConn` or `TcpListener` kept the descriptor number after another copy closed it; a write through the stale copy went to the next file opened | tests/run/resource_copies.pg |
| 14 | runtime bug | medium | FIXED: sockets were not close-on-exec: every job inherited the server's listener (and any open connection) | tests/run/resource_copies.pg |

## 1. No BLOBs in the sqlite package (fixed)

`sqlite.Value` had `Null`, `Int`, `Real` and `Text`. The job output is zlib-compressed,
so it could only be stored as base64 text (a third larger, and encoded on every read).
Added `Value.Blob([UInt8])`, bound with `sqlite3_bind_blob64` and read back for columns
of type BLOB; the tracker app, which matches on every variant, was updated (its
`health` report prints a blob as `x'hex'`, its JSON bench export as base64).

## 2. Proc gave text and had no limits (fixed)

`Proc.run_input(cmd, args, input)` returned `ProcOutput { code, stdout: Str, stderr: Str }`:
the bytes a program wrote were decoded as UTF-8 with replacement, so a job writing
binary data lost it (`printf '\377'` came back as `EF BF BD`). There was no timeout:
the first runner wrapped every command in `timeout -s KILL SECONDS cmd ...` and reported
a timeout when the status was 137 after at least the timeout, which a command can also
return by itself; and `timeout` kills only its direct child, so `sh -c 'sleep 30 &
wait'` left the `sleep` running. No working directory, environment or output cap either.

Fix: `Proc.exec(cmd, args, ProcOptions { input, cwd, env, timeout_ms, max_output })`
returns `ProcResult { code, signal, timed_out, truncated, elapsed_ms, stdout: [UInt8],
stderr: [UInt8] }`. The program runs in a process group of its own, with no signal
blocked or ignored; past the timeout the whole group gets SIGKILL; output past
`max_output` is read and dropped, so the program never blocks on a full pipe. Everything
the child needs (argv, the new environment, the directory) is built before `fork`, so
the child calls only async-signal-safe functions. POSIX only for now: on Windows and WASI
`exec` returns an error (`run` still works on Windows).

## 3. A running job could not be cancelled (fixed)

`Proc.exec` blocks the calling thread until the program ends; there was no handle to kill
it with, and no shared mutable state between threads to ask the worker to. Fixed with
`Proc.spawn(cmd, args, opts) -> Result[Child, Str]`: a `Child` has `wait()`,
`wait_for(ms) -> Result[Option[ProcResult], Str]` (keeps draining the pipes, enforces the
timeout and the output cap while the caller is away), `kill()` (SIGKILL to the process
group) and `pid()`. `Child` is a resource like `File`: its id cannot be forged.

jobq's worker now waits in steps of `poll_ms`; between steps it reads the job's
`cancel_requested` column, which `POST /jobs/:id/cancel` sets for a running job (202).
The integration test kills a `sh -c 'sleep 30'` job in about 10 ms, checks that the
process is gone, that the job is `cancelled` with "cancelled while running", and that
it is not retried. Schema version 2 adds the column; a version 1 database is migrated
in a transaction on start (unit test). Throughput of `true` jobs is unchanged within
noise (1 worker: 404-428 jobs/s before, 422-456 after, same session).

## 4. More long-running tasks than cores (fixed)

`par_map_io` runs its tasks on at most `PG_THREADS` (default: the number of cores)
threads, picking tasks dynamically. That is right for CPU work, but jobq's tasks never
finish on their own: with 4 cores, `workers = 6` gave 3 working workers, and on a
1-core machine (or `PG_THREADS=1`) the HTTP loop took the only thread and no job ever
ran. A program cannot set `PG_THREADS` for itself.

Fix: `threads_io(io, xs, f)`, the same structured call (it returns once every task has
finished, and re-raises a panic) with one thread per element whatever the core count, at
most 256. The runtime's `pg_par_for` gained an `every` flag; if a thread cannot be
created the program stops with a message instead of waiting forever for a task that
cannot start.

## 5. Closures cannot capture a Clock (by design)

Capabilities are passed explicitly so that a function's type shows its authority, and a
closure would hide one. The cost: the `web` package's handlers are plain
`fn(Ctx) -> Response`, so they cannot read the time. jobq builds its app per request
with the arrival time captured as an `Int`, which also keeps every handler free of I/O
other than the database and testable without a socket.

## 6. One connection at a time (fixed)

`http.handle(conn, handler)` read until the request was complete, with no deadline: a
client that opened a connection and sent nothing stopped the server. Added
`http.handle_within(io, conn, handler, timeout_ms)`, which bounds reading the request and
sending the answer (each with `with_timeout`), closes the connection exactly once (a
`TcpConn` is a copyable value and `close` is not idempotent, so closing after a timeout
that raced with a normal close could have closed a reused descriptor), and returns an
`Exchange` (method, path, status, bytes) for the access log. jobq's integration test
checks that a stalled client delays others by about `request_timeout_ms` and is then
disconnected.

The rest was fixed after #13 made sharing a listener sound: the HTTP threads (config
`server.http_threads`, default 4) each run the accept loop on a copy of one
`TcpListener`. After `net.poll` says the listener is ready they take the connection with
the new `accept_now()`, which returns `None` when another thread was faster, instead of
`accept`, which would then wait for the next client and miss a stop request. The first
version of `accept_now` turned `O_NONBLOCK` on and off around `accept`; the new
multithreaded test hung in 1 of its first 3 `--release` runs, because one thread's
"off" made another thread's `accept` block. Listeners are now always non-blocking and a
blocking `accept` waits with `poll` (0 hangs in 30 runs since). The integration test
checks that one stalled client no longer delays anyone, and that with all 4 threads
held a request waits only for the request timeout (0.8 s). Submitting from 8 clients
runs at about the same rate as before (2,500-2,850 requests/s with 1 or 4 threads; the
Python clients are the limit).

## 7. Str prefix and suffix helpers (fixed)

The client normalises `--url` by dropping trailing slashes; `trim_end_matches` was not
there (nor `strip_prefix`/`strip_suffix`). Added the four, with the semantics of their
Rust namesakes (`strip_*` return `Option[Str]`).

## 8. pg fmt and arguments in a method chain (fixed)

```
spec()
    .command(
        cli.app("submit", "...")      // was formatted one level to the left
            .option(...),
    )                                 // and this two
```

The formatter indents a line by the number of distinct lines that opened the brackets
around it, capped at one more than the opening line; a method-chain continuation line
is itself indented one extra level, which the count missed. Now a line inside a `(` or
`[` that ends a continuation line is indented one level in from that line (a `{` that
ends `if a &&` / `b {` keeps the block one level in from the `if`). Of the 495 `.pg`
files in the repository, none formats differently except jobq's `main.pg` (five test
fixtures that are deliberately unformatted stay so).

## 9. No raw strings (open)

`"\{\"cmd\": \"echo\"\}"` is the way to write a JSON literal; tests that send JSON are
noisy. A raw literal (`r"..."` or a non-interpolating quote) would fix it; it is a
language change and is left for the roadmap.

## 10. Text-only HTTP bodies (open)

`http.Request.body` and `Response.body` are `Str`, so `GET /jobs/:id/output` returns
JSON with base64 when the output is not UTF-8, and the client decodes it. A byte body
would be needed to stream output as `application/octet-stream`.

## 11. `File` could be forged (fixed)

Found while making `Child` a resource: `RESOURCE_TYPES` in the checker listed
`TcpConn` and `TcpListener` but not `File`, so `File { fd: 1 }.write("x")` compiled in a
function with no `Io`, `Fs` or `Net` parameter. That broke the guarantee that I/O needs
a capability. `File` and `Child` are now unforgeable (E0602 for a literal or a field
access outside std). No file in the repository used `File`'s field.

## 12. Pipe ends inherited across threads (fixed)

Found by the first multithreaded `spawn` test: four threads each ran `cat` (should end
at once) next to a `sleep 1`; the `cat`s took a second. `pipe()` without `O_CLOEXEC`
lets a `fork` in another thread copy the write end of a pipe that belongs to someone
else's child, so the reader sees end-of-file only when that unrelated process exits.
Pipes are now made with `pipe2(O_CLOEXEC)`, and the child clears the flag only on the
descriptors it `dup2`s to 0, 1 and 2. `tests/run/proc_pipes_threads.pg` printed `false`
with the previous runtime and prints `true` now.

## 13. Copies of a resource outlived its close (fixed)

Found while making the HTTP threads share a listener: a `TcpListener`, `TcpConn` or
`File` was a struct holding the descriptor number, so `let g = f; g.close()` left `f`
with a number the OS hands to the next `open`. A write through `f` then went into the
new file (reproduced in 1 of 1 runs). The prelude's doc comment even warned about it.
Resources now hold a handle: slot and generation in a runtime table whose slots count
the calls using them. `close` on any copy marks the slot closed; the last call to finish
closes the descriptor, after shutting a socket down so that a thread blocked in `accept`
or `read` on it wakes. Every later call through any copy is `Err("the file is closed")`
(or connection, listener). Cost: about 20-40 ns per call (1-byte `File.write` 368-399 ns
before, 392-430 after; `position()` 133-142 ns before, 174-188 after).
`tests/run/resource_copies.pg` covers files, connections, `poll`, a close that wakes a
blocked `accept` in another thread, and passes under tcc, gcc -O0, --release, ASan and
TSan; a scratch stress (4 threads opening and closing 300 files each, 3 clients and an
accepting thread sharing a listener) is clean under TSan.

## 14. Jobs inherited the server's sockets (fixed)

Sockets were created without `SOCK_CLOEXEC` (files and, since #12, pipes had it): every
job jobq started held the listening socket, so a job that outlived the server kept its
port open. Sockets are now close-on-exec (`SOCK_CLOEXEC`, `accept4`; `FD_CLOEXEC` where
those do not exist). The test starts `sleep 5`, closes the listener, and checks that the
port refuses connections.
