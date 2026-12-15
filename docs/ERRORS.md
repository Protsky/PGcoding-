# PG error index

Every diagnostic the compiler prints has a stable code. `pg explain E0300` prints the
entry for one code. Each example below is compiled by the test suite and must fail with
the code of its section. Examples that are statements run inside `fn main(io: Io)`.

## E0000: cannot read a source file

A file named on the command line, or a module reached through `import`, could not be
read: it does not exist or is not readable.

```text
$ pg run missing.pg
error[E0000]: cannot read `missing.pg`: No such file or directory
```

Check the path. Modules are looked up next to the importing file (`import geo` reads
`geo.pg`, `import a.b` reads `a/b.pg`) and in the package's dependencies.

## E0001: unterminated block comment

PG has only line comments (`//` and `///`). This error is reported for a `/*` that is
never closed.

```pg
/* not closed
```

Use `//` on each line.

## E0002: unexpected character

The lexer found a character that cannot start any token.

```pg
let x = 1 $ 2
```

Remove the character. Non-ASCII characters are only allowed inside strings and comments.
Some operators of other languages do not exist: bitwise NOT `~x` is `x ^ -1`, and `a ** b`
(reported as E0100) is `a.pow(b)`.

## E0003: invalid number literal

An integer literal does not fit in 64 bits, or a float literal is malformed.

```pg
let x = 99999999999999999999
```

Integers are 64-bit signed; use `Float` or `std.bigint` for larger magnitudes. A hex or
binary literal may use all 64 bits (`0xFFFFFFFFFFFFFFFF` is `-1`), but no more.

## E0004: unterminated string

A string literal, or an interpolation inside it, is not closed before the end of the file
(a string may span lines, so the error is reported where the string starts).

```pg
let s = "hello
```

Close the string. A literal `{` in a string must be written `\{`, otherwise it starts an
interpolation: `"\{\"key\": 1}"`.

The same code reports `{{` (not an escape in PG: write `\{`, and `\}` for the closing
brace; `pg fix` rewrites `"{{x}}"` to `"\{x\}"`) and an empty interpolation `{}`.

## E0005: unknown escape

A string contains a backslash followed by a character that is not an escape.

```pg
let s = "a\qb"
```

The escapes are `\n \t \r \0 \\ \" \{ \}` and `\u{...}`: 1 to 6 hex digits naming a Unicode
scalar value, such as `\u{e9}` or `\u{1F600}`. Surrogates (`D800` to `DFFF`) and values above
`10FFFF` are not characters and are rejected with this error.

## E0006: bad import

An `import` cannot be resolved: the module file does not exist, `import std.NAME` names a
standard module that does not exist, the same alias is imported twice, a module is named
`main` or `std`, or two modules would share one internal name (`a/b.pg` and `a_b.pg` both
become `a_b`).

```pg
import std.jsn
```

Check the spelling against the list in the message (`std` has a fixed set of modules; a local
`import a.b` reads `src/a/b.pg`). Give a second import of the same module a different alias
with `as`, and rename one of two files whose paths differ only in `/` versus `_`.

## E0100: syntax error

The parser expected one thing and found another, or an `@` annotation other than
`@derive` was used.

```pg
let = 5
```

Read the `expected ..., found ...` part of the message. A frequent cause is a line that
starts with a binary operator: a newline ends a statement, so put the operator at the end
of the previous line instead.

## E0101: C symbol must be a plain string

The symbol name after `extern fn ... =` must be a string literal without interpolation.

```pg
unsafe extern fn c_abs(x: Int) -> Int = "{name}"
```

Write the symbol literally: `= "labs"`.

## E0102: foreign functions must be unsafe

Calling C can break every guarantee PG makes, so foreign functions are declared with
`unsafe extern fn`, and a package must grant `unsafe` to use them.

```pg
extern fn labs(x: Int) -> Int = "labs"
```

Write `unsafe extern fn labs(x: Int) -> Int = "labs"`.

