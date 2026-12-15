# Findings: building kite

kite (a compiler and VM for a small language, about 3,500 lines of PG) is the first
application of phase 3. Measured on a shared 4-core Linux VM with the `target/release/pg`
of 2026-12-15. Every fixed PG finding has a regression test in the compiler's suite.

## PG findings

| # | kind | severity | summary | test |
|---|---|---|---|---|
| 1 | diagnostics (trap) | medium | FIXED: `["(", "{", "}", ")"]` compiled to an array of three strings: `"{", "}"` is one string literal whose `{...}` interpolates the literal `", "`. The program was wrong with no warning. Now E0004 "this interpolation holds nothing but a string literal", with the fix (`"\{"`) | tests/errors/brace_literal_interpolation.pg |
| 2 | missing API | low | FIXED: no `Array.truncate(n)` (the checker's scope stack needed it; `slice` copies) | tests/run/arr_truncate.pg |
| 3 | diagnostics | low | FIXED: `xs.iter().position(f)` got a bare E0300 type mismatch (`position` takes an array); the error now says to drop `.iter()` or add `.to_array()` | tests/errors/iter_array_method.pg |
| 4 | performance (codegen) | medium | FIXED: `checked_add`, `checked_sub`, `checked_mul` were prelude functions: each use was a call that pushed a stack-trace frame and returned an `Option` in memory, about 31 instructions where `+` costs 2, and gcc did not inline them into a large function (the VM loop). They now compile inline to `__builtin_*_overflow` unless a local or a function of the same name hides them | tests/run/checked_inline.pg |
| 5 | performance (codegen) | high | FIXED: `let t = s + x`, with `s` a string or array local at its last use, copied all of `s`: only the statement form `s = s + x` appended in place, so a loop building a string through a temporary was quadratic (the test below: 0.44 s with the previous compiler, 0.0065 s now). The left operand of `+` now gives its reference up at its last use, and the runtime appends in place when no one else holds the value | tests/run/append_last_use.pg |
| 6 | tooling (diagnostics) | low | FIXED: `pg build f.pg -o DIR` with DIR an existing directory said "the C compiler failed (this is a bug in the PG compiler; please report it)"; it now says the output is a directory and suggests `DIR/f` | e2e `build_output_is_a_directory` |
| 7 | performance (by design) | low | a `match` keeps its scrutinee alive until the arm ends, so inside `match v { S(x) => ... }` the string `x` has two holders and `x + t` copies it. Taking the value out first (`let cur = text_of(v)`, then use `cur` after the match) appends in place | (documented in KNOWN_LIMITATIONS) |
| 8 | tooling (by design) | low | `pg fmt FILE` rewrites FILE in place and prints nothing; a script that read its standard output as the formatted text (`pg fmt f > tmp && cp tmp f`, as `gofmt` would allow) emptied every source file of this app during development. Recovered from the session log; see the process note below | (documented in KNOWN_LIMITATIONS) |

Helpful diagnostics met along the way, kept as they are: `contains_key`/`insert` on a
`HashMap` suggest `contains`/`set`; `inout` in the wrong place shows the right form;
E0323 (an `inout` argument also changed by another argument of the same call, e.g.
`block(&g, 1 + below(&g, 3))`) says to compute the value into a `let` first;
`test` used as a variable name says it is reserved.

## kite's own bugs, found by its tests

These are bugs of the kite program, not of PG; they are listed because they show what
the differential fuzzer catches.

| # | found by | bug | fix |
|---|---|---|---|
| K1 | fuzzer, seed 4490 (100,000 programs) | the fused compare-and-jump (`a < b` on two locals) read both values as ints; with two strings the VM stopped with "an int was expected" | the instruction compares ints inline and anything else through the shared compare; `tests/str_less_fused.kt` |
| K2 | fuzzer, after K1's fix | 20,000 programs were killed for lack of memory: a loop doubling a string (`s = s + s` in nested loops) grows past any step limit | strings are limited to 1 MiB (a runtime error in every engine); `tests/rt_strlen.kt` |
| K3 | mutation testing | the interpreter counted a loop step when it entered the body, the VM when it jumped back, so a step limit stopped them at different points; programs that reached it were skipped, which hid an injected infinite loop | both count the jump back and report the loop's line; every program is also run with a limit of 0-5 steps, and those runs are compared too |

## Mutation testing of the fuzzer

Each row is a bug injected by hand into kite, then `kite fuzz` (and, from the second
round, the `tests/` programs) run against it.

| injected bug | first generator (300 programs) | final generator |
|---|---|---|
| `<` computed as `<=` in the int fast path | found (36 disagreements) | found |
| `true && b` folded to `true` | found (38) | found |
| fused `a < b` as `a <= b` | missed: no loop compared two locals | found (12 in 300) |
| `x = x - k` run as `x + k` | missed: the loops never ended and were skipped at the step limit | found (34 in 300) |
| `!!x` folded to `!x` | missed | found (3 in 3,000) |
| step-limit error reported at line 0 | missed | found (1 in 300) |
| interpreter limit off by one | (not tried) | found (17 in 300) |
| fused `a <= k` as `a < k` | missed in 5,000 (conditions rarely compared a variable with a small constant) | found (1 in 300) |
| fused `a == k` as `a >= k` | (not tried) | found (3 in 300) |
| `MIN / -1` check removed | PG stopped the VM itself: "integer overflow in `/`" | same |
| append overflow ignored | missed by the fuzzer | found by `tests/rt_overflow_append.kt` |
| string limit 4x too high in the VM | missed by the fuzzer | found by `tests/rt_strlen.kt` (prints each length) |

## Performance notes

Profiled with callgrind on a build with `-g` (the generated C keeps `#line` directives,
so costs show against the `.pg` lines):

- Before any fusing, the VM ran fib(30) in 0.186 s against CPython's 0.123 s, about
  70 instructions per bytecode instruction.
- Fused forms cut fib to 9 dispatches per call (from 14): 0.12 s.
- `value.binary` compared the operator as a string (`op == "+"`) on every arithmetic
  operation the VM did not inline; with integer codes and every int operation inline,
  the 10 M-iteration loop went from 1.5 s to 0.27 s and the sieve from 2.0 s to 0.53 s.
- In the loop benchmark, bounds checks are 14% and overflow checks 13% of all
  instructions: PG's safety costs about a quarter here, since the VM's indices are
  data the verifier cannot bound.
- `s = s + x` in kite became linear through `APPEND` (finding 5 and 7): 0.23 s to
  0.044 s on the strings benchmark.

## Process note

`pg fmt FILE > tmp && cp tmp FILE` (finding 8) emptied the 11 source files, which were
not yet committed. They were rebuilt by replaying, in a scratch copy, every command of
the development session that wrote them; `compile.pg` matched a copy taken before the
loss byte for byte, the fuzzer gave the same statistics on 20,000 programs as before
(it is deterministic), and all test programs matched their recorded outputs. The app is
now committed as soon as its tests pass.
