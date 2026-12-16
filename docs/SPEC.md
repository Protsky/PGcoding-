# PG language reference (v0.5)

This document describes the language as implemented by the compiler in this repository.
Where the implementation and this text disagree, it is a bug in one of them.

## 1. Lexical structure

- Source files are UTF-8 with the extension `.pg`.
- Comments: `// line comment` and `/* block comment */` (block comments nest).
  `/// doc comment` attaches to the next item and is used by `pg doc`.
- `@` starts an annotation (`@derive(...)`, §5).
- Identifiers: `[A-Za-z_][A-Za-z0-9_]*`. Types and enum variants start with an uppercase
  letter by convention; struct literals require an uppercase name.
- Keywords: `fn let var if else while for in match return break continue struct enum
  impl trait type where const test import as pub requires ensures invariant forall exists extern unsafe inout
  true false _`.
- Integer literals: `42`, `1_000_000`, `0xff`, `0b1010`. A decimal literal must fit in `Int`; a hex or binary literal is a 64-bit pattern read as two's complement (`0xFFFFFFFFFFFFFFFF == -1`), so hash and generator constants are written as published. Float literals: `3.14`, `1e9`, `2.5e-3`.
  A float literal always has a `.` or an exponent; integers never silently become floats.
- String literals: `"..."` with escapes `\n \t \r \0 \\ \" \{ \}`, `\u{...}` (1 to 6 hex
  digits naming a Unicode scalar value, written as UTF-8: `"caf\u{e9}"`), and interpolation
  `"{expr}"`. Any expression is allowed inside braces, including nested string literals.
  Interpolated values must implement `Show`. A string is shown as it is, and quoted when it
  is part of a larger value (`["a b"]`, `Some("x")`), also when held by a `dyn Show`. A string literal may span several lines; its
  newlines (and the following lines' indentation) are part of the string.
- Raw string literals: `r"..."` has no escapes and no interpolation (`r"\d+{2}"` is those
  six characters), for regular expressions, Windows paths and templates. It ends at the
  first `"`; to hold a `"`, open with `#`s and close with as many: `r#"say "hi""#`. A raw
  string may span several lines too.

### Automatic semicolons

Semicolons are optional: `;` separates statements written on one line, and a newline ends a statement when the previous token can end an
expression (an identifier, literal, `)`, `]`, `}`, `return`, `break`, `continue`), and
the newline is not inside `(` or `[`. Three exceptions keep common layouts working:

- a line that starts with `.` continues the previous expression (method chains);
- a line that starts with `&&` or `||` continues the condition above it (no statement
  can start with them), so a long `if` or `while` condition can be split before them;
- `}` followed by a newline and `else` continues the `if`.

A line that starts with any other binary operator does not continue the line above: break a long
expression after the operator (`a + b -` then `c`). A line starting with `-` would read as
a separate statement `-c`, so a statement that only combines values with operators and
has no effect is an error (E0328).

`pg fmt` produces the canonical layout: four-space indentation, one blank line at most
between statements and items, one space around binary operators; a multi-line list keeps
its line breaks and its trailing comma (or lack of one) as written.

## 2. Types

| Type | Meaning |
|---|---|
| `Int` | 64-bit signed integer; overflow panics |
| `Int8` `Int16` `Int32` `UInt8` `UInt16` `UInt32` | fixed-width integers, stored in their width; overflow panics |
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
subtyping.

Integer `/` truncates toward zero and `%` takes the sign of the dividend, as in C
(`-7 / 2 == -3`, `-7 % 2 == -1`). Both panic when the divisor is zero. `Int.MIN / -1`
panics because the quotient overflows; `Int.MIN % -1` is `0`, its exact value (the same
holds for the fixed-width types). `%` is defined for integers only. `Float` `/` follows
IEEE 754: `1.0 / 0.0` is infinity and `0.0 / 0.0` is NaN. Each `Float` operation is
rounded on its own (`a * b + c` is never fused into one rounding), so `+ - * /` and
`sqrt` give the same bits on every machine; `sin`, `exp` and the like come from the C
library and can differ in the last bit between systems.

Operands, arguments and the elements of a literal are evaluated left to right, so when
several of them would panic (`(a + b) - (c * c)` with both overflowing), the leftmost
one does, in every build.

Fixed-width integers take integer literals when their type is known
(`let b: UInt8 = 200`); a literal that does not fit is a compile error (E0300). Arithmetic
is checked against the width (`b + 100` panics), both operands have the same type, and
conversions are explicit and checked: `n.to_uint8()` panics if `n` is out of range,
`b.to_int()` and `b.to_float()` always succeed. Arrays of them are packed, so `[UInt8]`
is a byte buffer: `s.bytes()` gives a string's UTF-8 bytes, `bs.utf8()` decodes them
(`None` if they are not valid UTF-8), and `fs.read_bytes` / `fs.write_bytes` read and
write binary files. They cross `extern` as the matching C types (`uint8_t`, `int32_t`,
...). Strings cannot be indexed; use `chars()`, `byte_at(i)` or `slice(a, b)`
(byte offsets, which must fall on character boundaries, so a slice is always valid UTF-8).

Text that comes from outside keeps that guarantee: `read_file` fails on a file that is
not valid UTF-8 (the error names the first bad byte; `read_bytes` reads any file);
`TcpConn.read` never splits a character between two reads; standard input, the output
of `Proc.run` and strings returned by C replace each byte that does not start a valid
UTF-8 sequence with U+FFFD. Names the OS hands over (command-line arguments, environment
variables, `list_dir` and `read_link`) keep such a byte b as the character U+10FE00 + b
(U+10FE80..U+10FEFF, private use; other characters, U+10FFFF included, are unaffected), and every path given to `Fs` or `Proc.run` turns those
characters back into bytes: a listed name always opens its file, and two names that differ
only in bad bytes stay apart. A valid name that contains one of those 128 characters has
its bytes escaped the same way, so it round-trips too; only a path *written* in a program
with one of them names the raw byte instead.
Binary data goes through `[UInt8]`: `read_bytes`/`write_bytes` on `Fs` and `TcpConn`.

### Structs

```pg
/// A point on the plane.
pub struct Point {
    x: Int,
    y: Int,
}

let p = Point { x: 1, y: 2 }
```

Struct update syntax copies the remaining fields from another value of the same type:
`Point { x: 5, ..p }` (the base is evaluated first). Field values are evaluated in the
order they are written, whatever the order of the declaration.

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
Type arguments are inferred. A parameter can be bounded by one or more traits
(`[T: Ord]`, `[T: Show + Hash]`, `[T: geo.Shape]`); inside the body, the trait's methods
can be called on values of type `T`. Generic code is monomorphized: each instantiation
compiles to specialized C, and trait calls are resolved statically.

Four traits are built in (declared in the prelude) and **derived** structurally, so
most types satisfy them without an `impl`:

| Trait | Method | Enables | Derived for |
|---|---|---|---|
| `Eq` | `eq(self, other: Self) -> Bool` | `==`, `!=`, `contains`, `index_of` | every type except functions and `Io` |
| `Ord` | `cmp(self, other: Self) -> Int` | `<` `<=` `>` `>=`, `sort`, `minimum`, `maximum`, `Map` keys | `Int`, `Float`, `Bool`, `Str`, `()`, arrays, tuples and `Option`s of `Ord` types |
| `Show` | `show(self) -> Str` | interpolation, `to_str()` | every type except functions and `Io` |
| `Hash` | `hash(self) -> Int` | `HashMap` keys | every `Eq` type, unless it has a custom `Eq`/`Ord` impl and no `Hash` impl |

An explicit `impl` replaces the derived behaviour; structs and enums become `Ord` only
through an `impl Ord` or `@derive(Ord)` (§5). `cmp` returns a negative number, zero or a positive number. On `Float`, `<` and `==` follow IEEE 754
(every comparison with NaN is false) while `cmp` is a total order: NaN equals NaN and sorts
after every number, so `sort`, `min`, `max` and `Map` keys stay consistent with NaNs.
Derived `==` compares field by field, so a value holding a NaN is unequal to itself
wherever the NaN sits (in a tuple, array, struct, enum, `Option` or `Result`). A type with
an `impl Ord` and no `impl Eq` gets `==` from `cmp(a, b) == 0`, except `Option` and
`Result`, which keep the field-by-field comparison.

### Type aliases and refinement types

```pg
type Grid = [[Int]]                          // an alias: the same type under a new name
type Nat = Int where self >= 0               // a refinement: Int values satisfying the predicate
type Percent = Nat where self <= 100         // refinements stack
pub type Name = Str where self.len() > 0
```

An alias is interchangeable with the type it names. A refinement adds a predicate over
`self` that every value given that type must satisfy. It is enforced where the type is
written:

- a **parameter** of refinement type is an implicit `requires`, a **return type** an
  implicit `ensures`;
- `let x: Nat = e` and a **struct field** declared with a refinement check the value when
  it is bound or the struct is built (`var` bindings cannot have a refinement type, E0363).
  A refined field is checked again whenever it changes: assigned (`s.n = e`, `s.n += 1`),
  changed through an element (`s.items[0] = x`, `s.items.pop()`), or passed `inout`
  (checked after the call). An index on the way to such a field must be a variable or a
  literal (E0368), since the check reads the field again.
- A refinement type is only checked as the whole type of a binding, parameter, result or
  field; inside another type (`[Nat]`, `Option[Nat]`, `(Nat, Int)`) it is refused (E0369).

Like contracts, these checks are first given to the verifier: proved ones are removed
from the executable, impossible ones are compile errors (E0360 for an argument, E0364 for
a binding or field), and the rest run at run time and panic with
``refinement violated: `x` must be Nat (Int where self >= 0)``. Within the function, the
predicate is known to hold for the parameter, so `fn pred(n: Nat) -> Int { n - 1 }`
needs no further check. Predicates should use only `self`, literals, operators and
methods; values read back from fields or array elements are not assumed to satisfy their
refinement. Aliases take no type parameters, and an alias cannot refer to itself (E0207).
`pg test` generates property tests for functions whose signatures use refinement types.

### Constants

```pg
const DAY: Int = 24 * 60 * 60
pub const WEEK: Int = 7 * DAY
const GREETING: Str = "hello from {NAME}"
const PRIMES: [Int] = [2, 3, 5, 7, 11]
const LIMIT: UInt8 = 200
```

A `const` item is evaluated by the compiler and its value is inlined wherever it is used,
so a constant costs nothing at run time and can be used anywhere a literal can. The type
is required. The initializer may use literals, other constants (in any order, also from
imported modules as `time.MS_PER_DAY`), arithmetic, comparison and logical operators,
string interpolation, arrays, tuples, struct literals of non-generic structs
(`const ORIGIN: Point = Point { x: 0, y: 0 }`), field access, indexing, `.len()` and
`if`/`else`. Overflow,
division by zero, an out-of-range index, a call to a function, or a constant that depends
on itself are E0370; a value outside its numeric type (`const X: UInt8 = 300`) is E0300.
Constants are private to their module unless declared `pub`.

## 3. Bindings and mutation

```pg
let x = 1        // immutable
var y = 2        // mutable
y += x
let (a, b) = (1, "one")
let (n, (name, _)) = (1, ("one", true))   // patterns nest; `_` skips an element
```

A compound assignment `p op= v` is `p = p op v` with the place `p` evaluated once: in
`xs[f()] += 1` the index `f()` runs once, before `v`, and the read and the write use the
same element.

### Value semantics

Every variable holds its own value. Assigning or passing a value never creates an alias:
after `var b = a`, mutating `b` never changes `a`. Arrays and enum payloads share storage
under the hood and are copied lazily when one side is mutated (copy-on-write). There are
no references, pointers, or global variables.

The compiler avoids most of this copying. It never changes what a program computes, only
how fast it runs:

- **Last-use moves.** When a variable is read for the last time on every path, its value
  is moved instead of shared, so no reference count changes. A unique array that is moved
  stays unique, so `var ys = xs; ys.push(x)` updates it in place when `xs` is dead.
- **Owned parameters.** A function that consumes a parameter (stores it, returns it,
  matches on it, or passes it on to another consuming call) takes it owned. The caller
  hands its reference over, moving it when the argument is a last use, so
  `xs = append(xs, x)` runs in place in a loop.
- **Reuse.** In a `match` on a unique enum value, the variables bound to its fields take
  over the fields directly. A constructor of the same type in tail position of the arm
  reuses the matched cell instead of allocating, so `Cons(x + 1, inc(rest))` on an
  unshared list allocates nothing (Perceus-style reuse). The same holds for fields of
  tuples: `let (a, b) = pair`, a `match` arm `(a, b) => ...` and the `..base` of a struct
  update take the fields over instead of sharing them, so `a` stays unique.
  A match on a variable is a use of it: when that is its last use (`o = match o {...}`)
  the value moves into the match. When the variable is still needed in some arms but
  dead at the start of others (`if let Some(xs) = o { ...; o = Some(a) }`, whose `else`
  keeps `o`), the match takes the variable's reference and each arm that still needs it
  gets it back first; this applies when no arm has a guard and the arms that get it back
  bind nothing. Either way the payload stays unique, so updating it in a loop is linear.
  A slice pattern `[..rest, x]` (the rest first) on an array of scalars that nothing
  else holds gives `rest` the matched array's buffer, shortened, instead of a copy, so
  `while let [..rest, top] = stack { stack = rest; ... }` is linear (not with a guard,
  nor for elements that are strings, arrays or other managed values, which are copied).
- **In-place string append.** Strings carry a capacity. `x = x + r`, where `x` is a local
  or a field path rooted in one (including an `inout` parameter) and `r` cannot write any
  variable, appends to `x`'s buffer in place when no other value holds that string,
  growing it geometrically, so building a string in a loop is linear. A shared string is
  copied first, as before.
- **Uniqueness checks out of loops.** Every element write `a[i] = v` first makes `a`
  unique (copying it if it is shared). When a loop writes elements of an array variable
  or `inout` parameter `a`, and every other use of `a` in the loop (its body, condition,
  bounds and invariants) is an element read `a[i]`, an element place `a[i]...` (also as an
  `inout` argument), `a.len()`, `a.push(x)` or `a.pop()`, nothing in the loop can make `a`
  shared again, so `a` is made unique once before the loop and the writes inside skip
  the check. Bounds checks stay. Any other use (`let c = a`, `f(a)`, `f(&a)`, `a = b`,
  `for x in a`, a closure capturing `a`) keeps the check on every write.

`--no-moves` turns these off; tests check that programs print the same either way.

A value read out of a container is shared with the copy still in it, so changing it
copies it. To change an array kept in a `HashMap`, use `update`, which takes the value out
while its closure runs (`groups.update(key, [], fn(g) { var a = g; a.push(item); a })`,
4 ms for the grouping below, and the key keeps its place), or take it out yourself:

```pg
// copies the group's array on every push: the map still holds it (quadratic)
var g = groups.get_or(key, [])
g.push(item)
groups.set(key, g)

// moves the array out, pushes in place, puts it back (amortized constant time)
var g = groups.remove(key).unwrap_or([])
g.push(item)
groups.set(key, g)
```

Grouping 100,000 items under 10 keys takes 226 ms the first way and 4 ms the second
(`--release`). `remove` and `set` change the key's place in a `HashMap`'s iteration order.

Moves also reach closures: a lambda that consumes a parameter takes it owned, so a fold
that pushes onto its accumulator (`xs.fold([], fn(acc, x) { var a = acc; a.push(x); a })`)
grows one array in place instead of copying it at every step.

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
  variable (E0323), and no other argument (nor an index in an `inout` path) may modify
  an `inout` argument's variable, through a nested mutating call (`xs.push(xs.pop()...)`)
  or an assignment (E0323). Other arguments may read it; they are evaluated left to right
  to independent values before the call.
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
the return value bound to `result`. A failed check panics with the contract text. A failed
`requires` is the caller's mistake, so the panic is placed at the call and names the
clause, in release builds too:

```
panic at app.pg:11:18: precondition violated: requires n > 0 (required by `main.f` at app.pg:2:16)
```

A call through a function value, which
cannot pass its location, and a failed `ensures` are placed at the clause.
`--no-contracts` removes the checks. Overflow and bounds checks are never removed with
them: a build without contracts also keeps every overflow and bounds check the verifier
proved unnecessary, since those proofs may rely on the `requires` and `ensures` it no
longer checks.

#### Static verification

Before code generation the compiler tries to settle each contract at compile time. It runs
the program symbolically, tracking linear integer facts about `Int` values, array and
string lengths and calls to pure functions. A small decision procedure (equality
substitution, then Fourier–Motzkin elimination with gcd tightening) checks the goal.
Each obligation ends up in one of three states:

- **proved**: the condition holds on every path. A `requires` proved at every call site, or
  an `ensures` proved at every return, loses its run-time check, unless the function can be
  reached indirectly (passed as a value, through a trait or `dyn`, or `main`).
- **violated**: the condition is false on some path. A call that can never satisfy a
  precondition is error E0360. A return value that can never satisfy the postcondition is
  E0361. Only when the path to it can be taken: if what is known on the path involves a
  product, `/` or `%` of non-constants, or a call result (`x * x % 7 == 3`), the procedure
  may accept a path the program never takes, so the obligation is left unknown instead.
- **unknown**: the run-time check stays. Values read from effects, strings, and facts
  the procedure cannot derive fall here.

`Float` values carry bounds: an interval `[lo, hi]` and whether the value may be NaN. They
come from literals, from conditions (`requires`, `if`, `while`, `match` guards, invariants,
the `ensures` of a callee: `x >= 0.0`, `x < y`, `x.is_finite()`, `!x.is_nan()`) and from
`+ - * /`, unary `-`, `x * x`, `sqrt abs floor ceil round trunc`, `sin cos tanh atan
atan2 exp cosh hypot` and `Int.to_float()`. A comparison is proved when it holds for
every value in the bounds, NaN included: `x.abs() >= 0.0` is not proved for an
unconstrained `x`, because `NaN >= 0.0` is false. Each bound contains the exact real
result as well as the rounded one (the rounding error of every bound is computed
exactly), so a proof holds whether or not the C compiler fuses `a * b + c` into one
instruction; this assumes IEEE 754 double arithmetic, which every supported target uses.
`-0.0` and `0.0` are not told apart. Bounds lose the link between values (`a * (1.0 - t)
+ b * t <= 1.0` is not proved from bounds on `a`, `b` and `t`), except that `x * x` is
known to be non-negative. `tests/fuzz.rs` checks every proved `Float` postcondition of
random functions on sampled inputs, in debug and release builds.

Nonlinear integer arithmetic is handled by treating each product of variables as an atom
of its own: `x * (y + 1)` becomes the monomial `x*y` plus `x`, with the same atom wherever
the same product appears. The prover knows that even powers are non-negative, that
`x*x >= x` and `x*x >= -x`, that a zero factor makes a product zero, the sign of a product
from the signs of its factors, `x*y >= y` when `x >= 1` and `y >= 0`, and the bounds of
`x / k` and `x % k` for a positive constant `k`. Facts that need a case split are applied
in each case separately.

**Overflow checks.** Every `Int` `+`, `-` and `*` panics on overflow. The verifier also
tries to prove, for each one, that its result fits in 64 bits on every path to it: a sum
or difference when its value is within ±2^62 given the facts at that point, a product of
two non-constant factors when both are within ±3037000499 (so the product is below
`2^63`). An operation proved this way in every place the verifier reaches it is compiled
to the plain C operation, without the check. Because a program stops at an overflow,
the result of every operation is in range on the paths that continue, so a proved
product also bounds what follows (a product whose factors are within ±B is known to be
within ±B², for B up to 2^25), and `x / k` lies between 0 and `x`. In practice the
ranges come from `requires`, conditions, loop bounds and the types themselves (and the
length of an array or string is at most 2^57, since each element takes at least a byte
of memory, so `i + 1` under `i < xs.len()` needs no check): an `Int` is
within 64 bits and a fixed-width value within its type (`0..=255` for a `UInt8`, whether
it is a parameter, an element read from an array or the result of `n.to_uint8()` once the
check passed); like unfolded definitions, type ranges are used only when a goal fails
without them:

```
fn a(i: Int, j: Int) -> Float
    requires 0 <= i && i < 1000000 && 0 <= j && j < 1000000
{
    1.0 / ((i + j) * (i + j + 1) / 2 + i + 1).to_float()   // no overflow checks
}
```

`pg verify` reports how many overflow checks it removed. `tests/fuzz.rs` runs random
functions with range preconditions at the ends of their ranges, in debug and release
builds, and checks that each prints the exact value or stops with an overflow error
exactly when the exact computation leaves 64 bits.

**Bounds checks.** Every array index `a[i]` panics when `i < 0` or `i >= a.len()`. The
verifier tracks array lengths (an array literal has its number of elements,
`[x, ...].repeat(n)` has `n` times as many, `push` adds one, an element write `a[i] = v`
keeps the length, an `if` keeps the length each branch leaves, and a loop keeps it when
inference proves so; anything else, such as passing `&a` or assigning `a`, forgets it)
and tries to prove `0 <= i < a.len()` for each read `a[i]` and each element place
`a[i]...` of an array variable. An index proved this way everywhere the verifier reaches
it skips the check in release builds; debug builds keep it, reporting "internal error"
if a proved index were ever out of bounds, so the whole test suite also checks the
proofs. Together with inferred loop invariants this removes every check from the inner
loops of a sieve or a binary search. `pg verify` reports how many bounds checks it
removed; `tests/bounds` holds programs, most of them out of bounds in ways close to
provable ones, that must behave identically in debug and release builds.

Loops keep the facts that their bodies do not touch; what they change is forgotten unless
an **invariant** says otherwise:

```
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
```

A `while` loop's `invariant` clauses are checked before every evaluation of the condition.
A range loop's are checked at the start of every iteration and once more after the loop,
with the loop variable at its exit value (the end of the range, or the start for an empty
range), unless the body can leave with `break`. The verifier proves an invariant **on
entry** and **after an iteration** (assuming it and the condition at the start of an
arbitrary iteration); after the loop it assumes the invariant and the negated condition.
An invariant proved both ways loses its run-time check; one that can never hold on entry
or is broken by every iteration is error E0362.

Some invariants need no clause: the verifier **infers** them. For each integer variable
a loop assigns it tries "at least its value on entry" and "at most its value on entry",
and for each array variable "keeps its length on entry"; it keeps those that one
iteration preserves when all of them are assumed at its start, and repeats until none is
dropped. In

```
var lo = 0
var hi = xs.len()
while lo < hi {
    let mid = lo + (hi - lo) / 2
    if at(xs, mid) < t { lo = mid + 1 } else { hi = mid }
}
```

it finds `lo >= 0` and `hi <= xs.len()`, so the precondition `i >= 0 && i < xs.len()` of
`at(xs, i)` is proved at the call. Inference
skips loops whose body can `continue` and loops nested more than two deep inside other
loops (they get no inferred invariants, only what they leave untouched); it never adds a
run-time check, and an inferred invariant is assumed only where it was proved.

**Quantifiers** are Boolean expressions over integer ranges:
`forall i in 0..xs.len(): xs[i] >= 0` and `exists i in lo..=hi: p(i)`. The body extends as
far as possible, so parenthesize a quantifier inside a larger expression. At run time a
quantifier is a loop that stops at the first counterexample (or witness). Statically, a
`forall` that is assumed (a `requires`, an `assert`, an invariant, the `ensures` of a
callee) is instantiated at every index the function reads with an index provably in the
range, and a `forall` goal is proved for an arbitrary index in the range:

```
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

**Termination.** A `decreases` clause gives a measure: an `Int` expression over the
parameters that every recursive call must make smaller while the caller's value is
non-negative. Several expressions are compared lexicographically:

```
fn ack(m: Int, n: Int) -> Int
    requires m >= 0 && n >= 0
    decreases m, n
{
    if m == 0 { n + 1 } else if n == 0 { ack(m - 1, 1) } else { ack(m - 1, ack(m, n - 1)) }
}
```

A `while` loop takes `decreases m` after its condition: `m` must be non-negative when an
iteration starts and smaller when the next one starts. Each direct recursive call and
each loop is an obligation like a contract: proved checks disappear, unknown ones stay
as run-time checks that panic with `termination check failed`, and a measure that can
never decrease is error E0365. Functions without `decreases` are not checked.

**Lemmas.** A `lemma` is a function whose body is a proof. It is verified statically and
erased from the program: a call to a lemma generates no code, it only gives the verifier
the lemma's `ensures` at that point. Because nothing in a lemma can be left to run time,
its `ensures`, its `assert`s and its recursive calls' measures must be proved, a `panic`
in it must be unreachable, and every call to it must establish its `requires` (E0366). A
lemma returns nothing, takes no capability, and a recursive one needs `decreases`
(E0367). Recursion with `decreases` is proof by induction:

```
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
        gauss(n - 1)       // the induction hypothesis for n - 1
    }
}