## E0103: unclosed brace

A `{` has no matching `}` before the end of the file.

```pg
fn main() {
    let x = 1
```

Add the missing `}`; `pg fmt` output makes nesting easy to see.

## E0104: chained comparison

`a < b < c` would compare a `Bool` with `c`. PG rejects it rather than guess.

```pg
let ok = 1 < 2 < 3
```

Write `a < b && b < c`.

## E0105: invalid pattern

A pattern uses something patterns cannot contain: `-` not followed by an integer, an
interpolated string, or a misplaced `..rest`.

```pg
match "x" {
    "{1}" => {}
    _ => {}
}
```

Match on plain literals and bind the value to compare it in an `if` guard.

## E0200: unknown type

A type name is not defined, imported or built in.

```pg
let x: Integer = 1
```

Check the spelling (the help line suggests close names) or import the module that
defines it and qualify the name: `geo.Point`.

## E0201: private item

A function, type, constant or method from another module is used but not declared `pub`.

```text
// geo.pg
fn secret() -> Int { 1 }

// main.pg
import geo
fn main() { geo.secret() }     // error[E0201]
```

Mark it `pub` in its module, or use a public function instead.

## E0202: wrong number of type arguments

A type is given type arguments it does not take, or the wrong number of them.

```pg
let x: Int[Str] = 1
```

`Int`, `Str`, `Self` and non-generic structs take none; `Option[T]` takes one and
`Map[K, V]` two.

## E0203: defined twice

Two items in one module, or two bindings in one pattern, have the same name.

```pg
struct P {}
struct P {}
```

Rename one of them. PG has no overloading: two functions with one name are E0208.

## E0204: duplicate field

A struct declares a field twice, or a struct literal gives one twice.

```pg
struct P {
    x: Int,
    x: Int,
}
```

## E0205: duplicate variant

Variant names are visible in the whole module, so two enums in one module cannot share a
variant name.

```pg
enum A {
    On,
}

enum B {
    On,
}
```

Rename one, or put the enums in different modules.

## E0206: infinitely sized struct

A struct contains itself directly, so it would have no finite size.

```pg
struct Node {
    next: Node,
}
```

Use an indirection: `next: Option[[Node]]`, an array, or an enum such as
`enum List { Nil, Cons(Int, [List]) }`.

## E0207: impl or alias in the wrong place

An `impl` was written outside the module that defines the type (or the trait: the orphan
rule), or a type alias refers to itself.

```pg
type A = [B]
type B = (A, Int)
```

For aliases, use a struct or enum, which may be recursive through arrays. For impls, move
the impl to the module of the type or of the trait.

## E0208: function or method defined twice

A module has two functions with the same name, or a type has two methods with the same
name across all of its `impl` blocks.

```pg
struct P {}

impl P {
    fn f(self) {}
    fn f(self) {}
}
```

## E0209: type cannot cross the C boundary

An `extern` function uses a type that has no C representation: closures, enums, maps,
capabilities, nested arrays.

```pg
unsafe extern fn f(x: Option[Int]) -> Int = "f"
```

Use `Int`, `Float`, `Bool`, fixed-width integers, `Str`, structs of these, function
pointers or `inout` arrays of numbers.

## E0210: invalid main

`main` must be `fn main()` or `fn main(io: Io)`, returning `()` or `Result[(), E]`.

```pg
fn main(x: Int) {}
```

## E0211: shadowed type parameter

A method of a generic impl declares a type parameter with the same name as the impl's.

```pg
struct Box[T] {
    v: T,
}

impl Box[T] {
    fn f[T](self, x: T) {}
}
```

Use a different name for the method's parameter.

## E0212: unknown trait

A bound or `impl ... for` names a trait that does not exist.

```pg
fn f[T: Printable](x: T) {}
```

The built-in traits are `Eq`, `Ord`, `Show` and `Hash`.

## E0213: duplicate parameter

