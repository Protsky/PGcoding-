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
  root) is checked statically, which rules out aliasing bugs.
- Sharing is an implementation detail: arrays and enum nodes are reference-counted and
  copied on write, so passing a large value is O(1) until someone mutates it.
- Closures capture by value and cannot mutate what they capture.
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

**Trade-offs.** The capability is coarse: one `Io` for console, files, clock and
randomness, and grants are checked by scanning a dependency's source. Splitting it
(e.g. `Fs`, `Net`, `Clock`) is on the roadmap. Passing `io`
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

**What PG does.** `requires` / `ensures` clauses (with `result`) are checked at run
time. `test` blocks live next to the code and run with `pg test`. Integer overflow and
bounds are always checked.

**Trade-offs.** Contracts are runtime checks, not proofs. Their syntax is chosen so a
static verifier (SMT-based, as in Dafny or Verus) could be added later without changing
programs.

## 6. Toolchain: one binary

**Evidence.** Developers reward integrated official toolchains (Cargo, Go, uv). About
45% of former Rust users named compile times among their reasons for leaving. The fix
that works is a fast debug path that does not run a heavy optimizer on every edit.
(`tooling_surveys_supply_chain.md` §2, §3)

**What PG does.** A single `pg` binary with `run`, `build`, `check`, `test`, `fmt`,
`doc`, `audit`, `emit-c`, a package manager (`new`, `add`, `fetch`, `update`, with a
checksummed lockfile) and a language server (`lsp`). Debug builds use `-O0`; `--release` uses `-O2`. The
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

Still open:

1. **Finer capabilities.** Split `Io` into `Fs`, `Net`, `Clock`, `Rand` and `Env`, so a
   grant can say "may read files" rather than "may do I/O".
2. **Async I/O and cancellation.** The parallel primitives cover CPU-bound work; tasks
   that wait on the network need cancellation as an ordinary error and an event loop
   behind the `Io` capability, still without function colouring.
3. **Static contracts.** Discharge simple `requires`/`ensures` at compile time with an
   SMT solver; keep the runtime check as a fallback.
4. **Performance.** Uniqueness inference to skip copy-on-write checks and Perceus-style
   in-place reuse of enum nodes.
5. **Interop.** Structs and strings across `extern` boundaries, and a WebAssembly target.
6. **Or-patterns, slices in patterns, struct update syntax, and trait objects.**
7. **A package registry** with signed releases; today dependencies come from paths and
   git.
