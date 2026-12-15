# PG

PG is a small, statically typed, memory-safe programming language that compiles to C.
It is an attempt to take what the 2026 state of the art says a language *should* have
and put it in one coherent, deliberately small design:

> **Beta.** PG 0.6 is a beta: the language and the standard library are complete
> enough for real programs, and twelve of them are in [`apps/`](apps/PROJECTS.md). It
> is not yet stable. [`STABILITY.md`](STABILITY.md) says what may still change and how,
> and [`apps/KNOWN_LIMITATIONS.md`](apps/KNOWN_LIMITATIONS.md) says what PG does not do
> yet. Please report bugs as GitHub issues, with the smallest program that shows them.

- **Memory safety without a garbage collector or a borrow checker.** PG uses
  *mutable value semantics*: every variable owns its value, there are no
  first-class references, and mutation of a caller's value is explicit (`inout` / `&x`).
  Arrays are reference-counted and copy-on-write, so values are cheap to pass around.
- **No null, no exceptions.** `Option[T]` and `Result[T, E]` with `?` propagation;
  `match` is checked for exhaustiveness and unreachable arms.
- **Capabilities instead of ambient authority.** A function can only do I/O if it is
  handed an `Io` value. `main(io: Io)` is the root of all effects, so a function's
  signature tells you whether it can touch the console, files, clock or randomness.
  `pg audit` prints a capability report for a program and its modules.
- **Traits with coherent implementations.** `trait` / `impl Trait for Type`, default
  methods, static methods (`T.default()`), bounds on generics; `Eq`, `Ord`, `Show` and
  `Hash` are ordinary traits that are derived automatically and can be overridden.
  `@derive(Json, Ord, Default)` writes JSON encoding/decoding, orderings and default values
  for your own types, generic ones included; `const` items are evaluated at compile time.
- **Structured parallelism and tasks.** `par_map`, `par` and `par_all` run work on all
  cores and return only when every task has finished; value semantics means tasks share no
  mutable state, so there are no data races by construction. `concurrently`, `race` and
  `with_timeout` run I/O tasks as coroutines on an event loop, with cancellation and no
  function colouring.
- **Contracts, invariants and tests in the language.** `requires` / `ensures` clauses,
  loop `invariant`s, `decreases` termination measures and `forall` / `exists` over index
  ranges are proved at compile time when the verifier can, and checked at run time
  otherwise; `Float` contracts are proved from sound interval bounds that account for NaN,
  infinities and rounding. `lemma`s are proofs (induction included) that cost nothing at run time. `test "name" { ... }` blocks
  run with `pg test`.
- **Refinement types.** `type Nat = Int where self >= 0`: parameters, results, bindings
  and fields of a refinement type are checked by the verifier where possible and at run
  time otherwise; with `PG_Z3=1` open obligations also go to an SMT solver.
- **Checked arithmetic and bounds.** Integer overflow, out-of-bounds indexing and failed
  contracts panic with `file:line:col` instead of corrupting memory. An overflow check
  the verifier proves can never fail (from `requires`, conditions and loop bounds) is
  left out of the executable.
- **Machine-friendly by design.** One obvious way to write things, a canonical formatter
  (`pg fmt`), stable error codes with fix hints and explanations (`pg explain`), JSON
  diagnostics with exact fix edits (`--json`, `pg fix`), and an MCP server (`pg mcp`)
  for AI coding agents.
- **Systems-ready.** Fixed-width integers (`Int8` … `UInt32`) stored in their width, bitwise operators, and `[UInt8]` byte buffers, all overflow-checked.
- **Fast to run and to build.** Monomorphized generics and C output put it within a small
  factor of hand-written C. Debug builds go through tcc when it is installed, large
  programs are split into C units compiled in parallel, and builds are cached by content.
