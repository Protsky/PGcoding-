# PG language reference (v0.1)

This document describes the language as implemented by the compiler in this repository.
Where the implementation and this text disagree, it is a bug in one of them.

## 1. Lexical structure

- Source files are UTF-8 with the extension `.pg`.
- Comments: `// line comment`. `/// doc comment` attaches to the next item and is
  used by `pg doc`.
- Identifiers: `[A-Za-z_][A-Za-z0-9_]*`. Types and enum variants start with an uppercase
  letter by convention; struct literals require an uppercase name.
- Keywords: `fn let var if else while for in match return break continue struct enum
  impl test import as pub requires ensures extern unsafe inout true false _`.
- Integer literals: `42`, `1_000_000`, `0xff`. Float literals: `3.14`, `1e9`, `2.5e-3`.
  A float literal always has a `.` or an exponent; integers never silently become floats.
- String literals: `"..."` with escapes `\n \t \r \0 \\ \" \{ \}` and interpolation
  `"{expr}"`. Any expression is allowed inside braces, including nested string literals.
  Interpolated values must implement `Show`.

### Automatic semicolons

There are no semicolons. A newline ends a statement when the previous token can end an
expression (an identifier, literal, `)`, `]`, `}`, `return`, `break`, `continue`), and
the newline is not inside `(` or `[`. Two exceptions keep common layouts working:

- a line that starts with `.` continues the previous expression (method chains);
- `}` followed by a newline and `else` continues the `if`.

`pg fmt` produces the canonical layout: four-space indentation, one blank line at most,
trailing commas in multi-line lists.

## 2. Types

| Type | Meaning |
|---|---|
| `Int` | 64-bit signed integer; overflow panics |
| `Float` | 64-bit IEEE float |
| `Bool` | `true` / `false` |
| `Str` | immutable UTF-8 string |
| `()` | the unit type |
| `[T]` | growable array, value semantics, copy-on-write |
| `(A, B, ...)` | tuple |
| `fn(A, B) -> R` | function value (closure) |
| `Option[T]`, `Result[T, E]` | prelude enums |
| `Map[K, V]` | prelude ordered map (`K: Ord`) |
| `Io` | the I/O capability |
| `Never` | the type of `return`, `break`, `panic(...)`; coerces to any type |

There is no null, no implicit numeric conversion (`n.to_float()`, `x.to_int()`), and no
subtyping. Strings cannot be indexed; use `chars()`, `byte_at(i)` or `slice(a, b)`.

### Structs

```pg
/// A point on the plane.
pub struct Point {
    x: Int,
    y: Int,
}

let p = Point { x: 1, y: 2 }
```

Fields are read with `p.x` and assigned with `p.x = 3` when `p` is a `var`. A struct may
not contain itself directly (error E0206); recursion goes through an enum.

### Enums

```pg
pub enum Tree[T] {
    Leaf,
    Node(Tree[T], T, Tree[T]),
}
```

Variant names are module-level names. They are written unqualified (`Leaf`,
`Node(l, v, r)`) or qualified by their type (`Tree.Leaf`, `Tree.Node(l, v, r)`), in
expressions and in patterns. A variant constructor with fields is also a function value:
`xs.map(Some)`.

### Generics and bounds

Functions, structs, enums and impls take type parameters in brackets: `fn id[T](x: T) -> T`.
Type arguments are inferred. Three built-in bounds exist:

- `Eq`: `==` and `!=`. Every type except functions and `Io` is `Eq`.
- `Ord`: `<`, `<=`, `>`, `>=` and sorting. `Int`, `Float`, `Bool`, `Str`, and arrays and
  tuples of `Ord` types are `Ord`. `Ord` implies `Eq`.
- `Show`: string interpolation and `to_str()`. Every type except functions and `Io`.

Generic code is monomorphized: each instantiation compiles to specialized C.

## 3. Bindings and mutation

```pg
let x = 1        // immutable
var y = 2        // mutable
y += x
let (a, b) = (1, "one")
```

### Value semantics

Every variable holds its own value. Assigning or passing a value never creates an alias:
after `var b = a`, mutating `b` never changes `a`. Arrays and enum payloads share storage
under the hood and are copied lazily when one side is mutated (copy-on-write). There are
no references, pointers, or global variables.

### `inout` parameters

A parameter marked `inout` lets the callee mutate the caller's variable. The caller must
pass a mutable place prefixed with `&`:

```pg
fn bump(inout n: Int) { n += 1 }

var c = 0
bump(&c)
bump(&c)       // c == 2
```

- The argument must be a `var`, or a field or element path rooted in one (`&p.x`, `&xs[i]`).
- **Law of exclusivity:** two `inout` arguments of one call may not share a root
  variable (E0323), and while a call has an `inout` argument, the other arguments are
  evaluated to independent values first.
- Methods that mutate their receiver declare `inout self`; the receiver is passed
  implicitly (`xs.push(1)` requires `xs` to be a `var`).
- Closures capture by value and cannot mutate captured variables (E0310).

## 4. Functions

```pg
pub fn clamp[T: Ord](x: T, lo: T, hi: T) -> T
    requires lo <= hi
{
    if x < lo { lo } else if x > hi { hi } else { x }
}
```

- The last expression of a block is its value. `return e` returns early.
- A function without `-> T` returns `()`.
- `pub` makes an item visible to importing modules.
- Uniform call syntax: `f(x, y)` can be written `x.f(y)` when no method of that name exists.

### Contracts