fn fast_sum(n: Int) -> Int
    requires n >= 0
    ensures result == sum_to(n)  // proved: no call to sum_to at run time
{
    gauss(n)
    n * (n + 1) / 2
}
```

The verifier knows what a pure function computes: a call to a function without early
`return`s is unfolded one level into its body, so `sum_to(n)` is `0` when `n == 0` and
`n + sum_to(n - 1)` otherwise. Unfolded definitions are used only when a goal fails
without them. A lemma's body is still verified assuming that its array indexes are in
bounds and its divisions are by non-zero values, as everywhere else.

**SMT backend.** The built-in procedure (linear integer arithmetic over case splits, with
lemmas for products) gives up on large case analyses. With `PG_Z3=1`, obligations it leaves
open are passed to Z3 as QF_LIA queries (`PG_Z3="cvc5 --lang smt2"` names another solver
that reads SMT-LIB 2 on standard input); a query has a 5-second limit and an unanswered
one stays a run-time check, so results never depend on the solver being installed.

`pg verify FILE` lists every obligation with its state and the run-time checks that were
removed.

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

Methods are called as `p.norm1()`; a static function as `Point.origin()`. When the
arguments do not determine a generic type's parameters, give them: `Box[Int].empty()`,
`Page[User].from_json(j)` (E0202 for the wrong number of them). Enum variants
can be written with their type, `Shape.Circle(1.0)` or `Tree.Leaf`, in expressions and
patterns.

### Traits

```pg
trait Shape {
    fn area(self) -> Float
    fn describe(self) -> Str {          // default body, used unless the impl overrides it
        "shape with area {self.area()}"
    }
}