- **Batteries included.** `import std.json`, `std.regex` (linear-time, no catastrophic
  backtracking), `std.http` (client and server), `std.time`, `std.path`, `std.math`, `std.csv`,
  `std.cli` (argument parsing with generated help), `std.toml`, `std.encoding` (hex, Base64,
  percent), `std.hash` (SHA-256, HMAC, CRC-32, FNV-1a), `std.random` (seeded, reproducible),
  `std.collections` (heap, bit set, counting), `std.bigint` and `std.text` ship inside the compiler; `Set`, `StrBuilder` and lazy iterators are in the prelude; `io.proc()` runs
  other programs.
- **Portable.** Native executables, WASI preview 1 modules, WASI preview 2 components and
  wasi-threads modules whose parallel code runs on threads.

The design rationale, with sources, is in [`docs/DESIGN.md`](docs/DESIGN.md); the
language reference is in [`docs/SPEC.md`](docs/SPEC.md) and the standard prelude in
[`docs/PRELUDE.md`](docs/PRELUDE.md); the underlying research notes
are in [`research_notes/`](research_notes/).

## Quick start

PG needs a C compiler (`cc`, gcc or clang) to build programs. Install a released
compiler (Linux, macOS, Windows; x86-64 and ARM64):

```sh
curl -fsSL https://github.com/Protsky/PGcoding-/releases/latest/download/install.sh | sh
pg run examples/hello.pg
```

While PG is in beta, its releases are GitHub pre-releases, which `latest` skips: name
one with `PG_VERSION`, as in
`curl -fsSL https://github.com/Protsky/PGcoding-/releases/download/v0.6.0-beta.1/install.sh | PG_VERSION=v0.6.0-beta.1 sh`.
On Windows, `install.ps1` does the same. To build from source you need Rust (1.85+,
edition 2024):

```sh
cargo build --release
./target/release/pg run examples/hello.pg
```

```pg
fn main(io: Io) {
    io.println("Hello, world!")
    let xs = [1, 2, 3]
    let doubled = xs.map(fn(x) { x * 2 })
    io.println("doubled = {doubled}, sum = {doubled.sum()}")
}
```

```
Hello, world!
doubled = [2, 4, 6], sum = 12
```

## Commands

| Command | What it does |
|---|---|
| `pg run [FILE.pg] [-- args]` | compile and run |
| `pg build [FILE.pg] [-o out]` | compile to a native executable |
| `pg check [FILE.pg]` | type-check only |
| `pg test [FILE.pg] [--filter TEXT]...` | run the file's `test` blocks (those whose name contains one of the TEXTs) |
| `pg fmt [FILE.pg] [--check]` | format in place (or check formatting) |
| `pg fix [FILE.pg]` | apply the compiler's machine-applicable fixes until the file checks |
| `pg query KIND FILE.pg ...` | symbols, hover, definition, references, members of a value's type, calls (and the tests that reach a function), checked rename, as JSON |
| `pg facts [FILE.pg] [--compare OLD.json]` | API, capabilities, contracts, proofs and tests as JSON; flags what a change weakened |
| `pg doc [FILE.pg]` | print Markdown API docs from `///` comments |
| `pg audit [FILE.pg]` | report which modules use `Io` and `unsafe extern`, and what each package is granted (only for a program that type-checks) |
| `pg verify [FILE.pg]` | show which contracts and invariants are proved at compile time |
| `pg emit-c [FILE.pg]` | print the generated C |
| `pg new NAME [--lib]` | create a package |
| `pg add NAME --path DIR \| --git URL [--rev REV] [--allow io,unsafe]` | add a dependency |
| `pg add NAME --version REQ [--registry R]` | add a package from a registry |
| `pg fetch` / `pg update` | fetch dependencies as locked / re-resolve them and rewrite `pg.lock` |
| `pg keygen` / `pg publish` / `pg owner add KEY` / `pg yank VERSION [--undo]` | sign and publish releases to a registry (a directory or a git repository), grant owners, yank (signed) |
| `pg registry serve DIR [--port N]` | host a registry over HTTP; clients use `--registry sparse+http://HOST:PORT` |
| `pg explain E0xxx` | explain an error code, with an example (`--list` lists them) |
| `pg doc [FILE.pg] --html DIR` | write HTML API docs |
| `pg site DIR [--wasm pg.wasm]` | write the language website, with the in-browser playground |
| `pg playground [--port N]` | serve the website and run playground programs as sandboxed WebAssembly |
| `pg lsp` | run the language server on stdin/stdout |
| `pg mcp` | run a Model Context Protocol server, so AI agents can check, run, test, format and verify PG code |

