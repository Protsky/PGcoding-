# PG in one page

A compact reference for writing PG when you already know Rust, Swift, TypeScript or
Python: what is the same, what differs, and the mistakes the compiler will point out.
`pg guide` prints this page (MCP: `pg_guide`). Every program below is run by the test
suite and prints the output shown after it. The full rules are in [SPEC.md](SPEC.md),
the prelude in [PRELUDE.md](PRELUDE.md).

## A program

```pg
fn main(io: Io) {
    let name = "PG"
    var n = 2
    n += 1
    io.println("hello {name}, {n * 2} \{braces\}")
}
```

```text
hello PG, 6 {braces}
```

- `main` receives the root capability `Io`; there is no global I/O.
- `let` is immutable, `var` mutable. Semicolons are optional (a newline ends a statement).
- Strings interpolate `{expr}`; a literal brace is `\{` (not `{{`).
- Types: `Int` (64-bit, overflow panics), `Float`, `Bool`, `Str` (UTF-8), `[T]`,
  tuples `(A, B)`, `Option[T]`, `Result[T, E]`, `Map[K, V]`, `HashMap[K, V]`, `Set[T]`.
  Generic arguments use square brackets.

## Functions, structs, enums, methods

```pg
struct Point { x: Int, y: Int }

enum Shape {
    Dot,
    Circle(Int),
    Rect(Int, Int),
}

impl Point {
    fn origin() -> Point { Point { x: 0, y: 0 } }
    fn dist2(self) -> Int { self.x * self.x + self.y * self.y }
    fn shift(inout self, dx: Int) { self.x += dx }
}

fn area(s: Shape) -> Int {
    match s {
        Dot => 0,
        Circle(r) => 3 * r * r,
        Rect(w, h) if w == h => w * w,
        Rect(w, h) => w * h,
    }
}

fn main(io: Io) {
    var p = Point.origin()
    p.shift(3)
    io.println("{p} {p.dist2()} {area(Rect(2, 5))} {area(Circle(1))}")
}
```

```text
Point { x: 3, y: 0 } 9 10 3
```

- The last expression of a block is its value; `return` is for early exits.
- `match` is exhaustive and an expression; arms may have guards.
- A method that changes its receiver takes `inout self`; the variable must be a `var`.
- Every type can be printed, compared with `==` and hashed without a derive.

## Values, not references

```pg
fn bump(inout n: Int) { n += 1 }

fn main(io: Io) {
    let a = [1, 2, 3]
    var b = a
    b.push(4)
    var k = 1
    bump(&k)
    io.println("{a} {b} {k}")
}
```

```text
[1, 2, 3] [1, 2, 3, 4] 2
```

- Assignment copies the value (lazily: copy on write), so `a` never sees `b`'s change.
- A function changes a caller's variable only through an `inout` parameter, and the call
  marks it with `&`.
- There are no null pointers, no `&T` references, no lifetimes and no garbage collector:
  values are reference counted and freed deterministically.

## Loops, closures and collections

```pg
fn main(io: Io) {
    let xs = [5, 3, 8, 1]
    var total = 0
    for x in xs { total += x }
    for i in 0..xs.len() {
        if i == 1 { continue }
    }
    var j = 0
    while j < 3 { j += 1 }
    let k = 10
    let big = xs.filter(fn(x) { x > 2 }).map(fn(x) { x + k })
    let sum = xs.iter().filter(fn(x) { x % 2 == 1 }).fold(0, fn(a, x) { a + x })
    for (i, x) in xs.enumerate() {
        if i == 0 { io.println("first {x}") }
    }
    var m: Map[Str, Int] = Map.new()
    m.set("b", 2)
    m.set("a", 1)
    io.println("{total} {j} {big} {sum} {xs.sorted()} {m.get("a")} {m.keys()}")
}
```

```text
first 5
17 3 [15, 13, 18] 9 [1, 3, 5, 8] Some(1) ["a", "b"]
```

- Ranges are `lo..hi` (exclusive) and `lo..=hi`. There is no `loop`: write `while true`.
- Closures are `fn(x) { ... }` (types optional when inferred); they capture by value and
  cannot assign captured variables. Named functions can be passed as values.
- `xs.map(f)` and `xs.filter(f)` are eager; `xs.iter()` gives a lazy `Iter`. A chain
  from `xs.iter()` to a consumer compiles to a single loop.
- `Map` keeps keys sorted; `HashMap` does not. `m.get(k)` returns an `Option`.

## Errors: Option, Result and `?`