impl Shape for Circle {
    fn area(self) -> Float { 3.14159 * self.r * self.r }
}

impl Show for Tree[T: Show] { ... }     // generic impl with bounds

fn total[T: Shape](xs: [T]) -> Float { xs.fold(0.0, fn(acc, s) { acc + s.area() }) }
```

- A trait method has no type parameters of its own (E0215). `Self` names the
  implementing type inside a trait or impl, in types and in expressions: `Self.new(x)`
  calls a static function (in a generic impl, with the impl's type arguments),
  `Self.Leaf` is a variant (also in patterns), `Self { x: 1 }` a struct literal, and in a
  default body `Self.zero()` calls the trait's static function.
- A default body is checked once, as a generic function over `Self` bounded by the trait
  and by `Show`, `Eq` and `Hash` (which every type an impl can name has): it may call the
  trait's methods and use interpolation, `==` and hashing on `self`, but nothing a
  particular implementing type happens to have, such as `self * 2`. Its errors are
  reported once, whether the trait has no impl or many.
- A method without `self` is a static method, called on a type: `Int.zero()`, or `T.zero()`
  on a type parameter bounded by the trait (E0333 if no bound declares it):

  ```pg
  trait Zero { fn zero() -> Self; fn add(self, other: Self) -> Self }

  fn total[T: Zero](xs: [T]) -> T {
      var acc = T.zero()
      for x in xs { acc = acc.add(x) }
      acc
  }
  ```
- An impl must define every method without a default (E0216), no others (E0217), with
  exactly the declared signature (E0219).
- Coherence: at most one impl of a trait per type (E0218), written in the module of the
  trait or of the type (E0207, the orphan rule).
- Calling a function with a type that lacks a required impl is E0301; an unknown trait in
  a bound is E0212.

### Trait objects

`dyn Trait` is a value of any type that implements `Trait`, chosen at run time:

```pg
let shapes: [dyn Shape] = [Circle { r: 1.0 }, Square { side: 2.0 }]
let total = shapes.fold(0.0, fn(acc, s) { acc + s.area() })
let things: [dyn Show] = [1, "two", [3]]
```

- A value is converted to `dyn Trait` wherever that type is expected (annotated `let`,
  arguments, fields, array elements, return values); E0301 if its type lacks the impl.
- Calls go through a vtable. `dyn Trait` itself satisfies the bound `Trait`, so it can be
  passed to generic functions such as `fn largest[T: Shape](xs: [T])`.
- A trait can be used as `dyn` only if every method takes `self`, no method mentions
  `Self` outside the receiver and none takes `inout self` (E0220). `Show` and `Hash` qualify; `Eq` and `Ord` do not.
- Trait objects are immutable, reference-counted boxes; copying one is O(1).

### Derived impls

`@derive(...)` before a struct or enum asks the compiler to write impls for it:

```pg
import std.json

@derive(Json, Ord)
struct Version { major: Int, minor: Int, label: Str }

@derive(Json)
enum Shape { Dot, Circle(Float), Rect(Int, Int) }

let text = v.to_json().stringify()           // {"major":1,"minor":2,"label":"beta"}
let back = Version.from_json(json.parse(text)?)?
let newest = sorted(versions).last()
```

- `Json` adds `impl json.Codec`: `to_json(self) -> json.Json` and the static
  `from_json(j: json.Json) -> Result[Self, Str]`. Structs become objects with one member per field; `Option` fields are
  written as `null` and may be missing when decoding. Unit variants become strings
  (`"Dot"`), variants with a payload single-member objects (`{"Rect": [2, 3]}`). Fields can
  be `Int`, `Float`, `Bool`, `Str`, `json.Json`, arrays and options of these, and other
  types that implement `json.Codec` (derived or by hand). An option of an option is E0372:
  `Some(None)` and `None` would both be `null`. An `Option[json.Json]` decodes `null` as `None`. Decoding errors say where they happened:
  `User.tags[1]: expected a string, found an integer`. `Int` fields round-trip exactly (also
  beyond 2^53); a `Float` is written with its point (`2.0`). JSON has no NaN or infinity,
  so such a `Float` is written as `null` and does not decode. The module must `import std.json`.
- `Ord` adds `impl Ord`: structs compare field by field in declaration order, enums by
  variant order and then by payload. Every field must itself be `Ord`. On a generic type
  every type parameter gets an `Ord` bound: `@derive(Ord) struct Pair[A, B]` writes
  `impl Ord for Pair[A: Ord, B: Ord]`.
- `Default` (structs only) adds `impl Default`, the static `default() -> Self`, built
  from each field's default: `0`, `0.0`, `false`, `""`, `None`, `[]`, empty maps and sets,
  tuples of defaults, and `T.default()` for other types. With struct update syntax it
  gives configuration-style literals: `Config { port: 8080, ..Config.default() }`.
- On generic types, derives bound every type parameter by the derived trait:
  `@derive(Json) struct Page[T]` writes `impl json.Codec for Page[T: json.Codec]`, so
  `Page[User].from_json(j)` works when `User` derives `Json` too.
- Other derives are E0372.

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

(The bitwise operators sit between comparisons and `+`/`-`: `|`, then `^`, then `&`, then
`<<` / `>>`, from loosest to tightest.)

Bitwise operators work on `Int` and the fixed-width types: `&`, `|`, `^`, and the shifts
`<<` / `>>` (arithmetic for signed values). A shift by a negative amount or by 64 or more
panics, and so does `<<` when bits are lost, as with `*`. For hashing and checksums,
`a.wrapping_add(b)`, `wrapping_sub` and `wrapping_mul` wrap around instead of panicking;
`a.wrapping_shl(n)` drops the bits shifted out and `a.logical_shr(n)` fills with zeros
(both take `n` modulo 64, as Rust's `wrapping_shl`), and `count_ones`, `leading_zeros`
and `trailing_zeros` count bits (64 for zero); `a.rotate_left(n)` and `rotate_right` rotate
the 64 bits (`n` modulo 64). The fixed-width types have `wrapping_add`, `wrapping_sub` and
`wrapping_mul` too, modulo 2^width (two's complement for the signed ones:
`Int8.MAX.wrapping_add(1.to_int8()) == Int8.MIN`), and `rotate_left(n)` / `rotate_right(n)`
with an `Int` count taken modulo the width, so 32-bit hashes such as SHA-256 are written
with `UInt32` exactly as the standards define them and compile to the same instructions as
C. `x.to_bits()` is a `Float`'s IEEE 754 bit
pattern as an `Int` and `Float.from_bits(n)` the reverse.
Unlike C, the bitwise operators bind tighter than comparisons: `a & mask == 0` means
`(a & mask) == 0`.

`+` also concatenates strings and arrays. Integer `/` and `%` panic on division by zero
and on overflow.

Control flow:

```pg
if cond { a } else { b }            // an expression
while cond { ... }
for i in 0..n { ... }               // also 0..=n
for x in xs { ... }                 // iterates a snapshot of xs
for (i, x) in xs.enumerate() { ... }
for (i, (k, v)) in pairs.enumerate() { ... }   // tuple patterns nest
for x in it { ... }                 // a lazy `Iter[T]`, pulled one element at a time
for (k, v) in m { ... }             // any value with an `iter()` method (Map, HashMap)
break / continue / return e
```

The branches of an `if`/`else` used as a value must have one type (E0300). An `if` or
`match` whose value is dropped (a statement, the end of a loop body or of a function that
returns nothing) is a statement: each branch's value is dropped on its own, so
`if new { set.insert(x) } else { log.push(x) }` is fine although `insert` returns `Bool`.
A dropped `Result` is still an error (E0325) in each branch.

### Lazy iterators

`Iter[T]` (in the prelude) is a lazy sequence. Nothing is computed until it is consumed,
so iterators can be infinite and a chain of adapters builds no intermediate arrays:

```pg
let primes = count_from(2).filter(fn(n) { range_iter(2, n).all(fn(d) { n % d != 0 }) })
io.println("{primes.take(10).to_array()}")      // [2, 3, 5, ..., 29]
for (i, line) in text.lines().iter().enumerate() { ... }
```

- Sources: `xs.iter()`, `range_iter(lo, hi)`, `count_from(n)`, `iterate(x, f)`,
  `unfold(state, f)`, `once(x)`, `empty_iter()`, and `iter()` on `Map` / `HashMap`.
- Adapters: `map filter filter_map take skip take_while skip_while step_by zip
  enumerate chain flat_map`.
- Consumers: `for`, `to_array fold each count sum_by any all find first last nth`, and
  `next()`, which returns `Some((first, rest))` or `None`.
- An iterator is a value: consuming it twice computes it twice, and copying one is O(1).
- `for x in v` works for any type whose `iter()` method returns an `Iter`. The loop
  calls `next()` until it returns `None`.
- Each step of an iterator allocates a closure. A chain written in one expression from
  `xs.iter()` on an array or `range_iter(lo, hi)`, through `map`, `filter`, `filter_map`
  and `enumerate`, to `fold`, `count`,
  `sum_by`, `to_array`, `each`, `any`, `all`, `find` or a `for` loop is compiled as one
  loop over the array instead, with the same results and the same order of calls: the
  array, then the functions given to the chain (each once, left to right), then for each
  element the stages in order, stopping where the consumer stops. Such a chain allocates
  no iterator; its stack trace shows the closures called from the loop's function. Other
  chains (another source, `take`, `zip`, an `Iter` stored in a variable) stay lazy.

`match` is an expression:

```pg
match shape {
    Circle(r) => 3.14159 * r * r,
    Rect(w, h) if w == h => w * w,
    Rect(w, h) => w * h,
    _ => 0.0,
}
```

Patterns:

| Pattern | Matches |
|---|---|
| `42`, `"text"`, `true`, `_`, `name` | a literal, anything, anything (binding it) |
| `Some(x)`, `Rect(w, _)`, `Shape.Empty`, `Custom(..)` | a variant; `(..)` ignores all fields |
| `(a, b)` | a tuple |
| `p1 \| p2` | either alternative; every alternative must bind the same names with the same types (E0345) |
| `[]`, `[x]`, `[a, b]` | an array of exactly that length |
| `[first, ..rest]`, `[.., last]`, `[a, .., z]` | an array of at least that length; `..rest` binds the middle as a new array |

Arms can have guards (`if cond`). An arm whose pattern has alternatives tries the guard
with each alternative that matches, left to right (outer alternatives first, then nested
ones), and is taken at the first for which it holds; `[x, ..] | [.., x] if x == 9`
matches `[1, 9]`. A guarded pattern may stand for at most 16 combinations of
alternatives (E0348). The compiler rejects non-exhaustive matches (E0342,
naming a missing case, e.g. `[_, _, ..]`) and arms or alternatives that can never match
(E0341). A name may be bound only once per pattern (E0346), and `..rest` cannot appear
inside an or-pattern (E0347).

`if let` and `while let` test one pattern:

```pg
if let Some(user) = find_user(id) {
    greet(user)
} else {
    io.println("no such user")
}