Two parameters of one function have the same name.

```pg
fn f(a: Int, a: Int) {}
```

## E0214: `self` outside an impl

A parameter named `self` without a type only makes sense in a method.

```pg
fn f(self) {}
```

Move the function into `impl Type { ... }`, or give the parameter a name and a type.

## E0215: invalid trait method

Trait methods cannot have type parameters of their own, and `self` can only be the first
parameter.

```pg
trait T {
    fn make[U](self, u: U) -> U
}
```

## E0216: missing trait method

An `impl Trait for Type` does not define a method that has no default body.

```pg
trait Shape {
    fn area(self) -> Float
}

struct Sq {}

impl Shape for Sq {}
```

## E0217: method not in trait

An `impl Trait for Type` defines a method the trait does not declare.

```pg
trait Shape {
    fn area(self) -> Float
}

struct Sq {}

impl Shape for Sq {
    fn area(self) -> Float { 1.0 }
    fn name(self) -> Str { "sq" }
}
```

Put extra methods in a plain `impl Sq { ... }` block.

## E0218: duplicate impl

A trait is implemented twice for the same type. Coherence allows exactly one.

```pg
struct P {}

impl Show for P {
    fn show(self) -> Str { "p" }
}

impl Show for P {
    fn show(self) -> Str { "P" }
}
```

## E0219: signature does not match the trait

A method in an `impl Trait for Type` has different parameter or return types than the
trait declares.

```pg
trait Shape {
    fn area(self) -> Float
}

struct Sq {}

impl Shape for Sq {
    fn area(self) -> Int { 1 }
}
```

## E0220: trait cannot be used as `dyn`

A trait object only knows the receiver's type at run time, so every method must take
`self`, and none may mention `Self` outside the receiver or take `inout self`.

```pg
fn f(x: dyn Eq) {}
```

Use a generic function with a bound (`fn f[T: Eq](x: T)`) instead.

## E0300: mismatched types

A value does not have the type its position requires, or a literal does not fit its
numeric type. PG never converts between types implicitly.

```pg
let x: Float = 1
```

Write the value in the right type (`1.0`), or convert explicitly: `n.to_float()`,
`x.to_int()`, `n.to_uint8()` (which panics if `n` does not fit).

## E0301: missing trait implementation

A type is used where a trait is required (a bound, `<`, `==`, `sort`, interpolation, a
`dyn` conversion) but it does not implement it.

```pg
struct P {
    x: Int,
}

fn main() {
    let b = P { x: 1 } < P { x: 2 }
}
```

Add `impl Ord for P { ... }`, or `@derive(Ord)`.

## E0302: missing return value

A function or closure that returns a value has a path that ends without one.

```pg
fn sign(x: Int) -> Int {
    if x > 0 {
        return 1
    }
}
```

End every path with a value, for example with an `else` branch.

## E0303: cannot infer type

The compiler cannot work out a type, usually of an empty array or `None`.

```pg
let xs = []
```

Annotate it: `let xs: [Int] = []`.

## E0304: unreachable code

Statements follow a `return`, `break`, `continue` or `panic` in the same block.

```pg
fn f() -> Int {
    return 1
    2
}
```

Remove the dead code.

## E0305: capability in a `var`

Capabilities (`Io`, `Fs`, `Net`, ...) can be bound with `let` but not with `var`, so the
authority a name holds can never change.

```pg
var o = io
```

Use `let`.

## E0306: cannot iterate

A `for` loop iterates over something that is not a range, an array, a map, an `Iter` or
a type with an `iter()` method returning `Iter`.

```pg
for c in 5 {
}
```

Use `0..5`, or `s.chars()` for a string.

The same code reports `for (i, x) in xs` over elements that are not tuples: write
`for (i, x) in xs.enumerate()` for each element with its index.

## E0307: `return` without a value

A bare `return` was used in a function that returns a value.

```pg
fn f() -> Int {
    return
}
```

Write `return value`.

