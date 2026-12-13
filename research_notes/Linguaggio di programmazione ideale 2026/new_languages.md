# The landscape of newer programming languages (late 2026) and what each one teaches

Research date: 2026-12-13. About 25 searches and fetches. Primary sources (official release notes, project blogs, Wikipedia infoboxes that cite them) are preferred. Where only secondary or low-authority sources exist, or sources disagree, the note says so. Items marked **[unverified background]** come from the researcher's prior knowledge and were NOT confirmed in this session. They appear only in Gaps or Inferences, never as cited findings.

---

## Q1. Low-level and systems languages: Zig, Odin, Jai, C3, Hare, Carbon. Status in 2026 and design ideas

### Takeaway
Zig is the flagship "better C" language. It is still pre-1.0 in late 2026 (0.16 in April, a 0.17.x line by November), and in 2026 it shipped its biggest redesign yet: I/O became an interface passed as a parameter, which gives async without "function coloring". In the same year it lost its most famous user: Bun, after Anthropic acquired it, rewrote itself in Rust. Carbon is still experimental, with 0.1 no earlier than about late 2026. Jai is still a closed beta. Hare and C3 stay small and pre-1.0.

### Cited Findings

**Zig**
- **Status:** Zig 0.16.0 shipped on April 14, 2026. The release notes cover "8 months of work", with changes from 244 contributors across 1183 commits — [Zig 0.16.0 release notes](https://ziglang.org/download/0.16.0/release-notes.html); [search summary / Wikipedia](https://en.wikipedia.org/wiki/Zig_(programming_language)).
- **Status:** The Wikipedia infobox lists 0.17.1 as the latest version, dated 17 November 2026, with a confusing "(Beta)" label — [Wikipedia: Zig](https://en.wikipedia.org/wiki/Zig_(programming_language)). *Uncertain whether 0.17 is a tagged stable release or still a beta.*
- **1.0:** No 1.0 date exists. The release notes ask donors to help "accelerate the project along the Roadmap to 1.0". They also say Tier-1 targets with zero disabled tests "will become a requirement for post-1.0.0 Zig releases" — [Zig 0.16.0 release notes](https://ziglang.org/download/0.16.0/release-notes.html).
- **1.0 attitude:** The Register headline on the creator's stance: "Zig creator seeks 'uncompromising perfection' before blessing 1.0" (cited in [Wikipedia](https://en.wikipedia.org/wiki/Zig_(programming_language))).
- **1.0 speculation:** A Ziggit thread asking whether the Bun episode would speed up 1.0 got only speculation in reply — [search summary of Ziggit thread](https://ziggit.dev/t/rewriting-bun-in-rust/16592).
- **New Io (2026 headline):** "Starting with Zig 0.16.0, all input and output functionality requires being passed an `Io` instance." Implementations: `Io.Threaded` (the stable default), `Io.Evented` (experimental), `Io.Uring`, `Io.Kqueue`, `Io.Dispatch`, and `Io.failing`. The file system, networking and process APIs were all migrated — [Zig 0.16.0 release notes](https://ziglang.org/download/0.16.0/release-notes.html).
- **Async model:** `io.async` returns a `Future(T)`. `io.concurrent` means the operation *must* run concurrently for correctness, and it can fail with `error.ConcurrencyUnavailable`. `Group`/`Batch` handle many tasks, and cancelation runs throughout — [Zig 0.16.0 release notes](https://ziglang.org/download/0.16.0/release-notes.html).
- **History:** The old `async`/`await` keywords were removed during the 0.15 cycle. The new design is described as avoiding colored functions by mirroring the `Allocator` pattern: the capability is passed as a parameter — [Machine Herald](https://machineherald.io/article/2026-03/10-zig-016-nears-release-with-a-reinvented-async-io-that-sidesteps-function-coloring/); [bokvi blog](https://blog.bokvi.com/blog/zig-in-2026/) (secondary).
- **Breaking changes:** `std.Thread.Pool` was removed in favor of the Io primitives, and existing code does not compile on 0.16 without changes — [byteiota](https://byteiota.com/zig-0-16-0-juicy-main-i-o-interfaces-what-breaks/) (secondary).
- **Third-party Io:** An outside implementation ("zio") already plugs into the std Io API — [lalinsky.com](https://lalinsky.com/2026/05/11/async-io-in-zig-016-today.html).
- **Build system (0.16):** Local package overrides, project-local package fetching, unit test timeouts, and C translation moving from `@cImport` to `b.addTranslateC` — [Zig 0.16.0 release notes](https://ziglang.org/download/0.16.0/release-notes.html).
- **comptime:** "Zig can evaluate sections of code at compile time instead of runtime using the comptime keyword." This gives macro-like power without a preprocessor. Types are first-class values at compile time, and generics are built on that — [Wikipedia: Zig](https://en.wikipedia.org/wiki/Zig_(programming_language)).
- **Backends:** A self-hosted backend is available with `-fno-llvm`. LLVM stays the default except for SPIR-V and debug-mode x86-64. Zig bootstraps from a prebuilt WebAssembly binary — [Wikipedia: Zig](https://en.wikipedia.org/wiki/Zig_(programming_language)).
- **Incremental compilation (real-world report):** Roc reports about 35 ms rebuilds with `zig build --watch -fincremental` on a large codebase. But stable 0.16.0 has a bug that breaks `-fincremental` for their code (the fix needs nightly 0.17), and `-fincremental` works only on x86-64 — [Feldman, "How our Rust-to-Zig rewrite is going"](https://rtfeldman.com/rust-to-zig).
- **Funding:** The non-profit Zig Software Foundation funds development. Mitchell Hashimoto (Ghostty author) donated another $400,000 in 2026 — [Wikipedia: Zig](https://en.wikipedia.org/wiki/Zig_(programming_language)).
- **Notable users:** TigerBeetle (financial transaction database), Ghostty (GPU terminal emulator) and Roc's new compiler — [Wikipedia](https://en.wikipedia.org/wiki/Zig_(programming_language)); [rtfeldman.com](https://rtfeldman.com/rust-to-zig).
- **Bun left Zig:**
  - Bun was acquired by Anthropic in December 2025 — [Bun blog, "Rewriting Bun in Rust" (Jul 8, 2026)](https://bun.com/blog/bun-in-rust).
  - Bun was written in Zig "until v1.3.14" and was rewritten in Rust from v1.4.0 (released August 2026) — [Wikipedia: Zig](https://en.wikipedia.org/wiki/Zig_(programming_language)); [InfoQ](https://www.infoq.com/news/2026/09/bun-ai-rewrite-zig-rust-4-months/).
  - The port was an automated, all-at-once translation using a pre-release Claude model. It took about 4 months instead of an estimated year, and was validated against Bun's large TypeScript test suite — [InfoQ](https://www.infoq.com/news/2026/09/bun-ai-rewrite-zig-rust-4-months/); [Simon Willison](https://simonwillison.net/2026/Jul/8/rewriting-bun-in-rust/).
  - Bun reported that the Rust version fixed some memory leaks and was 3–8 MB smaller — [InfoQ](https://www.infoq.com/news/2026/09/bun-ai-rewrite-zig-rust-4-months/).
- **Kelley's response:** Andrew Kelley wrote a critical response ("My Thoughts on the Bun Rust Rewrite", Jul 9, 2026). He argued that the binary-size wins had nothing to do with the language change. HN disputed one of his claims about fuzzing, and the post's conclusion was later revised — [andrewkelley.me](https://andrewkelley.me/post/my-thoughts-bun-rust-rewrite.html); [search summary of HN/Ziggit](https://ziggit.dev/t/my-thoughts-on-the-bun-rust-rewrite-andrew-kelley/16599).
- **Roc's view of Zig:**
  - Strengths: build tooling, cross-compilation, packed structs, error handling, and an ecosystem built around passing allocators.
  - Pain points: no backward compatibility, no private fields, manual test cleanup. Rust's stable release process was "easier to live with" — [rtfeldman.com](https://rtfeldman.com/rust-to-zig).
- **Survey:** Zig had 64% admiration in the SO 2025 survey (secondary report) — [byteiota](https://byteiota.com/gleam-hits-70-developer-admiration-stack-overflow-survey/).

**Carbon (Google's experimental C++ successor)**
- **Roadmap:** The 2025 roadmap proposal (PR #4880) added "a concrete design for memory safe Carbon to the 0.1 milestone", with work running in parallel to the toolchain. It also said this made shipping 0.1 in 2025 impossible — [Carbon proposal p4880](https://docs.carbon-lang.dev/proposals/p004880-safety-milestones-and-a-2025-roadmap.html).
- **Migration and safety strategy:** First, "highly automated, minimal supervision migration from C++ to a dialect of Carbon designed for C++ interop and migration". Then incremental refactoring toward memory-safe designs — [docs.carbon-lang.dev](https://docs.carbon-lang.dev/).
- **Dates:** 0.1 is targeted for late 2026 at the earliest, and 1.0 is not expected before 2028. Both come from secondary sources, some apparently AI-generated — [programming-helper](https://www.programming-helper.com/tech/carbon-programming-language-2026-google-experimental-cpp-successor); [codearchaeology](https://codearchaeology.dev/languages/carbon/).
- **Distance from production:** A December 2026 article says Carbon is "years away from serious production use" — [Java Code Geeks](https://www.javacodegeeks.com/2026/12/cs-slow-motion-safety-retrofit-profiles-lifetimes-carbon-and-cpp2.html).

**Jai (Jonathan Blow / Thekla)**
- **Beta status:** As of 24 February 2026 the compiler was still a closed, invite-only beta — [Wikipedia: Jai (via search summary)](https://en.wikipedia.org/wiki/Jai_(programming_language)). The fetched article body itself only says "As of August 2023, the Jai compiler is in a beta release".
- **History:** Design started in 2014, and full-time work began in 2016 alongside a game engine and the game *Order of the Sinking Star*. In July 2024 Blow said Thekla could not afford to pay anyone to work on the compiler after *Braid: Anniversary Edition* sold poorly — [Wikipedia: Jai](https://en.wikipedia.org/wiki/Jai_(programming_language)).

**Odin**
- **Release scheme:** Releases are monthly dev snapshots. The latest found is dev-2026-02 (February 4, 2026), with no 1.0 — [Wikipedia: Odin](https://en.wikipedia.org/wiki/Odin_(programming_language)). *Probably stale: later monthly tags almost certainly exist.*

**Hare**
- **Status:** Hare 0.26.0 was released February 13, 2026 and is still pre-1.0. It is positioned as a small, stable language for the C niche — [Hare blog](https://harelang.org/blog/2026-02-13-hare-0.26.0-released); [pbxscience](https://pbxscience.com/hare-a-small-stable-systems-language-aimed-at-the-c-niche/).

**C3**
- **Status:** The 2026 blog archive lists C3 0.8.6, "Let's grab those libraries", with revamped library fetching and full-source library packaging. Still pre-1.0 — [c3-lang.org blog 2026](https://c3-lang.org/blog/archive/2026/).

### Inferences
- **Capabilities as parameters:** Zig's Io-as-a-parameter design is the most important 2026 systems-language idea for a new language. Effects (I/O, allocation) become explicit capabilities passed as values. Callers can then choose the execution model (threads, io_uring, GCD, test doubles), and async code is not "colored". It is a lightweight, non-type-system version of what effect systems (Koka) do.
- **Stability and transition cost:** Zig's repeated breaking changes are a real adoption cost (see Roc's complaint and Bun's departure). The Bun case also shows that LLM-assisted translation is now a big factor. When a team can port a large codebase to another language in months, ecosystem lock-in protects a language less than it used to, and safety guarantees and stability count for more.
- **Patronage and its limits:** Single-patron or very small teams (Jai, Odin, Hare, C3) produce coherent designs but slow, uncertain public availability. Zig shows that a non-profit plus a few wealthy users (Hashimoto) can sustain a language without a single corporate owner.

### Gaps
- No official Zig incremental-compilation status page was read; the 0.16 release-notes section was truncated in the fetch.
- Unclear whether 0.17 is stable.
- No official Carbon 2026 roadmap update was found. The "late 2026" 0.1 date is unconfirmed.
- Jai: no 2026 primary source on beta size or public release plans.
- Odin: no 2026 primary source. Its notable user JangaFX (EmberGen) and its design ("joy of programming", implicit `context` allocator, SOA types, no package manager by philosophy) are **[unverified background]**.
- Jai's design ideas (arbitrary compile-time execution, build scripts written in the language, SOA, implicit context) are **[unverified background]**.

---

## Q2. Memory-model innovators: Hylo, Vale, Austral, Pony, Inko, plus Rust 2024

### Takeaway
Several research-grade languages are trying alternatives to Rust's borrow checker:
- Hylo: mutable value semantics
- Vale: generational references
- Austral: linear types
- Pony and Inko: ownership with actors

All remain niche or experimental in 2026, and evidence of their progress is thin. Rust stays the incumbent. Its 2024 edition shipped in February 2025, and its 2026 goals focus on soundness, a new borrow checker (Polonius) and ergonomics.

### Cited Findings
- **Hylo (formerly Val):** Dave Abrahams and others put "mutable value semantics at the core of its philosophy" — [TT Lab blog](https://ttlab.hopto.org/blog/culture/2026-05-16-niche-emerging-languages-2026-crystal-nim-v-carbon-mojo-pony-hare-roc-hylo-vale-koka-tcl-9-fortran-2023-deep-dive) (low-authority).
- **Hylo activity:** The GitHub org shows hylo-language-server and a "hylo-new" repo updated in October 2026, which hints at a compiler restart. No releases were found — [github.com/hylo-lang](https://github.com/hylo-lang).
- **Inko:** Latest release is 0.21.1 (July 2026), with Argon2/BLAKE2b and performance work. The project describes itself as "a language for building concurrent software with confidence", with single ownership and lightweight processes. It is developed on Codeberg — [Inko news](https://inko-lang.org/news/); [Inko changelog](https://github.com/inko-lang/inko/blob/main/CHANGELOG.md); [Codeberg](https://codeberg.org/inko-lang/inko).
- **Rust 2024 edition:**
  - Rust 1.85.0 (20 Feb 2025) stabilized the 2024 edition and async closures (`async || {}`, RFC 3668) — [Rust blog: 1.85.0](https://blog.rust-lang.org/2025/02/20/Rust-1.85.0/).
  - Editions are "a mechanism for opt-in changes that may otherwise pose a backwards compatibility risk", and `cargo fix` migrations are conservative conversions — [Rust blog](https://blog.rust-lang.org/2025/02/20/Rust-1.85.0/).
- **Rust 2026 project goals:**
  - Flagships include cargo-script stabilization, a Polonius alpha borrow checker and ergonomic ref-counting.
  - "Project Zero" aims to fix every known type-system soundness bug, so that `unsafe` is the only way to cause UB. It depends on stabilizing the next-generation trait solver in 2026 — [RFC 3935 Project Goals 2026](https://rust-lang.github.io/rfcs/3935-Project-Goals-2026.html); [Project Zero](https://goals.rust-lang.org/2026/roadmap-project-zero.html); [goals highlights](https://goals.rust-lang.org/2026/highlights.html).
- **Rust admiration:** 72% in SO 2025 (secondary) — [byteiota](https://byteiota.com/gleam-hits-70-developer-admiration-stack-overflow-survey/). One secondary source reports 67.4% for 2026, still the highest — [wpnews](https://wpnews.pro/news/stack-overflow-2026-developer-survey) (unverified against the official survey).
- **Roc's data on borrow checking:** 21 of 2,596 Rust-era bug reports were memory corruption, versus 10 of 431 Zig-era reports. The Zig-era ones were mostly miscompilations; only 2 were in the compiler itself. The author concludes that the borrow checker or ReleaseSafe "would have made little practical difference" for that project — [rtfeldman.com](https://rtfeldman.com/rust-to-zig).

### Inferences
- **Design space:** A new language that wants memory safety without Rust's learning curve has candidate models to borrow from:
  - Hylo: mutable value semantics, with `inout` parameters instead of first-class references
  - Vale: generational references, checked at runtime and elided statically
  - Pony: reference capabilities
  - Austral or Rust: linear/affine types
  - Swift: `~Copyable` plus ARC
- **Unproven at scale:** None of the alternatives has been proven at scale. Rust's model has won by default despite its ergonomic costs.
- **Rust's 2026 priorities:** The goals (soundness, Polonius, ergonomic RC) suggest the friction points of the borrow checker model are still unsolved, even after ten years.
- **Indices over pointers:** Arena- and index-based designs, common in compilers, sidestep borrow checking but lose its guarantees (Roc's lesson). A language could make arenas and handles first-class and checked.

### Gaps
- No 2026 primary source on Vale (generational references, regions). Vale development seemed to have slowed by 2024 **[unverified background]**.
- No 2026 sources on Austral, which is linear types with a deliberately small, "fits in your head" spec by Fernando Borretti **[unverified background]**.
- No 2026 sources on Pony. Its known traits: actors, reference capabilities (iso/val/ref/box/trn/tag), no data races, a small community after Wallaroo pivoted away **[unverified background]**.
- No source on whether a Rust 2027 edition is planned (editions are roughly every 3 years).

---

## Q3. Functional and effect-oriented newcomers: Gleam, Roc, Koka, Unison, Lean 4

### Takeaway
Gleam is the clearest adoption success among small new languages:
- simple, typed, on the BEAM
- 1.x since 2024, with frequent releases
- second-most-admired language in SO 2025

Unison shipped 1.0 (Nov 2025) on its content-addressed code idea. Roc finally shipped 0.1.0 (Nov 30, 2026) after an eight-year effort that included a full compiler rewrite from Rust to Zig. Koka remains the research reference for effect handlers. Lean 4 is maturing toward stability in 2026 under the Lean FRO.

### Cited Findings

**Gleam**
- **Releases:** v1.14.0 shipped December 25, 2025. The latest line is 1.18 (1.18.0 on July 29, per InfoWorld; latest patch 1.18.1). Minor releases usually come every 1–3 months, and v1.18+ supports Erlang/OTP 28 and 29 — [endoflife.ai](https://endoflife.ai/gleam/1.14); [gleam.run holidays 2025](https://gleam.run/news/the-happy-holidays-2025-release); [Gleam compatibility](https://gleam.run/documentation/compatibility-reference/); [InfoWorld](https://www.infoworld.com/article/4204592/gleam-update-shines-on-language-server.html).
- **Focus of releases:** Release themes are heavily tooling-centric: language server features such as auto-imports, global rename, find references and tolerant expressions, plus formalising external APIs — [gleam.run news](https://gleam.run/news/global-rename-and-find-references); [gleam.run](https://gleam.run/news/auto-imports-and-tolerant-expressions).
- **SO 2025 survey:** Gleam was #2 most admired at 70%, behind Rust at 72% and ahead of Elixir (66%) and Zig (64%) — [Louis Pilfold on X](https://x.com/louispilfold/status/1950264564031115708); [byteiota](https://byteiota.com/gleam-hits-70-developer-admiration-stack-overflow-survey/).
- **SO 2026 survey:** Conflicting reports. One secondary source gives Gleam 52.3% (Elixir 62.1%, Rust 67.4%) — [wpnews](https://wpnews.pro/news/stack-overflow-2026-developer-survey). Elixir Forum says Gleam is "not far behind" Elixir — [Elixir Forum](https://elixirforum.com/t/stack-overflow-developer-survey-2026/75867). *Unresolved; verify against the official survey.*

**Roc**
- **0.1.0 release:** Announced around Nov 30, 2026 after about 8 years. Deliberately not 1.0 and with no stability promise; 0.1.1 is expected in December 2026 — [lavx news](https://news.lavx.hu/article/roc-0-1-0-ships-after-eight-years-of-development); [productwatch](https://productwatch.io/stories/roc-0-1-0-eight-years-in-the-fast-friendly-functional-language-ships-its-first-numbered-release) (secondary; dates should be checked against roc-lang.org).
- **Why the rewrite:** The Rust compiler could not correctly implement lambda-set specialization (closure defunctionalization). The problem was architectural, spanning several phases. The team chose Zig because of:
  - Cargo build times
  - fine-grained allocators and struct-of-arrays layouts
  - reusable Zig code, such as an LLVM bitcode writer that avoids LLVM API churn
  - safety checks for unsafe-heavy code

  The rewrite took 487 days to reach feature parity — [rtfeldman.com](https://rtfeldman.com/rust-to-zig).
- **Build-time results:**
  - Cold builds: Rust 25.4 s vs Zig 32.1 s, so no cold-build win.
  - Incremental: Rust 1.97 3.4 s vs Zig 8.6 s without `-fincremental`, about 35 ms with it (blocked on Zig bugs) — [rtfeldman.com](https://rtfeldman.com/rust-to-zig).
- **Features:** Hot code loading, cross-compilation (static musl), zero-allocation string-interpolation patterns and zero-parse on-disk caching through pointer-free, index-based data. Platforms include a browser "echo" platform and WASM-4 games (31 KB binaries) — [rtfeldman.com](https://rtfeldman.com/rust-to-zig).

**Unison**
- **Releases:** 1.0 shipped November 25, 2025. It declared the language, distributed runtime and developer workflow stable. The 1.x line continued, with 1.3.0 around May 2026 adding P-256 ECDSA builtins — [InfoWorld](https://www.infoworld.com/article/4100673/futuristic-unison-functional-language-debuts.html); [GitHub releases](https://github.com/unisonweb/unison/releases); [HN thread](https://news.ycombinator.com/item?id=46049722); [codearchaeology](https://codearchaeology.dev/languages/unison/).

**Koka**
- **Releases:** Koka is a strongly typed functional language with effect types and handlers. The latest release in koka-lang/koka appears to be v3.2.9 (2026-09-17); a mirror shows v3.2.3 (2026-03-17) — [github.com/koka-lang/koka](https://github.com/koka-lang/koka).

**Lean 4**
- **FRO roadmaps:** The Lean FRO moved from yearly to six-month roadmaps. The Year 3 roadmap (Aug 2025–Jul 2026) aimed to finish essential std modules (containers, networking, async I/O), finalize the API, ship a new compiler backend with smaller binaries, and extend do-notation for verification conditions and async/await — [Lean FRO Year 3 roadmap](https://lean-lang.org/fro/roadmap/y3/); [Lean FRO roadmap](https://lean-lang.org/fro/roadmap/).
- **Stability turn:** 2026 is described as the last year with significant language and stdlib changes; after that, "stability-first". Std is meant to be a stable foundation by July 2026 — [de Moura, State of Lean 2026](https://leodemoura.github.io/files/LeanTogether2026.pdf); [FLoC'26 talk](https://leodemoura.github.io/static/floc26/).
- **Year 4 Part 1 (Sep 2026–Feb 2027):** Reportedly focuses on Workbench/Verso UX, independent checking, scalability and software verification. This is from search snippets only; the primary page was not read — [lean-lang.org/fro/roadmap](https://lean-lang.org/fro/roadmap/).

### Inferences
- **Gleam's recipe:**
  - a deliberately small language (no macros, no typeclasses)
  - a host VM with a mature ecosystem and interop (BEAM, plus JS as a target)
  - first-class, batteries-included tooling in one binary
  - a friendly, highly visible community
  
  The tooling-heavy release notes show investment in developer experience over language features.
- **Content-addressed code (Unison):** Code is identified by a hash of its syntax tree. This gives no builds, no dependency conflicts, cached tests, and easy distributed code shipping. The cost is a non-file-based workflow that clashes with git and editors.
- **Roc's platforms/apps split:** Platforms are written in a host language and own all I/O and effects; apps are pure Roc. It is a capability/sandbox model at the package level, a cousin of Zig's Io parameter.
- **Roc's timeline as a warning:** Eight years to 0.1, with a full rewrite, shows the risk of perfectionism and of changing the implementation language.
- **Verification in a general-purpose language:** Lean 4 shows a language can be both a proof assistant and an efficient compiled general-purpose language (Lean is written in Lean). A "perfect" language might integrate lightweight verification: specs, VC generation in do-notation.

### Gaps
- No Gleam primary data on production users or package counts.
- No Roc official announcement was read; the 0.1.0 date rests on secondary sources.
- Roc's platform/app design details are **[unverified background]** beyond the brief mentions above.
- No adoption figures for Unison (e.g. Unison Cloud customers).
- Koka design specifics (row-polymorphic effect types, Perceus reference counting with reuse, FBIP) are **[unverified background]**.
- No source on Lean's adoption as a general-purpose (non-proof) language.

---

## Q4. AI/performance-driven newcomers: Mojo, Bend/HVM, MoonBit

### Takeaway
Mojo reached 1.0 (Aug 11, 2026) and open-sourced its compiler under Apache 2.0 (Aug 18, 2026). It also formally dropped the "Python superset" promise, so it is now a Python-like, MLIR-based systems language for heterogeneous hardware. MoonBit (a release candidate in Nov 2026, with 1.0 planned for Feb 18, 2027) markets itself explicitly as a language for AI agents, targeting Wasm, JS and native. Bend/HVM2 remains a niche experiment in automatic parallelism.

### Cited Findings
- **Mojo releases:**
  - Mojo 1.0.0 beta 1 and mojolang.org launched 7 May 2026.
  - "On 11 August 2026, Modular released Mojo 1.0.0", and "one week later on 18 August 2026, Modular open-sourced the Mojo compiler under the Apache 2.0 license" (with LLVM exceptions).
  - Latest stable is 1.2.0 (22 Oct 2026) — [Wikipedia: Mojo](https://en.wikipedia.org/wiki/Mojo_(programming_language)).
- **Mojo and Python:** The superset goal "has been either abandoned or postponed indefinitely as of March 2026". Mojo is not source-compatible with Python 3. It can import Python modules through CPython — [Wikipedia: Mojo](https://en.wikipedia.org/wiki/Mojo_(programming_language)). The roadmap says Mojo "may or may not evolve into a full superset of Python" — [mindpattern](https://mindpattern.ai/s/2026-08-20-mojo-went-apache-2-and-formally-abandoned-the-python-superset-goal) (secondary).
- **Mojo contributions:** Outside compiler contributions are not yet accepted; that path is expected by end of 2026 — [aitoolhunt](https://aitoolhunt.co/blog/mojo-open-source-ai-developers-2026); [pyramidledger](https://pyramidledger.com/blog/mojo-goes-fully-open-source-the-supply-chain-angle-for-ai-infra-teams) (secondary).
- **Mojo design:**
  - Built on MLIR rather than directly on LLVM, so it can target GPUs, TPUs and ASICs.
  - Rust-influenced borrow checker: arguments are immutable references by default, can be declared mutable, or can take ownership, with transfer via `^`.
  - Structs and traits (e.g. `Copyable`), SIMD, and GPU programming as a stdlib package.
  - `fn` was deprecated in 2026 in favor of `def` — [Wikipedia: Mojo](https://en.wikipedia.org/wiki/Mojo_(programming_language)).
- **Mojo GPU performance:** A 2025 Oak Ridge study found Mojo GPU kernels broadly competitive with CUDA/HIP for memory-bound workloads, with gaps on atomics and some AMD workloads — [Wikipedia: Mojo](https://en.wikipedia.org/wiki/Mojo_(programming_language)).
- **Qualcomm–Modular deal:** Reported by secondary sources, with a price of $3.9B vs about $4B and differing close dates. Wikipedia does not mention it — [Scaler](https://www.scaler.com/topics/mojo-programming-language/); [betterstack](https://betterstack.com/community/guides/ai/mojo/). *Unverified; treat with caution.*
- **MoonBit timeline:** An early roadmap said 1.0 in H1 2026. The 1.0 release candidate came out on Nov 26, 2026, with the compiler declared stable (bug fixes only). Official 1.0 and the stable core library are planned for February 18, 2027 — [MoonBit roadmap](https://www.moonbitlang.com/blog/roadmap); [MoonBit 1.0 RC (Chinese blog)](https://www.moonbitlang.cn/blog/moonbit-1-0-rc/).
- **MoonBit positioning:** Described as a general-purpose language for AI agents with JS, Wasm and native backends — [Matrix News](https://web.matrixnews.in/news/noyupufykgt3m/idea-unveils-moonbit-1-0-a-language-aimed-at-ai-agents); [dev.to](https://dev.to/mizchi/moonbit-a-modern-language-for-webassemblyjsnative-4p71).
- **Bend/HVM2:** Bend is "a massively parallel, high-level programming language" compiling to the HVM2 runtime (interaction combinators), from HigherOrderCO. A FreeBSD port shows version 0.2.38 — [GitHub HigherOrderCO/Bend](https://github.com/higherorderco/bend); [FreshPorts](https://www.freshports.org/lang/bend/).

### Inferences
- **"Superset of X" is a trap:** Mojo's retreat shows how hard it is to promise full compatibility with a dynamic language while adding static semantics. Interop through the host runtime (import Python modules) proved more feasible than source compatibility. A new language should promise interop, not superset compatibility.
- **MLIR as foundation:** MLIR-based compilers are the 2026 answer to heterogeneous hardware. A "perfect" language aimed at performance should consider MLIR (or a similar multi-level IR) rather than LLVM alone.
- **Designing for AI agents:** MoonBit and the Bun rewrite suggest that language design now has to think about LLM authors and readers. That means fast whole-program feedback, precise diagnostics and predictable syntax. One project explicitly markets itself on this.
- **Open source as a condition of adoption:** Mojo's closed compiler was a long-running criticism until August 2026. Being open source is effectively a prerequisite.

### Gaps
- No primary Modular blog post was read.
- No data on Mojo's adoption beyond Modular's own MAX stack.
- No 2026 status for Bend/HVM (activity level, HVM3, company pivot) was confirmed.
- MoonBit's design details (Rust-like syntax, GC, very fast Wasm output, integrated AI tooling) are partly **[unverified background]**.

---

## Q5. Mainstream languages evolving: Swift 6, Kotlin 2, Go, Rust

### Takeaway
The incumbents are absorbing the newcomers' ideas:
- Swift: official Android support (6.3, Mar 2026), embedded Swift and C interop
- Kotlin: K2 is now the only frontend, multiplatform with Compose for iOS stable, and Swift export
- Go: generics and range-over-func iterators, plus a new GC and `go fix` modernizers in 1.26
- Rust: 2024 edition, async closures, and 2026 goals on soundness and ergonomics

### Cited Findings
- **Swift 6.3 (Mar 24, 2026):**
  - "first official release of the Swift SDK for Android". It integrates with Kotlin/Java through swift-java and Swift Java JNI Core.
  - Embedded Swift gained better C interop, debugging and "steps toward a complete linkage model".
  - A new `@c` attribute exposes Swift functions and enums to C, and `@implementation` lets Swift implement C header declarations.
  - Module name selectors disambiguate identically named APIs.
  - A Swift Build preview is integrated into SwiftPM — [Swift.org: Swift 6.3 released](https://www.swift.org/blog/swift-6.3-released/).
- **Swift on Android in practice:** Swift compiles to a native .so per ABI inside an APK, and the UI typically stays in Kotlin/Compose — [byteiota](https://byteiota.com/swift-6-3-android-sdk-developer-guide/); [dev.to](https://dev.to/klukyanov/swift-on-android-part-1-what-the-official-sdk-does-and-how-it-differs-from-kmp-574b).
- **Swift 6.4:** Reportedly released Sep 15, 2026 (single secondary source, unverified) — [cognativ](https://www.cognativ.com/blog/swift-sdk-for-android/).
- **Kotlin 2.4.0:** Promotes context parameters, explicit backing fields and annotation use-site targets to Stable — [Kotlin docs: What's new in 2.4](https://kotlinlang.org/docs/whatsnew24.html); [JetBrains blog](https://blog.jetbrains.com/kotlin/2026/06/kotlin-2-4-0-released/).
- **Kotlin 2.4.20:** Released Sep 7, 2026 — [Kotlin docs](https://kotlinlang.org/docs/whatsnew2420.html).
- **K1 removal and Swift export:** K1 is reportedly removed in 2.4 (`-language-version 1.9` no longer possible), and Swift export moves to Alpha — [byteiota](https://byteiota.com/kotlin-2-4-swift-export-alpha-k1-compiler-removed/) (secondary).
- **K2 history:** K2 became the default in Kotlin 2.0 (May 2024) with about 2x compile speed — [JetBrains blog](https://blog.jetbrains.com/kotlin/2024/05/celebrating-kotlin-2-0-fast-smart-and-multiplatform/); [@IT](https://atmarkit.itmedia.co.jp/ait/spv/2405/28/news063.html).
- **Compose Multiplatform for iOS:** Stable since 1.8.0 (May 2025) — [JetBrains blog](https://blog.jetbrains.com/kotlin/2025/05/compose-multiplatform-1-8-0-released).
- **Go 1.25 (Aug 12, 2025):** No language changes. The spec dropped "core types". Green Tea GC is experimental (10–40% lower GC overhead), plus container-aware GOMAXPROCS, testing/synctest, and experimental encoding/json/v2 — [Go blog: Go 1.25](https://go.dev/blog/go1.25); [Go 1.25 release notes](https://tip.golang.org/doc/go1.25).
- **Go 1.26 (Feb 10, 2026):**
  - Green Tea GC is now the default, and cgo overhead is about 30% lower.
  - `new(expr)` is allowed.
  - Generic types can refer to themselves in their own type-parameter list.
  - Over 20 `go fix` analyzers modernize code.
  - Post-quantum hybrid TLS key exchange is on by default — [Phoronix](https://www.phoronix.com/news/Go-1.26-Released); [antonz Go 1.26 tour](https://antonz.org/go-1-26/).
- **Rust:** see Q2 (1.85/2024 edition, async closures, 2026 goals) — [Rust blog](https://blog.rust-lang.org/2025/02/20/Rust-1.85.0/); [RFC 3935](https://rust-lang.github.io/rfcs/3935-Project-Goals-2026.html).

### Inferences
- **The cross-platform gap is narrowing:** Swift is going to Android and embedded, and Kotlin to iOS and native. A new language must offer more than "runs everywhere".
- **Automated migration tooling is becoming standard:** Go's `go fix` modernizers, Rust editions with `cargo fix`, and Carbon's automated C++ migration. A new language should design in automated, versioned migration from day one (editions plus codemods).
- **Go keeps a small spec while evolving:** generics took a decade, iterators came cautiously. That stability is a large part of its adoption.

### Gaps
- No citation was fetched for Go 1.18 generics (March 2022) or Go 1.23 range-over-func iterators and the `iter` package (August 2024). Both are well known **[unverified background]**.
- No Go 1.27 feature list was found.
- Swift 6.2's "approachable concurrency" and default MainActor isolation, plus Swift's ownership features (`~Copyable`, `Span`, `InlineArray`), were not covered by the fetched 6.3 post **[unverified background]**.

---

## Q6. Other notable languages: Nim 2, Crystal, Elm, V, Jakt, Rhombus

### Takeaway
These languages are steady but niche:
- Nim: 2.2.x patches, with reports of 2.4 and a 3.0/"Nimony" rewrite
- Crystal: 1.20.x in 2026
- Elm: surprisingly shipped 0.19.3 in October 2026 after years of stagnation, with talk of 1.0

No evidence was found that any of them broke out in 2026.

### Cited Findings
- **Nim:**
  - The blog lists 2.2.8 (Feb 23, 2026) and 2.2.14 ("seventh patch release" of the 2.2 stable line) — [Nim blog 2.2.8](https://nim-lang.org/blog/2026/02/23/nim-228.html); [Nim blog](https://nim-lang.org/blog.html).
  - Wikipedia's infobox lists stable 2.4.2 (13 Nov 2026) — [Wikipedia: Nim](https://en.wikipedia.org/wiki/Nim_(programming_language)). *Conflicting; unverified.*
  - A 3.0 ("Nimony") compiler rewrite is described as upcoming — [asopi.tech](https://asopi.tech/en/blog/20260703_1/).
- **Crystal:** Stable 1.20.2 (15 May 2026) per Wikipedia (may be stale) — [Wikipedia: Crystal](https://en.wikipedia.org/wiki/Crystal_(programming_language)).
- **Elm:** The Discourse index shows "Elm 0.19.3 is out for real now" (Oct 5, 2026) after a pre-release, and Lamdera 1.5.0 bundles it — [discourse.elm-lang.org](https://discourse.elm-lang.org/). A 2026 HN item mentions a push toward Elm 1.0 — [hn.svelte.dev](https://hn.svelte.dev/item/48803364); [developersdigest](https://www.developersdigest.tech/blog/elm-1-0-roadmap-faster-builds).
- **Elm community history:** The community split during 0.18 to 0.19, which removed native/kernel code for third parties, and Elm was widely seen as stalled — [dev.to "Elm 0.19 broke us"](https://dev.to/kspeakman/elm-019-broke-us--khn); [Elm Discourse thread "prove that Elm is not dead"](https://discourse.elm-lang.org/t/request-elm-0-19-2-any-update-to-help-adoption-to-prove-that-elm-is-not-dead/8843/30); [derw substack](https://derw.substack.com/p/whatever-happened-to-elm-anyway).

### Inferences
- **Recurring pattern:** Elm and Nim both show a recurring pattern: a single benevolent dictator, slow or opaque releases, and a rewrite cycle (Nim 3/Nimony) rather than incremental delivery.

### Gaps
- V (vlang): no 2026 source found. Long-standing controversy over overpromised features (autofree memory management, compile speeds) versus delivered reality **[unverified background]**.
- Jakt (SerenityOS's memory-safe language transpiling to C++): no 2026 source. Ladybird browser chose Swift over Jakt in 2024 **[unverified background]**.
- Rhombus (Racket's new non-s-expression surface language, 1.0 around 2025?): no source found.
- Crystal and Nim adoption metrics: none found.

---

## Q7. Why new languages fail to gain adoption (D, Nim, Crystal, Elm, Dart), and counter-examples

### Takeaway
The evidence, mostly community discussion rather than formal research, points to a vicious circle: a small ecosystem leads to few users, which leads to a small ecosystem. Several things break the circle:
- a killer niche (Rust: safety; Go: cloud services; Dart: only via Flutter; Gleam: typed BEAM)
- seamless interop with an existing ecosystem
- excellent tooling
- sustained funding

Breaking changes and opaque governance (Elm 0.19, Zig's churn, D's two-stdlib split) actively drive users away. Corporate backing helps but is not sufficient (Dart pre-Flutter).

### Cited Findings
- **The vicious circle:** "The lack of adoption means few resources and a small community which in turns means lack of adoption in a vicious circle" — [D forum](https://forum.dlang.org/thread/vjxckusvwtooxmnqywca@forum.dlang.org?page=8).
- **Corporate backing:** Without big-company funding for full-time polish, docs and libraries, "a new language is always lacking vs established alternatives" — [HN: Why did Nim not catch on like Rust did?](https://news.ycombinator.com/item?id=36475744).
- **Backing is not sufficient (Dart):** Despite Google's resources, Dart did not reach Go-level popularity. "Dart's fate is now Flutter's fate", and Go had already taken the backend, so Dart "had nowhere left to go until Flutter" — [HN: Why isn't Dart more popular?](https://news.ycombinator.com/item?id=33338709).
- **No killer niche (Nim):** "Nim isn't really known for anything other than being a good general-purpose language". A killer feature must be beneficial enough to overcome the missing ecosystem — [HN](https://news.ycombinator.com/item?id=36476762); [HN](https://news.ycombinator.com/item?id=33563511).
- **Too many targets (Nim):** Compiling to C, C++ and JS fragments learning materials and identity — [HN](https://news.ycombinator.com/item?id=36475744).
- **Switching cost:** Pragmatists need a story in which "the transition will be seamless and free" — [HN: The D Programming Language](https://news.ycombinator.com/item?id=38513347).
- **Naming and searchability:** The ambiguity of names like Elm and D hurts discoverability — [HN threads above](https://news.ycombinator.com/item?id=36475744).
- **Interest vs use (Elm):** In State of JS 2018, about 30% were interested in learning Elm but only 6% had used it — [i-programmer](https://www.i-programmer.info/news/98-languages/12710-programming-languages-to-choose-or-avoid.html).
- **Breaking changes and governance (Elm):** 0.19 "broke" production users by restricting native code, which led to a community split and a "not dead?" perception — [dev.to](https://dev.to/kspeakman/elm-019-broke-us--khn); [Elm Discourse](https://discourse.elm-lang.org/t/request-elm-0-19-2-any-update-to-help-adoption-to-prove-that-elm-is-not-dead/8843/30).
- **Stability matters (Zig/Roc):** "Zig's lack of backward compatibility" was a pain point, while Rust's stable release process was easier to live with — [rtfeldman.com](https://rtfeldman.com/rust-to-zig).
- **The "proof" user can leave (Bun):** Zig's most visible user left after a corporate acquisition, made feasible by AI-assisted translation validated by a language-independent test suite — [Bun blog](https://bun.com/blog/bun-in-rust); [InfoQ](https://www.infoq.com/news/2026/09/bun-ai-rewrite-zig-rust-4-months/).
- **Funding fragility (Jai):** Even a celebrated design stalls without funding; Thekla could not pay compiler staff in 2024 — [Wikipedia: Jai](https://en.wikipedia.org/wiki/Jai_(programming_language)).
- **Academic work:** UC Berkeley researchers (Meyerovich and Rabkin) have studied language adoption sociologically; the paper itself was not retrieved — referenced in [search results](https://www.infoq.com/Language-Design/news/66).

### Inferences
Lessons for a "perfect" new language, synthesized from Q1–Q7:
1. **Pick a killer niche first.** Expand later (Rust → safety, Gleam → typed BEAM, Mojo → AI kernels, Zig → C replacement with a cross-compiling toolchain).
2. **Interop beats purity.** Ride an existing ecosystem: BEAM (Gleam), C ABI and C compilation (Zig's `zig cc`), Python modules (Mojo), C++ (Carbon), JVM/Kotlin (Swift-Java). Promise interop, not supersets.
3. **Ship tooling as part of the language:** one binary covering formatter, LSP, package manager, build system, test runner and cross-compilation (Gleam, Zig, Go). The tooling-heavy release notes of the most admired newcomer are evidence.
4. **Stability contract early.** Use editions plus automated migrations (Rust editions/`cargo fix`, Go `go fix`). Pre-1.0 churn costs users (Zig, Elm), and very long pre-1.0 periods (Roc: 8 years; Zig: 10+ years) signal risk.
5. **Make effects and capabilities explicit and parameterized:** Zig's Io and Allocator parameters, Roc platforms, Koka effect handlers. This gives testability, sandboxing and colorless async.
6. **Memory safety is now table stakes for systems languages,** but the ergonomic model is still open: borrow checking vs mutable value semantics vs generational references vs RC plus uniqueness. Safety also guards against the "rewrite to Rust" pressure seen with Bun.
7. **Fast compile and incremental feedback** is a differentiator in its own right (Roc's 35 ms incremental target, Go's culture, Kotlin K2's 2x). It also matters for AI-agent coding loops.
8. **Design for LLM authors and readers** (MoonBit's positioning, the Bun port): regular syntax, precise errors, rich types as machine-checkable specs, and a strong test and conformance culture.
9. **Sustainable, transparent funding and governance:** a foundation (ZSF, Lean FRO), a corporate sponsor with a strategic stake (Kotlin/JetBrains, Swift/Apple, Go/Google), or a commercial product built on the language (Unison Cloud, Modular MAX). Single-person projects stall (Jai, Elm).
10. **Open source from the start.** Mojo's closed compiler was a persistent adoption objection until 2026.

### Gaps
- Most evidence on adoption failure is anecdotal (HN and forums). The Meyerovich & Rabkin empirical study (OOPSLA 2013, "Empirical analysis of programming language adoption") is **[unverified background]** and was not retrieved.
- No quantitative ecosystem comparisons (package counts, GitHub stars over time) were gathered for these languages in this session.
- D-specific history (GC vs no-GC split, Phobos/Tango stdlib split, closed backend until 2017) is **[unverified background]**.
- Crystal-specific failure analysis (slow compiles, Windows support only arriving late) is **[unverified background]**.
