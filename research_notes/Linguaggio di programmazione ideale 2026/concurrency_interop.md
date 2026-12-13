# Concurrency, Parallelism and Interoperability: State of the Art (late 2026), Input for a "Perfect" Language

Status legend: **[SHIPPED]** = in a stable/GA release; **[PREVIEW]** = shipped behind a flag, preview or incubator; **[INTEGRATED]** = merged for a release that is not yet GA; **[PROPOSAL]** = design or goal only.
Source-quality note: items marked "(background)" cite canonical primary pages from prior knowledge that were **not re-fetched this session** (Dec 2026). They are long-established facts, but the report writer should treat them as lower-confidence than items checked this session.

---

## 1. Function coloring (async/await) vs green/virtual threads vs effects

### Takeaway
By 2026 the field has split into three ways to do concurrency. (a) Stackless async/await: Rust, JS, Python, C#, Swift and Kotlin `suspend`. It is cheap and works without a runtime, but it "colors" functions, and Rust is still filling gaps in 2026 (async fn in `dyn` traits, async drop). (b) Stackful runtime threads: Go goroutines and Java virtual threads. These have no coloring, and Java's last big pinning problem was fixed in JDK 24. (c) The newest idea is to make I/O and concurrency a **value passed in by the caller** (Zig 0.16 `std.Io`, shipped 2026) or an **algebraic effect** (OCaml 5). Either way, the same code runs on blocking threads or on an event loop, so there is no coloring. That is the most promising direction for a new language.