while let [..rest, last] = stack {
    stack = rest
    handle(last)
}
```

`if let P = e { A } else { B }` is exactly `match e { P => { A }, _ => { B } }`; without an
`else` the other path is `()`, so the `if let` is then a statement. An `else if` or
`else if let` may follow. `while let P = e { body }` is
`while true { match e { P => { body }, _ => break } }`: `e` is evaluated again before each
round, and `break` and `continue` work as in any loop. The bindings are visible only in
the first branch or the loop body. A pattern that always matches (`if let (a, b) = t`) is
E0341: use a plain `let`. Guards and `&&` chains after the scrutinee are not supported.

### Error propagation

A `Result` cannot be dropped silently: an expression statement of type `Result` is an
error (E0325). Handle it, or write `let _ = e` to ignore it on purpose. In the same way,
dropping the result of a function that only returns a changed copy (`xs.sort_by(f)`,
`s.trim()`, `xs.map(f)`, ...) is an error (E0326): it would change nothing.

`e?` on a `Result[T, E]` evaluates to the `Ok` value or returns the `Err` from the
enclosing function, whose return type must be a `Result`. When the error types differ,
`?` converts the error:

- into the function's error enum, if exactly one of its variants holds a single field of
  that type (`Parse(ParseError)` wraps a `ParseError`); two such variants are E0315;
- into `Str`, if the function's error type is `Str` and the error implements `Show`.

On an `Option[T]` it returns `None` from a function returning an `Option`.

### Panics

`panic("msg")`, `todo()`, failed `assert(cond)`, failed contracts, overflow, out-of-bounds
indexing, a string `slice` whose ends are not on character boundaries, and `unwrap()` on
`None`/`Err` stop the program with a message and the source location. Panics are for bugs; recoverable errors use `Result`.

Debug builds also print the PG call stack, most recent call first, and map the generated
C to PG lines with `#line`, so gdb and lldb step through PG source:

```
panic at app.pg:2:15: index 7 out of bounds for array of length 3
stack trace (most recent call first):
  at main.inner (app.pg:2)
  at main.outer (app.pg:8)
  at main.main (app.pg:13)
```

A panic raised inside the prelude or the standard library (`unwrap` on `None`, for
example) is reported at the line of the program's own code that called it, and the trace
still lists the library frames. `unwrap()` and `expect(msg)` on an `Err` include the
error's text: `called `unwrap` on `Err`: not a number: '80x'`.

Deep recursion stays readable: a run of identical frames is printed once, followed by
`... repeated N more times`, and when more than 64 lines remain only the 48 innermost and
the 16 outermost are printed, around `... N more frames ...`. This also holds for the
trace printed after a stack overflow.

A native program's `main` runs on a thread with a 256 MiB stack (reserved, and used
only as deep as the recursion goes), so debug and release builds allow about the same
recursion depth on every platform. `PG_STACK_MB` sets another size; `PG_STACK_MB=0`
keeps the process's own stack. Recursion beyond it ends in a stack-overflow panic.

A panic inside a task of `concurrently`, `race`, `with_timeout` or a parallel function is
re-raised where the tasks are awaited. Its trace lists the task's own frames first (down to
the task's closure), then the frames that started it, through nested tasks.

Release builds keep neither, so they pay nothing for them (a panic in library code is then
reported at its location in the library).

## 7. Effects: capabilities

There is no ambient I/O. The program entry point receives the root capability:

```pg
fn main(io: Io) { ... }
fn main() { ... }                         // a program that does no I/O
fn main(io: Io) -> Result[(), Str] { ... }
```

`Io` can be narrowed into finer capabilities, so a function's signature can say exactly
what it may touch:

```pg
fn save(fs: Fs, path: Str, text: Str) -> Result[(), Str] { fs.write_file(path, text) }
fn jitter(r: Rand, c: Clock) { c.sleep_ms(r.int(1, 50)) }

fn main(io: Io) {
    let _ = save(io.fs(), "out.txt", "hi")
    jitter(io.rand(), io.clock())
}
```

| Capability | From | Methods |
|---|---|---|
| `Io` | `main` | everything below, plus `print println eprintln read_line read_file write_file args exit clock_ms random_int` |
| `Console` | `io.console()` | `print(s)`, `println(s)`, `eprintln(s)`, `read_line() -> Option[Str]` |
| `Fs` | `io.fs()` | `read_file(p) -> Result[Str, Str]`, `write_file(p, s)`, `append_file(p, s)`, `remove_file(p)` (all `Result[(), Str]`), `exists(p) -> Bool`, `is_dir(p) -> Bool`, `list_dir(p) -> Result[[Str], Str]`, `read_bytes(p) -> Result[[UInt8], Str]`, `write_bytes(p, bs)`, `read_range(p, offset, len) -> Result[[UInt8], Str]`, `stat(p)`/`lstat(p) -> Result[FileInfo, Str]` (`size modified_ms mode is_file is_dir is_symlink`), `create_dir(p)`, `create_dir_all(p)`, `remove_dir(p)`, `rename(from, to)`, `symlink(target, p)`, `read_link(p) -> Result[Str, Str]`, `set_mode(p, mode)`, `sync(p)` (fsync), `truncate(p, len)`; file handles: `open(p)` (read), `create(p)` (write, emptied), `append_to(p)`, `open_rw(p)` (read and write, kept), each `-> Result[File, Str]` |
| `Clock` | `io.clock()` | `now_ms() -> Int` (monotonic), `now_ns() -> Int` (monotonic nanoseconds, for timing short work), `unix_ms() -> Int` (wall clock, since 1970 UTC), `sleep_ms(ms)` |
| `Rand` | `io.rand()` | `int(lo, hi) -> Int` (inclusive), `float() -> Float` in [0, 1) |
| `Env` | `io.env()` | `args() -> [Str]` (the command-line arguments after the program name; `pg run f.pg a b` gives `["a", "b"]`), `get(name) -> Option[Str]` |
| `Proc` | `io.proc()` | `run(cmd, args)`, `run_input(cmd, args, stdin)`, both `-> Result[ProcOutput, Str]` with `code`, `stdout`, `stderr` (text: bytes that are not UTF-8 become U+FFFD); `exec(cmd, args, opts) -> Result[ProcResult, Str]` with `ProcOptions { input: [UInt8], cwd, env: [(Str, Str)], timeout_ms, max_output }` (start from `proc_options()`; -1: no limit) and `ProcResult { code, signal, timed_out, truncated, elapsed_ms, stdout: [UInt8], stderr: [UInt8] }`, `success()`: the program runs in a process group of its own, which is killed (SIGKILL) past the timeout; output past `max_output` bytes per stream is dropped. `spawn(cmd, args, opts) -> Result[Child, Str]` starts the program the same way and returns at once (see `Child` below). `exec` and `spawn` are POSIX only for now (an `Err` on Windows and WASI). No shell is involved; `run` and `exec` block their thread. Pipes are close-on-exec, so programs started by different threads do not hold each other's pipes |
| `Net` | `io.net()` | `tcp_connect(host, port) -> Result[TcpConn, Str]`, `tcp_listen(port) -> Result[TcpListener, Str]` (every interface), `tcp_listen_on(host, port)` (one address: `"127.0.0.1"` for this machine only, `"::"` for every IPv6 and IPv4 one), `poll(reads, accepts, writes, timeout_ms) -> Result[Ready, Str]` (which connections can be read or written and which listeners accepted, as indices `reads accepts writes`; -1: no time limit; in a task the others run meanwhile) |

