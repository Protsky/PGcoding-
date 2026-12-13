# Type systems, effect systems, error handling and metaprogramming: state of the art, late 2026

Scope note: about 16 search/fetch calls. Statements under "Cited Findings" were checked against the linked source in this session. Statements under "Inferences" that are labelled **[BK]** come from the researcher's background knowledge (cutoff mid-2026) and were NOT re-verified this session. Treat them as pointers to check, not as citations. Status labels: **SHIPPED** = in a stable release; **EXPERIMENTAL** = in a release behind a flag; **PROPOSAL/RESEARCH** = not in any stable release.

---

## 1. Core type-system features: ADTs and pattern matching, null safety, inference, generics/traits, variance, nominal vs structural

### Takeaway
ADTs with exhaustive pattern matching, null safety through the type system (Option, or `T?`), local or bidirectional inference, and trait/typeclass-style constrained generics are now the uncontroversial baseline: Rust, Swift, Kotlin, Scala 3, OCaml, Haskell and Gleam all have them, and Java and C# have been adding them. The design choices still open are how much global inference to allow (full Hindley-Milner vs signatures at module boundaries), coherence rules for traits, and nominal vs structural typing.

### Cited Findings
- TypeScript, the main structurally typed industrial language, shipped TypeScript 7.0 on 8 July 2026. It is a native Go port of the compiler with "shared memory multithreading" and "typically 8x–12x" faster full builds. Its type-checking logic is "structurally identical to TypeScript 6.0". 7.0 ships without a programmatic API, which breaks tools such as webpack loaders for now. — [TypeScript 7.0 announcement](https://devblogs.microsoft.com/typescript/announcing-typescript-7-0/); [InfoQ](https://infoq.com/news/2026/08/typescript-7-released/); [7.0 Beta, 21 Apr 2026](https://devblogs.microsoft.com/typescript/announcing-typescript-7-0-beta/)
- Before release, the nightly `@typescript/native-preview` package had more than 8.5M weekly downloads. This is evidence of strong demand for type-checker speed. — [TypeScript 7.0 announcement](https://devblogs.microsoft.com/typescript/announcing-typescript-7-0/)
- Python typing survey 2026 (1,794 responses): the most-requested missing type-system feature is "better Callable syntax" (45.7%). 44.6% say the type system "can't describe everything the code does". Among infrequent users, 41.6% call the type system "too complex/verbose", against 14.5% of frequent users. — [Meta Engineering, Typed Python Survey 2026](https://engineering.fb.com/2026/10/27/developer-tools/python-typing-survey-2026-ai-tools-checker-landscape/)

### Inferences
- **[BK]** SHIPPED baseline across modern languages:
  - sum types with exhaustiveness checking: Rust `enum`/`match`; Swift `enum`/`switch`; Kotlin `sealed` + `when`; Scala 3 `enum`; Java 21 sealed interfaces + pattern-matching `switch` (JEP 441); C# switch expressions, where exhaustiveness is a warning only.
  - Exhaustiveness checking (Maranget's usefulness algorithm, as in OCaml and Rust) is cheap and gives large value. A new language should make non-exhaustive matches an error by default.
- **[BK]** Null safety:
  - Kotlin `T?`, Swift `Optional`, Rust `Option`, TypeScript `strictNullChecks`, C# 8 nullable reference types (opt-in, flow-sensitive warnings) and Dart 3 sound null safety (mandatory since Dart 3.0, 2023) show that it can be retrofitted.
  - Dart's migration is the strongest evidence that sound null safety is worth a breaking change.
  - Java's JEP for null-restricted types (Valhalla) was still a PROPOSAL/preview track as of mid-2026.
- **[BK]** Inference:
  - Full HM with let-generalization (OCaml, Haskell, F#, Elm, Roc, Gleam) gives the best concision but worse error locality.
  - Rust, Swift, Kotlin, Scala and TypeScript use local or bidirectional inference with mandatory signatures on top-level functions. Both the Rust and Haskell communities recommend signatures as documentation anyway.
  - Swift's bidirectional constraint solver with overloading and literals is known for exponential "expression too complex to type-check in reasonable time" failures. This is a cautionary tale: overloading plus bidirectional inference plus implicit conversions is dangerous.
- **[BK]** Generics:
  - Typeclasses and traits (Haskell, Rust, Swift protocols, Scala givens) give modular type checking and good error messages.
  - C++ templates and Zig `anytype`/comptime duck typing give maximum flexibility, but errors show up at instantiation and IDE support is poor (see section 6).
  - C++20 concepts and Go 1.18 type-parameter constraints (interfaces as type sets) are retrofits toward checked constraints.
  - Rust's orphan/coherence rules remain a recurring ergonomic complaint.
- **[BK]** Variance: declaration-site variance (Kotlin `in`/`out`, Scala `+`/`-`, C# interfaces) vs use-site variance (Java wildcards, widely considered confusing). Rust infers variance from field usage. Recommendation pattern: infer variance or use declaration-site variance; avoid Java-style wildcards.
- **[BK]** Nominal vs structural:
  - Most new systems languages are nominal for named types, with structural records, tuples or row types as an option. Examples: OCaml objects and polymorphic variants, PureScript and Roc row types, Go structural interfaces with nominal structs.
  - TypeScript shows that structural typing scales to the largest gradual ecosystem, but needs "branding" hacks to get nominal distinctions.

### Gaps
- No quantitative study found this session comparing HM vs local inference for error-message quality or productivity.
- Did not verify the status of Java's null-restricted types JEP or C# discriminated unions (both were proposals as of mid-2026).

---

## 2. Refinement types, dependent types, contracts and verification in practice

### Takeaway
Rust-hosted verifiers are the most active area: Verus (SMT, Microsoft Research), Kani (bounded model checking, AWS), Flux (liquid refinement types), Creusot and Prusti. They reuse Rust's "aliasing XOR mutability" to keep proofs tractable. They have real but niche industrial use, mostly security- and OS-critical components. Full dependent types (Lean 4, Idris 2, Agda) are now practical for proofs and some programming. Lean 4 has the strongest momentum, but nothing suggests dependent types are ready to be the default for general-purpose application code.

### Cited Findings
- Flux is "a static verifier for Rust built on the Liquid Types framework" that adds logical refinements to Rust types. Nico Lehmann's UCSD dissertation (Sept 2025) includes a chapter on verified isolation in a production embedded OS. The original paper is PLDI 2023. — [Lehmann dissertation, eScholarship](https://escholarship.org/uc/item/2zf4c27d); [Flux PLDI'23](https://nilehmann.github.io/papers/pldi23-flux.pdf); [Galois on Flux](https://www.galois.com/articles/flux-liquid-types-for-rust)
- PLDI 2025 "Thrust" introduces a prophecy-based refinement type system for Rust. It notes that Flux, Verus and other Rust verifiers rely on Rust's "aliasing XOR mutability" guarantee, and that Flux uses CHC solving ("liquid type inference"). — [Thrust, PLDI 2025](https://www.riec.tohoku.ac.jp/~unno/papers/pldi2025.pdf)
- Verus is an SMT-based verifier in which "programmers express proofs and specifications using the Rust language". Its case studies include distributed systems, an OS page table and NUMA-aware concurrent data structures. — [MSR: Verus, a practical foundation for systems verification](https://www.microsoft.com/en-us/research/publication/verus-a-practical-foundation-for-systems-verification/); [MSR project page](https://www.microsoft.com/en-us/research/project/practical-system-verification/)
- AWS's Nitro Isolation Engine, a formally verified hypervisor component for EC2 Graviton5 announced at re:Invent 2025, is written in Rust. The verification tool attribution in coverage (Kani vs others) is disputed; see Gaps. — [TYPES/announce: Nitro Isolation Engine](https://lists.seas.upenn.edu/pipermail/types-announce/2025/012222.html)
- The Rust standard library verification challenge (AWS + Rust Foundation) runs several tools in CI and lists more as add-ons: Verus, Creusot, KRust and RAPx. — [Rust Foundation: std verification contest](https://rustfoundation.org/?p=120341)
- AdaCore announced a collaboration with CMU researchers (Verus) on formal verification of Rust for high-integrity systems. This links the SPARK/Ada tradition to Rust. — [Elektor](https://www.elektormagazine.com/news/adacore-and-cmu-researchers-announce-collaboration-around-formal-verification-of-rust-for-high-integrity-systems)
- A 2026 TU Wien document "Verifying Rust code with Verus" (Hance 2026) exists, a sign of teaching and academic consolidation. — [repositum.tuwien.at](https://repositum.tuwien.at/handle/20.500.12708/230444?mode=full)

### Inferences
- **[BK]** Tool landscape:

  | Tool | Status | Approach |
  |---|---|---|
  | Ada/SPARK | SHIPPED, industrial for decades | Contracts `Pre`/`Post`; GNATprove proves absence of runtime errors |
  | Dafny | SHIPPED | Verification-aware language, compiles to C#/Java/Go/Python/JS; used at AWS for authorization (Cedar, IAM) |
  | F\* | SHIPPED (research language) | Dependent and refinement types; produced HACL\*/EverCrypt verified crypto shipped in Firefox, Linux and Python |
  | Liquid Haskell | SHIPPED | GHC plugin |
  | Kani | SHIPPED, AWS | Bounded model checker for Rust |
  | Prusti / Creusot | Research-grade | Rust verifiers |

- **[BK]** Dependent types:
  - Lean 4 is both a theorem prover and a reasonably fast compiled functional language (Mathlib, FRO-funded). It is increasingly used for AI-assisted theorem proving.
  - Idris 2 (QTT, linearity) remains research or hobbyist.
  - Agda is proof-oriented.
  - The ergonomic costs are well-known: proof burden, slow elaboration, brittle automation, and the gap between computing and reasoning. That points to a "pay-as-you-go" design: ordinary types by default, opt-in refinements or contracts, and SMT discharge.
- Inference from the Rust-verifier evidence: ownership/borrowing makes SMT verification much cheaper because it removes most aliasing reasoning. A new language that wants opt-in verification should combine affine/ownership types with a spec sublanguage (ghost code, `requires`/`ensures`) designed in from the start, not bolted on.
- Contracts as a lighter tier: runtime-checked pre/postconditions (Ada 2012, Eiffel, D; C++26 contracts were voted into the C++26 draft **[BK]**) can later be discharged statically. This gives a gradual path from tests to proofs.

### Gaps
- Conflicting claims about which verifier AWS uses for Nitro/Firecracker. One secondary source says Verus plus Kani; others say Kani only. No AWS primary source was found confirming Verus production use, so treat it as unverified.
- No hard numbers found on proof-to-code ratios for Verus, Flux or Creusot in 2025–26. Older Verus papers report ratios, but they were not re-checked here.
- C++26 contracts status not verified this session.

---

## 3. Algebraic effects and handlers; capability-based design

### Takeaway
Effect handlers have moved from research into one mainstream runtime: OCaml 5, SHIPPED since Dec 2022 and used by Eio, Miou and Lwt 6 for direct-style concurrency, but **without typed effects**. Typed effect systems with handlers exist in research or small-community languages: Koka, Effekt, Flix, Unison abilities. Scala 3 is pursuing "effects as capabilities" through capture checking, but it was still EXPERIMENTAL at the end of 2026. The capability-passing view (Effekt; Scala caprese) is the most promising route to typed effects with low annotation cost.

### Cited Findings
- OCaml 5 effects power Eio, "an effects-based direct-style IO stack for OCaml 5" that avoids monadic code. Activity in late 2025 includes Lwt 6.0.0 beta with direct-style and multi-domain support (Dec 2025), and Miou, a scheduler for OCaml 5 (Oct 2025). — [Eio GitHub](https://github.com/ocaml-multicore/eio); [OCaml discuss: effects tag](https://discuss.ocaml.org/tag/effects)
- In OCaml an effect goes to the nearest enclosing handler, which can re-perform it. Extra handlers in Eio fibres have a measurable cost. — [OCaml discuss: Eio thread](https://discuss.ocaml.org/t/eio-0-1-effects-based-direct-style-io-for-ocaml-5/9298/76)
- Effekt: in "Effects as Capabilities" (OOPSLA 2020), effect types express which capabilities a computation needs from its context. Semantics are given by translation to System Xi, an explicit capability-passing calculus. The OOPSLA 2023 follow-up "From Capabilities to Regions" covers efficient compilation of lexical effect handlers. — [Brachthäuser et al., OOPSLA 2020](https://ps.informatik.uni-tuebingen.de/publications/brachthaeuser20effects/); [Effekt project page](https://pl.cs.uni-tuebingen.de/research/handlers/effekt/)
- Flix:
  - It has effect polymorphism: a higher-order function's effect can depend on its arguments' effects. Every expression is pure, impure or effect-polymorphic. — [Flix](https://www.flix.dev/); [Wikipedia: Flix](https://www.wikipedia.org/wiki/Flix_(programming_language))
  - An OOPSLA 2025 paper presents System F<:BE, which adds effect polymorphism, subeffecting and polymorphic effect exclusion to Flix. "Abstraction-site subeffecting" eliminated all effect upcasts in the Flix standard library. This is a concrete ergonomics win. — [Lutze/Madsen/Lhoták et al., OOPSLA 2025](https://plg.uwaterloo.ca/~olhotak/pubs/oopsla25.pdf)
- Scala 3 capture checking:
  - Official docs call it "highly experimental and unstable", enabled by a language import. The 3.8.x docs add a "Separation Checking" page for controlling aliasing of capabilities. — [Scala 3 capture checking docs](https://scala-lang.org/api/docs/experimental/capture-checking/basics.html); [overview](https://scala-lang.org/api/3.x/docs/experimental/capture-checking/overview.html)
  - A 2025 arXiv paper describes a full reimplementation based on "System Capless", including migrating the collections library and an async library. — [arXiv 2509.07609](https://www.arxiv.org/abs/2509.07609)
  - VirtusLab calls it "close to graduating from experimental". No stable-release announcement was found. — [VirtusLab blog](https://virtuslab.com/blog/scala/beyond-memory-safety-verifying-structured-concurrency-with-the-type-system)

### Inferences
- **[BK]** Koka:
  - Row-polymorphic effect types with full inference: `div`, `exn`, `console`, user effects.
  - Perceus reference counting with reuse ("functional but in-place").
  - Evidence-passing compilation to C.
  - Remains a research language (Microsoft Research, Daan Leijen).
- **[BK]** Unison "abilities" are typed algebraic effects in a production-oriented language (Unison 1.0 announced 2025), used for IO, exceptions, remote computation and storage.
- **[BK]** What one mechanism can express:
  - **exceptions**: an abort without resumption
  - **generators/iterators**: yield, resumed once
  - **async/await**: suspend, resumed by the scheduler. This addresses the function-colouring problem; OCaml 5/Eio and Java's virtual threads are untyped versions.
  - **dependency injection / testing mocks**: swap handlers
  - **state, nondeterminism, backtracking**: multi-shot continuations, which are costly
  - The cost is that one-shot vs multi-shot affects runtime design. OCaml 5 and most production designs are one-shot only.
- Design recommendation (inference):
  - Typed effects are valuable only if annotation cost is near zero: effect inference, effect polymorphism without explicit row variables in common cases, and subeffecting (Flix's 2025 result).
  - The capability-passing / second-class-function style (Effekt, Scala CC) avoids effect-row noise in signatures and doubles as an object-capability security model.
  - Untyped handlers (OCaml 5) are the pragmatic floor: they give direct-style async without colouring, but no static guarantee that an effect is handled.
- Rust's "keyword generics" / effect-generics initiative (const/async/try polymorphism) remained a PROPOSAL **[BK]**. It is evidence that ad-hoc effects (async, const, fallibility) create combinatorial API duplication that a unified effect system would avoid.

### Gaps
- Could not confirm the 2026 Scala release (3.8/3.9) in which capture checking might have graduated. As of the sources found, it is experimental.
- No 2025–26 Koka or Unison primary sources fetched this session.
- No performance comparison found between OCaml 5 effects and other async approaches.

---

## 4. Gradual typing (TypeScript, Python, Mojo) and outcomes

### Takeaway
Gradual typing won in practice for dynamic-language ecosystems: about 86% of surveyed Python developers type often or always, and TypeScript dominates JS. But it is *unsound*, optional typing (types erased, no runtime checks). The main pains are untyped third-party libraries, checker disagreement and checker speed. In 2025–26 the field moved to fast native checkers (TypeScript 7 in Go; Rust-based Python checkers Pyrefly, ty and Zuban), and AI coding tools became a new driver for writing types.

### Cited Findings
- Python Typing Survey 2025: about 1,241 responses; 86% use type hints always or often; mypy 58% adoption, closely followed by Pyright/Pylance. — [Meta Engineering, 2025 survey](https://engineering.fb.com/2025/12/22/developer-tools/python-typing-survey-2025-code-quality-flexibility-typing-adoption/); [InfoQ](https://www.infoq.com/news/2026/01/facebook-typed-python-survey)
- Python Typing Survey 2026 (1,794 responses, Aug–Sep 2026). All figures from [Meta Engineering, 2026 survey](https://engineering.fb.com/2026/10/27/developer-tools/python-typing-survey-2026-ai-tools-checker-landscape/):
  - Frequent type-hint use was flat: 88.0% (2024), 85.9% (2025), 85.5% (2026).
  - 700 respondents chose mypy and 264 chose Pyrefly, of whom 83.3% also use another checker.
  - 49.9% use two or more checkers, up from 46.0%.
  - Speed is the top reason for choosing a checker (56.5%).
  - Top pains: missing third-party type info (65.1%); type system can't express the code (44.6%); inconsistencies between checkers (33.3%, and 42.7% among multi-checker users).
- AI and types (2026 survey). All figures from the same [Meta 2026 survey](https://engineering.fb.com/2026/10/27/developer-tools/python-typing-survey-2026-ai-tools-checker-landscape/):
  - "Makes AI-generated code more accurate/reliable" as a reason for typing: 38.4%, up from 18.5% in 2025.
  - 42.5% had AI tools write type hints; 32.6% wrote types to improve AI output.
  - 24.4% had an AI tool invoke the checker. Of those, 61.6% used AI to fix checker errors.
- TypeScript 7 (native Go port, July 2026) gives 8–12x faster builds with semantics unchanged from 6.0. Performance, not soundness, was the investment. — [TypeScript 7.0 announcement](https://devblogs.microsoft.com/typescript/announcing-typescript-7-0/); [InfoWorld](https://www.infoworld.com/article/4196378/go-based-typescript-7-0-arrives.html)

### Inferences
- Lessons for a new language:
  1. With several independent checkers for one gradual language, disagreement becomes a top-3 pain (Python). One reference checker that is part of the compiler avoids this.
  2. Checker speed is a first-order adoption factor (TypeScript 7, Rust-based Python checkers).
  3. Gradual typing's value depends on library coverage. A new language should be statically typed from day one rather than gradual, so the ecosystem is typed by construction.
  4. Types are now also an interface for LLM code generation and repair. That favours explicit signatures at module boundaries and machine-readable checker diagnostics.
- **[BK]** Mojo:
  - A Python-syntax superset by Modular with static `fn`, ownership (`owned`/`borrowed`/`inout`, later renamed `read`/`mut`/`out`), traits and compile-time parameters.
  - Pitched as "Python superset", but by 2025 Modular had de-emphasized full Python compatibility.
  - The standard library was open-sourced; the compiler status was not verified this session.
- **[BK]** Sound gradual typing (Typed Racket contracts at boundaries; Reticulated Python "transient" checks) has known performance costs, measured in Takikawa et al., POPL 2016, "Is sound gradual typing dead?". That is why industry chose erasure.

### Gaps
- Per-checker shares for Pyright, ty and Zuban in 2026 appear only in a chart, not the text, so they are not captured.
- No 2026 Mojo primary source fetched.

---

## 5. Error handling: exceptions vs Result vs Zig error unions vs Swift typed throws vs Go errors; panics

### Takeaway
The consensus direction is errors as values in the type, plus lightweight propagation syntax (Rust `?`, Zig `try`, Swift `try` with marked call sites), plus a separate non-recoverable panic/abort channel for bugs. Go, the main holdout with explicit `if err != nil`, formally stopped pursuing error-handling syntax in June 2025, even though error handling had been its top user complaint for years. Swift's typed throws (SE-0413, Swift 6) shows the tension: typed errors help performance and closed domains, but untyped `throws` remains the recommended default.

### Cited Findings
- Go, 3 June 2025 (Robert Griesemer, "[ On | No ] syntactic support for error handling"): the team will stop pursuing syntactic changes to error handling "for the foreseeable future" and close such proposals without further investigation. History and reasoning, all from [Go Blog: error syntax](https://go.dev/blog/error-syntax):
  - check/handle draft (2018): judged too complicated.
  - `try` built-in (2019): nearly 900 comments on #32437; abandoned partly because it could return from nested expressions.
  - Umbrella issue #40432 (2020).
  - Ian Lance Taylor's `?` proposal (#71203, 2024): user studies showed most participants guessed the meaning correctly, but there was no consensus. Moved to discussion #71460.
  - Reasons given: no consensus, even within the team; new syntax would shift dissatisfaction from one group to another; "multiple ways to do the same thing"; library and tooling alternatives (`cmp.Or`, wrapping helpers); language changes are costly and the team is small.
- Error handling has been the top complaint in Go developer surveys for years. It was briefly overtaken by generics, then returned to the top after generics shipped. — [Go Blog: error syntax](https://go.dev/blog/error-syntax)
- Swift SE-0413 typed throws (Swift 6): untyped `throws` "remains the better default" for most code. Typed throws avoid `any Error` existential overhead and help where the error set is small and closed, for example embedded code or generic code that would otherwise use `rethrows`. — [SE-0413](https://github.com/apple/swift-evolution/blob/main/proposals/0413-typed-throws.md); [Swift forums review](https://forums.swift.org/t/se-0413-typed-throws/68507)
- Typed errors have limited value unless the major libraries (Foundation) throw them too. — [mjtsai: Swift Proposal Typed Throws](https://mjtsai.com/blog/2023/11/28/swift-proposal-typed-throws)

### Inferences
- **[BK]** Error-handling mechanisms compared:

  | Language | Mechanism | Notes |
  |---|---|---|
  | Zig | Error unions `!T` with inferred error sets, `try`/`catch`, `errdefer`, error return traces | Close to the ideal of a typed, inferred, zero-cost error set. Error sets are plain integers with no payload, a known limitation. |
  | Rust | `Result<T, E>` + `?` + `From` conversion; `thiserror` (libraries) vs `anyhow` (applications) | The two-crate split is a sign that one error type does not fit both libraries and apps. `panic!` unwinding or abort for bugs; `try` blocks still unstable. |
  | Java | Checked exceptions | Widely regarded as a failure because they compose poorly with lambdas and generics. |
  | Swift | Marks every throwing call with `try` | Captures most of the visibility benefit Go wants without boilerplate. |

- Pattern for a new language (inference):
  - Errors in the signature: either an inferred error set, Zig-style, or a typed error effect.
  - Mandatory marking of propagation points (`try` or `?`).
  - Cheap context attachment, since Go's blog argues context matters more than brevity.
  - Distinct panics for invariant violations.
  - Algebraic effects subsume exceptions, so an effect-typed language can treat `throw` as an effect with an inferred effect row (Koka `exn`, Flix).

### Gaps
- No quantitative study found comparing defect rates across error-handling styles.
- Rust `try` blocks status in 2026 not verified.

---

## 6. Metaprogramming: Zig comptime, Rust proc macros, Lisp/Racket macros, Jai, staging, reflection; tooling trade-offs

### Takeaway
Two families dominate. Compile-time evaluation of ordinary code (Zig comptime, Jai `#run`, C++ `constexpr`/consteval, C++26 static reflection) gives one language for both stages but defeats IDE analysis unless the compiler itself serves the IDE. Syntactic macros (Rust proc macros, Lisp/Racket, Scala 3 inline/quotes) are flexible but cost compile time and IDE fidelity. Evidence in 2025–26 is mainly about cost: proc macros and `syn` measurably slow Rust builds, and Zig's AST-only language server cannot resolve comptime-dependent types.

### Cited Findings
- Rust proc-macro cost breaks into four parts (Nethercote, June 2025): compiling the macro crate, compiling its dependencies (`syn`/`quote`/`proc-macro2`), running the invocations, and compiling the generated code. The unstable `-Zmacro-stats` flag measures generated code volume. — [Nethercote: how much code does that proc macro generate](https://nnethercote.github.io/2025/06/26/how-much-code-does-that-proc-macro-generate.html); [Unstable book: macro-stats](https://doc.rust-lang.org/unstable-book/compiler-flags/macro-stats.html)
- `syn` accounted for about 8% of compile time in one 2022 benchmark collection. Lighter parsers (venial) parse 0.58s vs syn's 2.11s in one data point. — [venial docs](https://docs.rs/crate/venial/^0.4)
- One cargo issue reports a crate's debug build takes about 5m vs about 3m30s for release, attributed to serde impl expansion. — [cargo #5622](https://github.com/rust-lang/cargo/issues/5622)
- An internals proposal notes that serde's `Serialize` and `Deserialize` derives each re-parse the same input, which is redundant work. — [Rust internals](https://internals.rust-lang.org/t/idea-to-improve-compile-times-of-derive-macros-maybe-by-a-lot/23598)
- facet (fasterthanlime) proposes reflection as an alternative to per-type derive codegen in Rust. — [Introducing facet](https://fasterthanli.me/articles/introducing-facet-reflection-for-rust)
- Zig tooling:
  - The ZLS maintainer: ZLS is "not designed to perform comptime resolution – it's 100% AST based and performs no real type or semantic analysis", so hover and completion are "guesstimates". Explicit type annotations are the common workaround. — [Ziggit: ZLS vs compiler parity](https://ziggit.dev/t/parity-between-zls-hover-completion-and-zig-compiler-type-checking/5010); [Ziggit: comptime types in LSP](https://ziggit.dev/t/is-there-a-way-to-improve-lsp-for-comptime-types/10490); [ZLS README](https://raw.githubusercontent.com/zigtools/zls/master/README.md)
  - Matklad's analysis: a Zig IDE must either reimplement comptime, which risks divergence, or reuse the compiler incrementally. — [matklad: How a Zig IDE could work](https://matklad.github.io/2023/02/10/how-a-zig-ide-could-work.html)
  - Zig devlog: a type resolution redesign, with accompanying language changes. — [Ziggit devlog](https://ziggit.dev/t/devlog-type-resolution-redesign-with-language-changes-to-taste/14579)

### Inferences
- **[BK]** Zig comptime:
  - Types are first-class values at comptime, so generics are functions returning types.
  - There is no separate macro language and no hidden control flow.
  - The costs are duck-typed generics (errors at instantiation), weak IDE support (above) and harder separate compilation.
- **[BK]** Jai (Jonathan Blow): arbitrary compile-time execution (`#run`), compiler message loop / metaprogram plugins, and build scripts in the language. Still a closed beta, not publicly released as of mid-2026.
- **[BK]** Lisp/Racket hygienic macros (`syntax-parse`) are the gold standard for language-oriented programming. The tooling cost is mitigated in Racket because DrRacket uses expansion-aware binding info.
- **[BK]** C++26 adopted static reflection (P2996) in June 2025. This is SHIPPED in the standard, with compiler implementations in progress.
- **[BK]** Scala 3 replaced its Scala 2 macros with `inline` + quotes/splices (typed, staged), which is more principled but less powerful. MetaOCaml/BER and Lightweight Modular Staging are the research line for typed multi-stage programming.
- Design inference: the best tooling outcome comes when metaprogramming runs inside the compiler's query-based, incremental engine and that engine *is* the language server. Rust-analyzer's struggle with proc macros (it must run them via a proc-macro server) and ZLS's AST-only approach are both symptoms of a separate IDE frontend. Prefer:
  1. typed, hygienic, declarative macros or comptime over token-stream proc macros;
  2. built-in derive/reflection for common cases (serialization, Debug, Eq) to avoid the `syn` tax;
  3. a sandboxed, deterministic compile-time evaluator so results can be cached.

### Gaps
- No rigorous 2026 benchmark found isolating proc-macro share of total Rust build time across the ecosystem.
- No primary 2026 source on Jai availability.
- C++26 reflection compiler support not verified.

---

## 7. Immutability by default, value semantics

### Takeaway
Immutable-by-default bindings (Rust `let` vs `let mut`, Swift `let`, Kotlin `val`, Scala `val`, F#/OCaml) are standard in modern designs. Mutable value semantics, as in Swift structs with copy-on-write and Hylo/Val, is the main alternative to Rust-style borrowing: local mutation without shared mutable references. Perceus reference counting with in-place reuse (Koka, Lean 4, Roc) makes "functional but in-place" practical.

### Cited Findings
- Scala 3 separation checking (EXPERIMENTAL) targets control of aliasing and sharing of capabilities. Mainstream languages are converging on type-level aliasing control as the basis for safe mutation. — [Scala 3 capture-checking docs](https://scala-lang.org/api/docs/experimental/capture-checking/basics.html)
- Rust verifiers (Flux, Verus) rely on "aliasing XOR mutability". Controlled aliasing also pays off for verification, not just memory safety. — [Thrust, PLDI 2025](https://www.riec.tohoku.ac.jp/~unno/papers/pldi2025.pdf)

### Inferences
- **[BK]** Swift:
  - Value-type structs and enums, with copy-on-write for collections.
  - The `inout` parameter mode.
  - Swift 5.9+ added noncopyable types (`~Copyable`, SE-0390), and Swift 6.x added `borrowing`/`consuming` modifiers and lifetime-dependence work. Swift is moving toward Rust-like ownership as opt-in.
- **[BK]** Hylo (formerly Val):
  - A research language of "mutable value semantics": no first-class references, and parameter conventions `let`/`inout`/`sink`/`set`.
  - Claims Rust-level safety with simpler mental model; still pre-1.0 and research.
- **[BK]** Mutation strategies:
  - Koka and Lean 4 use Perceus/reference counting with destructive update when the refcount is 1, so pure code updates in place.
  - Roc does the same with uniqueness inference.
  - Clojure and Scala use persistent data structures (HAMTs) as the alternative.
- Inference: a plausible "ideal" combination is:
  - immutable bindings by default;
  - value semantics for aggregates (no implicit shared mutable aliasing);
  - explicit `inout`/borrow parameter modes instead of first-class references in most code;
  - opt-in ownership/linearity for resources;
  - RC with reuse analysis, or ownership, instead of a tracing GC where predictability matters.

  This makes refinement/verification and effect/capability tracking easier (sections 2 and 3).

### Gaps
- No empirical study fetched comparing defect rates or productivity for immutable-by-default vs mutable-by-default.
- Hylo, Swift ownership and Roc 2026 status were not re-verified this session.