```pg
fn parse_pair(s: Str) -> Result[(Int, Int), Str] {
    let parts = s.split(",")
    if parts.len() != 2 { return Err("expected two numbers") }
    let a = parts[0].trim().parse_int().ok_or("bad first number")?
    let b = parts[1].trim().parse_int().ok_or("bad second number")?
    Ok((a, b))
}

fn main(io: Io) {
    io.println("{parse_pair("3, 4")} {parse_pair("3")} {parse_pair("x,1")}")
    match parse_pair("10,20") {
        Ok((a, b)) => io.println("{a + b}"),
        Err(e) => io.println("error: {e}"),
    }
    let first: Option[Int] = [7, 8].first()
    if let Some(v) = first { io.println("{v}") }
    io.println("{first.unwrap_or(0)} {[1].get(5).is_none()}")
}
```

```text
Ok((3, 4)) Err("expected two numbers") Err("bad first number")
30
7
7 true
```

- `?` returns early with the `Err` (or `None`); `unwrap()` panics with the error.
- Panics (failed `assert`, out-of-bounds index, overflow, `unwrap` on `None`) stop the
  program with the source line and, in debug builds, a stack trace.

## Contracts and tests

```pg
fn clamp_index(i: Int, n: Int) -> Int
    requires n > 0
    ensures result >= 0 && result < n
{
    if i < 0 { 0 } else if i >= n { n - 1 } else { i }
}

fn main(io: Io) {
    io.println("{clamp_index(-5, 10)} {clamp_index(42, 10)}")
}

test "clamps" {
    assert(clamp_index(3, 4) == 3)
}
```

```text
0 9
```

- `requires` / `ensures` are checked; the verifier proves what it can at compile time
  (`pg verify`) and keeps a run-time check for the rest. `pg test` runs `test` blocks and
  derives property tests from contracts; a test that needs I/O takes `(io: Io)`;
  `pg test --coverage` reports the lines no test ran; `--sanitize` builds with
  AddressSanitizer and UBSan (`--sanitize=thread`: ThreadSanitizer).
- `bench "name" { black_box(f(black_box(n))) }` and `pg bench` measure optimized code.

## Capabilities and concurrency

```pg
fn total_len(fs: Fs, paths: [Str]) -> Int {
    var n = 0
    for p in paths {
        match fs.read_file(p) {
            Ok(text) => n += text.len(),
            Err(_) => n += 0,
        }
    }
    n
}

fn main(io: Io) {
    io.println(total_len(io.fs(), ["/nonexistent/file"]))
    let squares = [1, 2, 3, 4].par_map(fn(x) { x * x })
    let both = concurrently(io, [fn(io: Io) -> Int { 1 }, fn(io: Io) -> Int { 2 }])
    io.println("{squares} {both}")
}
```

```text
0
[1, 4, 9, 16] [1, 2]
```

- A function can do I/O only if it receives a capability (`Io`, or a narrower `Fs`,
  `Net`, `Clock`, `Rand`, `Env`, `Console`): the signature shows what it may touch.
  Capabilities cannot be stored in a `var`, a field or a closure.
- `par_map`, `par` and `par_all` run in parallel on copies of their inputs (no data
  races); `concurrently`, `race` and `with_timeout` run tasks on an event loop.

## Habits from other languages

Each snippet below is checked by the test suite, after `let xs = [1]`, `let x = 1.5` and
`let c = true`, and gives the error shown.

| Written | In PG | The compiler says |
|---|---|---|
| `let a = null` | `None` (an `Option`) | E0309, with a fix |
| `let f = x as Int` | `x.to_int()`, `n.to_float()` | E0100, with help |
| `io.println("{x:.2}")` | `"{x.to_fixed(2)}"` | E0100, with help |
| `io.println("{{")` | `"\{"` | E0004, with a fix |
| `loop { break }` | `while true { ... }` | E0100, with help |
| `let a = [0; 5]` | `[0].repeat(5)` | E0100, with help |
| `let n = xs.length` | `xs.len()` | E0311, with a fix |
| `let n = xs.size()` | `xs.len()` | E0333, with help |
| `let y = c ? 1 : 2` | `if c { 1 } else { 2 }` | E0100, with help |
| `let s: String = ""` | `Str` | E0200, with a fix |
| `let v: Vec[Int] = []` | `[Int]` | E0200, with help |
| `let k = 1; k = 2` | `var k = 1` | E0310, with a fix |
| `for (i, y) in xs { }` | `for (i, y) in xs.enumerate() { }` | E0306, with help |

`pg check --json FILE.pg` reports every error with a stable code, a `help` line and
machine-applicable `fixes`; `pg fix FILE.pg` applies them; `pg explain CODE` explains one.