## E0308: `break` or `continue` outside a loop

`break` and `continue` only work inside `while` and `for`, and not inside `forall` or
`exists` quantifiers.

```pg
break
```

## E0309: unknown variable

A name is not a local variable, parameter, function, constant or variant in scope. PG
has no `null`; `io` only exists when `main` takes `io: Io`.

```pg
let x = null
```

Use `None` for an absent value. To use I/O, declare `fn main(io: Io)` and pass `io` (or a
narrower capability) to the functions that need it. Names of other languages get their PG
form before any look-alike suggestion: `null`, `nil` and `undefined` become `None`, `True`
becomes `true`, `this` becomes `self` (`pg fix` applies these), and `Math.max` points to
the prelude's `max`. A look-alike is suggested within one edit for names of up to four
characters and two edits from five, a swap of neighbouring characters counting as one.

## E0310: cannot modify

A `let` binding, a parameter, or a variable captured by a closure is assigned or changed
by a mutating method.

```pg
let x = 1
x = 2
```

Declare it with `var`, take the parameter as `inout`, or return the new value from the
closure.

## E0311: unknown field

A struct has no field with that name.

```pg
struct P {
    x: Int,
}

fn main() {
    let p = P { x: 1 }
    let y = p.y
}
```

## E0312: cannot index

`[]` is used on a value that is not an array or a map. Strings are not indexable because
characters have variable width.

```pg
let c = "abc"[0]
```

Use `s.chars()[0]`, `s.slice(0, 1)` or `s.bytes()[0]`.

## E0313: not assignable

The left side of an assignment, or the receiver of a mutating method, is a temporary
value, not a variable, field or element.

```pg
fn f() -> [Int] { [] }

fn main() {
    f().push(1)
}
```

Store the value in a `var` first.

## E0314: invalid operator

An operator is used with types it does not support, such as bitwise operators on floats
or `+` between a string and a number.

```pg
let x = 1.5 & 2.0
```

Convert explicitly or use string interpolation: `"{a}{b}"`.

The same code is given when an operand's type is not known yet, which happens with a
lambda parameter that has no annotation and nothing in scope fixes its type:

```pg
let neg = fn(x) { -x }
```

A lambda's parameter types come from where it is passed (`xs.map(fn(x) { -x })` works);
here, annotate it: `fn(x: Int) { -x }`.

## E0315: invalid `?`

`?` returns early with the error or `None`, so the enclosing function must return a
`Result` with a compatible error type, or an `Option`.

```pg
fn f() -> Int {
    let n = "5".parse_int()?
    n
}
```

Make the function return `Option[Int]` or `Result[Int, E]`, or handle the case with
`match` or `unwrap_or`.

## E0316: range outside `for`

`a..b` is only a loop range, not a value.

```pg
let r = 0..5
```

Use `range(0, 5)` for an array.

## E0317: wrong number of variant fields

A variant is built or matched with a different number of fields than it declares.

```pg
enum Shape {
    Rect(Int, Int),
}

fn main() {
    let s = Rect(1)
}
```

## E0318: function cannot be a value

Functions with `inout` parameters cannot be stored in variables or passed as arguments
(other functions, `unsafe extern` ones included, can).

```pg
fn bump(inout x: Int) {
    x += 1
}

fn main() {
    let f = bump
}
```

Wrap the call in a closure that takes and returns values.

## E0319: not a struct

A struct literal names something that is not a struct.

```pg
enum E {
    A,
}

fn main() {
    let x = E { v: 1 }
}
```

## E0320: missing struct fields

A struct literal does not give every field. PG has no default values.

```pg
struct P {
    x: Int,
    y: Int,
}

fn main() {
    let p = P { x: 1 }
}
```

Give every field, or copy the rest from another value: `P { x: 1, ..origin }`.

## E0321: closure with `inout` parameter

Closures take their parameters by value.

```pg
let f = fn(inout x: Int) { x += 1 }
```

Return the new value instead.

