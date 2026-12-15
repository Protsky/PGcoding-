# Why PG looks the way it does

PG started from one question: *what should a programming language have in 2026?*
The research behind this document is in
[`research_notes/Linguaggio di programmazione ideale 2026/`](../research_notes/Linguaggio%20di%20programmazione%20ideale%202026/),
written in English despite the Italian folder name. It covers six areas: memory safety,
type and effect systems, concurrency and interop, tooling and supply chain, language
design for AI-assisted coding, and the landscape of new languages.

This document turns those findings into design decisions. Each section gives the
evidence, what PG does, and what PG gives up.

## The short version

1. Memory safety is the baseline, and a language should get there without asking every
   user to learn a borrow checker.
2. The "uncontroversial" type-system core (ADTs, exhaustive matching, no null,
   inference, constrained generics) is mandatory.
3. Effects should be visible in signatures. The cheapest way to do that is to pass
   capabilities as values.
4. Errors are values, and propagating them takes one character. Panics are for bugs.
5. Specifications (contracts, tests) belong in the language.
6. The toolchain is part of the language: one binary, a formatter, good errors.
7. Code is now read and written by both people and agents, so the language favours
   explicitness, one way to do things, and machine-readable feedback.
8. Small and coherent beats large and complete.

## 1. Memory: mutable value semantics

**Evidence.** Google's Android data is the strongest result in the field: writing new
code in memory-safe languages cut memory-safety bugs from about 76% of vulnerabilities
(2019) to under 20% (2025), even though the old C/C++ remained. Rust-style ownership is
the best-validated way to get safety without a GC. But the borrow checker is still the
main hurdle for beginners, and the most promising ergonomic improvements are
(1) value semantics with second-class references (Hylo, Swift, Mojo) and
(3) Perceus-style optimized reference counting for shared data.
(`memory_safety.md` §1, §2, §5; `new_languages.md` Q2)

**What PG does.**

- Every variable owns its value. There are no references, pointers or globals, so there
  are no lifetimes to annotate and no dangling pointers.
- Mutation through a call is explicit and second-class: `inout` parameters, marked with
  `&x` at the call site. The *law of exclusivity* (no two `inout` arguments may share a
  root, and no other argument may modify it) is checked statically, which rules out
  aliasing bugs.
- Sharing is an implementation detail: arrays and enum nodes are reference-counted and
  copied on write, so passing a large value is O(1) until someone mutates it. An enum
  whose payloads are all plain values (numbers, `Bool`, structs and tuples of them, other
  such enums), such as `Option[Int]`, is not a node: it is a tag and a union copied like
  a struct, so making one allocates nothing. Recursive enums and enums carrying strings,
  arrays or closures stay reference-counted nodes.
