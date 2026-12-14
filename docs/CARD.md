# PG in one page (for coding agents)

PG compiles to C. It is statically typed, memory-safe, and has no null, no exceptions
and no GC. Every `pg` block below is checked by `tools/card/check_card.py`.

## A whole program

```pg
struct Item { name: Str, qty: Int }

enum Cmd { Add(Item), Remove(Str), Clear }

fn apply(inout stock: [Item], c: Cmd) {
    match c {
        Add(it) => stock.push(it),
        Remove(n) => stock = stock.filter(fn(it) { it.name != n }),
        Clear => stock = [],
    }
}

fn total(stock: [Item]) -> Int
    ensures result >= 0
{
    var t = 0
    for it in stock { t += it.qty.max(0) }
    t
}

fn main(io: Io) {
    var stock: [Item] = []
    apply(&stock, Add(Item { name: "nut", qty: 3 }))
    apply(&stock, Add(Item { name: "bolt", qty: 5 }))
    apply(&stock, Remove("nut"))
    io.println("{stock.len()} item(s), total {total(stock)}")
}
```

## Everyday code

```pg
fn parse_all(lines: [Str]) -> Result[[Int], Str] {
    var out: [Int] = []
    for l in lines {
        match l.trim().parse_int() {
            Some(n) => out.push(n),
            None => return Err("not a number: {l}"),
        }
    }
    Ok(out)
}

fn main(io: Io) -> Result[(), Str] {
    let xs = parse_all(["3", " 4", "5"])?
    let evens = xs.filter(fn(x) { x % 2 == 0 })
    let sq = xs.map(fn(x) { x * x })
    io.println("{xs} {evens} {sq} sum={xs.sum()}")
    for i in 0..xs.len() { io.println("{i}: {xs[i]}") }
    for (i, x) in xs.enumerate() { if x > 3 { io.println("big at {i}") } }

    var counts: HashMap[Str, Int] = HashMap.new()
    for w in "a b a c a".split(" ") { counts.update(w, 0, fn(c) { c + 1 }) }
    io.println("a={counts.get_or("a", 0)}")

    var m: Map[Int, Str] = Map.new()
    m.set(2, "two")
    m.set(1, "one")
    io.println("{m.keys()}")
    if let Some(v) = m.get(2) { io.println(v) }

    let o: Option[Int] = xs.find(fn(x) { x > 4 })
    io.println("{o.unwrap_or(0)} {o.is_some()}")

    var sb = StrBuilder.new()
    for x in xs { sb.push(x.to_str()) }
    io.println(sb.to_str() + " " + "abc".slice(1, 3) + " " + "x".repeat(3))
    io.println("braces: \{literal\}")
    let f = 2.5
    io.println("{f.to_fixed(1)} {(7).to_float() / 2.0} {(3.9).to_int()}")
    Ok(())
}
```

## Rules that differ from other languages

| You may write | In PG |
|---|---|
| `String`, `i64`, `f64`, `bool`, `Vec<T>`, `null`, `nil` | `Str`, `Int`, `Float`, `Bool`, `[T]`, `None` (`Option[T]`) |
| `Option<T>`, `Vec::new()`, `a::b` | `Option[T]`, `[]`, `a.b` |
| `x as f64`, `x.length`, `len(x)`, `x ** 2` | `x.to_float()`, `x.len()`, `x.len()`, `x.pow(2)` |
| `let mut x`, `x++` | `var x`, `x += 1` |
| `fn f(x: &mut Vec<i32>)` / `f(&mut v)` | `fn f(inout xs: [Int])` / `f(&v)` |
| `\|x\| x + 1`, `lambda x: x + 1`, `x => x + 1` | `fn(x) { x + 1 }` |
| `loop { }`, labelled `break 'outer` | `while true { }`; no labels: `return` from a helper fn |
| `f"{x}"`, `` `${x}` ``, `format!("{}", x)` | `"{x}"` (any expression inside braces) |
| `"{{"` for a literal brace | `"\{"` and `"\}"` |
| `xs.map(f)` as a statement | E0326: use the result (`ys = xs.map(f)`) |
| a `Result` as a statement | E0325: handle it, `?` it, or `let _ = r` |
| `0..n` as a value | only in `for`; elsewhere `range(0, n)` |
| `s[i]` on a string | `s.slice(a, b)`, `s.chars()`, `s.byte_at(i)` |
| `print(x)`, `console.log(x)` | `io.println("{x}")`: I/O needs the `Io` value from `main` |
| `Math.max(a, b)`, `math.sqrt(x)` | `max(a, b)`, `x.sqrt()`; `import std.math` for `math.PI` |
| a global variable | none: pass values, or `const N: Int = 10` for constants |
| `x = y` aliasing a list | copies (value semantics): changing `x` never changes `y` |
| a closure that mutates a captured `var` | E0310: return the new value instead |
| `[x; n]`, `[x] * n` | `[x].repeat(n)` |
| `g = m.get_or(k, []); g.push(x); m.set(k, g)` | copies `g` each time (quadratic): `m.update(k, [], fn(g) { var a = g; a.push(x); a })` |
| `var b = bs[i]; b.xs.push(x); bs[i] = b` | copies each time: write in place, `bs[i].xs.push(x)` |
| `match` with `_ =>` | fine; `match` must be exhaustive |
| `a < b < c` | `a < b && b < c` |