`requires` conditions are checked on entry; `ensures` conditions are checked on exit, with
the return value bound to `result`. A failed check panics with the contract text and the
location of the call. `--no-contracts` removes the checks.

### Lambdas

```pg
let add = fn(a: Int, b: Int) -> Int { a + b }
let inc = fn(x) { x + 1 }       // parameter types inferred from context
```

## 5. Impl blocks

```pg
impl Point {
    pub fn origin() -> Point { Point { x: 0, y: 0 } }   // static: Point.origin()
    pub fn norm1(self) -> Int { self.x.abs() + self.y.abs() }
    pub fn shift(inout self, dx: Int) { self.x += dx }
}

impl Map[K: Ord, V] { ... }   // generic impl with bounds
```

## 6. Expressions and statements

Operator precedence, from loosest to tightest:

| Level | Operators |
|---|---|
| 1 | `\|\|` |
| 2 | `&&` |
| 3 | `==` `!=` |
| 4 | `<` `<=` `>` `>=` (not chainable: `a < b < c` is error E0104) |
| 5 | `+` `-` |
| 6 | `*` `/` `%` |
| 7 | unary `-` `!` |
| 8 | call, method call, field, index, `?` |

`+` also concatenates strings and arrays. Integer `/` and `%` panic on division by zero
and on overflow.

Control flow:

```pg
if cond { a } else { b }            // an expression
while cond { ... }
for i in 0..n { ... }               // also 0..=n
for x in xs { ... }                 // iterates a snapshot of xs
for (i, x) in xs.enumerate() { ... }
break / continue / return e
```

`match` is an expression:

```pg
match shape {
    Circle(r) => 3.14159 * r * r,
    Rect(w, h) if w == h => w * w,
    Rect(w, h) => w * h,
    _ => 0.0,
}
```

Patterns: literals, `_`, bindings, variant patterns (nested), tuple patterns and guards
(`if cond`). The compiler rejects non-exhaustive matches (E0342, naming a missing case)
and arms that can never match (E0341).

### Error propagation

`e?` on a `Result[T, E]` evaluates to the `Ok` value or returns the `Err` from the
enclosing function, whose return type must be a `Result` with the same error type.
On an `Option[T]` it returns `None` from a function returning an `Option`.

### Panics

`panic("msg")`, `todo()`, failed `assert(cond)`, failed contracts, overflow, out-of-bounds
indexing and `unwrap()` on `None`/`Err` stop the program with a message and the source
location. Panics are for bugs; recoverable errors use `Result`.

## 7. Effects: the `Io` capability

There is no ambient I/O. The program entry point receives the capability:

```pg
fn main(io: Io) { ... }
fn main() { ... }                         // a program that does no I/O
fn main(io: Io) -> Result[(), Str] { ... }
```

`Io` cannot be stored in a `var`, a struct or a closure; it can only be passed as a
parameter. A function without an `Io` parameter therefore cannot do I/O, directly or
indirectly.

| Method | Type |
|---|---|
| `print(s)`, `println(s)`, `eprintln(s)` | `Str -> ()` |
| `read_line()` | `Option[Str]` (`None` at end of input) |
| `read_file(path)` | `Result[Str, Str]` |
| `write_file(path, text)` | `Result[(), Str]` |
| `args()` | `[Str]` |
| `exit(code)` | `Never` |
| `clock_ms()` | `Int` |
| `random_int(lo, hi)` | `Int` |

## 8. Built-in methods

**Int:** `to_float abs to_str`, plus `min max clamp` from the prelude.
**Float:** `to_int abs sqrt floor ceil round pow sin cos ln is_nan to_str`.
**Str:** `len slice split trim contains starts_with ends_with find to_upper to_lower
parse_int parse_float byte_at chars replace repeat lines`; `chr(n)` builds a
one-byte string.
**[T]:** `len push pop insert remove clear slice concat contains reverse sort repeat join`
and `xs[i]` indexing with bounds checks.

**Prelude (written in PG, `std/prelude.pg`; full listing in [`PRELUDE.md`](PRELUDE.md)):** `map filter fold each any all find position
index_of first last is_empty sorted reversed swap sort_by_key zip enumerate flatten range sum
sum_float minimum maximum`, `Option` / `Result` methods (`is_some is_none is_ok is_err
unwrap expect unwrap_or map and_then ok_or map_err ok`), and `Map[K, V]` (`new get get_or
contains set remove len is_empty keys values entries`).

## 9. Modules

`import a.b` loads `a/b.pg` relative to the directory of the program's main file and
binds the module name `b`; `import a.b as x` binds `x`. Items are accessed as `b.f()`,
`b.Type`, `b.Type { ... }`, `b.Type.f()`, `b.Variant` or `b.Type.Variant`. Only `pub`
items are visible. Each module is loaded once, and modules may import each other.

## 10. Tests

```pg
test "parsing" {
    assert(parse("1+2") == Ok(3))
}
```

`pg test FILE.pg` runs each test in isolation; a panic fails that test only. For
`assert(a == b)` the failure message shows both sides.

## 11. Foreign functions

```pg
unsafe extern fn c_abs(x: Int) -> Int = "llabs"
```

Only `Int`, `Float` and `Bool` may cross the boundary, and the declaration must be
marked `unsafe` (E0102). `pg audit` lists every `unsafe extern` in a program.

## 12. Diagnostics

Every error has a stable code (`E0xxx`), a primary location and usually a `help:` line.
`--json` prints one JSON object per diagnostic:

```json
{"severity":"error","code":"E0323","message":"...","file":"a.pg","line":9,"col":15,"help":"..."}
```