Inside a package, the file argument can be left out: the manifest's entry file is used,
and `pg fmt` formats all of `src/`.

Options: `--release` (optimize with `-O3` under GCC 12 or later, else `-O2`),
`--profile` (run optimized and print where the CPU time went, by PG function and by
runtime operation such as `runtime: malloc` or `runtime: float formatting`, plus folded
stacks for flame graphs), `--no-contracts` (drop `requires`/`ensures` checks), `--json`
(machine-readable diagnostics), `--cc COMPILER`, `--link FILE` (C code for `extern`
functions), `--target wasm32-wasi | wasm32-wasip2 | wasm32-wasi-threads`. `PG_THREADS=N`
sets the number of worker threads used by parallel code; `PG_NO_CACHE=1` turns off the
build cache and `PG_UNITS=N` sets the number of parallel C units.

## A short tour

### Values, not references

```pg
fn main(io: Io) {
    var a = [1, 2, 3]
    var b = a          // b is an independent value (copied lazily)
    b.push(4)
    io.println("{a} {b}")   // [1, 2, 3] [1, 2, 3, 4]
}
```

Mutating a caller's variable is visible at the call site:

```pg
fn push_twice(inout xs: [Int], v: Int) {
    xs.push(v)
    xs.push(v)
}

fn main(io: Io) {
    var xs = [1]
    push_twice(&xs, 7)
    io.println("{xs}")      // [1, 7, 7]
}
```

The *law of exclusivity* rules out aliasing: passing the same variable as `inout`
twice is a compile error.

```
error[E0323]: the same variable is passed as `inout` twice
  --> swap.pg:9:15
  |
9 |     swap(&x, &x)
  |               ^
  = help: an `inout` argument must be the only access to its variable during the call (law of exclusivity)
```

### Structs, enums, generics, pattern matching

```pg
struct Point {
    x: Int,
    y: Int,
}

impl Point {
    fn add(self, other: Point) -> Point {
        Point { x: self.x + other.x, y: self.y + other.y }
    }

    fn scale(inout self, k: Int) {
        self.x *= k
        self.y *= k
    }
}

enum Shape {
    Circle(Float),
    Rect(Float, Float),
    Empty,
}

fn area(s: Shape) -> Float {
    match s {
        Circle(r) => 3.14159 * r * r,
        Rect(w, h) => w * h,
        Empty => 0.0,
    }
}

fn largest[T: Ord](xs: [T]) -> Option[T] {
    xs.maximum()
}
```

Forgetting a case is an error, with the missing pattern spelled out:

```
error[E0342]: `match` is not exhaustive: `Blue` is not covered
```

### Errors as values

```pg
fn safe_div(a: Int, b: Int) -> Result[Int, Str] {
    if b == 0 {
        return Err("division by zero")
    }
    Ok(a / b)
}

fn compute(a: Int, b: Int, c: Int) -> Result[Int, Str] {
    let x = safe_div(a, b)?
    let y = safe_div(x, c)?
    Ok(x + y)
}
```

`main` may return `Result[(), E]`; an `Err` is printed and the process exits with status 1.

### Contracts and tests

```pg
fn isqrt(n: Int) -> Int
    requires n >= 0
    ensures result * result <= n
{
    var r = 0
    while (r + 1) * (r + 1) <= n {
        r += 1
    }
    r
}

test "isqrt" {
    assert(isqrt(17) == 4)
}
```

