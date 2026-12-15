# jobq

A job queue written in PG: an HTTP API in front of a SQLite database, and worker threads
that run the queued commands. Built as the integrated application of phase 2 of the
validation plan (see `../ROADMAP.md`): it puts together the pieces the earlier apps
tested one by one — a TOML configuration, structured logs, an HTTP server, SQLite with
transactions, HMAC tokens, zlib, SHA-256, child processes, threads, signals and a
command-line client — and looks for what breaks when they meet.

```
jobq serve --config jobq.toml                    # the server
jobq token --config jobq.toml ann                # ann's API token
export JOBQ_URL=http://127.0.0.1:8090 JOBQ_TOKEN=ann.5f0c...
jobq submit -- sh -c 'make test'                 # prints the job id, e.g. 7
jobq submit --priority 5 --timeout-ms 30000 --attempts 2 --input-file data.csv -- ./import
jobq wait 7 && jobq output 7                     # wait exits 0 if done, 3 if failed or cancelled
jobq list --state failed
jobq cancel 8
jobq stats                                       # admins only
```

## Configuration

```toml
[server]
host = "127.0.0.1"          # jobq has bearer-token auth but no TLS: keep it on a trusted network
port = 8090                 # 0: any free port
port_file = ""              # write the port here once listening
request_timeout_ms = 10000  # per connection, to send the request and to take the answer
http_threads = 4            # connections answered at once
[store]
db = "jobq.db"
[workers]
count = 2                   # threads running jobs (1..64)
poll_ms = 100               # how often an idle worker looks for work
[jobs]
default_timeout_ms = 60000
max_timeout_ms = 600000
max_attempts = 3            # default; a job may ask for 1..100
retry_delay_ms = 1000       # doubled after every failed attempt (up to an hour)
max_output_bytes = 1048576  # per stream; the rest is dropped and the job's error says so
max_input_bytes = 1048576
[auth]
secret = "..."              # at least 16 bytes; tokens are HMAC-SHA256(secret, name)
admins = ["ops"]
```

A misspelt key is an error, not a silent default.

## API

Every route but `/health` needs `Authorization: Bearer TOKEN`. Users see and change only
their own jobs (another user's job is reported as missing); admins see all.

| Route | Answer |
|---|---|
| `POST /jobs` `{"cmd", "args", "input", "priority", "timeout_ms", "max_attempts"}` | 201 `{"id", "state"}` with `Location`; 400 with `{"error"}` for anything invalid |
| `GET /jobs?state=&before=&limit=&owner=` | `{"jobs": [...]}`, newest first (`owner` for admins) |
| `GET /jobs/:id` | the job: state, attempts, exit code, error, times, output size |
| `GET /jobs/:id/output` | `{"encoding": "utf-8" \| "base64", "stdout", "stderr", "sha256"}` |
| `POST /jobs/:id/cancel` | 200 when the job is (now) cancelled, 202 when it is running (its worker kills it within `poll_ms`), 409 when it already ended |
| `GET /stats` | jobs per state (admins) |
| `GET /health` | `ok` |

A job is `queued`, `running`, then `done` (exit status 0), or `failed` (after its last
attempt), or `cancelled` (while queued, or while running: the worker checks every `poll_ms`, kills
the process group and does not retry). A failed attempt is queued again after
`retry_delay_ms`, doubled for each attempt so far. The command runs without a shell,
in a process group of its own; past its timeout the whole group is killed. Its output is
stored compressed (zlib) with the SHA-256 of the standard output, which the client checks.

## Design

| Module | What it does |
|---|---|
| `config.pg` | TOML settings, defaults and limits |
| `auth.pg` | `name.HMAC` tokens, constant-time check |
| `model.pg` | jobs and job requests, to and from JSON (unknown fields are refused) |
| `store.pg` | the SQLite schema (WAL mode, versioned: an older database is migrated in a transaction on start), claim with one `UPDATE ... RETURNING`, finish with a holder check, crash recovery |
| `runner.pg` | runs a job with `Proc.exec` (timeout, process group, byte output, output limit) |
| `worker.pg` | the claim / run / record loop of one worker thread |
| `api.pg` | the routes (`web` package), built per request |
| `server.pg` | `threads_io`: `http_threads` HTTP threads sharing one listener (`accept_now`) and N workers; SIGTERM handling |
| `main.pg` | the command line: `serve`, `token` and the client commands |

Each thread has its own SQLite connection. A job is claimed by a single statement, so two
workers never take the same job; a worker records the result only if it still holds the
job, so a job requeued by a restart cannot be finished twice. At start, jobs left
`running` by a crash are queued again (or failed, if that was their last attempt).

On SIGTERM or SIGINT the HTTP threads stop accepting, each worker finishes the job it is
running, and the process exits 0 once every thread has stopped.

Known limits: `server.http_threads` (default 4) connections are answered at once; with
that many clients stalled, the next waits up to `request_timeout_ms`; output
that is not UTF-8 comes back base64-encoded (`std.http` bodies are text). See
`FINDINGS.md`.

## Tests

```
./run_tests.sh [STRESS]      # unit tests, reproducible release build, end-to-end tests
SANITIZE=1 ./run_tests.sh    # the same against an ASan + UBSan build
COVERAGE=1 ./run_tests.sh    # line coverage of src/ from the end-to-end run
```

`tests/integration.py` starts real servers on localhost and checks 84 behaviours:
configuration errors, every authentication failure, ownership, request validation, exit
codes, standard input, binary output, timeouts (including the processes a job started),
retries and their back-off, output limits, priorities, cancelling, three jobs running at
once, a stalled client, SIGTERM finishing the running job, SIGKILL in the middle of a job
followed by recovery, and a stress run of concurrent clients in which every job must run
exactly once, with descriptor and memory checks and SQLite's `integrity_check` at the end.