- A freed enum node goes on a free list for its size (16-byte classes up to 128 bytes)
  and is handed to the next node of that size instead of going back to `malloc`. Trees
  and lists allocate and free nodes of a few sizes in great numbers, and the list makes
  that a pointer swap: binarytrees went from 1.27 s to 0.77 s (median of 10 interleaved
  runs). Strings up to about 100 bytes use the same lists (their capacity is rounded up to
  the size class, so a block's class always follows from its capacity): the strings
  benchmark, which splits 300,000 lines into fields, went from 0.061 s to 0.052 s. Array
  headers and array buffers up to 128 bytes use them too (a buffer's class follows from
  element size times capacity, and growth past 128 bytes moves it to `malloc`, where
  `realloc` takes over): on the strings benchmark, whose `split` makes a header, a buffer
  and three strings per line, that removed 600,000 `malloc`/`free` pairs and 13% of the
  instructions (624 M to 542 M, callgrind); wall times of the other benchmarks stayed
  within run-to-run noise in interleaved A/B runs. Sanitizers bypass the lists, so
  `tests/memcheck_pools.sh` runs the `tests/run` programs on the pooled runtime under
  valgrind memcheck (about a minute; not part of `cargo test`). Programs that start threads (`par`, `par_map`, `par_all`) have one set of lists per thread, so
  there is no locking: a node freed on another thread joins that thread's lists. A worker
  thread hands its lists (and the rest of its slab) to shared lists when it ends, which the
  next thread to run out of blocks takes over; without that, 300 rounds of
  `par_map` building trees grew to 1.25 GB instead of 13 MB (`tests/run/parallel_trees.pg`,
  checked under a memory limit by the e2e test `worker_pools_are_freed`). A parallel
  binarytrees (depths computed with `par_map`, 4 cores) went from 2.51 s to 1.12 s of CPU
  time and from 0.73 s to 0.37 s of wall time, with the same peak memory. The lists are
  not used under sanitizers, which must see every allocation. Memory on a list is reused
  only for blocks of the same size class, and the main thread's lists are not returned to
  the system until exit. Blocks are carved from 64 KB slabs rather than taken from
  `malloc` one by one, so a block carries no allocator header: a 32-byte tree node takes
  32 bytes, not 48. On binarytrees this cut peak memory by a third and time by a fifth
  (0.67 s). `PG_NO_SLAB=1` gives each block its own `malloc` call, which
  `tests/memcheck_pools.sh` uses so that memcheck sees every block's bounds. Under
  valgrind (detected from `LD_PRELOAD`) this is the default, and `main` stays on the
  process stack instead of a 256 MiB thread (`PG_STACK_MB`), so a leak-free program gets
  a clean report: no "possibly lost" thread storage, and `--error-exitcode` can gate CI.
- A variable declared in a block is released right after the last statement that mentions
  it, not at the end of the block (as in Perceus, Reinking et al., PLDI 2021, which
  drops at the last use). A big temporary, such as binarytrees' stretch tree that is
  checked once and never read again, is freed before the rest of the block runs: peak
  memory went from 100 MB to 51 MB, and to 34.5 MB with slabs (Rust: 35 MB). Variables a
  closure captures stay to the end of the block, and none is released while a borrowed
  cursor, which may point into it, is still in use.
- `for line in s.lines()` does not build the array of lines, which the program could not
  see: the loop cuts one line per round (`pg_str_next_line`, the same cuts as `lines()`)
  and releases it at the end of the round, or at `break`, `continue` or `return`. The
  string is held for the whole loop, so assigning to it inside the loop does not change
  what the loop sees (`tests/run/lines_loop.pg`). On the strings benchmark (300,000 lines)
  this went from 0.046 s to 0.030 s (median of 15 interleaved runs), 542 M to 464 M
  instructions, and peak memory from 29 MB to 13 MB, since the lines are never all alive
  at once.
- `x = x + y` on a string or an array hands `x`'s reference to the concatenation, which
  appends in place when that is the only reference (`pg_str_append`, `pg_arr_append`) and
  copies otherwise. A loop of `xs = xs + [i]` over 100,000 elements took 6.2 s (a copy per
  step) and takes 0.004 s (`tests/run/array_append_loop.pg`).
- Closures capture by value and cannot mutate what they capture.
- A parameter a function consumes (stores, returns or hands on) is passed owned: the
  caller gives up its reference, moving the argument at its last use, and the callee
  releases it; other parameters are borrowed. For a named function the code generator
  knows the convention at every call. A lambda is only called through its function
  value, so the value carries it: bit i of `PgFn.own` is set when the lambda consumes
  parameter i. A call through a function value retains a borrowed argument for such a
  parameter and releases an owned one afterwards only if the bit is clear (one test of a
  bit per reference-counted argument). Before this, closures always borrowed, so
  `xs.fold([], fn(acc, x) { var a = acc; a.push(x); a })` copied the accumulator at every
  step: 80,000 elements took 3.8 s, and take 0.004 s now, the accumulator staying unique
  and growing in place (`tests/run/closure_owned_params.pg`). A named function used as a
  value is called through a wrapper and keeps borrowing.
- A `match` consumes its scrutinee only when an arm can use the reference: it has a guard
  or builds a value of the scrutinee's type in tail position (which can reuse the matched
  cell). Otherwise the scrutinee is read where it is, with no retain or release: when the
  arms bind only scalars (`MapBranch(lv, _, _, _, _) => lv`), or when it is a borrowed
  parameter, which lives through the call and cannot be reassigned, so the bindings borrow
  its fields. A lookup that walks a tree (`Map.get`) then touches no reference counts.
  Arguments of a call with an `inout` argument are evaluated into temporaries first; one
  at its last use is moved into its temporary instead of retained, so `l.ins(k, v,
  &added)` hands over a unique subtree. binarytrees runs 11% fewer instructions.