```
$ pg test isqrt.pg
test isqrt ... ok
test contract of `isqrt` (100 generated cases) ... ok
2 passed, 0 failed
```

Every function with a contract also gets a *property test* for free: `pg test` calls it
with generated inputs that satisfy its `requires`, checks its `ensures`, and shrinks any
failure to a minimal counterexample (`abs_val(x = -1)`).

Refinement types put such contracts into signatures:

```pg
type Nat = Int where self >= 0

fn dec(n: Nat) -> Nat { n - 1 }     // pg test: the result must be Nat, fails for dec(n = 0)

let k: Nat = -3                     // error[E0364]: this value can never satisfy its type
```

`pg verify` shows what the compiler proved: proved checks are removed from the
executable, refuted ones are compile errors, and the rest stay as run-time checks. Loops
can state invariants, and contracts can quantify over index ranges:

```pg
fn triangle(n: Int) -> Int
    requires n >= 0
    ensures 2 * result == n * (n - 1)
{
    var s = 0
    for i in 0..n invariant 2 * s == i * (i - 1) {
        s = s + i
    }
    s
}

fn sum_nonneg(xs: [Int]) -> Int
    requires forall i in 0..xs.len(): xs[i] >= 0
    ensures result >= 0
{
    var s = 0
    for i in 0..xs.len() invariant s >= 0 {
        s = s + xs[i]
    }
    s
}
```

Both functions are proved: their invariants and `ensures` clauses cost nothing at run
time.

`decreases` proves that recursion and loops terminate, and a `lemma` is a proof that is
checked by the compiler and erased from the program. Recursion in a lemma is induction:

```pg
fn sum_to(n: Int) -> Int
    requires n >= 0
    decreases n
{
    if n == 0 { 0 } else { n + sum_to(n - 1) }
}

lemma gauss(n: Int)
    requires n >= 0
    ensures 2 * sum_to(n) == n * (n + 1)
    decreases n
{
    if n > 0 {
        gauss(n - 1)
    }
}

fn fast_sum(n: Int) -> Int
    requires n >= 0
    ensures result == sum_to(n)
{
    gauss(n)
    n * (n + 1) / 2
}
```

### Closures and the prelude

```pg
fn make_adder(n: Int) -> fn(Int) -> Int {
    fn(x) { x + n }
}

fn main(io: Io) {
    let words = "the quick brown fox jumps over the lazy dog".split(" ")
    var counts: Map[Str, Int] = Map.new()
    for w in words {
        counts.set(w, counts.get_or(w, 0) + 1)
    }
    let long = words.filter(fn(w) { w.len() > 4 })
    io.println("{counts.get_or("the", 0)} {long} {make_adder(2)(40)}")
}
```

### Lazy iterators

```pg
fn main(io: Io) {
    let odd_squares = count_from(1).map(fn(x) { x * x }).filter(fn(x) { x % 2 == 1 })
    io.println("{odd_squares.take(5).to_array()}")     // [1, 9, 25, 49, 81]
    for (i, w) in ["a", "b"].iter().enumerate() {
        io.println("{i}: {w}")
    }
}
```

`Iter[T]` is lazy and can be infinite; `for` works over iterators, maps and any type with
an `iter()` method.

### Traits

```pg
trait Shape {
    fn area(self) -> Float
    fn name(self) -> Str
    fn describe(self) -> Str {            // default method
        "{self.name()} with area {self.area()}"
    }
}

struct Circle { r: Float }

impl Shape for Circle {
    fn area(self) -> Float { 3.14159 * self.r * self.r }
    fn name(self) -> Str { "circle" }
}

fn total[T: Shape](xs: [T]) -> Float {
    xs.fold(0.0, fn(acc, s) { acc + s.area() })
}

struct Version { major: Int, minor: Int }

impl Ord for Version {                    // custom ordering: <, sort, maximum use it
    fn cmp(self, other: Self) -> Int {
        if self.major != other.major { self.major - other.major } else { self.minor - other.minor }
    }
}
```