`TcpConn` (`read(max) -> Result[Str, Str]`, text, empty at end of stream; `write(s)`;
`read_bytes(max) -> Result[[UInt8], Str]` and `write_bytes(bs)` for binary data;
`write_some(bs) -> Result[Int, Str]`, what the socket takes now without waiting;
`peer() -> Str`, the other end's address such as `127.0.0.1:52344`; `set_nodelay(on)`
and `nodelay()` for TCP_NODELAY; `set_recv_buffer(n)`, `set_send_buffer(n)`,
`recv_buffer()`, `send_buffer()` for the kernel buffer sizes, which the kernel may round
or double; `close()`)
and `TcpListener` (`accept() -> Result[TcpConn, Str]`; `accept_now() ->
Result[Option[TcpConn], Str]`, which does not wait; `port()`; `close()`) are
*resources*: holding one is the authority to use that one socket. They can be stored and
passed around, but not created or inspected outside the standard library (E0602). A copy
of a resource is the same socket, file or process, not a new one: several threads may
use one listener (the kernel gives each connection to one of them), and `close` on any
copy closes it for all. A call on a closed resource, through any copy, is an `Err`; it
never reaches whatever the operating system opened next under the same number. A
`close` while another thread is in a call on it (even one blocked in `accept` or
`read`) wakes that call, and the descriptor is released when it returns. Programs started
by `Proc` inherit no file, socket or pipe. So is
`File` (`read(max)` and `read_all()` `-> Result[[UInt8], Str]`, `write(bs)`,
`write_str(s)`, `read_at(offset, max)` and `write_at(offset, bs)`, which leave the
position alone, `seek(pos)`, `seek_end(delta)`, `position()`, `size()`, `sync()`,
`truncate(len)`, and `close()`, which takes `inout self`: a closed `File` returns `Err`
from every method). Reads and writes are not buffered. So is `Child`, a running program
from `Proc.spawn` (`wait() -> Result[ProcResult, Str]`; `wait_for(ms) ->
Result[Option[ProcResult], Str]`, `None` while it still runs, the pipes drained and the
timeout enforced meanwhile; `kill()`, SIGKILL to its process group; `pid()`). A `Child`
can be waited for once: waiting again, or from two threads at once, is an `Err`.

Rules that keep authority visible in signatures:

- Capabilities cannot be created (`Fs {}` is E0602), only derived from `Io`.
- They cannot be stored in a `var` (E0305), in a struct field or enum variant (E0350), or
  captured by a closure (E0351). They can only be passed as parameters, so a function
  without a capability parameter cannot do I/O, directly or indirectly.
- Parallel tasks that need I/O receive it as a parameter: `par_map_io(io, xs, fn(io, x) { ... })`.

## 8. Built-in methods

**Int:** `to_float abs to_str wrapping_add wrapping_sub wrapping_mul wrapping_shl
logical_shr rotate_left rotate_right count_ones leading_zeros trailing_zeros`, the checked
conversions `to_int8 to_int16 to_int32 to_uint8 to_uint16 to_uint32`, plus `min max
clamp pow` from the prelude (`2.pow(10) == 1024`; `pow` requires `exp >= 0` and panics on
overflow). Every integer type has the constants `MIN` and `MAX`: `Int.MAX`, `UInt8.MIN`.
**Int8 … UInt32:** `to_int to_float to_str wrapping_add wrapping_sub wrapping_mul rotate_left rotate_right`.
**[UInt8]:** `utf8` (to `Option[Str]`: `None` unless the bytes are valid UTF-8), `utf8_lossy` (to `Str`: each byte that does not start a valid UTF-8 sequence becomes U+FFFD), plus every array method.
**Float:** `to_int abs sqrt cbrt floor ceil round trunc pow exp ln log2 log10 sin cos tan asin acos atan sinh cosh tanh is_nan is_inf is_finite to_str to_bits` (and `Float.from_bits(n)`), and with a second `Float` argument `atan2` (`y.atan2(x)`) and `hypot`. They map to the C library's functions, so the last bit of a transcendental result can differ between platforms. `x.to_fixed(d)` writes `x` with `d` digits after the point (0 to 30; rounded to nearest as C's `printf` rounds the exact binary value, so `2.5.to_fixed(0)` is `"2"`), for example `"{total.to_fixed(2)}"`.
**Str:** `len slice split trim contains starts_with ends_with find to_upper to_lower
parse_int parse_float byte_at chars code_points bytes replace repeat lines is_empty trim_start trim_end strip_prefix strip_suffix trim_start_matches trim_end_matches`; `s.code_points()` is the
list of its code points (`"é!".code_points() == [233, 33]`) and `chr(n)` the
one-character string with code point `n` (`chr(233)` is `"é"`), and panics unless `n` is a
Unicode scalar value (0 to 0x10FFFF, not a surrogate), so every `Str` stays valid UTF-8. `to_upper` and `to_lower` change ASCII letters only (`"é"` stays as it is). `parse_int` takes an optional sign
and decimal digits (`"+5"`, `"-07"`), `None` if the value does not fit in `Int`;
`parse_float` takes an optional sign and decimal notation (`"1.5"`, `".5"`, `"5."`,
`"1e-3"`) or `inf`, `infinity`, `nan` in any letter case. Neither accepts surrounding
spaces, `_` separators or hex.
**[T]:** `len push pop insert remove clear truncate slice concat contains reverse sort repeat join`
and `xs[i]` indexing with bounds checks.

**Prelude (written in PG, `std/prelude.pg`; full listing in [`PRELUDE.md`](PRELUDE.md)):** `map filter fold each any all find position
index_of get first last is_empty sorted reversed swap sort_by_key sort_by take skip zip enumerate flatten range sum
sum_float minimum maximum`, for strings `words is_digit is_alpha is_alnum is_space` (ASCII) and `char_count pad_left pad_right pad_left_with pad_right_with` (counting code points: `price.to_fixed(2).pad_left(8)` right-aligns a column, `n.to_str().pad_left_with(5, "0")` pads with zeros),
`Option` / `Result` methods (`is_some is_none is_ok is_err
unwrap expect unwrap_or map and_then ok_or map_err ok`, and for `Result` also `unwrap_err err`), the ordered `Map[K: Ord, V]` and
the hash map `HashMap[K: Hash, V]` (both: `new get get_or contains set remove len is_empty
keys values entries iter update`; `update(k, default, f)` sets `k` to `f(old)` (`old` is
`default` for a missing key), taking the old value out of the map while `f` runs, so
growing a value in place does not copy it, and `HashMap`'s keeps the key's place; `HashMap` iterates in insertion order, except that `remove` moves the last entry into the
removed one's place; `Map` is a balanced tree, so `get`, `set` and `remove` take O(log n)
steps, it iterates in key order, `keys`, `values` and `entries` walk the whole tree, and
`iter` walks it lazily on a snapshot; `Map` also has the ordered queries `first last`,
`floor(k)` / `ceil(k)` (the entry with the largest key `<= k` / smallest `>= k`),
`range(lo, hi)` (the entries with `lo <= key < hi`, O(log n + m)) and `iter_from(lo)` (a
lazy walk from the first key `>= lo`)), `Set[T: Hash]` (`new from
insert remove contains len is_empty to_array iter union intersection difference is_subset`),
`StrBuilder` (`new push push_line len to_str`: appends in amortized constant time), lazy
iterators (below), and the parallel functions.

A function whose first parameter takes a value can be called with method syntax on that
value (`xs.sorted()`, `s.words()`). When the program defines a function with the same
name as a prelude function, `x.name(...)` calls the program's function, unless its first
parameter cannot take `x` (a different type) while the prelude's can: then it calls the
prelude's. A plain call `name(...)` always calls the program's function.

### Standard library modules

Modules shipped inside the compiler, imported with `import std.NAME` (no download, no
manifest entry). They are ordinary PG with `test` blocks; they need no grant, but their
functions that do I/O take the capability as a parameter like any other code.