## E0322: closure captures an `inout` parameter

A closure would outlive the call that lent the `inout` parameter.

```pg
fn f(inout x: Int) {
    let g = fn() -> Int { x }
}
```

Copy the value into a `let` first and capture that.

## E0323: same variable passed `inout` twice

Two `inout` arguments of one call refer to the same variable, so one write could overwrite
the other. The same code is reported when another argument of the call modifies the
variable that is passed `inout` (`set_at(&ys, 0, ys.pop().unwrap())`,
`xs.push(xs.pop().unwrap())`): arguments are evaluated before the call, so the call would
silently receive the already-changed value. Compute such a value into a `let` first.
Reading the variable in another argument (`set_at(&ys, ys.len() - 1, v)`) is allowed.

```pg
fn swap(inout a: Int, inout b: Int) {
}

fn main() {
    var x = 1
    swap(&x, &x)
}
```

## E0324: `&` mismatch

An `inout` parameter must be passed with `&`, and only `inout` parameters may be.

```pg
fn bump(inout x: Int) {
    x += 1
}

fn main() {
    var n = 1
    bump(n)
}
```

Write `bump(&n)`.

## E0325: ignored `Result`

A call whose `Result` is dropped without a look: if it failed, nothing would notice.

```pg
fn save(ok: Bool) -> Result[Int, Str] {
    if ok { Ok(1) } else { Err("disk full") }
}

fn main() {
    save(false)
}
```

Pass the error on with `?`, handle it with `match`, stop the program on it
with `.unwrap()`, or write `let _ = save(false)` to ignore it on purpose.

## E0326: dropped copy

A call to a function that only returns a changed copy or a new value (`sort_by`,
`sort_by_key`, `sorted`, `reversed`, `take`, `skip`, `map`, `filter`, `enumerate`, `zip`,
`words`, `pad_left`, `pad_right`, `pad_left_with`, `pad_right_with`, the methods `slice`, `concat`, `repeat`, `trim`,
`to_upper`, `to_lower`, `replace`, `split`, `chars`, `lines`, `bytes`, and `+` on arrays and
strings) is a statement, so its result is lost and nothing changes: PG has no in-place
`sort_by`. Each branch of an `if` statement is checked. A lazy `Iter` that is dropped
(`xs.iter().map(f)`) is reported too: none of its steps run until something consumes it
(`.to_array()`, a `for` loop, `.each(f)`, `.count()`).

```pg
fn main() {
    var xs = [3, 1, 2]
    xs.sort_by(fn(a: Int, b: Int) -> Int { b.cmp(a) })
}
```

Assign the result (`xs = xs.sort_by(...)`), or write `let _ = ...` to drop it on purpose.

## E0327: `expect_panic` outside a test

`expect_panic` checks, in a `test` block, that a call panics. A program cannot catch a
panic: failures it handles are `Result`s.

```pg
fn main() {
    let m = expect_panic(fn() { panic("boom") })
}
```

Return a `Result` from the function that can fail, or move the check into a `test` block.


## E0328: statement with no effect

A statement that only combines literals and variables with operators computes a value
and drops it.

```pg
fn total(a: Int, b: Int, c: Int) -> Int {
    let x = a + b
        - c
    x
}
```

A line that starts with `-` begins a new statement, so `- c` is not part of `x`. End the
line above with the operator (`a + b -`), or assign the value (`n = n + 1`).
## E0330: not callable

A call targets something that is not a function.

```pg
let x = 5
x(1)
```

## E0331: wrong number of arguments

A function is called with more or fewer arguments than it declares.

```pg
fn f(a: Int) {}

fn main() {
    f(1, 2)
}
```

## E0332: unexpected `inout` argument

`&x` is passed to a function value or a built-in that takes no `inout` arguments.

```pg
let f = fn(x: Int) -> Int { x }
var n = 1
f(&n)
```

## E0333: no such method

A type has no method or static function with that name.

