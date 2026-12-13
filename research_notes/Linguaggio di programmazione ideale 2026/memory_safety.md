# Memory Safety and Memory Management Models (state of the art, late 2026)

Research date: 2026-12-13. Status labels used throughout:
- **[SHIPPED]**: available in a stable release.
- **[NIGHTLY/EXPERIMENTAL]**: implemented but not stable.
- **[PROPOSAL]**: a design document or committee paper only.
- **[RESEARCH]**: a research language or prototype, not production-ready.
- **[BACKGROUND]**: from the researcher's prior knowledge. The URL is canonical but was NOT re-fetched in this session, so verify it before quoting.

---

## 1. Rust's borrow checker: costs, recent improvements, pain points

### Takeaway
The borrow checker is still the main hurdle for beginners. Experienced users report that it mostly stops hurting, and the pain shifts to async. The big 2026 improvement is Polonius Alpha, a flow-sensitive borrow checker. It was enabled on nightly in August 2026 and targeted for stabilization by end of 2026. I could not confirm that it is stable yet. Full Polonius, the rest of the "Borrow Checker Within" agenda, and self-referential types remain future work.

### Cited Findings
**Survey and qualitative data on difficulty**
- The 2025 State of Rust Survey ran from 17 Nov to 17 Dec 2025 and drew 7,156 responses. Results were published on 2 Mar 2026, with a 59-page PDF. The search excerpts showed no headline borrow-checker percentage. — [Rust Blog: 2025 State of Rust Survey Results](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results)
- The Rust Vision Doc team ran about 70 interviews and collected about 5,500 survey responses. The survey responses were not analyzed in the post. On the borrow checker the post says it is "a hard topic that basically every beginner struggles with" and "'Rust experts' don't really complain about the borrow checker anymore". It also says the borrow checker "remains a difficult part of the Rust language", and that the team must be "careful when adjusting something as core as the borrow checker". An earlier version of the post was retracted and revised. — [Rust Blog: What we heard about Rust's challenges (20 Mar 2026)](https://blog.rust-lang.org/2026/03/20/rust-challenges)
- The same post says "async was consistently something that many people had issues with" and that beginners "basically completely ignore async while learning". On function coloring it says "we don't have good 'solutions' just quite yet". The planned fixes are async fn in traits, async drop and async versions of std traits. GUI developers named compile time as their biggest issue. — [Rust Blog, 20 Mar 2026](https://blog.rust-lang.org/2026/03/20/rust-challenges)
- A JetBrains State of Rust 2025 summary says the learning curve "doesn't feel vertical anymore" for experienced users. Heise headlined the survey as developers criticizing complexity. — [JetBrains blog](https://blog.jetbrains.com/rust/2026/02/11/state-of-rust-2025/); [heise](https://heise.de/-11205023)
- Caution: figures such as "2–4 weeks to grasp ownership" circulate on aggregator sites but could not be traced to the official survey. — [byteiota (aggregator, unreliable)](https://byteiota.com/rust-2025-survey-45-5-adoption-41-6-worry-complexity/)

**Polonius / borrow checker improvements**
- The 2026 Project Goal is to stabilize **Polonius Alpha**, which fixes NLL "problem case #3" (conditional return of a borrow) and lending-iterator patterns (rust-lang/rust#92985). Full Polonius, meaning full flow-sensitivity beyond the alpha, is explicitly future work. A companion goal models borrow checking in a-mir-formality and upstreams it into the Rust Reference. — [Rust Project Goals 2026: Polonius](https://rust-lang.github.io/rust-project-goals/2026/polonius.html); [Roadmap: The Borrow Checker Within](https://rust-lang.github.io/goals/2026/roadmap-borrow-checker-within.html)
- **[NIGHTLY/EXPERIMENTAL]** On 4 Aug 2026 Polonius Alpha was enabled by default on nightly, with `-Zpolonius=off` as the escape hatch. The canonical example it now accepts is `get_mut_or_default`, a conditional return of `&mut` from a map. The post says Alpha does "strictly equal or more work" than NLL. Among the top 10,000 crates there were "relatively few 'significant' regressions". Crates with many borrows regressed by up to 2–3x in borrow-check time. The goal is to stabilize "prior to the end of the year". Some code accepted by the old datalog Polonius is still rejected, e.g. a linked-list `conditional()` example. — [Rust Blog: Enabling Polonius Alpha on nightly](https://blog.rust-lang.org/2026/08/04/enabling-polonius-alpha-on-nightly)
- **[SHIPPED, older]** Non-lexical lifetimes (NLL) and two-phase borrows have been stable since Rust 2018 (NLL in Rust 1.31 for the 2018 edition, and for 2015 in 1.36). Two-phase borrows allow e.g. `vec.push(vec.len())`. — [BACKGROUND] [RFC 2025 two-phase borrows](https://rust-lang.github.io/rfcs/2025-nested-method-calls.html)

### Inferences
- Rust's cost is front-loaded, which fits the "novice pain / expert indifference" pattern. A new language that wants Rust-level guarantees should invest in (a) a flow-sensitive checker from day one (Polonius-like, not lexical or NLL-limited), (b) excellent diagnostics, and (c) less annotation burden. Annotation burden is the theme of the "Borrow Checker Within" roadmap: view types / partial borrows, place-based lifetimes.
- Rust's remaining structural pain points are self-referential structs (Pin), async + borrowing (futures capturing borrows, Send bounds, function coloring), and partial borrows across method boundaries. These are where a 2026 design can most clearly beat Rust.

### Gaps
- I could not confirm whether Polonius Alpha reached **stable** by December 2026. The latest primary source found is the August 2026 nightly announcement.
- I found no official quantitative survey number for "borrow checker is hard". The PDF report was not fetched.
- I found no 2026 primary source on self-referential struct solutions (e.g. `Move`/`Pin` ergonomics proposals). The Vision Doc post does not mention Pin.

---

## 2. Alternatives to Rust-style borrow checking

### Takeaway
The design space has converged on a few families:
- (a) **Static ownership + borrowing**: Rust, Swift ~Copyable/borrowing/consuming, Mojo origins, Carbon's plan.
- (b) **Mutable value semantics with second-class references**: Hylo.
- (c) **Ownership + cheap runtime checks**: Vale generational references.
- (d) **Optimized reference counting**: Perceus in Koka/Lean, Lobster, Swift ARC.
- (e) **Capabilities / linear types**: Pony, Austral.
- (f) **Manual + checked build modes**: Zig, Odin.
- (g) **Retrofitting safety onto C/C++**: profiles, Fil-C, CHERI.

Only (a), (d) and (f) are shipped at scale. Hylo and Vale are still research-stage. C++ profiles have slipped to a C++29 target.

### Cited Findings

**Swift (ownership, non-copyable/non-escapable types, Swift 6 concurrency)**
- **[SHIPPED]** SE-0446 adds non-escapable types (`~Escapable`). Lifetime-dependency syntax (`@lifetime`) was exposed as an **experimental** feature in Swift 6.2 so that `Span` could ship before the final syntax. SE-0456 added Span-returning stdlib properties built on this not-yet-official feature. A "Pitch #3: compile-time lifetime dependency annotations" is still under discussion. — [Swift Forums: Experimental support for lifetime dependencies in 6.2](https://forums.swift.org/t/experimental-support-for-lifetime-dependencies-in-swift-6-2-and-beyond/78638); [Pitch #3](https://forums.swift.org/t/pitch-3-compile-time-lifetime-dependency-annotations/84968)
- `InlineArray` (Swift 6.2 stdlib) relies on the same lifetime-dependency machinery, with Span as the safe accessor. False "lifetime-dependent value escapes its scope" diagnostics were still being fixed. — [Swift 6.2.3 InlineArray.swift source](https://sources.debian.org/src/swiftlang/6.2.3-1/swift/stdlib/public/core/InlineArray.swift); [swiftlang/swift PR #84660](https://github.com/swiftlang/swift/pull/84660)
- **[SHIPPED, older]** Noncopyable types (`~Copyable`) and the `borrowing`/`consuming` parameter modifiers have been available since Swift 5.9 (2023). — [BACKGROUND] [SE-0390 Noncopyable structs and enums](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0390-noncopyable-structs-and-enums.md); [SE-0377 borrowing/consuming](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0377-parameter-ownership-modifiers.md)
- Swift 6 strict concurrency (data-race safety) caused heavy migration pain. One commentary says many teams "stayed on Swift 5 mode or sprinkled @MainActor until the errors went quiet". Swift 6.2 / Xcode 26 added "Approachable Concurrency", a group of settings, plus an optional "default actor isolation = MainActor" mode. A further semantics change made nonisolated async functions inherit the caller's isolation, and it broke some existing code. — [InfoQ: Swift 6.2 approachable concurrency](https://www.infoq.com/news/2025/08/swift62-approachable-concurrency); [Approachable concurrency vision (Holly Borla)](https://github.com/hborla/swift-evolution/blob/approachable-concurrency-vision/visions/approachable-concurrency.md); [Swift Forums thread](https://forums.swift.org/t/nonisolated-async-function-in-swift-6-2/80629); [mjtsai summary](https://mjtsai.com/blog/2025/11/03/swift-6-2-approachable-concurrency/)

**Hylo (formerly Val), mutable value semantics**
- **[RESEARCH]** The official site says Hylo is "under active development and is not ready to be used yet". It claims that "mutable value semantics ensures that ordinary code is memory safe, typesafe, and data-race-free". Subscripts *project* values (temporary read/write access) instead of returning references. — [hylo-lang.github.io index](https://github.com/hylo-lang/hylo-lang.github.io/blob/main/index.md); [hylo-lang/hylo repo](https://github.com/hylo-lang/hylo)
- A secondary notes page (May 2026) reports a Val→Hylo rename in January 2024 and no production deployments. It says graph-like shared mutable structures must be encoded as indices into value tables. — [tamnd research notes: Hylo (secondary)](https://tamnd.github.io/brain/research/memory-management/ownership/03_hylo_val/)

**Vale, generational references + regions**
- **[RESEARCH]** Generational references benchmarked at about 10.84% overhead vs unsafe mode, against about 25% for reference counting, without regions. — [Vale blog: Generational References](https://vale.dev/blog/generational-references)
- In the first regions prototype, combining regions with generational references removed most check overhead: "no observable slowdown" compared with bounds checking alone. The author notes that benchmarks on larger programs were noisy. — [Vale blog: First regions prototype](https://vale.dev/blog/first-regions-prototype)
- A 2024 Cal Poly thesis studies static analysis to reduce Vale's overhead. — [Watkins thesis (core.ac.uk)](https://core.ac.uk/download/479136012.pdf)
- Unconfirmed: a secondary source says Vale development is paused and that its author spent about 18 months at Modular working on Mojo. — [tamnd notes (secondary)](https://tamnd.github.io/brain/research/memory-management/ownership/02_vale_generational_references/)

**Mojo**
- **[SHIPPED in Mojo, evolving]** Argument conventions were renamed: `inout`→`mut`, `borrowed`→`read`. A new `out` convention covers constructor `self` and named results. "Lifetimes" were renamed to **"origins"** (v24.6, Jan 2025). — [Mojo v24.6 release notes](https://www.mojolang.org/releases/v0.24.6/); [Modular blog: Hands-on with Mojo 24.6](https://www.modular.com/blog/hands-on-with-mojo-24-6)
- **ASAP destruction**: values are destroyed after their last use, not at end of scope, including intermediates in expressions. — [Mojo manual: Death of a value](https://docs.modular.com/mojo/manual/lifecycle/death); [Modular: Deep dive into ownership in Mojo](https://modular.com/blog/deep-dive-into-ownership-in-mojo)
- The Mojo v1.0.0 release notes list "interior origins" as experimental. Sources conflict on whether `owned` has been renamed to `var`: a secondary source says yes, while the docs still show `owned`. — [Mojo v1.0.0 notes](https://mojolang.static.modular.com/releases/v1.0.0/); [Mojo ownership docs](https://docs.modular.com/mojo/manual/values/ownership)

**Perceus / Koka (and Lean, Lobster, Roc)**
- **[SHIPPED in Koka & Lean]** Perceus is precise, compile-time-inserted reference counting with reuse and specialization. It enables "functional but in-place" (FBIP), with guaranteed in-place updates when the RC is 1. It was a PLDI'21 Distinguished Paper, is proven sound and garbage-free in a linear resource calculus, and is implemented in Koka and the Lean 4 compiler. On a tree-insert benchmark, purely functional Koka is "within 10%" of in-place C++ `std::map`. — [MSR: Perceus (PLDI 2021)](https://www.microsoft.com/en-us/research/publication/perceus-garbage-free-reference-counting-with-reuse-2/); [Extended TR](https://microsoft.com/en-us/research/uploads/prod/2020/11/perceus-tr-v4.pdf)
- Follow-up (ICFP 2022): reuse analysis itself is *not* garbage-free. "Drop-guided reuse" / frame-limited reuse is more robust and gives significant speedups. — [Lorenzen & Leijen, Frame-Limited Reuse](https://www.microsoft.com/en-us/research/uploads/prod/2021/11/flreuse-tr-v1.pdf)
- Caveat: the performance evidence comes from the authors themselves. No independent benchmark suite was found.

**Carbon**
- **[PROPOSAL]** The 2025 roadmap (P4880) made "a concrete and specific design for memory safety" a priority alongside C++ interop. It warned that adding memory safety to the 0.1 target makes shipping 0.1 in 2025 impossible. — [Carbon P4880: Safety milestones and a 2025 roadmap](https://docs.carbon-lang.dev/proposals/p004880-safety-milestones-and-a-2025-roadmap.html); [Carbon roadmap](https://docs.carbon-lang.dev/docs/project/roadmap.html)
- **[PROPOSAL]** The updated strategy (P5914) defines "memory-safe" as rejecting temporal, spatial and type errors at compile time, or catching them at runtime with fail-stop behavior. It names "supporting safe, shared mutation" as the most significant change, which departs from Rust's aliasing-XOR-mutation. It targets incremental migration of large C++ codebases with mixed safe and unsafe code. — [Carbon P5914 (search snippet; full page returned 404 at fetch time)](https://docs.carbon-lang.dev/proposals/p005914-updating-carbon-s-safety-strategy.html); [ICFP/SPLASH 2025 talk "Carbon: from C++ to Memory Safety"](https://conf.researchr.org/details/icfp-splash-2025/rebase-2025-papers/5/Carbon-from-C-to-Memory-Safety)

**C++: profiles vs Safe C++**
- **[ABANDONED/DEPRIORITIZED]** In 2025 the Safety & Security study group chose profiles over Sean Baxter's Safe C++ (P3390, a Rust-like borrow checker for C++). Baxter said in June 2025 that the work would not continue. EWG co-chair Erich Keane disputed the "rejected" framing. — [The Register, 16 Sep 2025](https://www.theregister.com/2025/09/16/safe_c_proposal_ditched/)
- **[PROPOSAL]** Profiles did **not** make C++26. At Hagenberg (Feb 2025) the committee said profiles "as they stand today are not ready" and asked for a white paper covering profiles, contracts and Erroneous Behavior. Stroustrup's P3651R0 had pushed for initial profiles in C++26. P4186R0 (Apr 2026) proposes a *tentative* plan to finish profiles for **C++29** and notes there is no agreement yet on the principles. — [WG21 Hagenberg report](https://cplusplus.github.io/unofficial-meeting-reports/2025/02-Hagenberg.html); [P3651R0](https://open-std.org/JTC1/SC22/WG21/docs/papers/2025/p3651r0.pdf); [P4186R0](https://open-std.org/JTC1/SC22/WG21/docs/papers/2026/p4186r0.html)

**Fil-C (memory-safe C via runtime capabilities + GC)**
- **[SHIPPED, single-author project]** The documentation estimates about 4x slowdown for most programs, depending on pointer density. LWN reports later optimization brought it to "a few times slower" than Clang, and a Fil-C-built Bash was not noticeably slower in use. Forum data shows a big cluster between 1x and 1.5x, with 4x already an outlier. An informal QuickJS bytecode benchmark showed about 30x. Pointer-containing structs use about 2x memory (an auxiliary word per pointer). — [LWN article on Fil-C](https://lwn.net/Articles/1042938/); [EEVblog thread](https://www.eevblog.com/forum/programming/a-(runtime)-memory-safe-c-fil-c/); [HN discussion](https://news.ycombinator.com/item?id=45133938)

**Hardware: CHERI / MTE**
- CISA counts transition to memory-safe hardware, specifically CHERI, as an acceptable path in memory-safety roadmaps. — [CISA: The Case for Memory Safe Roadmaps](https://www.cisa.gov/case-memory-safe-roadmaps)
- A secondary survey (May 2026) lists CHERIoT 1.0, Arm Morello, MTE, and Apple Memory Integrity Enforcement (MIE) on the iPhone 17 (Sep 2025) as the current hardware landscape. — [tamnd research index (secondary)](https://tamnd.github.io/brain/research/memory-management/)

**Inko, Pony, Austral, Zig, Odin/Jai, Lobster** (not re-verified this session, so treat as [BACKGROUND])
- Pony: reference capabilities (iso, trn, ref, val, box, tag) give data-race freedom checked at compile time, with a per-actor GC (ORCA). — [BACKGROUND] [Pony tutorial: Reference capabilities](https://tutorial.ponylang.io/reference-capabilities/)
- Austral: linear types plus capability-based security, deliberately small and simple ("a spec you can hold in your head"). — [BACKGROUND] [Austral spec](https://austral-lang.org/spec/spec.html)
- Inko: single ownership with move semantics. Borrows are runtime-counted, and dropping an owned value while borrows exist is a runtime panic, not a compile error. Concurrency is actor-based. — [BACKGROUND] [Inko docs: Memory management](https://docs.inko-lang.org/manual/latest/getting-started/memory-management/)
- Zig: manual memory management with explicit allocator parameters (allocators are first-class values passed to functions). Debug/ReleaseSafe modes keep bounds, overflow and null checks, while ReleaseFast removes them. There is no temporal (use-after-free) safety, so Zig is not memory-safe by CISA's definition. — [BACKGROUND] [Zig docs: Build modes](https://ziglang.org/documentation/master/#Build-Mode); [Zig docs: Choosing an Allocator](https://ziglang.org/documentation/master/#Choosing-an-Allocator)
- Odin: an implicit `context` carries the allocator and temp_allocator, so arenas are idiomatic. Jai is similar, and it remains in closed beta. — [BACKGROUND] [Odin overview: implicit context](https://odin-lang.org/docs/overview/#implicit-context-system)
- Lobster: compile-time ownership analysis that removes most RC operations, falling back to RC. — [BACKGROUND] [Lobster memory management](https://aardappel.github.io/lobster/memory_management.html)

### Inferences
- No single model dominates all three axes. Two patterns look most promising for a 2026 language:
  1. **Static ownership + second-class / inferred borrows + escape hatches.** This is the Swift / Mojo / Hylo direction: references cannot be stored in structs by default, so most lifetime annotations disappear. Explicit lifetimes are an opt-in for library authors (Swift `@lifetime`, Rust).
  2. **Optimized RC (Perceus-style) as the default for shared data**, plus ownership and uniqueness to remove RC traffic. This is the Koka / Lean / Lobster / Swift direction.
- Vale's results (about 11% overhead dropping to near zero with regions) suggest that a *hybrid*, mostly static with cheap runtime checks where static proof fails, can match safety at low cost. The evidence is still prototype-grade.
- Carbon's explicit goal of "safe shared mutation" and Swift's non-escapable types both show that mainstream designers see Rust's strict aliasing-XOR-mutation as the main ergonomic cost they want to relax.
- C++ will not have standardized memory safety before C++29 at the earliest. "Rewrite in/interop with a safe language" therefore remains the industry path.

### Gaps
- Hylo 2026 roadmap or compiler milestones: none found.
- Vale's current status is unconfirmed (reportedly paused).
- Inko, Pony, Austral, Zig, Odin and Lobster details were not re-verified in 2026 sources.
- CHERI deployment data (e.g. CHERIoT silicon shipping, Microsoft/Google CHERI announcements) was not verified from primary sources.
- I found no independent benchmark comparing Perceus RC, Swift ARC, Vale and Rust on the same workloads.

---

## 3. GC vs no-GC: modern low-latency GCs, and when GC is fine

### Takeaway
Production GCs now reach sub-millisecond pauses (ZGC) and keep cutting throughput overhead (Go's Green Tea GC: 10–40% less GC time). For most application and server software, GC latency is no longer the blocker. The remaining costs are memory overhead (typically 2–3x heap headroom), throughput, FFI/embedding friction, and unsuitability for hard real-time, kernels, firmware and tight-memory embedded work.

### Cited Findings
- **[SHIPPED]** JDK 23 (JEP 474) made generational mode the default for ZGC, and JEP 490 later removed non-generational mode. ZGC targets sub-millisecond maximum pauses that are independent of heap size. Generational ZGC improved P99 pauses by 10–20% over single-generation ZGC (JDK 21 measurements, in microseconds). — [JEP 474](https://openjdk.org/jeps/474); [JEP 439 Generational ZGC](https://openjdk.org/jeps/439); [Inside Java: Gen ZGC explainer](https://inside.java/2023/11/28/gen-zgc-explainer/); [Oracle JDK 23 GC tuning: ZGC](https://docs.oracle.com/en/java/javase/23/gctuning/z-garbage-collector.html)
- **[SHIPPED]** Go 1.26 enabled the Green Tea GC by default after it was an experiment in 1.25. It is page-oriented rather than object-oriented marking, for better locality and CPU scalability. The release notes say: "somewhere between a 10–40% reduction in garbage collection overhead in real-world programs that heavily use the garbage collector". The opt-out `GOEXPERIMENT=nogreenteagc` is expected to be removed in Go 1.27. — [Go 1.26 Release Notes](https://go.dev/doc/go1.26); [Go Blog: Green Tea GC](https://go.dev/blog/greenteagc)
- **[SHIPPED, older]** OCaml 5.0 (Dec 2022) introduced a multicore GC (per-domain minor heaps plus a shared major heap) alongside effect handlers. — [BACKGROUND] [OCaml 5.0 release](https://ocaml.org/releases/5.0.0); [Sivaramakrishnan et al., "Retrofitting Parallelism onto OCaml", ICFP 2020](https://dl.acm.org/doi/10.1145/3408995)
- Fil-C shows that even C can be made memory-safe with a GC plus capability metadata, at roughly 1.5–4x cost. — [LWN](https://lwn.net/Articles/1042938/)

### Inferences
- **GC is fine when** latency SLOs are at least about 1 ms, memory headroom is available, and the code is application or server logic. **GC is not fine when** you need deterministic destruction (RAII of non-memory resources), hard real-time, kernels or drivers, tight-memory embedded, or a library embedded in other runtimes. Low-overhead C ABI interop matters there too.
- For a "perfect" general-purpose language: deterministic ownership + RC (or regions/arenas) gives predictable resource management without a tracing GC. Tracing GC could be an *optional* per-region or per-heap strategy, not the global default. That points toward first-class allocators.
- **Allocators as first-class**: Zig's explicit allocator parameters and Odin's implicit context allocator are the two shipped idioms (see section 2, [BACKGROUND]). Rust's `allocator_api` is still unstable after years. — [BACKGROUND] [Rust tracking issue #32838](https://github.com/rust-lang/rust/issues/32838)

### Gaps
- No 2026 primary data on OCaml 5.x GC performance.
- No primary quantitative source on GC memory headroom; the 2–3x figure is commonly cited folklore.
- MMTk / LXR and WasmGC developments were not covered.

---

## 4. Government and industry push on memory safety

### Takeaway
Pressure is strong but voluntary. The US government (ONCD Feb 2024, CISA/FBI/NSA) recommends memory-safe languages and published roadmaps, with a 1 Jan 2026 roadmap target. Google's Android data is the strongest empirical evidence that *new code* in a memory-safe language drives the vulnerability share down even while old C/C++ remains: from about 76% in 2019 to under 20% in 2025.

### Cited Findings
- **[SHIPPED data]** Google, "Rust in Android: move fast and fix things" (13 Nov 2025):
  - Memory-safety vulnerabilities fell **below 20%** of Android vulnerabilities in 2025, for the first time.
  - Rust's memory-safety vulnerability density is about **0.2 per MLOC** against about **1,000 per MLOC** historically for C/C++, which Google calls a ">1000x reduction".
  - Medium and large Rust changes have a roughly **4x lower rollback rate** than C++, spend about **25% less time in code review**, and need about **20% fewer revisions**.
  - Android has about **5 million lines of Rust**, of which about **4%** is inside `unsafe{}`.
  - In Q1–Q3 2025, net new Rust code slightly exceeded new C++ in first-party Android.
  - Near-miss: CVE-2025-48530, a linear buffer overflow in CrabbyAVIF (Rust, in unsafe code). It was fixed before release and made non-exploitable by Scudo guard pages.
  — [Google Security Blog / blog.google](https://blog.google/security/rust-in-android-move-fast-fix-things/)
- The ~76% (2019) Android baseline comes from Google's 2022 post, "Memory Safe Languages in Android 13" (76% in 2019 → 35% in 2022). The 2025 post shows yearly values only in a chart. — [BACKGROUND] [Google Security Blog, Dec 2022](https://security.googleblog.com/2022/12/memory-safe-languages-in-android-13.html)
- About 70% of Microsoft CVEs (2006–2018) and about 70% of high/critical Chromium security bugs are memory-safety issues. — [BACKGROUND] [MSRC blog, Jul 2019](https://msrc.microsoft.com/blog/2019/07/a-proactive-approach-to-more-secure-code/); [Chromium: Memory safety](https://www.chromium.org/Home/chromium-security/memory-safety/)
- **White House ONCD**, "Back to the Building Blocks: A Path Toward Secure and Measurable Software" (26 Feb 2024): it says "the highest leveraged method… is to secure one of the building blocks of cyberspace: the programming language". It also discusses memory-safe hardware and formal methods. — [ONCD Technical Report PDF](https://www.whitehouse.gov/wp-content/uploads/2024/02/Final-ONCD-Technical-Report.pdf); [ONCD fact sheet (archived)](https://bidenwhitehouse.archives.gov/oncd/briefing-room/2024/02/26/memory-safety-fact-sheet)
- **CISA/NSA/FBI + international partners**, "The Case for Memory Safe Roadmaps" (Dec 2023). It recommends that manufacturers publish roadmaps, including a date after which new products use memory-safe languages, and accepts transition to memory-safe hardware such as CHERI. — [CISA](https://www.cisa.gov/case-memory-safe-roadmaps); [CISA press release](https://www.cisa.gov/news-events/news/cisa-nsa-fbi-and-international-cybersecurity-authorities-publish-guide-case-memory-safe-roadmaps)
- CISA/FBI Product Security Bad Practices guidance set a **1 January 2026** target for memory-safety roadmaps for existing products, focused on critical infrastructure and network-facing code. It is guidance, not mandatory. — [TechRepublic](https://techrepublic.com/article/cisa-fbi-memory-safety-recommendations); [The New Stack](https://thenewstack.io/feds-critical-software-must-drop-c-c-by-2026-or-face-risk/)
- In June 2025 CISA/NSA published new joint guidance on reducing memory-related vulnerabilities through memory-safe languages. — [CISA alert, 24 Jun 2025](https://www.cisa.gov/news-events/alerts/2025/06/24/new-guidance-released-reducing-memory-related-vulnerabilities)

### Inferences
- Android's data supports a "safe by default for new code, interop with legacy" strategy. Memory-safety vulnerabilities fall roughly in line with the share of new code that is unsafe, because vulnerabilities decay with code age. A new language must therefore have first-class C/C++ interop to be adoptable.
- Google reports that Rust *also* improved delivery speed (rollbacks, review time). This is a strong counter to the "safety costs productivity" argument, at least for teams past the learning curve.
- A 2026 language that is not memory-safe by default will face regulatory and procurement headwinds (CISA bad-practices list, the EU CRA).

### Gaps
- No public CISA scorecard on compliance with the January 2026 deadline was found. A secondary source says none exists as of May 2026.
- The 2025 administration's posture on the 2024 ONCD report was not researched.
- EU Cyber Resilience Act specifics were not researched.

---

## 5. Best known trade-off between safety, performance and ergonomics; what a 2026 language should adopt

### Takeaway
The best evidenced trade-off today is **Rust-class static safety (ownership + borrowing, aliasing-XOR-mutation) with zero-cost abstractions**, validated at scale by Android. But it carries a front-loaded learning cost and async/self-reference pain. The most promising ergonomic improvements, evidenced in shipped or advanced work, are:
1. value semantics with second-class / projected references (Hylo, Swift, Mojo) to remove most lifetime annotations;
2. flow-sensitive checking (Polonius);
3. Perceus-style optimized RC for genuinely shared data;
4. runtime-checked fallbacks (generational references or borrow flags) instead of `unsafe`;
5. first-class allocators/regions.

### Cited Findings
- Static safety works at scale: memory-safety vulnerability density about 1000x lower, and fewer rollbacks. — [Google, Nov 2025](https://blog.google/security/rust-in-android-move-fast-fix-things/)
- The ergonomic cost is mostly novice-front-loaded. Experts don't complain about the borrow checker, but async stays hard. — [Rust Blog, Mar 2026](https://blog.rust-lang.org/2026/03/20/rust-challenges)
- Flow-sensitivity fixes long-standing false positives, at up to 2–3x borrow-check cost in the worst cases. — [Rust Blog, Aug 2026](https://blog.rust-lang.org/2026/08/04/enabling-polonius-alpha-on-nightly)
- Runtime-check hybrids cost about 11% without regions and near zero with regions in the Vale prototype. — [Vale](https://vale.dev/blog/generational-references); [Vale regions](https://vale.dev/blog/first-regions-prototype)
- Optimized RC can come within 10% of mutating C++ on functional code (author benchmarks). — [Perceus](https://www.microsoft.com/en-us/research/publication/perceus-garbage-free-reference-counting-with-reuse-2/)
- Mainstream successors (Swift, Carbon) are moving toward non-escapable / lifetime-dependent types and "safe shared mutation" rather than copying Rust's model wholesale. — [Swift forums](https://forums.swift.org/t/experimental-support-for-lifetime-dependencies-in-swift-6-2-and-beyond/78638); [Carbon P5914](https://docs.carbon-lang.dev/proposals/p005914-updating-carbon-s-safety-strategy.html)
- Data-race safety bolted on late, as in Swift 6, caused severe migration pain and needed a 6.2 "approachable" redesign. That argues for designing concurrency safety in from day one. — [InfoQ](https://www.infoq.com/news/2025/08/swift62-approachable-concurrency)
- Retrofitting safety onto C++ is slow: profiles slipped from C++26 to a tentative C++29. — [P4186R0](https://open-std.org/JTC1/SC22/WG21/docs/papers/2026/p4186r0.html)

### Inferences (design recommendations for a 2026 language; these are synthesis, not sourced facts)
1. **Memory-safe by default, including data-race freedom.** Use `unsafe` blocks with auditable boundaries; Android's 4% unsafe share is a realistic target.
2. **Ownership + move semantics as the core.** Use deterministic destruction (RAII); ASAP destruction à la Mojo is worth considering.
3. **Second-class references by default**: parameter modes such as `read` / `mut` / `consume` / `out` (Mojo/Swift/Hylo style), with no lifetimes in ordinary signatures. Allow **stored references / explicit lifetimes only as opt-in** for library code (Swift `~Escapable` + `@lifetime`).
4. **Flow-sensitive borrow analysis** (Polonius-alpha class) from the start, plus partial borrows / view types, so the checker accepts what programmers expect.
5. **Shared ownership via compiler-optimized RC** (Perceus: precise, reuse, borrowing inference). Add opt-in cycle handling or weak refs. Use **arena/region allocation** for graphs, as an alternative to Hylo-style index encoding.
6. **Runtime-checked escape valve**: generational references or RefCell-like borrow flags with fail-stop semantics. This lets users trade a little speed for ergonomics without reaching for `unsafe`, consistent with Carbon's "compile-time or fail-stop runtime" definition.
7. **First-class allocators** (Zig/Odin style): an explicit or contextual allocator parameter, plus arenas and temp allocators in the stdlib.
8. **Build modes** like Zig's ReleaseSafe/ReleaseFast for spatial checks (bounds, overflow). Temporal safety must stay static, never compiled out.
9. **Structured concurrency + actor/isolation model** designed jointly with ownership, to avoid Rust's async borrow pain and Swift 6's migration pain. A sendable/isolated region analysis would serve this (Swift's region-based isolation; Pony capabilities as inspiration).
10. **First-class C/C++ interop**. The safety gains come mainly from new code (Android data), so adoption depends on mixing with legacy.
11. **Optional tracing GC** only for specific heaps or domains, not as a global requirement. Modern GCs (ZGC, Green Tea) are good enough for app code, but a global GC rules out systems use.

### Gaps
- No rigorous head-to-head study compares programmer productivity across Rust, Swift ownership, Hylo-style MVS and Vale. Ergonomic claims for Hylo and Vale come from their designers.
- No production-scale evidence exists yet for mutable value semantics (Hylo) or generational references (Vale).
- Self-referential structs remain an unsolved ergonomic problem. No 2026 primary design was found that cleanly solves them in a static-ownership language.