Implementations are coherent: at most one `impl` of a trait per type, and only in the
module of the trait or of the type.

The compiler can also write impls for you, and evaluate constants:

```pg
import std.json

const MAX_USERS: Int = 16 * 1024

@derive(Json, Ord)
struct Release { major: Int, minor: Int, notes: Option[Str] }

let text = r.to_json().stringify()                    // {"major":1,"minor":2,"notes":null}
let back = Release.from_json(json.parse(text)?)?      // errors say where: "Release.minor: expected an integer, ..."
let latest = sorted(releases).last()
```

### Hash maps

```pg
var ages: HashMap[Str, Int] = HashMap.new()
ages.set("ada", 36)
ages.set("alan", 41)
io.println("{ages.get_or("ada", 0)} {ages}")   // 36 {"ada": 36, "alan": 41}
```

`HashMap` keeps insertion order (`remove` moves the last entry into the gap) and works for any key type with `Hash` (every `Eq`
type gets one derived). Each probe slot keeps 31 bits of the key's hash next to the
entry's index, so a lookup compares keys only when those bits match (string-keyed
lookups ran about 1.9x faster with this). The ordered `Map[K: Ord, V]` is also available.

### Standard library

```pg
import std.http
import std.json
import std.regex

fn main(io: Io) {
    let r = http.get(io.net(), "http://127.0.0.1:8080/items").unwrap()
    let items = json.parse(r.body).unwrap()
    let id = regex.compile("^item-(\\d+)$").unwrap()
    for it in items.as_array().unwrap_or([]) {
        match id.captures(it.as_str().unwrap_or("")) {
            Some(groups) => io.println("id {groups[1].unwrap()}"),
            None => {}
        }
    }
}
```

