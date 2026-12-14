---
name: pg
description: Write, fix, test and verify programs in PG, the language whose compiler emits C (files ending in .pg, a pg.toml project, or the `pg` command). Use it whenever a task reads or writes PG code, because PG differs from Rust, Python and Swift in ways that break code written from habit (var not let mut, impl Stack[T] not impl[T], fn(x) { } closures, "{x}" interpolation, Io passed from main).
---

# Writing PG

PG is statically typed, memory-safe, with value semantics (assignment copies; `inout`
parameters are the only way to change a caller's value), no null, no exceptions and no
GC. Its tools answer in JSON with exact fix edits, so let the compiler guide you instead
of guessing.

## Before writing code

Read `reference/CARD.md` (one page, every example in it compiles). The table "Rules that
differ from other languages" lists the mistakes models make most often. Measured on
PG-Eval (55 tasks): without the card a model passed 2 of 20 easy tasks, with it 20 of 20.

## The loop

1. Write the file, then `pg check --json FILE.pg`. Each diagnostic has a code, a span
   and, when the fix is mechanical, `fixes` with exact edits.
2. `pg fix FILE.pg` applies those edits. Re-run `pg check`.
3. For an unfamiliar code, `pg explain E0xxx` (meaning and a correct example).
4. For an unfamiliar value, `pg query members FILE.pg LINE COL` lists its methods;
   `docs/PRELUDE.md` lists the standard library.
5. `pg test FILE.pg` runs `test "..." { }` blocks and 100 generated inputs against
   every function with a contract. Then `pg run FILE.pg` (add `--release` for speed).
6. If the task asks for proofs, add `requires`/`ensures` (and `invariant` on loops) and
   run `pg verify FILE.pg`: every line must say `proved`. `runtime` means the check
   stays in the program; E0360/E0361 mean the claim is false for some input or never
   true, and the message names it.

The same tools are MCP tools when `pg mcp` is configured (`pg_check`, `pg_fix`,
`pg_explain`, `pg_query`, `pg_test`, `pg_run`, `pg_verify`, `pg_doc`); its resources
include this card as `pg://docs/card`.

## Habits that fail in PG

- `let mut x` is `var x`; `x++` is `x += 1`; `for` ranges `0..n` only in `for`.
- A closure cannot change a captured `var` (E0310): return the new value.
- `xs.map(f)` and a `Result` cannot be dropped as statements (E0326, E0325).
- Output needs the `Io` value: `fn main(io: Io)` and `io.println("{x}")`; a literal
  brace in a string is `\{`.
- `impl Stack[T] { }`, never `impl[T] Stack[T]`. Variants of an imported enum are
  qualified: `json.Array(items)`, `json.Text(s)`.
- `while true { ... return x }` followed by code is E0304 (unreachable): end the
  function inside the loop or use `break`.

## When the compiler and this page disagree

The compiler wins. `docs/SPEC.md`, `docs/PRELUDE.md` and `docs/ERRORS.md` in the PG
repository are the full reference.
