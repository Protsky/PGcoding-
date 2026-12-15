# Known limitations (validated scope)

What PG does not do, or does with a caveat, as met by real programs. Each has a
reason; items that are bugs go to [BUGS.md](BUGS.md) instead.

## Soundness: what is guaranteed, enforced, tested, proven

| Property | Status |
|---|---|
| Memory safety of PG code (no use-after-free, no out-of-bounds, no data race on shared values) | **by design and enforced by the compiler** (value semantics, no references, bounds checks unless proved, RC with atomic counts in threaded programs); **tested** by ASan/UBSan runs (difftest, apps under `--sanitize`), TSan e2e test; **not formally proven** |
| Integer overflow | **enforced**: every arithmetic overflow panics unless the verifier proved it cannot happen; checked/wrapping operations are explicit |
| Contracts (`requires`/`ensures`/`invariant`) | **checked at run time** unless the verifier proved them; the verifier (Fourier-Motzkin + DNF + Houdini) is **tested** against oracles (soundness.py, arrays.py, fields.py, vacuity) with no false proof found; **not formally proven sound** |
| Generated C free of undefined behaviour | **tested** (UBSan on difftest's random programs and on the apps); not proven |
| `unsafe extern` C code | **outside the guarantee**: capability `unsafe` must be granted; `pg audit` lists it |

## Language and library limitations
- Enum variants are module-global: two enums in one module cannot share a variant name (E0205).
- `{` always starts interpolation in an ordinary string literal; write `\{` and `\}` for
  braces, or use a raw string `r"..."` / `r#"..."#` (no escapes, no interpolation; added
  after rex #2, BUGS #108).
- A package function can shadow a prelude method of the same name.
- The verifier proves no Float contracts; Float contracts are checked at run time.
- `Map` (ordered) is an AA tree with one entry per node: on 800k Int keys, random lookups
  are 3.7x and removals 6-8x slower than Rust's `BTreeMap` (cache misses). `HashMap` is
  the fast map (bench `hashmap`: 1.22x C). A B-tree `Map` is on the roadmap.

## Open after phase 1 (from the apps' findings)

Closed since phase 1 (BUGS #40-#56): poll over many connections and partial writes,
signals, bind address and peer address, file handles with seek and positioned I/O,
`Map` range queries, `std.cli` subcommands, `Float` bits, wrapping and logical shifts,
a heap with a comparator, `pg fmt` continuations, `pg fmt`/`check` on several files.

- Servers: tasks cannot share mutable state and there is no dynamic spawn, so a server
  that wants one task per connection still rebuilds a `race` per event (or uses
  `net.poll` in one loop). `race` picks the first ready task in list order (not fair).
  `TcpListener` has no socket options of its own (`TcpConn` has `set_nodelay` and
  buffer sizes). After
  `io.watch_stop()` only `net.poll` is woken by a signal (sleeps, reads and accepts are
  not); on Windows a blocked poll sees Ctrl-C within 100 ms instead of at once.
- Files: a name that is not UTF-8 shows its bad bytes as private-use characters
  (U+10FE80..U+10FEFF); a path written in a program with one of those characters names the
  raw byte. A C extern given such a `Str` receives the escaped bytes.
- `io.exit` inside a task of `concurrently`/`race`: `--sanitize` reports the values of
  the frames outside the task as leaks (an exit elsewhere reports none).

## Open after phase 2 (jobq)

- Processes: `Proc.spawn` returns a `Child` that the thread holding it can poll with
  `wait_for` and `kill`; a `Child` cannot be shared between threads (no shared mutable
  state), so another thread asks for a kill through some other channel (jobq uses a
  database column). `exec` and `spawn` are POSIX only (an `Err` on Windows and WASI). Children are started with
  `fork`, which costs more for a parent with a large heap than `posix_spawn`.
- `std.http` has no threaded server of its own: jobq shows the pattern (threads sharing
  a listener with `accept_now`, `handle_within` per connection). Bodies are text, so
  binary payloads need base64.
- Windows: no symbolic links (`symlink` is an `Err`), and `set_mode` only toggles the
  read-only flag (a mode reads back as 438 or 292). Windows, macOS and ARM64 Linux run the
  test suite in CI, but have run far fewer real programs than Linux x86-64.
- WASI: no networking, no processes other than `Proc.run`, no catching a panic (a panic
  ends the program), and only the current directory is reachable. The stack is 1 MB.
- Resource handles: a slot's generation wraps after 2^31 reuses of that slot, so a copy
  kept that long could in principle reach a new resource. On Windows, writes on a
  connection shared by a task and a thread toggle its blocking mode (as on POSIX before
  #81 for listeners).
- `threads_io` is capped at 256 threads; a closure cannot capture any capability, so
  `web` handlers cannot read the clock or log (pass values in, or build per request).

## Open after phase 3, F1 (kite)

- A `match` keeps its scrutinee alive until the arm ends: in `match v { S(x) => x + t }`
  the string `x` has two holders, so `+` copies it. Take the value out first.
- `pg fmt FILE` rewrites FILE in place and prints nothing: a script must not read its
  output as the formatted text (`pg fmt --check` reports without writing).
- Every PG function pushes a stack-trace frame, which limits inlining of small helpers in
  hot loops (kite's VM inlines its integer paths by hand).

## Open after phase 3, F2 (sim)

- A panic caught by the internal `__catch_panic` (used by tests of panics) does not
  release the locals of the frame that panicked; ASan reports them as leaks.
- `std.cli` has `int` for options but no `float`; read the text and `parse_float` it.
- Bounds checks remain on indexes that are not the loop counter plus an unchanging
  offset (tree walks, `queue`'s heap), and overflow checks stay in release builds: `bh`
  and `queue` run 1.2-1.4x Rust.