Modules are listed in the [spec](docs/SPEC.md#standard-library-modules); they are written
in PG and their tests run with the compiler's.

### Parallelism

```pg
fn fib(n: Int) -> Int { if n < 2 { n } else { fib(n - 1) + fib(n - 2) } }

fn main(io: Io) {
    let xs = [30, 31, 32, 33].par_map(fib)          // one task per element, all cores
    let (a, b) = par(fn() { fib(30) }, fn() { fib(31) })
    io.println("{xs} {a + b}")
}
```

Parallel calls are *structured*: they return only after every task has finished, and a
panic in any task is re-raised in the caller. Closures capture copies of values, so tasks
cannot race on shared state; reference counts become atomic only in programs that use
parallelism. `par_map_io` hands the `Io` capability to tasks that need it.

### Modules and packages

```pg
import lib.geom            // loads lib/geom.pg next to this file (or in src/ of a package)
import lib.geom as g

fn main(io: Io) {
    let v = geom.Vec2 { x: 3.0, y: 4.0 }
    io.println("{v.len()}")
}
```

Only `pub` items are visible outside their module.

A package is a directory with a `pg.toml`:

```toml
[package]
name = "app"
version = "0.1.0"

[dependencies]
geometry = { path = "../geometry" }
logger = { git = "https://example.com/logger.git", rev = "v1.2.0", allow = ["io"] }
```

`import geometry` loads the dependency's `src/lib.pg`, `import geometry.shapes` its
`src/shapes.pg`. `pg.lock` pins every dependency to a commit and a SHA-256 checksum of
its sources. Dependencies get **no capabilities by default**: a dependency module that
mentions `Io` or `unsafe` is rejected (E0600 / E0601) unless the manifest grants it with
`allow`, and grants only shrink down the dependency tree. `pg audit` shows the result.
[`packages/`](packages/README.md) holds first-party packages around C libraries
(`sqlite`, `zlib`), taken from this repository with `dir = "packages/sqlite"`.

### Editor support

`pg lsp` is a Language Server Protocol server: diagnostics as you type, hover with types
and doc comments, go to definition, find references, rename, inlay hints for inferred
types, quick fixes, completion after `.`, document symbols and formatting.
Any LSP-capable editor can use it; for example in Neovim:

```lua
vim.lsp.start({ name = "pg", cmd = { "pg", "lsp" }, root_dir = vim.fs.root(0, { "pg.toml", ".git" }) })
```

### AI agents

`pg mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server with the
tools `pg_check`, `pg_fix`, `pg_query`, `pg_rename`, `pg_facts`, `pg_run`, `pg_test`,
`pg_fmt`, `pg_verify`, `pg_explain`, `pg_guide`, `pg_doc`, `pg_packages` and `pg_audit`, which take a file path or inline source (`pg_run` also takes
`release`, `stdin` and `max_output_bytes`). `pg_guide` (and `pg guide`) returns
[a one-page reference](docs/QUICKREF.md) whose every example is tested, the first call
for an agent new to PG; `pg_doc` with `module: "language"` returns the full reference. Diagnostics carry exact text edits for
mechanical fixes (`"fixes"` in `--json` output), shared by `pg fix`, `pg_fix` and the
language server's quick fixes ([the recommended agent loop](docs/AGENTS.md)). `pg query` (and `pg_query`) gives symbols, types,
definitions, references and call graphs (with the tests that reach a function) as JSON; `pg query rename` (and `pg_rename`) renames across
modules and refuses a rename that would not type-check or would make a name refer to
something else (shadowing). `pg facts` (and `pg_facts`) snapshots each function's
signature, capabilities, contracts and proof status and the program's tests; compared
with a snapshot from before a change, it warns about removed tests or `ensures`, checks
moved to run time, new capabilities and public API breaks. For example, in Claude Code:

```sh
claude mcp add pg -- pg mcp
```

### Website and playground

```sh
cargo build --release --target wasm32-wasip1        # the compiler as WebAssembly
pg site site --wasm target/wasm32-wasip1/release/pg.wasm
pg playground                                       # http://localhost:8080/playground/
```

`pg site` writes the website: this guide, the language reference, the prelude, the
standard library's API, the error index and the playground. In the playground the
compiler runs in the browser (check, verify, format, show the C), with examples and
shareable links. Running a program needs `pg playground`, which compiles it to
WebAssembly and runs it with no file system access, an empty environment, a time limit
and capped output (`--native` runs it natively instead, for local use only). A static
copy of the site, such as the one `.github/workflows/pages.yml` publishes on GitHub
Pages, has no server: there, Run shows each example's output as recorded when the site
was built. CI builds the site as an artifact.

### Hosting a registry

```sh
pg registry serve /srv/pg-registry --port 8090      # put a TLS proxy in front of it
pg add json5 --version 1 --registry sparse+https://registry.example.com
pg publish --registry sparse+https://registry.example.com
```

The server keeps the same layout as a directory registry and accepts a change only if
it extends the package's signed history: owners granted by the chain, releases and yanks
signed by an owner, archives matching their signed checksums. It holds no keys and has no
accounts; an owner's signing key is the credential.

## Performance

Eleven programs, each written in PG, C, C++ and Rust with the same algorithm and output,
are timed by [`bench/run.py`](bench/run.py). The table shows median seconds of 7 runs on
one machine (lower is better). C and C++ are built with `-O3`, the same level as PG's
release builds. The full table, the compilers and the flags are in
[`bench/RESULTS.md`](bench/RESULTS.md).

| Benchmark | PG | C | C++ | Rust | PG / C |
|---|---|---|---|---|---|
| fib | 0.002 | 0.015 | 0.016 | 0.024 | 0.14x (see note) |
| sieve | 0.128 | 0.120 | 0.119 | 0.085 | 1.07x |
| nbody | 0.214 | 0.227 | 0.218 | 0.160 | 0.94x |
| spectral | 0.384 | 0.394 | 0.387 | 0.413 | 0.97x |
| mandelbrot | 0.859 | 0.879 | 0.872 | 0.907 | 0.98x |
| fannkuch | 0.190 | 0.171 | 0.157 | 0.188 | 1.11x |
| binarytrees | 0.893 | 1.244 | 1.368 | 1.237 | 0.72x (see note) |
| hashmap | 0.141 | 0.150 | 0.363 | 0.150 | 0.94x |
| strings | 0.027 | 0.032 | 0.043 | 0.033 | 0.84x |
| sort | 0.106 | 0.461 | 0.245 | 0.124 | 0.23x |
| pipeline | 0.143 | 0.171 | 0.202 | 0.108 | 0.84x |

Every row is at most 1.11x C. The geometric mean is 0.82x, leaving out fib and
binarytrees, which are explained below.

- PG is faster than C on sort, because C's `qsort` calls its comparison through a
  pointer.
- It is about as fast on spectral, nbody, mandelbrot, strings, hashmap and pipeline.
  pipeline is an iterator chain that PG compiles into one loop.
- It is up to 1.11x slower on fannkuch and sieve.

Timings on this shared machine move by 10-30% between runs. That is why the gaps that
mattered were also checked with exact instruction counts (callgrind), as recorded in
[`apps/BENCHMARKS.md`](apps/BENCHMARKS.md). PG keeps checked arithmetic, bounds checks
and reference counting in release builds, where the C versions check nothing. It leaves
out only the checks its verifier proves can never fail. There is no garbage collector
and no runtime beyond a small C header.

Two rows need a note:

- **fib**: GCC merges repeated calls of a pure function in the C that PG generates. The
  row does not show faster calls.
- **binarytrees**: PG's runtime recycles freed nodes, while the C version calls `malloc`
  for each one.

The PG spectral also states its index ranges as preconditions. All three are explained in
[`bench/RESULTS.md`](bench/RESULTS.md).
`bench/py/` has Python versions of fib and sieve for scale (0.86 s and 3.5 s).
Run `python3 bench/run.py --write` to reproduce the table on your machine.

## Built with PG

Twelve programs, written to find what PG gets wrong. Most are tested against an
independent reference (SQLite, Python, C, Rust, GNU grep) and under AddressSanitizer
and UndefinedBehaviorSanitizer.
[`apps/BUGS.md`](apps/BUGS.md) lists the 110 problems in PG found during this work, with
how each was fixed and tested.

| App | What it is | Lines |
|---|---|---:|
| [colq](apps/colq/) | columnar CSV query engine with SQL (joins, aggregation, external sort), checked against SQLite | 6,941 |
| [kvd](apps/kvd/) | HTTP key-value service with a write-ahead log, 10k connections | 4,620 |
| [tracker](apps/tracker/) | issue tracker on SQLite, with migrations and crash recovery | 4,610 |
| [kite](apps/kite/) | compiler for a small typed language: type checker, bytecode VM, fuzzer | 3,463 |
| [snap](apps/snap/) | content-addressed backup tool (SHA-256, zlib, parallel) | 3,410 |
| [jobq](apps/jobq/) | job queue: HTTP API, worker threads, processes, SQLite | 1,892 |
| [pkgm](apps/pkgm/) | package manager: semver, backtracking resolver, atomic installs | 1,699 |
| [rex](apps/rex/) | Python's regular expressions in linear time, and a grep that takes 1.3-2.3x GNU grep's time | 1,684 |
| [ledger](apps/ledger/) | double-entry bookkeeping on SQLite | 1,654 |
| [sim](apps/sim/) | Barnes-Hut gravity, the heat equation, a queueing simulation (same bits as C and Rust) | 985 |
| [lisp](apps/lisp/) | a Scheme interpreter | 812 |
| [logstat](apps/logstat/) | parallel log analyser | 192 |

## Implementation

The compiler is about 20k lines of Rust with no dependencies:

| File | Role |
|---|---|
| `src/lexer.rs` | tokens, string interpolation, automatic semicolons |
| `src/parser.rs` | recursive descent + precedence climbing |
| `src/check.rs`, `src/check/` | name resolution, bidirectional type inference, generics, exhaustiveness (Maranget's usefulness algorithm), `inout` / exclusivity rules |
| `src/codegen.rs` | monomorphization and C generation with reference counting and copy-on-write |
| `src/build.rs` | the build cache and parallel compilation of C units |
| `runtime/pg_runtime.h` | the runtime: strings, arrays, panics, checked arithmetic, I/O, the thread pool |
| `std/prelude.pg` | the standard prelude, written in PG |
| `src/fmt.rs` | the formatter |
| `src/tools.rs` | `pg doc` and `pg audit` |
| `src/verify.rs` | static contract verification (symbolic execution + Fourier–Motzkin) |
| `src/fiv.rs` | interval bounds of `Float` values for the verifier (rounding-exact, NaN-aware) |
| `src/lastuse.rs` | last-use moves and owned-parameter inference (feeds Perceus-style reuse) |
| `src/uniq.rs` | moves copy-on-write uniqueness checks of array writes out of loops |
| `src/pkg.rs` | manifests, lockfile, dependency resolution, checksums |
| `src/registry.rs`, `src/ed25519.rs` | the package registry and its signatures (SHA-512, Ed25519) |
| `src/lsp.rs`, `src/json.rs` | the language server and `pg query` (checked renames) |
| `src/mcp.rs` | the MCP server for AI agents |
| `src/facts.rs` | `pg facts`: program facts and change review |

Tests: `cargo test` runs every program in `tests/run` against its expected output, every
file in `tests/errors` against its expected error code, the `test` blocks in `tests/test`,
and checks that all PG sources are formatted. The stress programs (`tests/run/stress_*.pg`)
run thousands of random array, string, map and tree operations; their expected output comes from
independent Python models in `tests/models`, and a test checks that the two agree. `PG_ASAN=1 cargo test` repeats the run with
AddressSanitizer and UndefinedBehaviorSanitizer to catch leaks and memory errors in the
generated code, and the parallel programs under ThreadSanitizer. Further tests cover
packages (lockfile, checksums, capability grants), the registry (signatures, tampering,
untrusted keys, git registries, signed yanks), the WebAssembly targets (`PG_WASM=1`,
`PG_WASM_P2=1`, `PG_WASM_THREADS=1`) and the language server.

## Status

PG 0.6 is a beta. It has a standard library (JSON, regex, HTTP, time, paths, processes,
TOML, CSV, hashing, big integers), refinement types, property tests derived from
contracts, an optional SMT backend, `@derive` and compile-time constants, a website with
an in-browser playground, an HTTP registry server and an MCP server. It also has
fine-grained capabilities, tasks with cancellation on an event loop, statically verified
contracts, loop invariants and quantifiers, last-use moves and in-place reuse, C interop
with strings, structs, callbacks and `inout` arrays, WebAssembly targets (WASI preview 1,
preview 2 components, threads), cached and parallel builds, and a registry with signed
releases and yanks.

The roadmap is in [`docs/DESIGN.md`](docs/DESIGN.md#roadmap), and the record of the
validation work is in [`apps/`](apps/PROGRESS.md). That record covers each app built,
what it found and the measurements.

Memory safety and freedom from data races are properties of the design (outside
`unsafe extern`), not a machine-checked proof: they hold only as far as the compiler and
its C runtime are correct. Those are tested with AddressSanitizer, UndefinedBehaviorSanitizer,
ThreadSanitizer, valgrind, fuzzing and randomized stress programs, which still find bugs
(for example a heap overflow when an array was sorted and then grown, fixed in 0.5).
