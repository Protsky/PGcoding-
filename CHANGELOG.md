# Changelog

Entries before 0.5.0 are not described.

The format follows [Keep a Changelog](https://keepachangelog.com/); versions follow
[STABILITY.md](STABILITY.md).

## 0.6.0-beta.1 (not yet tagged)

### Breaking

- `File` is a resource, as the spec already said: `File { fd: 1 }` and `f.fd` outside the
  standard library are E0602. Before, a function with no capability could build one and
  do I/O on any descriptor.
- `read_file` returns `Err` for a file that is not valid UTF-8 (use `read_bytes`): it
  used to return a `Str` holding the raw bytes, breaking the guarantee that every `Str` is
  UTF-8 (slicing it could panic, `chars()` miscounted). Text from arguments, the
  environment, file names, standard input, `Proc.run` and C is made valid with U+FFFD.
- `std.http`'s server answers a body that is not UTF-8 with 415, an oversized request
  with 413 and a bad `Content-Length` with 400; the client returns `Err` for a non-UTF-8
  response.
- A call whose string-literal argument can never meet the callee's `requires` is a
  compile-time error (E0360), e.g. `pad_left_with(3, "00")`.
- An ignored `Result` is an error (E0325); `let _ = e` ignores one on purpose.
- `{{` and an empty `{}` in strings are rejected; `pg fix` rewrites them to `\{` and `\}`.
- `parse_int` and `parse_float` accept only decimal syntax (no leading whitespace, hex
  or `nan(...)`).
- `chr(n)` is the character with code point `n`.
- `Str.slice` panics when an index falls inside a UTF-8 character.
- Passing a variable `inout` and reading it in the same call is rejected (E0323).
- Refinements inside other types are refused; refined struct fields are checked on every
  change.
- Two local modules whose paths join to the same internal name are rejected instead of
  miscompiling.
- Import errors (missing module, unknown `std` module, alias imported twice, reserved
  name, internal-name clash) have their own code, E0006; E0002 is only the lexer's
  unexpected character.

### Added

- The website can be published on GitHub Pages (`.github/workflows/pages.yml`, run by
  hand or on a release tag). On a static copy, the playground's Run shows each example's
  output, recorded when the site was built, and explains that edited programs need
  `pg playground`. Markdown `*emphasis*` is rendered.
- Raw string literals `r"..."` and `r#"..."#`: no escapes and no interpolation, for
  regular expressions, Windows paths and templates (`r"\d{2,3}"`).
- `wrapping_add`, `wrapping_sub`, `wrapping_mul`, `rotate_left` and `rotate_right` on the
  fixed-width integer types (modulo 2^width, two's complement for the signed ones; the
  rotation count modulo the width), and `rotate_left`/`rotate_right` on `Int`.
- `Str.code_points() -> [Int]`: the code points of a string, the inverse of `chr`.
- `Map.update(k, default, f)`: change a value in place (`f` gets the only reference, so
  pushing onto an array value is not a copy).
- A `for` loop, `while`, `let`, `var`, `return`, `break` or `continue` can be a `match`
  arm's body without braces (it was E0100).
- `collections.Deque[T]`: a double-ended queue (`push_back push_front pop_back
  pop_front front back get set clear len is_empty to_array`).
- Hex and binary literals are 64-bit patterns: `0x9E3779B97F4A7C15` is the `Int` with
  those bits (negative); a literal wider than 64 bits is still E0003.
- `[T].truncate(n)`: shrink an array in place (panics on a negative length).
- E0004 for an interpolation that holds nothing but a string literal (`"{", "}"`), which
  silently joined two literals.
- `checked_add`, `checked_sub` and `checked_mul` compile inline (no call, no frame);
  `let t = s + x` appends in place when `s` is at its last use.
- `pg build -o DIR` with an existing directory gives a clear error.
- `TcpListener.accept_now() -> Result[Option[TcpConn], Str]`: take a waiting connection
  without waiting; several threads can share one listener (jobq answers on 4).
- `Proc.spawn(cmd, args, opts) -> Result[Child, Str]` and the `Child` resource
  (`wait`, `wait_for(ms)`, `kill`, `pid`): a program another part of the code can stop
  while its output is drained and its timeout enforced.
- `Proc.exec(cmd, args, opts)`: run a program with `ProcOptions` (input bytes, working
  directory, extra environment variables, a timeout that kills its whole process group,
  an output cap) and get a `ProcResult` (exit code, signal, `timed_out`, `truncated`,
  elapsed time, stdout and stderr as bytes). POSIX only for now.
- `threads_io(io, xs, f)`: `par_map_io` with a thread per element whatever the number of
  cores, for tasks that run until told to stop (servers, workers).
- `std.http.handle_within(io, conn, handler, timeout_ms)`: `handle` with a deadline for
  reading the request and for sending the answer, returning an `Exchange` (method, path,
  status, bytes) for access logs.
- `Str.strip_prefix`, `strip_suffix` (`-> Option[Str]`), `trim_start_matches`,
  `trim_end_matches`.
- sqlite package: `Value.Blob([UInt8])`, bound as a BLOB and read back from BLOB columns
  (code that matches on every `Value` variant needs a `Blob` arm).

- `TcpConn.set_nodelay(on)`, `nodelay()`, `set_recv_buffer(n)`, `set_send_buffer(n)`,
  `recv_buffer()`, `send_buffer()`: TCP_NODELAY and kernel buffer sizes.
- `pg build --coverage` and `pg coverage DIR`: the lines every run of a built program
  executes, summed over runs (coverage of integration scripts).
- `std.toml` writes TOML: `doc.stringify()` (read back by `parse` as the same value, keys
  in order), `value_text`, `key_text`, `quote`.
- `io.watch_stop()` and `io.stop_requested()`: SIGINT and SIGTERM request a stop, which
  makes `net.poll` return at once, so a server can shut down cleanly; a second signal ends
  the program. kvd stops gracefully on `kill` and Ctrl-C.
- `Net.tcp_listen_on(host, port)` listens on one address (IPv4 or IPv6) and
  `TcpConn.peer()` gives the other end's address. kvd listens on 127.0.0.1 by default.
- `pg fmt` and `pg check` take several files and directories (every `.pg` file inside,
  recursively); `check` checks each file in its own project.
- Bit operations: `Int.wrapping_shl`, `logical_shr`, `count_ones`, `leading_zeros`,
  `trailing_zeros`; `Float.to_bits` and `Float.from_bits`.
- `std.collections.HeapBy`: a heap ordered by a comparison function (`heap_by`,
  `heap_by_of`, `replace_top`), for orders known only at run time.
- `std.cli` subcommands: `spec.command(cli.app("add", "...").positional(...))`, nestable,
  with the program's options shared by every command, `args.command()`, "did you mean"
  for an unknown command and `spec.help_for(args)`. The program's `about` text is
  wrapped at 88 columns in the usage.
- `File` handles: `fs.open`, `create`, `append_to` and `open_rw`, with `read`, `read_at`,
  `read_all`, `write`, `write_str`, `write_at`, `seek`, `seek_end`, `position`, `size`,
  `sync`, `truncate` and `close`. Appending bytes no longer needs Base64 or an open per
  write (kvd's log: small PUTs 1.15x faster).
- `Map` ordered queries: `first`, `last`, `floor(k)`, `ceil(k)`, `range(lo, hi)` and the
  lazy `iter_from(lo)`, so a prefix listing or "the next 10 keys after k" costs
  O(log n + m) instead of walking the whole map (`Map.iter_from(k).take(10)` on a million
  keys: ~1.2 us).
- `pg test` runs each test in a child process (POSIX): a crash such as a stack overflow
  or a segfault in linked C code fails that test, and the run goes on to the summary.
  `PG_TEST_NOFORK=1` runs them in one process as before.
- `Net.poll(reads, accepts, writes, timeout_ms)`: one task can serve many connections
  (an event loop without a `race` per event); `TcpConn.write_some(bs)` writes what the
  socket takes without waiting.
- `Clock.now_ns()` (monotonic nanoseconds) and `DateTime.iso_ms()` (fixed-width ISO
  text with milliseconds, which sorts in time order).
- Using a reserved word (`exists`, `forall`, `match`, ...) as a name says so.
- `Fs`: `create_dir`, `create_dir_all`, `remove_dir`, `rename`, `stat`/`lstat` (a
  `FileInfo`), `symlink`, `read_link`, `set_mode`, `sync` (fsync), `truncate` and
  `read_range` (part of a file).
- Package `sqlite`: `Db.error_code()`, `Db.busy_timeout(ms)` and result-code constants;
  repeated statements are kept prepared (32 per connection), about 4x faster lookups.
- `TcpConn.read_bytes(max)` and `TcpConn.write_bytes(bs)` for binary protocols;
  `TcpConn.read` keeps a character split between packets whole.
- `--sanitize` (AddressSanitizer + UBSan) and `--sanitize=thread` for `run`, `test`,
  `build` and `bench`: checks the runtime, generated C and linked C code.
- Constants may hold struct literals of non-generic structs and read their fields
  (`const ORIGIN: Point = Point { x: 0, y: 0 }`, `const W: Int = BOX.hi.x`).
- `bench "name" { ... }` blocks and `pg bench`: calibrated, optimized micro-benchmarks
  reporting the median time per iteration; `black_box(x)` keeps the optimizer from
  removing or folding the measured work.
- `pg test --coverage`: line coverage of the program's files (uncalled functions
  included), with LCOV output for editors and coverage services.
- The MCP tool `pg_packages` searches the package index for agents; `pg_doc` with
  `module: "std"` lists the standard modules. The website has a Packages page.
- A line starting with `&&` or `||` continues the condition above it; `pg fmt` indents
  continuation lines (after a trailing operator or before `&&`/`||`) one level deeper.
- `Fs.is_dir`, `Str.trim_start`, `Str.trim_end`; `http.status_text` knows every standard
  status code.
- A test may take the program's `Io`: `test "name" (io: Io) { ... }`.
- A struct literal may name a type alias of the struct (`type Q = P; Q { x: 1 }`).
- A closure whose body ends in a statement returns `()` (`fn(x: Int) { let _ = f(x) }`).
- Twenty more first-party packages in `packages/`, all in the index (`pg add NAME`):
  bindings `compress` (xz, bzip2), `crypto` (OpenSSL: SHA-2, HMAC, AES-256-GCM, PBKDF2),
  `tls` (HTTPS client), `png`, `xml` (expat) and `yaml` (libyaml); and in PG `web`
  (router and middleware on `std.http`), `uuid`, `datetime`, `stats`, `matrix`, `graph`,
  `diff`, `markdown` (CommonMark), `template` (Mustache), `semver`, `log`, `term`, `glob`
  and `config` (.env, INI).
- Tuple patterns nest in `let`, `var` and `for`: `for (i, (k, v)) in pairs.enumerate()`.
- `Str.is_empty`, `Result.unwrap_err` and `Result.err`.
- An array literal receiver takes the expected element type: `let k: [UInt8] = [11].repeat(3)`.

- Standard library modules `std.toml` (configuration files), `std.encoding` (hex, Base64,
  Base64url, percent encoding), `std.hash` (SHA-256, HMAC-SHA-256, CRC-32, FNV-1a),
  `std.random` (a seeded, platform-independent xoshiro256** generator), `std.collections`
  (min-heap, bit set, `counts`, `most_common`, `group_by`, `unique`, `chunks`),
  `std.bigint` (arbitrary-precision integers) and `std.text` (wrapping, dedent, case
  conversion, Levenshtein distance, grouped number formatting).
- First-party packages in `packages/`: `sqlite` (SQL databases with `?` parameters) and
  `zlib` (compression and checksums), wrapping the system libraries.
- Git dependencies take `dir = "SUBDIR"` (`pg add --dir`) for a package inside a
  repository, fetched with a partial, sparse clone; a `pg add` whose result does not
  parse leaves `pg.toml` unchanged.
- A package index (`packages/index.toml`, built into the compiler): `pg search [TERM]`
  lists the first-party packages and `pg add NAME` adds one with the grants it lists.
- `inout` extern parameters may be arrays of fixed-width integers, such as a `[UInt8]`
  byte buffer that C fills.
- `checked_add`, `checked_sub`, `checked_mul`, `checked_pow` return `Option[Int]`.
- `main` runs on a 256 MiB stack (`PG_STACK_MB`): deep recursion no longer overflows
  debug builds first.
- `libs = ["sqlite3"]` in `pg.toml` links system libraries (dependencies need `unsafe`).
- `if let`, `while let`, the unit pattern `()`, `\u{...}` escapes, `Self` in impl
  expressions, explicit type arguments on static calls (`Page[User].from_json(j)`).
- Prelude: `xs.get(i) -> Option`, `HashMap.update`, `Int.MIN`/`MAX` for every integer type,
  `Int.pow`, `char_count`, `pad_left`/`pad_right` and their `_with` forms, `words`,
  `sort_by`, `take`/`skip`, `expect_panic`, `Float.to_fixed`, `[UInt8].utf8_lossy`.
- `std.json` keeps integers exact (`Integer` variant); `derive(Json)` round-trips `Int`.
- Verifier: the ranges of integer types are known (`UInt8` is `0..=255`, `Int` is 64
  bits, `x.to_uint8()` is in range once checked), so `x.to_int() * 1000` on a `UInt8`
  needs no overflow check.
- Verifier: constants up to 2^66 (so `Int.MIN`/`Int.MAX` in contracts can be proved);
  `char_count` and `len` of string literals are evaluated.
- Verifier: array bounds are proved and release builds drop proved checks; monotonic loop
  invariants are inferred; integer fields of literals are known.
- Tools: `pg facts` (program facts as JSON, `--compare` for change review), `pg guide`,
  `pg test --filter`, `pg query calls`/`members`, LSP call hierarchy, MCP resources (the
  language card and docs), `pg mcp` tools `pg_facts`, `pg_guide`, `pg_doc`.
- Property tests generate struct parameters field by field and shrink them.
- Verifier: struct fields assigned through `inout` (`s.f = v`, `s.f[i] = v`) are known
  after the assignment, and a callee's `ensures` holds after a call with `inout`
  arguments; array reads are congruent (`i == j` gives `a[i] == a[j]`) and see earlier
  stores; `&`, `|`, `^`, `>>`, `<<` by a constant, `std.min`/`max`/`clamp` have facts;
  Bool loop invariants are kept; `forall` over a small constant range is checked index by
  index. The five repros in `notes/repros/verify_*.pg` are now proved.
- `pg run --profile` measures CPU time instead of inferring it from the sample count
  (the kernel delivers samples every ~4 ms, not every 1 ms); closures show as
  `<closure main.main:12>` in profiles and stack traces.

### Changed (performance)

- `Str.find`, `contains` and `replace` jump between candidate first bytes with `memchr`
  (they compared at every offset, and `replace` copied one byte per call), and reading a
  file checks UTF-8 eight ASCII bytes at a time: a `lines()` + `contains` scan of 28 MB
  went from 80 to 45 ms.
- The verifier proves that a loop index stays below a length known before the loop
  (a hash-table probe `i = (i + 1) & mask`, a ring index `(i + 1) % n`), so such loops
  lose their bounds and overflow checks; `HashMap` hashes a new key once and rebuilds
  without comparing keys (the `hashmap` benchmark: 1.35x -> 1.02x C).
- `std.hash` SHA-256 runs at the speed of portable C (50 MB: 395 ms -> about 210 ms, C
  about 210 ms): `UInt32` words, local working variables, rotations.
- Constant tables of numbers or booleans are static data in the generated C: a use is a
  constant address (no first-use construction, no atomic load, no retain or release).
- The verifier bounds a counter bumped at most once per iteration of a loop over an
  array or a range by the trip count, so `count += 1` in `for x in xs` loses its
  overflow check and such loops vectorize; loops over arrays get invariant inference.
- Faster checking: candidate bounds that keep weakening are widened (kite: 28 inference
  rounds -> 6), and formulas too large to split into cases are rejected before any case is
  built. `pg check` on a program importing `std.time` 2.2 s -> 0.07 s; the apps compile
  2-5x faster with the same checks removed. `PG_VERIFY_TIMES=MS` reports functions
  whose verification takes MS ms or more.
- Loop versioning: an innermost `for i in lo..hi` whose array indexes are `i`, `i + k`
  or `i - w` (offsets the body does not change) checks the whole range once and runs an
  unchecked, vectorizable copy; out-of-range loops run the checked copy and panic as
  before. A heat-equation stencil went from 2.8x to 1.06x the time of C.
- Release builds use GCC's `-O3` vectorizer cost model (was `very-cheap`): loops that
  need an aliasing check are vectorized (sieve 1.4x, pipeline 1.4x faster).
- `xs.pop()` copies its element inline (was a `memcpy` call).
- Index arithmetic in loops loses its overflow check: the verifier knows that a length is
  at most 2^57 and proves sums within ±2^62 (was ±2^52), so `i += 1` under
  `i < xs.len()` and `xs[i + 7]` are plain C. `hash.crc32` went from 13 to 9 ms per
  16 MiB (plain C slice-by-8: 8.3 ms).
- `import a.b.{X}` and `import a.b.*` explain that PG imports modules only and show
  the qualified name to use (`b.X`) instead of "expected module name".
- Diagnostics name a std module's types as imported (`std.cli.Spec`), not by the
  internal prefix (`std_cli.Spec`).
- `Map.iter()` walks the tree lazily instead of collecting every entry first: a loop
  that stops early costs only what it visits, and a full walk is ~1.7x faster.
- Tasks: finished tasks' stacks are reused (64 per thread) and x86-64 Linux switches with
  the runtime's own routine instead of `swapcontext` (`pg build` adds
  `-fcf-protection=none` there): a `race` over 64 connections per event went from 417 to
  44 us.