- The prelude `Map` was a sorted array: `set` and `remove` moved half the entries, and
  200,000 random-order keys took 3.7 s to insert and 3.5 s to remove. It is an AA tree
  now (`MapTree`, rebuilt along the path with the matched cells reused): 0.1 s and 0.4
  s. Small maps pay for it: a 64-key workload of sets, gets and iteration runs 35% more
  instructions than with the array.
- `Iter` is persistent (`next` returns the element and the rest), so each step of each
  stage allocated a closure and a tuple: `xs.iter().map(f).filter(g).fold(0, h)` over 5M
  integers, ten times, took 1.82 s against 0.10 s for the same loop written by hand. A
  push-based iterator would avoid that, but needs closures that mutate captured state or
  a field of polymorphic function type, and PG has neither. The checker therefore fuses
  a chain written in one expression, from `.iter()` on an array to a consumer, into one
  loop over the array (`src/check/fuse.rs`): 0.11 s. Intermediate iterators of such a
  chain are never visible, and the loop evaluates everything in the order the lazy
  version does; `tests/run/iter_fusion.pg` holds the output of a compiler without fusion.
- `s.chars()` allocated one string per character: counting commas and digits in a 12 MB
  string took 0.66 s, two thirds of it in `malloc`. One-byte ASCII characters are now
  128 immortal strings in the runtime, shared like literals (a change to a copy makes a
  new string, as for any shared string), and string comparison decides on the first
  byte before calling `memcmp`: 0.18 s, 5.0G to 1.7G instructions.
- The same rules make parallelism safe: `par_map`, `par` and `par_all` give each task
  copies of what it captures, so tasks share no mutable state and there are no data
  races to check for. The calls are structured (fork-join, no detached tasks), in line
  with the structured-concurrency consensus (`concurrency_interop.md` §1–§3). Reference
  counts switch to atomic operations only in programs that use these functions.

**Trade-offs.** No cyclic data structures without an index-based encoding. Reference
counting costs some throughput. There is no compile-time proof of uniqueness yet, so
copy-on-write checks happen at run time.

## 2. Types: the uncontroversial core

**Evidence.** ADTs with exhaustive matching, null safety through the type system, local
or bidirectional inference, and constrained generics are now the baseline across Rust,
Swift, Kotlin, Scala 3, OCaml and Gleam. Gleam, a small typed language with "one way to
do it", was the second most admired language in the 2025 Stack Overflow survey.
(`type_systems_effects.md` §1; `tooling_surveys_supply_chain.md` §1, §5)

**What PG does.** Structs, generic enums, tuples, `Option`/`Result`, no null.
Bidirectional inference inside function bodies, with explicit signatures at function
boundaries. Generics bounded by traits, monomorphized. Traits are coherent (one impl
per type, orphan rule) and the core ones (`Eq`, `Ord`, `Show`, `Hash`) are derived
structurally unless the user writes an impl.
Exhaustiveness and redundancy checking with Maranget's usefulness algorithm, reporting
a concrete missing pattern. No implicit numeric conversions.

**Trade-offs.** Traits are static only: there are no trait objects or associated types,
and trait methods cannot be generic. Runtime polymorphism uses enums or closures. This
keeps dispatch predictable and the checker small.

## 3. Effects: capabilities, not ambient authority