| Module | Contents |
|---|---|
| `std.json` | `Json` enum (`Null Boolean Integer Number Text Array Object`: a number without a fraction or exponent that fits an `Int` parses as an exact `Integer`, any other as a `Number(Float)`), `parse(text) -> Result[Json, Str]` (depth-limited, `\u` escapes and surrogate pairs), `stringify`, `pretty`, accessors `get at as_str as_float as_int as_bool as_array as_object is_null with`, constructors `int object` |
| `std.regex` | `compile(pattern) -> Result[Regex, Str]`; `is_match matches_all find find_at find_all captures replace_all split` (`$1` in replacements), `escape`. A Pike VM: matching is linear in the input for every pattern, so there is no catastrophic backtracking. Classes, `\d \w \s`, anchors, groups `(…)`/`(?:…)`, `* + ? {m,n}` with lazy forms. Matches whole characters (code points); offsets are bytes |
| `std.http` | HTTP/1.1 over `Net`: `get(net, url)`, `post(net, url, type, body)`, `request(...)`; `serve(listener, handler, max)` and `handle(conn, handler)` with `fn(Request) -> Response`, and `handle_within(io, conn, handler, timeout_ms) -> Result[Exchange, Str]`, which bounds reading the request and sending the answer and says what was exchanged (`method path status bytes_in bytes_out`); `Request.header/route/query`, `response(status, body)`, `with_header`, `parse_url`, `url_encode/url_decode`; chunked responses. Plain `http://` |
| `std.time` | `DateTime` (UTC, ms precision): `now(clock)`, `date(y, m, d)`, `from_unix_ms`, `parse_iso`; `unix_ms add_ms add_days add_months diff_ms weekday weekday_name day_of_year date_iso iso iso_ms format("YYYY-MM-DD hh:mm:ss")`; `is_leap_year days_in_month duration_text`; `Ord`, `Show` |
| `std.path` | `join join_all base_name dir_name extension stem with_extension is_absolute normalize components` (pure string operations, `/` separated) |
| `std.csv` | RFC 4180: `parse(text)`, `parse_with(text, sep)` (quoted fields, `""` escapes, fields spanning lines, `\r\n`), `format(rows)`, `format_row`, `quote_field`; `parse_table(text) -> Table` with a header row: `column get values len to_csv`. Errors name the line |
| `std.math` | Constants `PI TAU E SQRT_2 LN_2 LN_10`; `inf() nan() degrees radians lerp clamp_f approx_eq(a, b, tol)`; `gcd lcm` on `Int` |
| `std.cli` | Command-line parsing: `app(name, about)` then `.flag(long, short, help)`, `.option(long, short, help, default)`, `.positional(name, help)`, `.rest(name, help)`; `parse(io.args()) -> Result[Args, Str]` (`--name=v`, `--name v`, `-n v`, `-nv`, `-abc`, `--`; errors end with the usage); `Args.flag value values int get rest command`; `usage()`; `--help`/`-h` built in; subcommands with `.command(app(name, about)...)` (nestable): the program's options are shared and accepted on either side of the command name, `args.command()` is the command given (`"user add"` for nested ones), an unknown one gets a "did you mean", and `spec.help_for(args)` is the help of the command asked about |
| `std.toml` | `parse(text) -> Result[Toml, Str]` (errors name the line): a `Toml` enum (`Text Integer Number Boolean Datetime Array Table`, tables in document order) from the common subset of TOML 1.0: bare, quoted and dotted keys, `[a.b]` headers, `[[arrays of tables]]`, basic and literal strings (multi-line too) with escapes, `0x`/`0o`/`0b` and `_` in integers, `inf`/`nan`, arrays over several lines, inline tables, comments; dates kept as text. Accessors `get("server.port") get_path key at keys kind as_str as_int as_float as_bool as_datetime as_array as_table`. Writing: `doc.stringify() -> Result[Str, Str]` (a table; `parse` reads it back as the same value, keys in order), `value_text(v)`, `key_text(k)`, `quote(s)` |
| `std.encoding` | `hex_encode hex_decode`, `base64_encode base64_decode` (RFC 4648, padded), `base64url_encode base64url_decode` (URL-safe, unpadded; decoding accepts both), `percent_encode percent_decode` (RFC 3986 unreserved characters kept); each encoder has a `_bytes` form for `[UInt8]`, each decoder returns `Result` (with a `_str` form that checks UTF-8) and names the offending index |
| `std.hash` | `sha256(s) -> Str` (hex), `sha256_bytes`, `sha256_digest -> [UInt8]`, `hmac_sha256(key, msg)`, `hmac_sha256_digest`, `crc32` (IEEE, as a non-negative `Int`), `crc32_bytes`, `crc32_update` (streaming), `crc32_update_range(crc, data, from, to)` (no copy; eight bytes per step), `fnv1a64` (64 bits as an `Int`), `hex64` |
| `std.random` | `seeded(seed) -> Rng` (xoshiro256** seeded by splitmix64: the same sequence on every platform, no capability needed) or `from_rand(rand)`; `Rng.next_int int_in(lo, hi)` (inclusive, unbiased) `below(n) float float_in bool chance shuffle(&xs) choice(xs) -> Option sample(xs, k)`. Not for cryptography |
| `std.collections` | `Heap[T: Ord]` (binary min-heap: `heap() heap_of(xs) Heap.new from_array push pop peek len is_empty to_array into_sorted`); `HeapBy[T]` (ordered by a function: `heap_by(cmp) heap_by_of(xs, cmp) push pop replace_top peek len is_empty into_sorted`, for orders known at run time); `Deque[T]` (double-ended queue: `deque() deque_of(xs) Deque.new push_back push_front pop_front pop_back front back get set clear len is_empty to_array`); `BitSet` (`bitset(size) bitset_of set clear toggle contains count to_array union intersection difference is_subset`); `counts(xs) -> HashMap[T, Int]`, `most_common(xs, k)`, `group_by(xs, key)`, `unique`, `chunks(xs, n)` |
| `std.bigint` | `BigInt`, arbitrary-precision and signed: `from_int parse(decimal) -> Option zero one`; `add sub mul divmod(d) -> Option` (truncating, like `Int`'s `/` and `%`) `div rem pow neg abs sign is_zero is_negative to_int -> Option to_str`; `Ord`, `Hash`, `Show` (interpolation prints the digits) |
| `std.text` | `wrap(s, width)` `wrap_lines indent(s, prefix) dedent truncate`; `split_words snake_case camel_case pascal_case kebab_case constant_case title_case capitalize`; `levenshtein similarity closest(word, candidates, max)` ("did you mean"); `common_prefix common_suffix`; `format_int_grouped(1234567) == "1,234,567"`, `format_int_with(n, sep)`. Widths and distances count code points |

In a program, `{` starts interpolation, so a counted regex repeat is written `"a\{2,3}"`,
or as a raw string: `r"a{2,3}"`.

### Parallelism

| Function | Meaning |
|---|---|
| `xs.par_map(f)` | `xs.map(f)`, with elements processed on all cores |
| `par_map_io(io, xs, f)` | the same for `f: fn(Io, T) -> U` |
| `threads_io(io, xs, f)` | like `par_map_io`, with a thread per element whatever the number of cores (at most 256): for tasks that run until told to stop, such as an accept loop beside workers |
| `par(f, g)` | run two closures in parallel, return `(f(), g())` |
| `par_all(tasks)` | run an array of closures in parallel, results in order |

These calls are structured: they return only when every task is done. Tasks see copies
of the values they capture (value semantics), so data races are impossible in safe code.
A panic in a task is re-raised in the calling thread after the others finish. Nested
parallel calls run inline when no core is free. The worker count defaults to the number
of CPUs and can be set with the `PG_THREADS` environment variable. Programs that do not
use parallelism keep non-atomic reference counts.

### Concurrent tasks and cancellation

For work that waits (on sockets, timers, other processes), tasks run as coroutines on an
event loop and can be cancelled:

| Function | Meaning |
|---|---|
| `concurrently(io, tasks)` | run every `fn(Io) -> T` at once; results in order |
| `race(io, tasks)` | the result of the first task to finish; the others are cancelled |
| `with_timeout(io, ms, task)` | `Some(result)`, or `None` if the task ended after the deadline (it is cancelled at the deadline; it always starts, and a negative `ms` means no deadline) |
| `io.cancelled()` | whether the current task has been cancelled |
| `io.watch_stop()` | from now on SIGINT and SIGTERM (Ctrl-C, `kill`) request a stop instead of ending the program |
| `io.stop_requested()` | whether a stop has been requested since `watch_stop` |

Like the parallel functions, these are structured: they return only after every task has
stopped, so no task outlives the call that started it. There is no `async` keyword and no
coloured functions: a task is an ordinary closure. Cancellation is cooperative and
scoped: cancelling a task also cancels the tasks it started. In a cancelled task,
`sleep_ms` returns early and `TcpConn.read` / `TcpListener.accept` return
`Err("cancelled")`; long computations can poll `io.cancelled()`. A panic in
`concurrently` cancels the siblings and is re-raised; in `race` and `with_timeout`, a
panic after cancellation (e.g. from unwrapping `Err("cancelled")`) is ignored.

Each task is a stackful coroutine with its own stack (1 MiB of reserved address space with
a guard page, committed lazily; `PG_TASK_STACK_KB` changes the size). The thread that calls
`concurrently`, `race` or `with_timeout` drives a `poll` reactor: when a task would block
on `sleep_ms`, `accept`, `read`, `write` or `connect`, it parks and the loop runs another
task, so ten thousand tasks waiting on sockets or timers cost ten thousand small stacks,
not ten thousand threads. Nested task groups run on the same loop. Deadlines of
`with_timeout` are timers on the loop, so a timed-out task is woken and cancelled even
while it waits. Tasks on one loop never run at the same time; `io.cancelled()` also yields
to the loop, so a long computation that polls it lets the other tasks progress. CPU-bound
work belongs in `par_map` and friends, which use all cores.

**Stopping on a signal.** After `io.watch_stop()`, the first SIGINT or SIGTERM sets a flag
that `io.stop_requested()` reads, and every `net.poll` (in any task, with or without
sockets, whatever its time limit) returns at once with nothing ready while the flag is
set. A server loop that polls can so finish the requests in flight, close its files and
return from `main` normally; a task that only calls `net.poll([], [], [], -1)` is a stop
watcher for a `race`. A second signal ends the program as the default action would (exit
status 128 + signal). Other blocking calls (`sleep_ms`, `read`, `accept`) are not woken:
the program sees the stop when it next polls or checks the flag. While watching, a
blocking poll wakes at least every 100 ms, so a stop is seen within that time even if the
signal arrives just before the poll starts. On Windows, Ctrl-C and Ctrl-Break set the flag
but do not interrupt a poll already blocked (it ends at its timeout or after 100 ms); on
wasm32-wasi there are no signals and `watch_stop` does nothing.

Standard output is flushed before the program blocks (a poll, a sleep, a read on a
connection), so a line printed before waiting reaches a pipe or a log file at once.

## 9. Modules and packages

`import a.b` loads `a/b.pg` and binds the module name `b`; `import a.b as x` binds `x`.
Outside a package, paths are relative to the directory of the program's main file; inside
a package, relative to its `src/`. Items are accessed as `b.f()`, `b.Type`,
`b.Type { ... }`, `b.Type.f()`, `b.Variant` or `b.Type.Variant`. Only `pub` items are
visible. Each module is loaded once, and modules may import each other.

### Packages

A package is a directory containing `pg.toml`:

```toml
[package]
name = "app"
version = "0.1.0"
entry = "src/main.pg"        # default

[dependencies]
geometry = { path = "../geometry" }
logger = { git = "https://example.com/logger.git", rev = "v1.2.0", allow = ["io"] }
```

- `import NAME` loads the dependency's `src/lib.pg`; `import NAME.sub` loads
  `src/sub.pg`. A dependency's own imports resolve inside that dependency.
- Git dependencies are cloned into `.pg/deps/`. `pg.lock` records, for each package, its
  source, commit and a SHA-256 checksum of its `.pg` files and manifest. `pg fetch`
  restores exactly the locked commits and fails if a checkout's contents no longer match
  the checksum; `pg update` resolves again (honouring `rev`) and rewrites the lock.
  `dir = "packages/sqlite"` takes the package from a subdirectory of the repository
  (relative, without `..`), so one repository can hold several packages; the
  first-party ones in [`packages/`](../packages/README.md) are used this way. They are
  listed in `packages/index.toml`, which the compiler carries: `pg search [TERM]` lists
  them and `pg add NAME` adds one with its `git`, `dir` and the grants the index gives
  it (printed, and written to `pg.toml` for review). Only the package's directory is
  fetched (a partial, sparse clone) when git supports it.
- **Capability grants.** The main package has every capability. A dependency has none
  unless granted: `allow = ["fs"]` lets its modules use `Fs` (likewise `net` for `Net`,
  `TcpConn` and `TcpListener`, and `clock`, `rand`, `env`, `console`, `proc` for `Proc`); `allow = ["io"]`
  grants all of these and `Io` itself; using one without the grant is E0600.
  `allow = ["unsafe"]` lets them declare `unsafe extern` functions (otherwise E0601).
  Grants are transitive but can only shrink: a dependency of a dependency gets at most
  what its parent was granted. `pg audit` lists the grants and the actual use.

### Registries and signed releases

A registry is a directory, local or a git repository, that holds signed releases:

```toml
[registry]
default = "https://example.com/pg-registry.git"   # or a local path

[dependencies]
json = { version = "1.2" }                         # from the default registry
csv = { version = "=0.3.1", registry = "../registry", key = "9f2c…" }
```

- **Versions** are `MAJOR.MINOR.PATCH`. A requirement `1.2` or `1.2.0` means any
  compatible release (`>=1.2.0, <2.0.0`; for `0.x`, the same minor). `=1.2.3` means
  exactly that release, and `*` means any. The newest matching release that is not
  yanked is chosen, then pinned in `pg.lock` with its version and checksum.
- **Publishing.** `pg keygen` creates an Ed25519 key in `~/.pg/signing.key` (`$PG_HOME`
  overrides the directory). `pg publish --registry DIR` packs the manifest, `src/`, the
  native `link` files and `README.md` into a deterministic archive. It signs
  `name, version, SHA-256(archive)` and adds the release to `index/NAME.toml`. Published
  versions are immutable, and a published package may not depend on local paths.
  `--registry` may also be a git URL: `pg publish`, `pg owner add` and `pg yank` keep a
  clone under `$PG_HOME/registries`, apply the change, commit it and push. A push that
  loses a race with another publisher is retried on top of the new head.
  `sparse+http://HOST` (or `sparse+https://`) names a registry served by
  `pg registry serve DIR`: clients download `index/NAME.toml` and the archives they need
  with `curl`, and send changes (the new index and archives) to
  `POST /api/v1/update/NAME`. The server accepts a change only if it extends the signed
  history (owners and releases are only added, every grant, release and yank is signed
  by a trusted owner, archives match their checksums), so it needs no accounts.
- **Owners.** The first publisher's key signs its own owner record. `pg owner add KEY`
  lets another key publish; the grant is signed by an existing owner. `pg yank VERSION`
  hides a release from new resolutions, while lockfiles that name it keep working. A yank
  is signed (`pg-yank-v1`, name, version, `yanked` or `restored`) by an owner, and
  clients ignore yank flags without a valid signature from a key they trust, so a
  registry host cannot hide releases on its own. `pg yank VERSION --undo` restores one.
- **Verification.** When it fetches a release, `pg` checks the archive's SHA-256
  against the signed checksum and the lockfile. It checks the Ed25519 signature, and that
  the signing key is trusted. The trusted keys are the one pinned in `pg.lock` (or the
  manifest's `key`), plus every owner that key granted, directly or not. On the first
  fetch, the package's first owner is pinned. The pin survives `pg update`, so a
  registry that is compromised or rewritten cannot slip in a release signed by a
  stranger: it fails with "not trusted". To accept new owners on purpose, delete the
  package's entry from `pg.lock` or set `key`.

## 10. Tests

```pg
test "parsing" {
    assert(parse("1+2") == Ok(3))
}
```

`pg test FILE.pg` runs each test in isolation; a panic fails that test only. On Linux and
macOS each test runs in a child process, so a crash (a stack overflow, a segfault in linked
C code) also fails only that test (`PG_TEST_NOFORK=1` runs them in one process, as
`--sanitize` builds do; there, if a test panicked, the leak check at exit is skipped with a
note, since a panic does not free what it held). `io.exit(code)` releases what the
function calling it owns before ending the process, so a `--sanitize` build reports no
leak for an early exit; values of callers stay reachable from their frames. An exit from
inside a task of `concurrently` or `race` is the exception: the leak checker does not
scan the stack outside the task and reports the callers' values.
`--filter TEXT` runs only the tests whose name contains TEXT (and fails when none does); it can be given several times, and `module: name` (as `pg facts` lists tests) selects that test. For
`assert(a == b)` the failure message shows both sides.

`bench "name" { ... }` declares a benchmark (`bench` is a keyword only before a string).
`pg test` type-checks benchmarks without running them; `pg bench FILE.pg [--filter TEXT]`
builds optimized code and runs each one in batches until a batch takes 10 ms, then
takes 11 samples within a time budget (`$PG_BENCH_MS`, default 300 ms) and prints the
median time per iteration with the fastest and slowest samples. `black_box(x)` returns
`x` and makes the optimizer assume it is used, so a result is not computed away and a
constant argument is not folded: `bench "fib" { black_box(fib(black_box(20))) }`.

`pg test --coverage` (also `pg run --coverage`) builds with GCC's coverage
instrumentation, runs the tests, and reports for each of the program's own files the
lines of code that ran at least once and the ranges that never did, counting functions
no test calls; `pg-coverage.lcov` (`$PG_COVERAGE_OUT`) holds the counts in LCOV format.
It needs `gcc` and `gcov`, and native debug builds.
`pg build --coverage -o OUT` keeps the instrumented objects in `OUT.coverage`: every run
of `OUT` adds its counts there (until the next build), and `pg coverage OUT.coverage`
reports them the same way, so an integration script that drives the built program
measures what it covers. `test` blocks are not counted in a build.

`--sanitize` (with `run`, `test`, `build` and `bench`) builds with AddressSanitizer and
UndefinedBehaviorSanitizer, `--sanitize=thread` with ThreadSanitizer. PG code cannot cause
memory errors itself, so what these find is in the runtime, in generated C (a compiler
bug) or in C code linked through `unsafe extern`: the program stops with the
sanitizer's report. The runtime's free lists are off under sanitizers, so every
allocation is seen. Debug builds use `-O1` instead of `-O0` under a sanitizer.

A test that needs files, the clock, randomness or the network takes the program's `Io`,
as `main` does: `test "roundtrip" (io: Io) { ... }`. No other parameter is allowed
(E0331). The test's own capabilities are those of the package being tested, so code
that takes `Rand` or `Net` is tested with real values instead of a pure stand-in.

`expect_panic(fn() { ... })` runs the closure, which must panic, and returns the panic's
message, so a test can check that bad input is refused:
`assert(expect_panic(fn() { let _ = matmul(a, b) }).contains("dimension"))`. It is only
allowed in `test` blocks (E0327): a program handles failure with `Result`. On the WASI
targets a panic cannot be caught, so a test that uses `expect_panic` fails there.

### Property tests from contracts

`pg test` also derives a test from every function of the main file that has a
`requires` or `ensures` clause, no type parameters, no `inout` or capability parameters,
and parameters of generatable types (`Int`, `Bool`, `Float`, `Str`, arrays and `Option`s
of these, pairs, and non-generic structs of the main file whose fields are all generatable
and not refined; a struct shrinks one field at a time). The test calls the function with 100 pseudo-random inputs that grow
in size; inputs rejected by the function's own `requires` are discarded. Any other panic
(a violated `ensures`, an overflow, an index out of bounds, a contract of a function it
calls) fails the test, and the failing input is shrunk to a minimal counterexample.
About one generated `Float` in sixteen is a value that breaks float code (NaN, `inf`,
`-inf`, `-0.0`, `±1e308`, the smallest subnormal) and another is very large; a function
that does not handle them should say so with `requires x.is_finite()`.

```
test contract of `abs_val` (100 generated cases) ... panic at <property tests>:36:13:
  contract of `abs_val` fails for abs_val(x = -1) after 46 cases:
  postcondition violated: ensures result >= 0 (at buggy.pg:5:20)
```

Runs are deterministic (the seed derives from the function name). `PG_NO_PROPERTIES=1`
turns the derived tests off; WebAssembly targets do not run them.

## 11. Foreign functions

```pg
unsafe extern fn c_abs(x: Int) -> Int = "llabs"
```

The declaration must be marked `unsafe` (E0102). `pg audit` lists every `unsafe extern`
in a program. These types may cross the boundary (anything else is E0209):

| PG type | C parameter | C return |
|---|---|---|
| `Int`, `Float`, `Bool` | `int64_t`, `double`, `bool` | same |
| `()` | — | `void` |
| `Str` | `const char *` (NUL-terminated, borrowed for the call) | `const char *`, copied; C keeps ownership |
| `[Int]`, `[Float]`, `[UInt8]` (any fixed-width element) | two arguments: `const int64_t *` / `const double *` / `const uint8_t *` and `int64_t` length | — |
| struct of `Int`/`Float`/`Bool` fields, or of such structs | the same C struct, by value | same |
| `inout Int`, `inout Float`, `inout Bool` | `int64_t *`, `double *`, `bool *` into the variable | — |
| `inout [Int]`, `inout [Float]`, `inout [UInt8]` (any fixed-width element) | `int64_t *` / `double *` / `uint8_t *` and `int64_t` length; C may change elements, not the length | — |
| `CPtr` (an opaque C pointer; `CPtr {}` is null, `is_null()`, `addr()`) | `void *` | `void *` |
| `inout CPtr` | `void **`: C hands back a pointer through it | — |
| `fn(A...) -> R` with `Int`/`Float`/`Bool` parameters and an `Int`/`Float`/`Bool`/`()` result | two arguments: `R (*)(void *ctx, A...)` and `void *ctx`; C calls `f(ctx, ...)` during the call only | — |

A struct crosses with the layout C gives the equivalent declaration, fields in order:

```pg
struct Vec2 { x: Float, y: Float }               // typedef struct { double x, y; } Vec2;
unsafe extern fn vec2_add(a: Vec2, b: Vec2) -> Vec2 = "vec2_add"
unsafe extern fn shout(s: Str) -> Str = "shout"
unsafe extern fn sum(xs: [Int]) -> Int = "sum_ints"  // int64_t sum_ints(const int64_t *, int64_t)
unsafe extern fn scale(inout xs: [Float], k: Float) = "scale"  // void scale(double *, int64_t, double)
unsafe extern fn apply_n(f: fn(Int) -> Int, n: Int, x: Int) -> Int = "apply_n"
// int64_t apply_n(int64_t (*f)(void *, int64_t), void *ctx, int64_t n, int64_t x)
```

An `unsafe extern` function is declared to C under a name of PG's own bound to the C
symbol, so it may be a function the C library's headers also declare (`llabs` above,
whose header type `long long` differs from `int64_t` in spelling). Without `inout`
parameters it can be used as a function value, `[-3, 4].map(c_abs)`, which wraps it in
a closure. An `inout` array is made unique before the call (copy on write), so values that shared
it keep their old elements. A callback may be any closure; a panic inside it unwinds
through the C frames without running C cleanup.

`pg bindgen lib.h -o lib.pg` writes these declarations for a C header: the header goes
through the C preprocessor, and the functions, plain structs, enum values and numeric
`#define`s that come from it become PG. `int` is `Int32`, `int64_t`, `long` and
`size_t` are `Int` (PG has no unsigned 64-bit type), `double` is `Float`,
`const char *` is `Str`, `const T *` followed by a length is `[T]` (the length may be
32 bits on 64-bit targets; pass `--wasm` when binding for WebAssembly, where it must
be 64), `T *` followed by a length is `inout [T]` (C fills the buffer: `uint8_t *buf,
size_t len` is `inout buf: [UInt8]`), `T *` alone is `inout T` for `Int`/`Float`/`Bool`, `T **` is `inout CPtr`, other
pointers are `CPtr`, and a function pointer followed by a `void *` is a callback.
What cannot be bound (variadic functions, `float`, unions, bit-fields, inline
functions, globals) is listed at the end with the reason. Functions declared in headers
that the header includes are bound with `--also other.h`; `-I` and `-D` go to the
preprocessor.

C code is compiled and linked with `--link`, which takes C sources, objects, archives,
`-lNAME` and `-LDIR`: `pg run --link native/vec.c main.pg`. A package lists its native
files in its manifest, `link = ["native/vec.c"]` under `[package]`, and the system
libraries it needs as `libs = ["sqlite3"]` (passed as `-lsqlite3`, after the package's
files). A dependency that links native code or system libraries must be granted
`unsafe` (E0601).

### WebAssembly

`pg build --target wasm32-wasi main.pg` produces `main.wasm`, a WASI preview 1 module.
`pg run --target wasm32-wasi` runs it with `wasmtime` if installed, otherwise with
Node's built-in WASI. This needs clang with the wasm32 target and a WASI sysroot:
`$WASI_SYSROOT`, the WASI SDK in `/opt/wasi-sdk`, or a distribution's `wasi-libc` package.
`$PG_WASM_CC` overrides the compiler. `--link` files are compiled for wasm too.

WASI has one thread, no stack unwinding and no sockets, so on this target:

- `par_map`, `par` and `par_all` run sequentially, with the same results.
- `concurrently` runs its tasks one after another. `race` runs the first task, which
  wins. `with_timeout` cancels cooperatively: sleeps and `io.cancelled()` see the
  deadline.
- `tcp_connect` and `tcp_listen` return `Err`. A panic ends the program with exit
  code 101. `pg test` runs each test in a process of its own.

Two more WASI targets:

- `--target wasm32-wasip2` builds a WASI preview 2 **component**. With `wasm-tools` and
  the preview 1 adapter (`wasi_snapshot_preview1.command.wasm` from a wasmtime release,
  found through `$PG_WASI_ADAPTER`) the preview 1 module is wrapped into a component;
  otherwise clang builds it directly, which needs the WASI SDK 22 or later. It runs with
  `wasmtime` (or `jco run`).
- `--target wasm32-wasi-threads` builds a module with shared memory where `par_map`,
  `par` and `par_all` run on real threads (`$PG_THREADS` threads, 4 by default). It needs
  a sysroot with `lib/wasm32-wasi-threads` (the WASI SDK has one) and a runtime that
  implements wasi-threads, such as wasmtime up to version 46 (`-W threads=y -S
  threads=y`, which `pg run` passes). Tasks stay sequential: WASI cannot switch stacks.

## 12. Tooling

- **Builds.** `pg run` and `pg build` cache finished programs under `$PG_HOME/cache`
  (default `~/.pg/cache`), keyed by a hash of the generated C, the compiler and its
  version, the flags and the linked files, so running an unchanged program does not
  compile it again. Large programs are split into eight C units: each function goes to
  a unit chosen by a hash of its name and each unit declares only what it uses, so the
  units compile in parallel and an edit recompiles only the units it touches (objects are
  cached too). `PG_UNITS=n` forces the number of units, `PG_NO_CACHE=1` turns caching
  off. Debug builds use `tcc` when it is installed and the program starts no threads; it
  compiles about twenty times faster than `cc -O0`. `--cc` or `$CC` picks a compiler
  explicitly and `PG_NO_TCC=1` opts out.
- `pg run --profile` builds optimized, samples the call stack a thousand times per second
  of CPU time (SIGPROF; not on Windows or WebAssembly) and at exit prints the functions
  by total and self time and writes folded stacks (`outer;inner;leaf COUNT`, for
  flamegraph.pl or speedscope) to `pg-profile.folded` or `$PG_PROFILE_OUT`. Time spent
  in the runtime appears below its caller under the operation's name: `runtime: malloc`,
  `free`, `string concatenation`, `string append`, `string building`, `float formatting`,
  `int formatting`, `array growth`, `array copy (copy-on-write)`, `sort`, `join`,
  `Str.split`, `Str.replace`, `output`, `input`.
- `pg fmt` is the canonical formatter; `pg fmt --check` fails on unformatted files. A file
  that does not parse is reported with its parse error and left as it is.
- `pg doc` renders `///` comments, signatures, traits and impls as Markdown; with
  `--html DIR` it writes a page per module.
- `pg explain E0xxx` prints the explanation of a diagnostic code from the error index
  (docs/ERRORS.md), with an example that the test suite checks.
- `pg site DIR [--wasm pg.wasm]` writes the website: guide, this reference, the prelude,
  the standard library's API, the error index and the playground, in which the compiler
  (built for `wasm32-wasip1`) checks, verifies and formats code in the browser.
  `pg playground [--port N] [--site DIR] [--timeout S] [--native]` serves it and runs
  programs: compiled to `wasm32-wasi`, with no preopened directories, an empty
  environment, a time limit and at most 64 KiB of output per stream.
- `pg mcp` is a Model Context Protocol server (JSON-RPC 2.0, one message per line on
  stdin/stdout) with the tools `pg_check`, `pg_fix`, `pg_query`, `pg_rename`, `pg_run`,
  `pg_test`, `pg_fmt`, `pg_verify`, `pg_facts`, `pg_explain`, `pg_guide`, `pg_doc`,
  `pg_packages` and `pg_audit`. `pg_packages` searches the package index (what each
  package does, its grants, its system library, the `pg add` command); `pg_doc` with
  `module: "std"` lists the standard modules. `pg_guide` is `pg guide`: a one-page reference for writing PG
  ([QUICKREF.md](QUICKREF.md)), whose examples the test suite runs.
  `pg_query` and `pg_rename` are `pg query`, `pg_facts` is `pg facts` (below; its
  `compare` argument takes an earlier result). `pg_fix` applies the fixes of §13
  (in place with `path`; with `source` it returns the fixed source). `pg_run` takes `release` (an optimized build),
  `stdin` and `max_output_bytes` (default 1 MiB per stream; longer output keeps its start
  and its end, cut at line boundaries, and says how much was left out).
- `pg lsp` speaks the Language Server Protocol over stdin/stdout (full document sync):
  diagnostics, hover (types, signatures, doc comments), go to definition, find
  references, call hierarchy (incoming and outgoing calls, as `pg query calls`), rename (locals, functions, methods and struct fields, across modules and
  inside string interpolation; items of the standard library are refused; checked as
  `pg query rename` below), inlay hints with the inferred
  types of `let`/`var` bindings, code actions (the fixes of §13), completion (members after `.` and names in
  scope), document symbols and formatting.

- `pg query KIND FILE.pg [LINE COL] [NEW] [--write]` answers the language server's
  semantic queries as one JSON value, for tools that do not speak LSP: `symbols` (the
  file's declarations, nested, with `kind` such as `function`, `struct`, `field`),
  `hover` (type or signature and doc comment), `definition` (the declaration's name) and
  `references` (every place naming the same symbol; fields are told apart by struct).
  `members` gives the type of the variable, parameter or field named at the position and
  its fields and methods (with signatures), including prelude functions callable with
  method syntax.
  `calls` takes the function named at the position, or the one whose body holds it, and
  gives its `callers` and `callees` (each the other function and the call site) and the
  `tests` that reach it through calls, which are the tests to run after changing it. A
  lambda's calls count as calls of the function it is written in, passing a function as a
  value counts as calling it, and a trait method called through `dyn` or a bounded type
  parameter counts as a call of every user implementation of it, as do `==`, `<`, ... and
  string interpolation for a user `eq`, `cmp` or `show`. Generic code thus counts as
  calling the implementations of every type, so `tests` can list a test that never uses
  one (an over-approximation, never an omission, except for a user implementation called
  from inside a derived `eq`, `cmp`, `show` or `hash` of a containing type).
  Positions are 1-based `line`/`col`, ranges end at `end_line`/`end_col` (exclusive).
  `rename` returns the edits of a rename and, with `--write`, applies them. A rename is
  checked before anything is written: the renamed program is type-checked again, and the
  new name's references must be exactly the renamed places. Because PG allows shadowing,
  renaming `x` to `y` next to another `y` can type-check and still change what `x + y`
  means; such renames are refused ("would change what a name refers to"), as are renames
  that break the program. Errors are `{"error": "..."}` with exit status 1.

- `pg facts FILE.pg` prints what the program promises and may do, as JSON: for each
  function written in it, its signature, whether it is `pub`, the capabilities it takes,
  its `requires`/`ensures` clauses, how many contract checks arising in it are proved,
  left to run time or violated, how many overflow checks were removed, a fingerprint of
  its `body` (its typed body, contracts and lambdas without source positions, so layout,
  comments and moving code do not change it) and the `tests` that reach it through calls
  (as `pg query calls` finds them); the names of its test blocks; and its `unsafe extern`
  functions. `pg facts FILE.pg --compare
  OLD.json` lists what changed since an earlier snapshot. Warnings (exit status 1) are
  changes that weaken or widen the program and deserve a reviewer's look: a removed or
  changed `pub` function or a `requires` added to one, a capability a function did not
  take before (or a new function that takes one), a removed `ensures`, a contract check
  moved from proved to run time or a violation, fewer overflow checks proved unnecessary,
  a removed test block, a new `unsafe extern`. Other changes are `info`. A warning is not
  an error: it says what a change gave up, so that a change made only to get the checks
  through (by deleting a test or a postcondition) does not go unnoticed. The comparison
  also lists `tests_to_run`: the tests reaching a function whose body or signature
  changed or that is new, and new tests, named `module: name`, which `pg test --filter`
  accepts. Run them first for quick feedback, then the whole suite.

## 13. Diagnostics

Every error has a stable code (`E0xxx`), a primary location and usually a `help:` line.
`pg explain CODE` explains it; [the error index](ERRORS.md) lists them all.
`--json` prints one JSON object per diagnostic:

```json
{"severity":"error","code":"E0323","message":"...","file":"a.pg","line":9,"col":15,"help":"...","fixes":[]}
```

Every independent error is reported: after an error in a statement, the check goes on
with the next one (a binding that failed is given a type nothing contradicts), and errors
that may only follow from an earlier one in the same function (uses of a binding that
failed, a missing value, unreachable code) are left out. At most 20 are reported per
function. An impl with a missing method, a method its trait does not declare or a method
whose signature differs from the trait's is reported and the bodies are still checked
(calls use the trait's signature); errors are listed in source order.

`fixes` lists machine-applicable fixes, each a `title` and `edits` in the diagnostic's
file: replace from `line`:`col` up to `end_line`:`end_col` (exclusive; lines and columns
start at 1 and count characters) by `text`. For example, assigning to a `let` binding:

```json
"fixes":[{"title":"use `var` instead of `let`","edits":[{"line":2,"col":5,"end_line":2,"end_col":8,"text":"var"}]}]
```

Code written as in another language gets a help line with the PG way: `let` used as a value, `loop`,
`as` casts, `[x; n]`, `c ? a : b`, format specifiers in interpolation, character literals,
`{{` in strings, `::` paths, loop labels, nested `fn` declarations, `pub` fields, enum
variants with named fields, `**`, `~`, and type and method names such as `String`, `Vec`,
`Vec.new()`, `.collect()`, `.size()` or `.split_whitespace()`.

Fixes are offered for a misspelled name with one close match ("did you mean"), `let`
that must be `var` (E0310), `var` that must be `let` because it holds a capability
(E0305) or has a refinement type (E0363), and a missing `&`
before a variable passed to an `inout` parameter (E0324), `inout` in the wrong place
(E0100: `f(inout x)` becomes `f(&x)`, `xs: inout [T]` becomes `inout xs: [T]`), and an integer literal where a
`Float` is expected (E0300: `2` becomes `2.0`, only when the literal is the whole argument,
initializer or returned value), a type name of another language with a plain PG
equivalent (E0200: `String` becomes `Str`, `i64` `Int`, `bool` `Bool`), `::` in a path
(E0100: becomes `.`) and `{{x}}` in a string (E0004: becomes `\{x\}`). A fix is only offered when the
source text says what the fix expects (for example exactly one `let name` on the
declaring line); otherwise `fixes` is empty. `pg fix FILE.pg` applies the first fix of
each error in the file, checks again, and repeats until the file checks (exit 0) or no
fix applies (exit 1, with the remaining errors). The language server's quick fixes and
the MCP tools use the same fixes. A fix makes the code compile; it does not decide that
the result is what was meant, so review it like any other change.