```pg
let n = 5.lenght()
```

`pg doc` lists the methods of the standard types; PRELUDE.md lists the prelude.

## E0340: empty `match`

A `match` has no arms.

```pg
match 1 {
}
```

## E0341: unreachable pattern

A `match` arm or an alternative of an or-pattern can never be chosen, because earlier
patterns cover all of its values.

```pg
match 1 {
    _ => {}
    0 => {}
}
```

Remove it, or move it before the arm that covers it.

The same code is reported for an `if let` or `while let` whose pattern always matches,
such as `if let (a, b) = pair { ... }`: the other path can never run, so bind the value
with a plain `let` (for a loop, `while true`).

## E0342: non-exhaustive `match`

Some value of the matched type is not covered by any arm. The message names one.

```pg
let x: Option[Int] = None
match x {
    Some(n) => {}
}
```

Add the missing arm, or `_ => ...` for the rest.

## E0343: pattern does not fit the type

A tuple or slice pattern is used on a value of another shape.

```pg
match 5 {
    (a, b) => {}
}
```

## E0344: unknown variant

A pattern names a variant that does not exist in the matched enum.

```pg
let x: Option[Int] = None
match x {
    Nothing => {}
    _ => {}
}
```

## E0345: binding missing from an alternative

Each alternative of an or-pattern must bind the same names, so the arm body can use them.

```pg
let x: Option[Int] = None
match x {
    Some(n) | None => {}
}
```

## E0346: name bound twice in a pattern

```pg
match (1, 2) {
    (a, a) => {}
}
```

Use different names and compare them in a guard: `(a, b) if a == b`.

## E0347: `..rest` in an or-pattern

A slice rest binding cannot appear inside an or-pattern.

```pg
match [1, 2] {
    [1, ..r] | [2, ..r] => {}
    _ => {}
}
```

Use two arms.

## E0348: too many alternatives in a guarded pattern

A guarded arm tries its guard with each combination of the alternatives in its pattern,
and at most 16 are allowed.

```pg
match (1, 2) {
    (1 | 2 | 3 | 4 | 5, 1 | 2 | 3 | 4) if true => {}
    _ => {}
}
```

Split the arm into several arms with the same guard.

## E0350: capability stored in a type

Struct fields and enum payloads cannot hold capabilities, so a function's signature
always shows the authority it receives.

```pg
struct Logger {
    io: Io,
}
```

Pass the capability as a parameter where it is used.

## E0351: closure captures a capability

```pg
let f = fn() { io.println("hi") }
```

Pass it to the closure as a parameter (`fn(io: Io) { ... }`), or use the `_io` variants
of the parallel functions such as `par_map_io`.

## E0360: precondition violated

The verifier proved that a call breaks the callee's `requires` clause, or that an
argument can never satisfy a refinement type.

```pg
fn sqrt_floor(n: Int) -> Int
    requires n >= 0
{
    n
}

fn main() {
    let x = sqrt_floor(-4)
}
```

Fix the argument, or check the condition before the call.

## E0361: postcondition violated

The verifier proved that a path of the function breaks its `ensures` clause.

```pg
fn abs_val(x: Int) -> Int
    ensures result > x
{
    x
}
```

## E0362: loop invariant does not hold

An `invariant` of a `while` loop is false on entry or not preserved by an iteration.

```pg
fn main() {
    var i = 0
    while i < 10
        invariant i >= 1
    {
        i += 1
    }
}
```

## E0363: refinement type on a `var`

A `var` could later be assigned a value that breaks the predicate.

```pg
type Nat = Int where self >= 0

fn main() {
    var n: Nat = 1
}
```

Use `let`, or a plain `Int` and check when converting.

## E0364: value can never satisfy its type

The verifier proved that a value bound to a refinement type, or stored in a refined field,
breaks the type's predicate.

```pg
type Nat = Int where self >= 0

fn main() {
    let k: Nat = -3
}
```

## E0365: measure does not decrease