### Cited Findings
- **Coloring problem (definition):** in async/await languages, "red" (async) functions can only be called from red functions, which splits APIs and libraries in two — (background) [Bob Nystrom, "What Color is Your Function?" (2015)](https://journal.stuffwithstuff.com/2015/02/01/what-color-is-your-function/).
- **Zig 0.16 `std.Io` [SHIPPED, 2026]:** all I/O must be passed an `Io` instance, just as memory goes through `Allocator`. The interface covers operations that "block control flow or introduce nondeterminism" — [Zig 0.16.0 release notes](https://ziglang.org/download/0.16.0/release-notes.html).
- Zig separates **asynchrony from concurrency**. `io.async` returns a `Future(T)` and is infallible, and an implementation may legally just call the function directly. `io.concurrent` is for cases where correctness *requires* concurrency, so it can fail with `error.ConcurrencyUnavailable`. `Future` has `await` and `cancel`. `Group` gives many tasks one shared lifetime, and `Batch` gives lower-level operation concurrency. Cancellation surfaces as `error.Canceled`, which is now in most I/O error sets — [Zig 0.16.0 release notes](https://ziglang.org/download/0.16.0/release-notes.html); design rationale in [Andrew Kelley, "Zig's New Async I/O" (Oct 2025)](https://andrewkelley.me/post/zig-new-async-io-text-version.html) and [Loris Cro, "Zig's new async I/O"](https://kristoff.it/blog/zig-new-async-io/).
- Zig backend maturity in 0.16:
  - `Io.Threaded` is "feature-complete and well-tested", including cancellation, and is the default via "Juicy Main" (`main` taking a `process.Init` that gives an allocator, an `Io` and the environment).
  - `Io.Evented` (userspace stack switching, M:N) is "work-in-progress, experimental" and has no networking yet.
  - `Io.Uring` and `Io.Kqueue` are proofs of concept. `Io.Dispatch` (GCD) exists.
  - `-fsingle-threaded` disables task concurrency and cancellation.
  - Source: [Zig 0.16.0 release notes](https://ziglang.org/download/0.16.0/release-notes.html).
- Zig 0.16 is a breaking release: `std.Io` replaces most of `std.posix`, and existing code does not compile unchanged — [Ziggit 0.16.0 Released thread](https://ziggit.dev/t/0-16-0-released/14930); [LWN](https://lwn.net/Articles/1046084/). Exact release date not confirmed from the primary page; secondary coverage puts it around April–May 2026 ([machineherald, May 2026](https://machineherald-io.pages.dev/article/2026-05/20-zig-0160-ships-io-as-an-interface-rewrites-type-resolution-and-lands-incremental-compilation), possibly AI-generated, low confidence).
- **Java virtual threads:** final in JDK 21 [SHIPPED] — (background) [JEP 444](https://openjdk.org/jeps/444).
- **JEP 491 "Synchronize Virtual Threads without Pinning"** was delivered in JDK 24 [SHIPPED]. A virtual thread blocked inside `synchronized` can now unmount from its carrier — [JEP 491](https://openjdk.org/jeps/491); [InfoQ](https://www.infoq.com/news/2024/11/java-evolves-tackle-pinning).
  - Remaining pinning case: native frames (JNI/FFM) still pin the carrier — [InfoQ, "Virtual threads after JDK 24"](https://infoq.com/articles/virtual-threads-after-jdk24).
  - JDK 25 is the first LTS that includes JEP 491 — [InfoQ](https://infoq.com/articles/virtual-threads-after-jdk24).
- **Rust async gaps (2026 project goals):**
  - Async fn in traits (AFIT) has been stable since 1.75, but traits with async methods are **not dyn-compatible**.
  - The 2026 goal is only to *settle a design* for async fn through `dyn Trait`, "not necessarily to implement it or even stabilize it". This sits under the "Just add async" roadmap, 2026–2027 [PROPOSAL].
  - Sources: [Rust goals 2026 – Just add async](https://goals.rust-lang.org/2026/roadmap-just-add-async.html); [AFIDT goal](https://goals.rust-lang.org/2026/afidt-box.html).
- Other Rust async items:
  - "Prepare TAIT + RTN for stabilization" is a 2026 goal, needed so async trait methods work with `Send` and `dyn`.
  - The async drop stabilization rows read 💤 (not started) on the async-fundamentals roadmap.
  - "Guaranteed destructors" (opting out of `mem::forget`, which would allow safe scoped async spawn) is a 2026–27 exploration [PROPOSAL].
  - Sources: [Rust goals 2026 – Just add async](https://goals.rust-lang.org/2026/roadmap-just-add-async.html); [async fundamentals roadmap](https://rust-lang.github.io/async-fundamentals-initiative/roadmap.html). That roadmap table is undated and partly stale (it still lists AFIT as "proposed").
- **OCaml 5 effect handlers** shipped in OCaml 5.0 (Dec 2022) together with multicore domains [SHIPPED]. Effects let libraries such as Eio offer direct-style (uncolored) concurrency without a monadic `Lwt`/`Async` split. Effects are *untyped* in the current type system — (background) [OCaml manual: effect handlers](https://ocaml.org/manual/5.2/effects.html); [Eio](https://github.com/ocaml-multicore/eio).
- **Kotlin coroutines:** `suspend` is a function color, but structured concurrency (`CoroutineScope`, `Job` hierarchy) and dispatchers make it ergonomic [SHIPPED] — (background) [Kotlin coroutines docs](https://kotlinlang.org/docs/coroutines-basics.html).
- **WASI 0.3 explicitly bridges stackless and stackful models:** the Component Model async ABI was designed so that stackless coroutines (Python, JS, C#, C) and stackful ones (Go) interoperate. Go presents synchronous-looking calls that become async at the ABI boundary — [Bytecode Alliance, WASI 0.3 (11 Jun 2026)](https://bytecodealliance.org/articles/WASI-0.3).
- **Python** now has true parallel threads as an option. The free-threaded (no-GIL) build is *officially supported* in 3.14 under PEP 779 (Phase II), but it is a separate opt-in build; the default `python3.14` keeps the GIL — [PEP 779](https://peps.python.org/pep-0779/); [The Register, Oct 2025](https://theregister.com/software/2025/10/08/python-314-released-with-cautious-free-threaded-support/349336).
  - Reported single-thread overhead is ~5–10% in 3.14 (5–15% in 3.13). This figure comes from secondary sources and was not verified against primary benchmarks — [InfoWorld](https://www.infoworld.com/article/3975624/the-best-new-features-and-fixes-in-python-3-14.html).

### Inferences
- Coloring lives in the *type of the effect*, not in the runtime. Zig avoids it with an explicit capability parameter, OCaml with effect handlers, and Go/Java by owning the scheduler. A new language can avoid it with an effect/capability system: `Io` as a parameter or effect, and the backend chosen at the program edge. That also makes I/O mockable and deterministic for testing (`Io.failing`).
- Zig's split of `async` (may run inline) from `concurrent` (must run in parallel, can fail) is a precise semantic lesson worth copying. It stops deadlocks being blamed on a backend choice.
- Stackful green threads have a recurring cost: FFI and native frames pin carriers (Java), and stack growth or segmentation is needed. Plan FFI semantics around the scheduler from day one.
- Rust shows that bolting async onto a trait system late leaves years of gaps (dyn, Send bounds, drop, closures). Design async and generics together.

### Gaps
- No primary benchmark data was collected comparing virtual-thread vs async throughput or memory in 2026.
- OCaml typed effects: no 2026 status found (not searched).
- Kotlin 2.x coroutine changes in 2026: not checked.
- C# "runtime async" (moving async state machines into the .NET runtime, .NET 10/11): not checked this session.

---

## 2. Structured concurrency and cancellation

### Takeaway
Structured concurrency ("no task outlives its scope") is now mainstream. Trio introduced it, and Kotlin and Swift have shipped it for years. Java's `StructuredTaskScope` reached its final API only in late 2026, after ~9 rounds. Zig 0.16's `Group` and `Future.cancel` bring it to systems programming, and cancellation is increasingly modeled as an ordinary error value.

### Cited Findings
- Foundational essay: `go`-style unscoped spawning is the concurrency equivalent of `goto`. Nurseries make task lifetimes lexical, so errors propagate and cancellation is reliable — (background) [N. J. Smith, "Notes on structured concurrency, or: Go statement considered harmful" (2018)](https://vorpus.org/blog/notes-on-structured-concurrency-or-go-statement-considered-harmful/).
- **Java StructuredTaskScope history:**
  - Incubators: JEP 428 (JDK 19) and JEP 437 (JDK 20).
  - Previews: JEP 453 (21), 462 (22), 480 (23), 499 (24), 505 (25), 525 (26) and 533 (27).
  - **JEP 543 final, integrated into JDK 28** [INTEGRATED; JDK 28 GA scheduled March 2027].
  - Each `fork()` starts a virtual thread by default, and subtasks inherit `ScopedValue` bindings.
  - Source: [InfoQ, 19 Oct 2026](https://www.infoq.com/news/2026/10/jep-543-jdk-28/); [JEP 525](https://openjdk.org/jeps/525).
- Java API changes on the way to final:
  - JDK 25 replaced the public constructors with static factories and introduced `Joiner`s.
  - After JDK 26: `FailedException` became `ExecutionException`, and `TimeoutException` was removed in favor of a `CancelledByTimeoutException` cause.
  - `Joiner.awaitAll()` was removed, and `onTimeout()` became an abstract `timeout()`.
  - Source: [InfoQ, 19 Oct 2026](https://www.infoq.com/news/2026/10/jep-543-jdk-28/); [JEP 505](https://openjdk.org/jeps/505).
- A DEV Community post claiming Java 26 "finalized" structured concurrency under JEP 480 conflicts with the JEP pages and is unreliable — [JEP 525](https://openjdk.org/jeps/525) vs [dev.to post](https://dev.to/machinecodingmaster/java-26-structured-concurrency-stop-subclassing-structuredtaskscope-and-use-jep-480-joiners-1ibf).
- **Zig 0.16:** `Future.cancel`, and `Group` for tasks sharing one lifetime. Cancellation is delivered as `error.Canceled` at the next acknowledged cancellation point (I/O ops) [SHIPPED] — [Zig 0.16.0 release notes](https://ziglang.org/download/0.16.0/release-notes.html).
- **Swift:** `async let` and `TaskGroup` (SE-0304) give structured child tasks with cooperative cancellation (`Task.isCancelled`, `withTaskCancellationHandler`) [SHIPPED since Swift 5.5] — (background) [SE-0304](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0304-structured-concurrency.md).
- **Kotlin:** `coroutineScope` and `supervisorScope`, where a child failure cancels its siblings [SHIPPED] — (background) [Kotlin docs](https://kotlinlang.org/docs/coroutines-basics.html#structured-concurrency).
- **Rust:** has no structured async concurrency in std. Safe scoped async spawn is blocked on guaranteed destructors (cannot rely on `Drop` running, because `mem::forget` is safe) [PROPOSAL] — [Rust goals 2026](https://goals.rust-lang.org/2026/roadmap-just-add-async.html).

### Inferences
- Java took ~5 years of previews. Getting the failure, timeout and joining policy API right is hard: Java went from subclassing to Joiners, and the exception types changed late. A new language should make the *scope* a primitive and the *policy* (all-succeed, first-success, timeout) a library value.
- Cancellation as a normal error variant (Zig) composes better with a typed error system than as an exception or out-of-band flag. Cancellation must be cooperative at defined suspension points.
- Linear or guaranteed-destructor types are a prerequisite for safe scoped tasks that borrow from the parent stack. That is a type-system decision, not a library one.

### Gaps
- Python 3.11+ `asyncio.TaskGroup` and Trio adoption numbers: not searched.
- No comparative studies found on the effectiveness of cancellation semantics.

---

## 3. Data-race freedom: Rust Send/Sync, Swift 6, Pony, actors, deterministic parallelism

### Takeaway
Two static approaches dominate: ownership and capabilities (Rust `Send`/`Sync`, Pony reference capabilities), and isolation domains (Swift 6 actors + `Sendable`). Swift's strict mode caused enough migration pain that Swift 6.2 (2025) added "Approachable Concurrency" and an optional default `@MainActor` isolation. That is evidence that full data-race safety must be *progressive*, with single-threaded-by-default ergonomics. Runtime isolation through actors (BEAM) remains the most battle-tested route to fault tolerance.

### Cited Findings
- **Rust:** `Send` (safe to move across threads) and `Sync` (safe to share `&T`) are auto-traits that make data races in safe code a compile error [SHIPPED] — (background) [Rustonomicon: Send and Sync](https://doc.rust-lang.org/nomicon/send-and-sync.html).
- **Swift 6** language mode (2024) enforces full data-race safety via `Sendable` and actor isolation [SHIPPED] — (background) [Swift 6 migration guide](https://www.swift.org/migration/documentation/migrationguide/).
- **Swift 6.2 "Approachable Concurrency"** is a bundle of settings independent of the "Default Actor Isolation" setting (nonisolated or MainActor) [SHIPPED, Xcode 26] — [InfoQ, Aug 2025](https://www.infoq.com/news/2025/08/swift62-approachable-concurrency); [M. Tsai blog roundup](https://mjtsai.com/blog/2025/11/03/swift-6-2-approachable-concurrency/).
  - It includes SE-0461: nonisolated async functions now run on the caller's actor by default (`nonisolated(nonsending)`) instead of hopping to the global executor — [Swift forums thread](https://forums.swift.org/t/nonisolated-async-function-in-swift-6-2/80629); [approachable concurrency vision](https://github.com/hborla/swift-evolution/blob/approachable-concurrency-vision/visions/approachable-concurrency.md).
- **Swift migration pain evidence:** developers report `Sendable` closure errors with Xcode 26 / Swift 6.2 — [Apple Developer Forums](https://developer.apple.com/forums/thread/788052).
  - Community opinion is split on MainActor-by-default. Some recommend enabling both settings, while others advise against MainActor default isolation — [M. Tsai: "(No) MainActor by Default"](https://mjtsai.com/blog/?p=50122); [Swift forums asymmetry thread](https://forums.swift.org/t/am-i-doing-approachable-concurrency-right-this-asymmetry-feels-weird/83085).
- **Pony:** reference capabilities (`iso`, `val`, `ref`, `box`, `trn`, `tag`) give actors with compile-time data-race freedom and no locks [SHIPPED; niche adoption] — (background) [Pony tutorial: reference capabilities](https://tutorial.ponylang.io/reference-capabilities/reference-capabilities.html).
- **BEAM (Erlang/Elixir/Gleam):** processes share nothing, use per-process GC and copy messages, with supervision trees for fault tolerance. Gleam adds static types on BEAM [SHIPPED] — (background) [Erlang docs](https://www.erlang.org/doc/system/conc_prog.html); [Gleam](https://gleam.run/).
- **Python free-threading** moves CPython from GIL-serialized to truly shared-memory threads. The ecosystem is "still catching up" on thread safety of C extensions — [PEP 779](https://peps.python.org/pep-0779/); [The Register](https://theregister.com/software/2025/10/08/python-314-released-with-cautious-free-threaded-support/349336).

### Inferences
- Swift's experience is the clearest 2024–2026 lesson. Retrofitting strict isolation onto a large existing ecosystem produces diagnostic floods. Defaulting to "everything on one actor / main thread, opt out explicitly for parallelism" is what made it tolerable. A new language should **start** with isolation semantics (region-based or ownership-based), so there is no migration.
- Rust-style auto-traits (Send/Sync) are cheap for programmers when ownership already exists. Swift-style `Sendable` without ownership needs many escape hatches (`@unchecked Sendable`, `nonisolated(unsafe)`).
- Ideal combination: ownership/regions for static race freedom, plus optional actor/process isolation with supervision for failure domains (BEAM model), plus deterministic-parallel constructs (fork-join over disjoint borrows, as with Rayon) as the default for CPU work.

### Gaps
- Deterministic parallelism (e.g. Deterministic Parallel Java, Rayon's guarantees, Verona/region research) and Akka licensing changes were not researched this session.
- No quantitative data found on Swift 6 adoption or migration rates.

---

## 4. Data parallelism / SIMD / GPU

### Takeaway
Portable SIMD is finally standardized in C++26 (`std::simd`, P1928), but it is criticized for performance and compile time. Java's Vector API is still incubating (13th incubator targeted for JDK 28) while it waits for Valhalla. Mojo reached 1.0 in Aug 2026 as the main "one language, CPU + GPU kernels" bet. The space is still fragmented between vendor (CUDA) and portable (SPIR-V, Triton, Mojo) targets.

### Cited Findings
- **C++26 `std::simd`** was adopted via P1928 [SHIPPED in the standard; libstdc++ implementation landing in 2026] — [libstdc++ commit "Implement [simd] for C++26" (2026)](https://gcc.gnu.org/pipermail/libstdc++-cvs/2026q1/044515.html); [M. Kretz, intro to std::simd (May 2026)](https://mattkretz.github.io/2026/05/21/intro-to-std-simd-part-1.html).
  - Criticism: a 2026 essay argues it is slower than scalar or auto-vectorized loops and libraries like Google Highway (which has runtime ISA dispatch), and compiles slowly — [Substack: "C++26 Shipped a SIMD Library Nobody Asked For"](https://lucisqr.substack.com/p/c26-shipped-a-simd-library-nobody). This is opinion; the benchmarks were not verified.
- **Java Vector API:**
  - Releases: JEP 529 (11th incubator, JDK 26), JEP 537 (12th, JDK 27, unchanged) and JEP 548 (13th, targeted JDK 28) [PREVIEW/incubator].
  - It will stay in incubation until Valhalla value-class features are available as preview, then move to preview.
  - Valhalla's JEP 401 (value objects) is slated for JDK 28.
  - Sources: [JEP 529](https://openjdk.org/jeps/529); [InfoWorld, JDK 27](https://www.infoworld.com/article/4229750/jdk-27-the-quiet-before-the-storm.html); [InfoQ Nov 30 2026 roundup](https://www.infoq.com/news/2026/12/java-news-roundup-nov30-2026/).
- **Mojo 1.0** was released on 11 Aug 2026 as part of Modular 26.5 [SHIPPED] — [The Register, 12 Aug 2026](https://theregister.com/ai-and-ml/2026/08/12/modulars-mojo-programming-language-hits-10-milestone/5286545).
  - The stdlib is under Apache 2.0 with LLVM exceptions.
  - The 1.0 guarantee covers source compatibility, not ABI — [DEV write-up](https://dev.to/shresthapandey/mojo-hits-10-a-technical-look-50ga) (secondary).
  - Accelerators: GPU kernels are written in the same language. Added support for AMD MI250X and NVIDIA B300 — [mojolang.org v1.0.0b1 notes](https://mojolang.org/releases/v1.0.0b1/).
  - Qualcomm closed its acquisition of Modular on 29 Jul 2026 — [The Register](https://theregister.com/ai-and-ml/2026/08/12/modulars-mojo-programming-language-hits-10-milestone/5286545).
  - **Conflict on compiler openness:** The Register (12 Aug) says Modular "intends" to open-source the compiler this year. Better Stack claims it was open-sourced on 18 Aug 2026 at ModCon — [Better Stack](https://betterstack.com/community/guides/ai/mojo/). Unresolved.
- **Rust portable SIMD (`std::simd`):** still nightly-only as of the last known status — (background) [portable-simd repo](https://github.com/rust-lang/portable-simd). Not re-verified for 2026.
- **CUDA, Triton, SPIR-V:** not re-researched this session. Background: Triton is a Python DSL compiling tile-based kernels via MLIR, used by PyTorch's `torch.compile` — (background) [Triton docs](https://triton-lang.org/). SPIR-V is Khronos' portable IR for Vulkan/OpenCL — (background) [Khronos SPIR-V](https://www.khronos.org/spirv/).

### Inferences
- Library-only SIMD types (C++ `std::simd`, Java Vector API) struggle. They need value types (Java waits on Valhalla) and good inlining, and they lack runtime ISA dispatch. A new language should treat vectors/tiles as first-class value types with compiler-known lane semantics, plus multiversioning (runtime CPU feature dispatch) built in.
- The winning GPU approaches (Triton, Mojo) program at the *tile/block* level, not the SIMT thread level, and lean on MLIR. A new language aiming at accelerators should target MLIR or SPIR-V and expose tile abstractions.
- Mojo's corporate acquisition plus unclear compiler licensing show the governance risk of a single-vendor language.

### Gaps
- Rust `std::simd` stabilization status in 2026, CUDA 13 / CUDA Python (cuTile) developments, and Triton backends beyond NVIDIA/AMD: not verified this session.
- No independent benchmarks of Mojo 1.0 vs CUDA/Triton were found.

---

## 5. Interoperability: C ABI, Zig, Swift/C++, Carbon, Kotlin/Java, WebAssembly

### Takeaway
The C ABI remains the universal FFI. Higher-level interop is converging on two models: (1) a compiler that embeds Clang to read C/C++ headers directly (Zig, Swift, Carbon); (2) the WebAssembly Component Model with WIT as a language-neutral IDL. As of WASI 0.3 (ratified 11 Jun 2026), the Component Model includes **async** in its canonical ABI. Carbon, the most ambitious C++-interop language, is still pre-0.1.

### Cited Findings
- **WASI 0.3.0** was ratified and released on 11 Jun 2026 [SHIPPED] — [Bytecode Alliance](https://bytecodealliance.org/articles/WASI-0.3); [wasi.dev releases](https://wasi.dev/releases).
  - `async func`, `stream<T>` and `future<T>` are first-class in the canonical ABI.
  - `wasi:io` (pollables, streams) is gone, absorbed into the ABI.
  - The 0.2 `start-foo/finish-foo/subscribe` pattern is eliminated.
  - The **host runs one shared event loop** for all components, so async components compose and futures can be awaited across component boundaries.
  - The model is completion-based (epoll-style readiness can be emulated).
  - `wasi:http` replaces the `proxy` world with `service` and `middleware` worlds.
  - 0.3.x patch releases are planned every two months.
- WASI 0.3 tooling:
  - Wasmtime 46+ has WASI 0.3 and component-model async on by default.
  - jco supports all of 0.3.
  - Guest bindings are in progress for Rust (wit-bindgen, `wasm32-wasip3` target), Python (componentize-py), JS, C#, C and Go (componentize-go).
  - 0.3 runtimes can polyfill 0.2 imports at the host boundary.
  - Sources: [Bytecode Alliance](https://bytecodealliance.org/articles/WASI-0.3); [CM migration guide 0.2→0.3](https://component-model.bytecodealliance.org/design/migrating-to-p3.html); [Rust 2026 goal: wasm components](https://goals.rust-lang.org/2026/wasm-components.html).
  - Some third-party blogs date 0.3 to Feb 2026; these describe preview builds, not the ratified release — [wasi.dev/releases](https://wasi.dev/releases).
- **Zig C interop:**
  - `@cImport` is **deprecated** in 0.16. C translation moves to the build system (`b.addTranslateC`), with an official translate-c package available as a dependency.
  - Zig also ships `zig cc` and a `zig libc` section, but those sections were not read in full.
  - Source: [Zig 0.16.0 release notes](https://ziglang.org/download/0.16.0/release-notes.html).
  - Background: `zig cc` is a drop-in Clang-based C/C++ cross-compiler that bundles libc headers for many targets, making cross-compilation one flag (`-target`) — (background) [Loris Cro, "zig cc"](https://andrewkelley.me/post/zig-cc-powerful-drop-in-replacement-gcc-clang.html).
- **Swift/C++ interop** [SHIPPED since Swift 5.9, evolving]:
  - The official status page lists the supported features and says they may change across releases.
  - Swift 6.2 added diagnostics to catch calls to unsafe C/C++ functions, with annotations (e.g. lifetimebound) for safe import.
  - An Aug 2026 forum pitch proposes `@unsafe(always)` to require explicit `unsafe` in all modes [PROPOSAL].
  - Sources: [swift.org C++ interop status](https://swift.org/documentation/cxx-interop/status); [Safely Mixing Swift and C/C++](https://swift.org/documentation/cxx-interop/safe-interop/); [WWDC25 session 311](https://developer.apple.com/videos/play/wwdc2025/311?time=159); [Swift forums cxx-interop tag](https://forums.swift.org/tag/cxx-interop/338).
- **Carbon:**
  - 2024: Clang integrated into the toolchain.
  - 2025 objective: demo C++ interop in realistic scenarios plus memory-safety design.
  - 2026 goal: ship a 0.1 language for evaluation, with the earliest 0.1 date pushed to end of 2026 by the safety design work [PROPOSAL / experimental].
  - The project states Carbon is not ready for use.
  - Sources: [Carbon roadmap](https://docs.carbon-lang.dev/docs/project/roadmap.html); [Carbon README](https://raw.githubusercontent.com/carbon-language/carbon-lang/trunk/README.md). No 2026 interop progress report found.
- **Kotlin/Java:** seamless bidirectional interop on the JVM (same bytecode and object model), with nullability annotations bridging the type systems [SHIPPED] — (background) [Kotlin docs: Java interop](https://kotlinlang.org/docs/java-interop.html).
- **Java FFM API** (Panama) final in JDK 22 [SHIPPED] — (background) [JEP 454](https://openjdk.org/jeps/454). Native frames entered via FFM still pin virtual threads — [InfoQ](https://infoq.com/articles/virtual-threads-after-jdk24).

### Inferences
- **The C ABI is necessary but not sufficient.** Modern interop needs (a) automatic header import (Zig, Swift, Carbon all embed Clang), (b) a lifetime/safety annotation story at the boundary (Swift 6.2 lifetimebound, `@unsafe`), and (c) async-aware boundaries (WASI 0.3, Java FFM pinning).
- WIT plus the Component Model is the most credible *language-neutral* interop layer of 2026, now with cross-language async. A new language should generate WIT bindings natively and support both stackless and stackful lowering.
- Zig moving C translation out of the language into the build system shows that interop tooling is best kept versionable and replaceable, not frozen into language syntax.
- Cross-compilation as a one-flag operation with bundled libcs (Zig) is a decisive usability feature to copy.

### Gaps
- Rust/C++ interop (crubit, cxx, the Rust Foundation interop initiative), Kotlin Multiplatform/Swift export, and .NET interop were not researched this session.
- WASI 1.0 / Component Model 1.0 timeline and cooperative threads in the CM: not found in the fetched article.
- No 2026 Carbon interop demo report found.

---

## 6. Embedded / no-runtime / freestanding support

### Takeaway
Languages that keep concurrency in libraries or capabilities, not the runtime, serve freestanding targets best. Zig makes I/O a passed-in interface with a single-threaded mode, Rust has `no_std` plus async executors such as Embassy, and C/C++ need no runtime. Green-thread and GC runtimes (Go, Java, BEAM) need special variants (TinyGo etc.).

### Cited Findings
- Zig 0.16 support:
  - Many `*-freestanding` targets, at varying support tiers.
  - `std.debug.SelfInfo` can be overridden from the root module to get stack traces on unsupported freestanding targets.
  - `-fsingle-threaded` and the `Io` abstraction let the same code run without threads.
  - `Io.failing` simulates a platform with no supported operations.
  - Source: [Zig 0.16.0 release notes](https://ziglang.org/download/0.16.0/release-notes.html).
- **Rust `no_std` + async:** stackless futures need no allocator or OS. Embassy uses async/await as an embedded RTOS replacement [SHIPPED] — (background) [Embassy](https://embassy.dev/).
- Mojo 1.0 guarantees source compatibility only, not ABI — [DEV write-up](https://dev.to/shresthapandey/mojo-hits-10-a-technical-look-50ga) (secondary).

### Inferences
- Stackless async has one clear advantage: it compiles to state machines that run on bare metal. Its disadvantage is coloring. Zig's capability-passing design gets both: the threaded/blocking `Io` for hosted targets, and an evented or bare-metal `Io` written by the user for embedded.
- A "perfect" language should keep the scheduler, allocator and I/O out of the core language: pass them as capabilities or effects. That makes freestanding support free, and avoids a mandatory runtime.

### Gaps
- TinyGo, Swift Embedded (Embedded Swift mode), and Rust Embassy 2026 status were not verified this session.