- `Float` to text (`to_str`, interpolation, `json`) uses Ryu: about 46 ns instead of about
  1 us per 17-digit value. The text is the same, except for 46 powers of two (such as
  2^-1017) where the old search printed 17 digits although 16 read back the same Float.
- A constant array literal is built by one function per distinct literal (numbers from
  static C data), not expanded at each use: a 2048-entry table used 8 times made 2.9 MB
  of C and minutes of `gcc -O3`; now 180 KB and 0.25 s.
- `xs.concat(ys)` compiles as `xs + ys`, so `buf = buf.concat(part)` appends in place
  (400 appends of 64 KiB: 1750 ms -> 12 ms).
- `Map.remove` rebalances only where a level dropped (Andersson's AA deletion) and takes
  the successor in one walk: 1.4x faster on random removals (random 400k of 800k keys:
  1.08 s -> 0.6-0.8 s). `Map` is still 3.7x slower than Rust's `BTreeMap` on lookups
  (a binary tree, one key per node).
- The prover tries a lemma only when its premise is about atoms of the case at hand: a
  SHA-like loop of bit operations is checked in 0.7 s instead of 3.2 s, with the same
  proofs on the test programs, benchmarks, std and packages.
- The verifier checks the independent parts of a context apart (facts sharing no atom),
  so unrelated case splits no longer multiply: a 60-function program went from over a
  minute to 2.7 s.
- Only the standard-library functions a program can reach are verified: `pg check` of a
  program importing `std.toml`, `std.hash` and `std.bigint` went from 0.86 s to 0.04 s,
  and of a program with no imports from 0.29 s to 0.02 s (the prelude is no longer
  verified whole).
- Lower peak memory: a variable is released right after the last statement that
  mentions it instead of at the end of its block (Perceus-style drop at last use), and
  pooled blocks are carved from 64 KB slabs, so they carry no `malloc` header. binarytrees
  went from 100 MB to 34.5 MB peak (Rust: 35 MB) and from 0.85 s to 0.67 s.
- `[Float]` sorts with a typed merge sort, like `[Int]`.
- `split` and `lines` about 25% faster (no push overhead, shared one-character pieces).
- An array literal of literals (every `const` array) is built once and shared;
  copy-on-write copies it for whoever changes it (a table read in a loop: 2 s -> 9 ms).
- Iterator chains over arrays fuse into one loop (17x on the pipeline benchmark).
- Enum nodes, small strings and small arrays come from per-size free lists; enums with
  plain payloads are values (binarytrees 1.27 s -> 0.77 s).
- `xs = xs + ys` appends in place when `xs` is unique; closures take consumed parameters
  owned, so folds with an array accumulator are linear.
- `Map` is a balanced AA tree; `HashMap` keeps a hash tag per slot; `[Int]` has a typed
  sort; array element access uses a constant element size.
- One-byte ASCII strings are immortal; `for line in s.lines()` streams.
- Uniqueness through `inout`: a function that uses an `inout` parameter only for element
  reads and writes, `len`/`push`/`pop`/`sort`, scalar fields and calls that do the same
  keeps the arrays reachable from it through struct fields unique. Its copy-on-write
  checks move to the call site (once, and none at all from another such function, so
  recursion has none) or to its entry (queens -23%, towers -10%, permute -10% in
  instructions).
- Borrowed cursors: a local that only walks a borrowed list or tree (`cur = rest`) takes
  no reference count (list 942k -> 318k instructions per iteration).
- Parameters matched and then consumed (`Some(p) => { var q = p; q.a[i] = 1 }`) are taken
  owned, so the binding is unique and the write does not copy.
- `match` without guards is an `if`/`else` chain; releasing an enum node inlines the
  count test and calls the free path out of line; a slot taken by `match` is written back
  through the same pointer; a matched unique node whose fields are all bound is freed at
  once (towers 1.16M -> 0.57M instructions per iteration).
- Copy-on-write and free-list misses run out of line (no saved registers on the common
  path); `push` is inlined with the element size known (iterator pipeline -26%); array
  headers use a counter type distinct from `Int`, so element stores do not force their
  reload; small functions are marked `inline`; an `inout` array written more than once is
  made unique once on entry; an exact slice pattern (`[x]`, `[a, b]`) on a unique array
  takes its elements over instead of copying them.
- `[x, ..rest]` matched on an array that `rest` then replaces (`q = rest`) drops the front
  in place instead of copying the tail; an array literal stored into a unique small array
  reuses its buffer, and `[]` stored back into a slot just taken reuses the taken array;
  an index checked earlier in a straight-line block is not checked again (redundant
  bounds-check elimination); bounds checks are one unsigned compare; small constant
  `for` ranges are unrolled; an `inout` element argument counts as a write for the
  uniqueness hoisting (richards 16.8M -> 9.1M, list 300k -> 233k instructions per
  iteration).
- `[Int]` sorts of 1024 elements or more use an LSD radix sort that skips constant bytes
  (sort benchmark 0.33 s -> 0.15 s, below Rust's `sort` in instructions).
- The verifier infers facts about the whole program and uses them only to remove
  overflow and bounds checks (contracts are still judged from their own clauses): bounds
  on the integer parameters and the array parameters' lengths of functions whose every
  call is known (Houdini, as in ESC/Java), bounds on `Int` results and on array results'
  lengths, and object invariants on struct fields (`Int` values, array lengths) checked
  at every write. An `inout` array parameter that a function only indexes keeps its
  length across calls; an element passed `inout` (`&a[i]`) leaves the array's length as
  it was. A `len()` proved constant becomes the constant (constant loop bounds). permute
  323k -> 235k, sieve 138k -> 80k, queens 148k -> 92k, nbody 155M -> 133M instructions
  per iteration.
- Enums that cannot contain themselves are values (a tag and a union passed like a
  struct), not reference-counted cells; a recursive enum's cell is reused by a
  constructor anywhere in the arm that frees it; small functions get copies that borrow
  consumed parameters the caller keeps (no retain/release around the call); `x += k` on
  an `inout` integer is an add in memory and a jump on overflow; `[x].repeat(n)` of a
  plain value fills the new array directly (storage 2.08M -> 1.06M).
- `--release` uses `-O3` with GCC 12 or later (without procedure cloning, with the cheap
  vectorizer cost model, with a larger budget before a function counts as large) and
  `-fno-math-errno` with every compiler (`sqrt` is one instruction); free lists hold
  addresses as integers, so a node freed and one allocated soon after are seen as the
  same block (towers 506k -> 473k).
- `inout` struct parameters are unpacked, as objects are in Spec# and Boogie: their
  inferred field bounds may be broken between writes and are checked where the value is
  used whole, at loop boundaries and on return; the bounds the two branches of an `if`
  give a field are kept as plain facts; inferred bounds may also bound the sum of two
  integer parameters (`from + to` in `towers`, octagon-style); `x.abs()` of an argument
  bounded away from the most negative integer has no check; an index in an `inout`
  argument (`&balls[j]`, `s.tasks[t].wkq.push(q)`) or in a `match` or `if let` on a place
  (`if let [p, ..rest] = s.tasks[c].q1`) is proved like one in an assignment (bounce
  132k -> 125k, towers 473k -> 459k, richards 6.92M -> 6.77M).
- A small array used as a queue (`[x, ..rest]` at the front, `push` at the back) grows to
  16 elements before its live elements are moved back to the start, instead of moving
  them at every `push` once full; `[x, ..rest]` drops the front with the element size
  known (richards 6.77M -> 6.42M, towers 459k -> 452k).

### Fixed

- With GCC 15, the message of a panic caught with `__catch_panic` came back empty when it
  was over 103 bytes long.
- Builds running at the same time no longer fail when one prunes the shared build cache
  while another is about to link an object from it.
- `Float` arithmetic gives the same bits on every machine: GCC no longer fuses
  `a * b + c` into one FMA on ARM64 or on x86-64 systems whose compiler targets
  x86-64-v3 (C builds get `-ffp-contract=off`).
- When two operands can both panic (`(a + b) - (c * c)` with both overflowing), every
  build reports the leftmost one; GCC builds could report the other, as C leaves the
  order of a call's arguments open.
- `pg bench` builds with GCC 14, and programs build for WASI again (`Fs.sync` used
  `open` without `<fcntl.h>` there).
- WASI: a stack deeper than 64 KB (one `read_file` was enough) overwrote the program's
  data without an error. Programs now link a 1 MB stack placed first in memory, so an
  overflow traps. Programs build for `wasm32-wasi-threads` again.
- macOS and Windows: closing a listener from another thread now ends an `accept` blocked
  on it (it used to block for ever).
- Windows: `read_at`/`write_at` leave the file position alone; two threads running
  `Proc.run` at once no longer hand each other's pipes to their children; network errors
  say what went wrong instead of "Unknown error"; `port()` of an IPv6 listener is right.
- `par_map` called in a loop leaked memory and slowed down quadratically (each worker
  thread took a new 64 KB slab; free lists were walked at every thread exit).
- A copy of a `File`, `TcpConn` or `TcpListener` kept working after another copy was
  closed, on whatever the OS opened next under the same descriptor number (a write
  through a stale `File` copy landed in another file). Resources are now handles into a
  generation-checked table: every copy sees the close, and a close wakes a call blocked
  on it in another thread. Cost: about 20-40 ns per call.
- A `threads_io` thread that ran tasks leaked its task scheduler when it ended (found by
  LeakSanitizer in jobq), and the task stack size was cached with a data race (TSan).
- Sockets were inherited by programs started with `Proc` (a child kept a closed
  listener's port open); they are now close-on-exec, like files and pipes.
- Pipes made by `Proc.run`/`exec` were inherited by programs that other threads started
  at the same moment, so a reader could wait for an unrelated program to exit; they are
  now close-on-exec.
- `pg fmt` indented an argument list opened at the end of a method-chain line
  (`.command(` / `cli.app(...)` / `)`) one level too little, and its closing bracket two.

- A file whose name is not UTF-8 can be opened, renamed and told apart: names from the
  OS (`list_dir`, `read_link`, arguments, environment) keep each bad byte b as U+10FE00 + b,
  and paths given to `Fs` and `Proc.run` turn those characters back into bytes. They
  used to become U+FFFD, which named no file.
- `pg run prog.pg ARG` no longer panics when ARG is not UTF-8.
- `x.to_u8()`, `x.to_i32()`, `x.to_f64()`, `x.to_usize()` and similar Rust spellings get
  "PG calls this `to_uint8`" (`to_int32`, `to_float`, `to_int`) instead of a bare
  "no method".
- `pg bindgen` binds `T *` followed by a length as `inout [T]` for every fixed-width
  element type (a `uint8_t *` buffer C fills); it used to skip all but `[Int]` and
  `[Float]`.
- Coverage counted the last line of a function's last branch (an `else` that never ran)
  as run, because the function's return carried its line; the code after an `if`,
  `match` or loop now belongs to that statement's line.
- `std.toml.parse` panicked on valid documents with a 4-byte character in a string
  (`x = "😀"`) or after a value (`x = 0` followed by `"😀" = 1`): a keyword check sliced
  through the character.
- `io.exit` releases what the calling function owns first, so `--sanitize` builds no
  longer report a value held by the exiting function as a direct leak.
- `std.hash.crc32` and `crc32_bytes` are about 3x faster (eight bytes per step; `crc32`
  no longer copies the string); `crc32_update_range` hashes part of an array in place.
- Output printed before a program blocks (in `net.poll`, `sleep_ms`, a read or an
  accept) is flushed first: a server's "listening on ..." written to a pipe or a log file
  used to appear only when the buffer filled or the program ended.
- `pg emit-c f.pg | head` (and `doc`, `guide`, `explain`, `check`, ...) panicked with
  "Broken pipe" when the reader stopped early; they now end quietly.
- `pg fmt`: a line ending in `|` or `&` inside an expression is continued one level
  deeper, like other operators (it was pulled back to the statement's column); the body
  of a closure that starts on the line closing the previous one (`}, fn(x) {`) is no
  longer indented one level too deep. Six files formatted the old way were reformatted.
- `Fs.read_range(p, offset, len)` returned up to 4 bytes when `len` was below 4.
- The runtime called `pthread_getattr_np` without a declaration (glibc declares it only
  under `_GNU_SOURCE`): GCC 14, where that is an error, could not build any program.
  An e2e test compiles the generated C with GCC 14's errors.
- `pg test --sanitize`: tests that run tasks or panic on purpose reported false leaks.
- `pg test --coverage` works when two packages link C files of the same name.
- Under valgrind a leak-free program reported "possibly lost" blocks (the storage of the
  thread that runs `main`, and slab interiors), so `valgrind --error-exitcode` failed
  every PG program; it now gets a clean report.
- `pg test` no longer loses every later test and the summary when one test crashes.
- `write_file`, `write_bytes` and `append_file` reported `Ok` when the write failed (a
  full disk): every `fwrite`/`fflush`/`fclose` failure is now an `Err`. `read_file` and
  `read_bytes` on a directory, or after an I/O error, return `Err` instead of a short `Ok`.
  `read_bytes` reads straight into the array (no second copy).
- `sqlite` package: text with U+0000 was cut at the NUL when bound and when read; text
  now crosses with its length.
- **Memory safety:** a local read in an interpolation on an early-return path and then
  captured by closures was moved into the first closure, leaving the next one a null
  string (crash). A pending last-use move no longer outlives its statement, and a
  capture never consumes one (`tests/run/capture_after_interp_return.pg`).
- A segmentation fault that is not a stack overflow is reported as such (with a hint to
  run `--sanitize`), instead of "most likely a stack overflow" (Linux/glibc).
- `pg run --profile` could crash at exit on deep recursion: the sampler read frames that
  the optimizer had published before filling them, or whose stack slot inlined code had
  reused. Frame pushes and pops are now ordered with compiler fences in profile builds.
- An `unsafe extern` declaration of a function the C headers also declare (`llabs`,
  the SPEC's own example) failed to compile with GCC (`int64_t` vs `long long`):
  externs are now declared under PG's own name bound to the symbol with an asm label.
- `unsafe extern` functions can be used as function values (wrapped in a closure).
- `std.http`: a HEAD request is answered with the head a GET would get (its
  `Content-Length`) and no body; the client reads no body for HEAD, 1xx, 204 and 304.
- `pg fmt` and `pg fmt --check` report a file that does not parse (with the parse
  error) and leave it untouched, instead of reindenting it or calling it unformatted.
- `pg audit` lists functions that take a `TcpListener` or `TcpConn` (network use), also
  inside arrays, tuples and generic types.
- `pg test` runs only the program's tests, not those of the std modules it imports.
- `pg fmt` no longer indents the closing `}` of a block argument in the middle of a call
  deeper than the line that opened it.
- `sort` followed by `push` could overflow the heap (scratch buffer capacity).
- Every runtime allocation is checked.
- `==` follows IEEE for NaN inside `Option`, `Result` and boxed enums.
- Struct literal fields are evaluated in the order written; the index of a compound
  assignment is evaluated once.
- `--link` flags go after a package's `link` files, so `--link -lsqlite3` links.
- The compiler runs on a 256 MiB thread stack (debug builds overflowed Windows' 1 MiB
  stack); the Windows language server no longer hangs.
- Diagnostics: every independent error is reported; failed `requires` points at the
  call; prelude panics point at the caller's line; many hints for habits from other
  languages.