Integer overflow, out-of-bounds indexing and failed contracts panic with
`file:line:col`; `/` and `%` follow C (truncate toward zero). To handle overflow
instead, `a.checked_add(b)` (and `_sub`, `_mul`, `_pow`) returns `Option[Int]`.

## Contracts and tests

```pg
fn clamp(x: Int, lo: Int, hi: Int) -> Int
    requires lo <= hi
    ensures lo <= result && result <= hi
{
    if x < lo { lo } else if x > hi { hi } else { x }
}

test "clamp" {
    assert(clamp(5, 0, 3) == 3)
    assert(clamp(-1, 0, 3) == 0)
}

fn main(io: Io) {
    io.println("{clamp(7, 1, 4)}")
}
```

`requires`/`ensures` are proved at compile time where the verifier can and checked at
run time otherwise (`pg verify` says which). `pg test` also runs 100 generated inputs
against every function with a contract.

## Generics, traits, std.json, loop invariants

```pg
import std.json

struct Stack[T] { items: [T] }

impl Stack[T] {
    fn new() -> Stack[T] { Stack { items: [] } }
    fn push(inout self, x: T) { self.items.push(x) }
    fn peek(self) -> Option[T] { self.items.last() }
}

trait Named { fn name(self) -> Str }

struct Dog { age: Int }

impl Named for Dog { fn name(self) -> Str { "dog aged {self.age}" } }

fn largest[T: Ord](xs: [T]) -> Option[T] { xs.sorted().last() }

fn names(text: Str) -> Result[[Str], Str] {
    var out: [Str] = []
    match json.parse(text)? {
        json.Array(items) => for it in items {
            if let Some(json.Text(s)) = it.get("name") { out.push(s) }
        },
        _ => return Err("not an array"),
    }
    Ok(out)
}

fn sum_to(n: Int) -> Int
    requires 0 <= n && n <= 1000
    ensures result >= 0
{
    var s = 0
    var i = 0
    while i <= n
        invariant s >= 0 && i >= 0
    {
        s += i
        i += 1
    }
    s
}

fn main(io: Io) {
    var st = Stack[Int].new()
    st.push(4)
    let all: [dyn Named] = [Dog { age: 3 }]
    io.println("{st.peek()} {all[0].name()} {largest([2, 9, 4])} {sum_to(10)}")
    io.println("{names("[\{\"name\": \"ann\"\}]")}")
    let (q, r) = (17 / 5, 17 % 5)
    io.println("{q} {r}")
}
```

`impl Stack[T]`, never `impl[T]`. Variants of an imported enum are qualified
(`json.Text(s)`). `Json` is exactly `Null`, `Boolean(Bool)`, `Integer(Int)`,
`Number(Float)`, `Text(Str)`, `Array([Json])`, `Object([(Str, Json)])`. `Str` methods:
`len split trim contains starts_with ends_with find` (`Option[Int]`) `to_lower to_upper
parse_int parse_float` (`Option`) `chars` (each a one-character `Str`) `words lines
replace repeat slice`; a free `parse_int(s)` or `str(x)` does not exist.

## The loop for an agent

1. `pg check --json FILE.pg`: diagnostics with codes and exact fix edits.
2. `pg fix FILE.pg`: apply the machine-applicable fixes.
3. `pg explain E0xxx`: what an error means, with an example.
4. `pg test FILE.pg`, then `pg run FILE.pg` (`--release` for speed).
5. `pg query members FILE.pg LINE COL`: the methods of the value at a position.

The same tools are MCP tools under `pg mcp` (`pg_check`, `pg_fix`, `pg_run`, `pg_test`,
`pg_query`, `pg_doc`, ...). Full reference: `docs/SPEC.md`, `docs/PRELUDE.md`,
`docs/ERRORS.md`, `docs/AGENTS.md`.
