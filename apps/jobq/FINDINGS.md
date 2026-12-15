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
| 3 | missing API | medium | a running child cannot be stopped from another thread (no process handle), so `POST /jobs/:id/cancel` works only for queued jobs | (design; see below) |
| 4 | runtime limit | high | FIXED: `par_map_io` starts at most one thread per core; with more long-running tasks than cores (an accept loop and N workers) the extra ones never start, and on one core the server never runs a job | repro/01_long_tasks_beyond_cores.pg, tests/run/threads_io.pg |
| 5 | language (by design) | low | a closure cannot capture a capability, not even `Clock`, so a `fn(Request) -> Response` handler cannot read the time; the app is rebuilt per request with the time as an `Int` | repro/03_closure_cannot_capture_clock.pg |
| 6 | std limit | medium | PARTLY FIXED: `http.handle` waited forever for a client that stopped sending, and said nothing an access log could use; `http.handle_within` bounds the wait and returns an `Exchange`. The server still answers one connection at a time | repro/04_http_one_connection_at_a_time.pg, tests/run/http_handle_within.pg |
| 7 | missing API | low | FIXED: no `strip_prefix`, `strip_suffix`, `trim_start_matches`, `trim_end_matches` on `Str` | repro/06_strip_suffix.pg, tests/run/str_strip.pg |
| 8 | tooling bug | low | FIXED: `pg fmt` indented an argument list opened at the end of a method-chain line one level too little (and the closing `)` two) | tests/run/fmt_chain_args.pg |
| 9 | language | low | no raw string literals: JSON in tests needs every brace escaped (`\{ \}`) | repro/05_raw_json_in_strings.pg |
| 10 | std limit | low | `std.http` bodies are text only, so binary job output goes over the API base64-encoded | (design) |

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

## 3. A running job cannot be cancelled (open)

`Proc.exec` blocks the calling thread until the program ends; there is no handle another
thread could use to kill it, and no shared mutable state between threads to ask the
worker to. Possible designs: a `Proc.spawn` returning a handle with `wait`/`kill`, or a
cancellation token checked by `exec`. jobq answers 409 for a running job.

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

## 6. One connection at a time (partly fixed)

`http.handle(conn, handler)` read until the request was complete, with no deadline: a
client that opened a connection and sent nothing stopped the server. Added
`http.handle_within(io, conn, handler, timeout_ms)`, which bounds reading the request and
sending the answer (each with `with_timeout`), closes the connection exactly once (a
`TcpConn` is a copyable value and `close` is not idempotent, so closing after a timeout
that raced with a normal close could have closed a reused descriptor), and returns an
`Exchange` (method, path, status, bytes) for the access log. jobq's integration test
checks that a stalled client delays others by about `request_timeout_ms` and is then
disconnected. Serving connections concurrently would need the event-loop structure kvd
uses (kvd FINDINGS 4), which `std.http` does not offer.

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