A `decreases` measure must be smaller at every recursive call than it was on entry
(where it must be non-negative), or, for a `while` loop, non-negative when an iteration
starts and smaller when the next one starts. The compiler found a call or an iteration
where that can never happen.

```pg
fn spin(n: Int) -> Int
    decreases n
{
    spin(n + 1)
}
```

## E0366: lemma not proved

A lemma is erased from the program, so nothing in it can be left to a run-time check:
its `ensures`, its `assert`s and the measures of its recursive calls must be proved,
every `panic` in it must be unreachable, and every call to it must establish its
`requires`.

```pg
lemma wrong(x: Int)
    ensures x * x > 0
{
}
```

## E0367: invalid lemma

A lemma returns nothing, takes no capability, and must terminate: a recursive lemma needs
a `decreases` clause, and so does every `while` loop in one.

```pg
lemma circular(n: Int)
    ensures n >= 0
{
    circular(n - 1)
}
```

## E0368: refined field changed through a computed index

A change to a struct field of refinement type, made through an array element whose index
is computed, as in `rows[next(i)].items.push(x)` or a call that takes it `inout`. The
field is checked again after the change, which would evaluate the index a second time.

```pg
type NonEmpty = [Int] where self.len() >= 1

struct Row {
    items: NonEmpty,
}

fn main() {
    var rows = [Row { items: [1] }]
    rows[0 + 0].items.push(2)
}
```

Bind the index to a `let` first: `let k = next(i)`, then `rows[k].items.push(x)`.

## E0369: refinement type inside another type

A refinement type is checked where a value is bound with `let`, passed as a parameter,
returned, or stored in a struct field. Inside another type (`[Nat]`, `Option[Nat]`,
`(Nat, Int)`, `fn(Nat) -> Int`) nothing would check it, so it is refused.

```pg
type Nat = Int where self >= 0

fn main() {
    let xs: [Nat] = [1, 2]
}
```

Write the underlying type (`[Int]`), or make the element a struct with a field of the
refinement type, which is checked whenever the field is set.

## E0370: invalid constant

A `const` initializer uses something the compiler cannot evaluate (a function call, a
variable), overflows, divides by zero, indexes out of range, or depends on itself.

```pg
const A: Int = B + 1
const B: Int = A * 2
```

Constants may use literals, other constants, operators, interpolation, arrays, tuples,
indexing, `.len()` and `if`/`else`.

## E0372: cannot derive

`@derive` names something other than `Json`, `Ord` or `Default`, `@derive(Json)` is used
without `import std.json`, or `@derive(Default)` is used on an enum or on a struct with a
function or `dyn` field.

```pg
@derive(Debug)
struct P {
    x: Int,
}
```

`Show`, `Eq` and `Hash` need no derive: every type has them automatically.

`@derive(Json)` also reports a field whose type has no JSON form: a tuple, a function, a
`dyn` type, a map or set, or an option of an option (`Some(None)` and `None` would both be
written as `null`, so decoding could not tell them apart; use an enum with one variant per
case).

## E0600: capability not granted to a package

A dependency uses a capability that the depending `pg.toml` does not grant it.

```text
error[E0600]: package `fetch` uses the `net` capability but was not granted `net`
```

Add it to the dependency's `allow` list, for example
`fetch = { path = "../fetch", allow = ["net"] }`, after checking why it needs it.

## E0601: `unsafe` not granted to a package

A dependency declares `unsafe extern` functions but is not granted `unsafe`.

```text
error[E0601]: package `fastmath` declares `unsafe extern` functions but was not granted `unsafe`
```

Grant `"unsafe"` in its `allow` list only if you trust its C code.

## E0602: capability cannot be created

Capabilities only come from `main`'s `io` parameter and the methods that narrow it
(`io.fs()`, `io.net()`, ...); they cannot be built with a struct literal.

```pg
let fs = Fs {}
```

Take the capability as a parameter from the caller.
