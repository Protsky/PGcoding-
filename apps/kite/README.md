# kite

A small statically typed language with a compiler and a bytecode VM, written in PG.
It is the first application of phase 3 of the validation plan (see `../ROADMAP.md`):
a compiler is a program made of recursive data, string handling, hash maps and one hot
loop (the VM), so it tests PG where the earlier apps did not.

```
kite run FILE        check, optimize, compile and run on the VM
kite interp FILE     check and run with the reference interpreter (a tree walker)
kite check FILE      report every error, by position
kite dis FILE        show the bytecode
kite fmt FILE        print the program as kite writes it
kite fuzz N [SEED]   run N random programs on every engine; report any disagreement
kite gen SEED        print the random program the fuzzer makes from SEED
```

Exit status: 0 ok, 1 a compile error, 2 a runtime error, 3 usage, 4 the fuzzer found a
disagreement.

## The language

```
fn fib(n: int) -> int {
    if n < 2 {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}

fn main() {
    var xs: [int] = []
    var i = 0
    while i < 15 {
        push(xs, fib(i))
        i = i + 1
    }
    print xs
    print "fib(25) = " + str(fib(25))
}
```

- Types: `int` (64-bit, every overflow is a runtime error), `bool`, `str` (UTF-8; `len`
  counts characters), `[T]` arrays. Arrays are shared references: a function that
  pushes to an array it was given changes the caller's.
- `let` (constant) and `var`; a variable ends with its block. `if` / `else if` / `else`,
  `while`, `break`, `continue`, `return`, `print`. `&&` and `||` short-circuit.
- Built-in functions: `len`, `push`, `pop`, `str`.
- The checker reports every error, not only the first, each at its line and column, and
  checks that a function with a result returns it on every path.
- Runtime errors stop the program with a line number: integer overflow (also
  `MIN / -1`), division by zero, an index out of range, `pop` from an empty array,
  more than 2000 nested calls, a string longer than 1 MiB, the step limit (10^9 loop
  iterations).

## How it is built

| module | |
|---|---|
| `lexer.pg` | tokens with line and column; newlines end statements except inside `(` `[` |
| `parser.pg` | recursive descent with operator precedence; the first syntax error |
| `ast.pg` | the tree, and a printer whose output parses back to the same tree |
| `check.pg` | types, scopes, `let`/`var`, missing returns, `break` outside a loop |
| `interp.pg` | the reference interpreter: the meaning every other engine must match |
| `opt.pg` | constant folding (never folding away an error), dead branches and code after `return` |
| `compile.pg` | bytecode: locals in numbered slots, constants shared, fused forms (below) |
| `vm.pg` | a stack VM with one value stack and a frame stack |
| `value.pg` | values and every operation both engines share (so they fail alike) |
| `gen.pg` | the random program generator and the differential fuzzer |

The compiler emits fused instructions for common shapes: `x = x + k` (`INCR`),
`x = x + e` (`APPEND`, which for a string appends in place), `x op k` with a constant
(`BINK`), and a comparison of a local with a local or a constant followed by a jump
(`CMPJF`, `CMPKJF`).

## Testing

`./run_tests.sh [N]` runs the unit tests of every module (`pg test`), every program in
`tests/` on both engines against its expected output (`.out`: stdout, stderr and the
exit status), checks that `kite fmt` output is stable and means the same, and runs the
differential fuzzer on N random programs (default 3000). `SANITIZE=1` builds with
AddressSanitizer and UBSan.

The fuzzer makes random well-typed programs (helper functions, recursion, nested
bounded loops with `break` and `continue`, arrays, strings, integer edge values) and
runs each four ways: the interpreter, the VM on plain bytecode, the VM on optimized and
fused bytecode, and all three again with a step limit of a few loop iterations. The
outputs and the error (message and line) must be equal. Each program also goes through
the printer and the parser. About 30% of the programs stop with a runtime error, so
error paths are compared as much as normal ones.

How well it finds bugs was measured by injecting bugs (mutation testing, see
`FINDINGS.md`): the first version of the generator missed 3 of 5; after changing it,
every injected bug in the VM, the compiler, the optimizer and the step counting was
found, most within 300 programs.

## Performance

`bench/` holds the same programs in kite and Python. On the shared 4-core VM where it
was written (best of 3; CPython 3):

| program | kite VM | kite interpreter | CPython |
|---|---|---|---|
| `fib.kt` (fib 30, 2.7 M calls) | 0.12 s | 1.9 s | 0.12 s |
| `loop.kt` (10 M iterations) | 0.27 s | | 0.55 s |
| `sieve.kt` (2 M) | 0.53 s | | 0.36 s |
| `strings.kt` (100 k appends, 100 k compares) | 0.044 s | | 0.050 s |

The VM checks every array index and every integer operation, as PG does: those checks
are about a quarter of its instructions (`FINDINGS.md`).