**Evidence.** Typed effect handlers are still mostly research (Koka, Effekt, Flix). The
most promising route to typed effects with low annotation cost is *capability passing*
(Effekt, Scala's capture checking). In 2026 Zig shipped the same idea for systems code:
I/O is an interface passed as a parameter, which also avoids async function colouring.
On the security side, the 2025 npm worms spread because any dependency could run code
with full authority. (`type_systems_effects.md` §3; `concurrency_interop.md` §1;
`tooling_surveys_supply_chain.md` §4)

**What PG does.** `main(io: Io)` receives the only I/O capability. `Io` can be passed
as a parameter but never stored, so a function's signature says whether it can touch
the outside world. `pg audit` prints, for each module, which functions take `Io` and
which `unsafe extern` declarations it has. A module with neither is pure by
construction. The package manifest extends this to dependencies: a dependency gets no
capability unless `pg.toml` grants it (`allow = ["io"]`), and grants shrink down the
tree, so a compromised transitive dependency cannot start doing I/O unnoticed.

**Trade-offs.** `Io` splits into `Fs`, `Net`, `Clock`, `Rand`, `Env` and `Console`
(since 0.3), but grants are still checked by scanning a dependency's source. Passing `io`
down a deep call stack is verbose. That is deliberate, but it is a cost.

## 4. Errors: values, `?`, and panics for bugs

**Evidence.** The consensus is errors as values in the type, lightweight propagation
(`?` in Rust, `try` in Zig and Swift), and a separate non-recoverable panic channel.
Go's verbose error handling was its top complaint for years.
(`type_systems_effects.md` §5)

**What PG does.** `Result[T, E]` and `Option[T]` with `?`. `main` may return a
`Result`. Panics (overflow, bounds, failed contracts, `unwrap` on `None`) stop the
program with `file:line:col`. There are no exceptions.

## 5. Specifications in the language

**Evidence.** Verified languages make the strongest case for machine-checked
specifications. In one large "vericoding" benchmark, models produced verified code in
Dafny 82% of the time. Contracts also give agents and reviewers a precise statement of
intent. Full dependent types are not ready to be the default for application code.
(`type_systems_effects.md` §2; `ai_era_design.md` §2)

**What PG does.** `requires` / `ensures` clauses (with `result`), loop `invariant`s
and `forall` / `exists` over index ranges. The compiler proves what it can and keeps run
time checks for the rest; `pg verify` shows which is which. `test` blocks live next to the code and run with `pg test`. Integer overflow and
bounds are always checked: in release builds an operation or index the verifier proves
safe on every path skips its check (debug builds keep every bounds check, as a check of
the proofs). Simple loop invariants (a counter only grows, an array keeps its length) are
inferred, so sieves and binary searches lose all their inner-loop checks without
annotations. In a whole program it also infers bounds on parameters, results, array
lengths and struct fields that every call site and every write establishes (Houdini, as
in ESC/Java) and uses them only to remove checks; contracts are still judged from their
own clauses, so a proof never depends on how the rest of the program calls a function.
Field bounds are object invariants: an `inout` struct parameter may break them between
writes (it is unpacked, as in Spec#) and must restore them wherever the value is used
whole, at loop boundaries and on return. Only the standard-library functions a program
can reach are verified (nothing else of the library is generated), so importing
`std.toml` or `std.bigint` costs no verifier time for the parts left unused: checking a
program that imports three modules went from 0.86 s to 0.04 s. A library function that
ran without having been reached in this sense would keep all its checks, and so would
the `requires` of the functions it calls, which also get no inferred bounds.

**Trade-offs.** A built-in verifier (see the roadmap) proves the common cases and
removes their checks; the rest stay runtime checks rather than proof obligations, so a
program never fails to build because a proof is out of reach. The syntax leaves room for
an SMT-based verifier (as in Dafny or Verus) without changing programs.

## 6. Toolchain: one binary

**Evidence.** Developers reward integrated official toolchains (Cargo, Go, uv). About
45% of former Rust users named compile times among their reasons for leaving. The fix
that works is a fast debug path that does not run a heavy optimizer on every edit.
(`tooling_surveys_supply_chain.md` §2, §3)

**What PG does.** A single `pg` binary with `run`, `build`, `check`, `test`, `fmt`,
`doc`, `audit`, `emit-c`, a package manager (`new`, `add`, `fetch`, `update`, with a
checksummed lockfile, a signed registry) and a language server (`lsp`). Debug builds
use tcc when it is installed (else `-O0`), are cached by content and split large programs
into C units compiled in parallel; `--release` uses `-O3` with GCC 12 or later (without
procedure cloning, with the cheap vectorizer cost model) and `-O2` otherwise. The
compiler is plain Rust with no dependencies. Errors carry stable codes and
`help:` hints.

## 7. Designed to be read and written by agents too

**Evidence.** In LLM-generated TypeScript, about 94% of compile errors are type errors,
and compiler feedback loops recover much of that. Practitioners list what helps agents:
explicit effects, local reasoning, greppable qualified names, one module per file, no
macros, deterministic tests and builds, uniform tooling, results over exceptions, and a
single failure mode. Designers stress readability for human review over "LLM-only"
syntax. A new language starts with little training data, so its documentation should be
easy to feed to a model. (`ai_era_design.md` §1–§5)

**What PG does.**

- Explicit effects (`Io`) and explicit mutation (`&x`), so code can be understood locally.
- No macros, no operator overloading, no implicit conversions, one canonical format.
- One file is one module; names are reached through the module (`geom.Vec2`).
- `--json` diagnostics with codes and fix hints, designed for compiler-in-the-loop repair.
- The whole language fits in a short reference ([`SPEC.md`](SPEC.md)) that fits in a
  model's context.

## 8. Small on purpose

**Evidence.** Simplicity drives satisfaction (Go: 91%), but users of simple languages
still ask for sum types and better error handling. Breaking changes and churn drive
users away. (`tooling_surveys_supply_chain.md` §5; `new_languages.md`)

**What PG does.** PG keeps the features with the strongest evidence (sum types, `?`,
value semantics, capabilities) and leaves out features whose cost is well documented:
macros and compile-time evaluation (build time, IDE fidelity), exceptions, inheritance,
null, and implicit conversions.

## Roadmap

Done in 0.2:

- **User-defined traits** with default methods, generic impls, coherence and an orphan
  rule; `Eq`, `Ord`, `Show` and `Hash` became ordinary (derived) traits.
- **Structured parallelism** (`par_map`, `par`, `par_all`, `par_map_io`): fork-join
  over a pthread pool, panics propagated to the caller, atomic reference counts only in
  programs that need them. Value semantics gives data-race freedom without a borrow
  checker; ThreadSanitizer runs in the test suite.
- **A hash map** in the prelude (open addressing, insertion-ordered).
- **A package manager** with a lockfile, content checksums and per-dependency capability
  grants (`allow = ["io", "unsafe"]`), attenuated down the dependency tree: a
  coarse-grained version of the manifest-granted capabilities from the research.
- **A language server** backed by the checker's typed IR.

Done in 0.3:

1. **Finer capabilities.** `Io` splits into `Fs`, `Net`, `Clock`, `Rand`, `Env` and
   `Console`, and package grants name them (`allow = ["fs"]`). Capabilities cannot be
   stored, captured or forged.
2. **Tasks and cancellation.** `concurrently`, `race` and `with_timeout` run tasks on
   threads in a cancellation scope. Sleeps, accepts and reads are cancellation points,
   and `io.cancelled()` lets loops cooperate. No function colouring: a task is an
   ordinary `fn(Io) -> T`.
3. **Static contracts.** A symbolic executor and a Fourier–Motzkin decision procedure
   for linear integer arithmetic prove `requires`/`ensures` at compile time. Proved
   checks are removed, refuted ones are errors (E0360/E0361), and the rest stay at run
   time. `pg verify` reports the outcome. A full SMT solver is not needed for the common
   cases (bounds, signs, lengths) and would break the zero-dependency build.
4. **Performance.** Last-use analysis turns copies into moves, borrow inference passes
   consumed parameters owned, and a unique matched enum cell is reused by the
   constructor in tail position (Perceus-style). Unique arrays update in place, and a
   list map allocates nothing.
5. **Interop.** `Str`, `[Int]`/`[Float]` and plain C structs cross `extern`. C files link
   with `--link` or the manifest's `link`, which needs the `unsafe` grant. A
   `wasm32-wasi` target runs under wasmtime or Node.
6. **Patterns and objects.** Or-patterns, slice patterns with rest bindings, struct
   update syntax and `dyn Trait` objects (vtables, object-safety rules).
7. **A registry with signed releases.** Ed25519 signatures (implemented in the compiler
   and checked against the RFC 8032 vectors), owner chains, key pinning that survives
   `pg update`, immutable versions and yanking.

Done in 0.4:

1. **An event loop.** Tasks are coroutines on a `poll` reactor: a blocked read, accept
   or sleep parks the task instead of an OS thread, so one process serves thousands of
   connections. Cancellation and timeouts work as before.
2. **More verification.** Products of variables are monomials with sign lemmas (so
   `x * x >= 0` and `w * h >= 0` are proved), division and remainder by constants are
   bounded, loops take `invariant` clauses (checked on entry and after an iteration,
   proved when possible), and `forall` / `exists` over index ranges work in contracts,
   instantiated at the indices the proof uses.
3. **WASI preview 2 and threads.** `wasm32-wasip2` builds a component (through the
   preview 1 adapter and `wasm-tools`, or directly with a WASI SDK), and
   `wasm32-wasi-threads` runs parallel code on wasi-threads. `pg test` works on every
   target, one process per test.
4. **Faster builds.** Builds are cached by content, large programs are split into C
   units compiled in parallel, and debug builds use tcc when it is installed (about 20×
   faster to compile than `cc -O0`).
5. **Smaller limits lifted.** C callbacks (`fn` values with scalar signatures cross
   `extern` through a trampoline), `inout` arrays and scalars for `extern`, Perceus field
   reuse for tuples and struct update, publishing to git registries (clone, commit,
   push, retry on a lost race) and signed yanks that registry hosts cannot forge.

Done in 0.5:

1. **Everyday programming.** Lazy iterators (`Iter[T]`, `for` over any type with
   `iter()`), fixed-width integers and byte buffers, panics with stack traces and `#line`
   mapping to PG sources, and a standard library: `Set`, `StrBuilder`, and the modules
   `std.json`, `std.regex` (a linear-time Pike VM), `std.http` (client and server on the
   event loop), `std.time`, `std.path`, plus a `Proc` capability for subprocesses.
2. **Specifications that test themselves.** `pg test` derives property tests from
   `requires`/`ensures` and refinement types, generating inputs that satisfy the
   preconditions and shrinking failures to a minimal counterexample.
3. **Refinement types.** `type Nat = Int where self >= 0` makes parameters, results,
   bindings and fields carry checked predicates, which the verifier proves where it can.
   With `PG_Z3`, obligations the built-in procedure cannot decide go to an SMT solver,
   keeping the default build free of dependencies.
4. **Metaprogramming without macros.** `const` items evaluated by the compiler and
   `@derive(Json, Ord, Default)` for structs and enums, generic ones included (static
   trait methods such as `T.from_json` make that possible): generated code is ordinary PG that the
   checker sees, so errors and tooling work on it.
5. **Tooling.** The language server finds references, renames across modules, shows
   inferred types as inlay hints and offers quick fixes. Every diagnostic code has an
   explanation with a tested example (`pg explain`, docs/ERRORS.md).
6. **Adoption.** `pg site` builds the website (guide, reference, error index, standard
   library docs) and a playground in which the compiler itself, built for
   `wasm32-wasip1`, checks, verifies and formats code in the browser; `pg playground`
   serves it and runs programs as sandboxed WebAssembly. `pg doc --html` documents a
   project. `pg registry serve` hosts a registry over HTTP that verifies every signature
   itself, so it needs no accounts and cannot forge a release. `pg mcp` exposes the
   compiler to AI agents over the Model Context Protocol.

Still open:

1. **A native debug backend.** tcc is fast but optional; a built-in backend (or
   Cranelift) would make fast debug builds the default everywhere, and would let the
   playground run programs in the browser without a server.
2. **Deeper verification.** Termination measures, lemmas and induction work over
   integers; contracts over data structures beyond arrays (recursive enums, maps) and
   mutual recursion are not verified yet.
3. **WASI 0.3 async.** The event loop maps onto `poll`; preview 3's native async would
   let components yield to the host instead.
4. **User-defined derives.** `@derive` covers `Json` and `Ord` (generic types included);
   a library cannot add its own derive yet.
5. **A public instance.** The registry server and playground are ready to deploy; none is
   run for the public yet.
