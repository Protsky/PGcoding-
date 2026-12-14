# What three real programs found in PG

Three programs were written to use PG the way a user would, not the way its tests do:
`lisp/` (an interpreter), `ledger/` (a double-entry bookkeeping tool on SQLite) and
`logstat/` (a log analyzer measured against Python and C). Every bug, slowdown and
friction met while writing them is listed here, with a reproducer.

| # | Program | Kind | Finding |
|---|---|---|---|
| 1 | lisp | performance (compiler) | Reading a `const` array rebuilds it at every use |
| 2 | lisp | behaviour differs by build | Deep recursion overflows the C stack ~2x sooner in debug builds |
| 3 | lisp | missing API | No checked integer arithmetic |

## 1. Reading a `const` array rebuilds it at every use

`const PRIMS: [Str] = [...]` (43 names) made every builtin call of the interpreter push
43 strings into a fresh array: the checker substitutes the constant's value as a
literal at each use (`src/check/consts.rs`, `check_const_use`) and codegen emits the
array literal again. Moving the array into the interpreter's state made the
interpreter 2.8x faster (`fib` 384 -> 136 ms).

```pg
const TABLE: [Int] = [1, 2, 3, ..., 32]
for i in 0..n { s += TABLE[i % 32] }     // 214 ns per iteration: 32 pushes each time
```

Fix: emit a constant array (and string) once, as a static value with an immortal
reference count, and make uses read it.

## 2. Deep recursion: the debug build overflows the stack first

The interpreter recurses once per nested Lisp call. Built with `pg build --release` it
reaches 4000 levels; run with `pg run` (tcc, debug) it dies with "segmentation fault
(most likely a stack overflow)" near 2800, because tcc's frames are larger. The message
and the stack trace are good, but a program cannot know its stack budget or ask for a
bigger one (no `spawn` with a stack size), so the interpreter now stops at 2000 levels
with a Lisp error, and a quicksort of 3000 elements written with non-tail `filter`
cannot run.

## 3. No checked integer arithmetic

Overflow panics, which is right for most code, but an interpreter must report it as an
error of the interpreted program. Without `checked_add`/`checked_mul` (returning
`Option[Int]`) the interpreter carries 25 lines of hand-written range checks
(`lisp/src/interp.pg`, `add`/`sub`/`mul`). `wrapping_*` exist; `checked_*` would be
the natural companion.

## What worked well (lisp)

- The interpreter compiled after two errors, both correct and useful: E0304
  "unreachable code" after `io.exit(...)` and after a `while true` loop.
- Patterns on another module's enum (`value.Sym(s) =>`), `?` through mutual
  recursion, and `inout` state across modules behaved as expected; every test program
  gave the right output on the first run.
- The panic message for a stack overflow names the recursion and prints the PG stack.
