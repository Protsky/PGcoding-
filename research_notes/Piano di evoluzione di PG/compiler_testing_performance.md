# Compiler testing and near-C performance for PG (a compile-to-C language with RC and value semantics)

Research date: 2026-12-14. Scope: (1) compiler testing (fuzzing, differential/metamorphic testing, verifier soundness testing, reducers), (2) performance engineering and honest benchmarking for compile-to-C RC/value-semantics languages, (3) what a small team can realistically build as separate tools/directories without touching the compiler core.

Context from the user's memory (project note "project_pg_language", written 2026-12-13, not re-verified here): a 2026-12-13 port of LocateMe code to PG found these PG bugs: sort wrong with NaN, Map[Float] duplicating NaN keys, asymmetric max/min with NaN, quadratic StrBuilder, Float.to_str about 100x slower than Rust, `--profile` missing C-runtime time. The verifier proves 0 Float contracts and property tests never generate NaN/inf. The owner's brief says "no rigged benchmarks" and "never call runtime-checked 'proved'". These bear directly on the generator and benchmark design below.

## 1. Compiler fuzzing and differential testing (Csmith, YARPGen, EMI, LLM fuzzers, verifier soundness)

### Takeaway
Random program generators that emit only UB-free, deterministic, terminating programs, combined with differential testing across implementations or optimisation levels, are the most proven way to find miscompilations. Csmith found 325+ bugs, YARPGen 220+, EMI/Orion 147 confirmed and Rustlantis 22 in rustc. Rustlantis is the closest model for PG: a generator that targets one IR with a deterministic semantics. For a verifier, the XDsmith approach (generate programs whose correct verification outcome is known ahead of time) found 10 Dafny verifier soundness/precision bugs. LLM fuzzers (Fuzz4All, WhiteFox) find bugs too, but in mature systems and with large budgets.

### Cited Findings
**Csmith (PLDI 2011)**
- The authors spent three years using Csmith and reported more than 325 previously unknown bugs. Every compiler they tested crashed and also silently generated wrong code on valid input — [Csmith PLDI'11 preprint](https://www-old.cs.utah.edu/~regehr/papers/pldi11-preprint.pdf); [Regehr blog](https://blog.regehr.org/?p=492) (344 bugs as of the blog date; the paper's figures were frozen earlier).
- A later dissertation reports more than 450 bugs in GCC and LLVM over 4.25 years of Csmith testing — [summary of search results citing the Utah dissertation](https://collections.lib.utah.edu/ark:/87278/s6tj1vzr).
- The Fuzz4All authors cite a prior study in which Csmith found no new bugs in the latest GCC/Clang releases, so generators saturate once a compiler has been hardened against them — [Fuzz4All arXiv](https://arxiv.org/abs/2308.04748).

**YARPGen (OOPSLA 2020; loop version PLDI 2023)**
- OOPSLA 2020: 83 new GCC bugs, 62 LLVM and 76 Intel C++ Compiler — [YARPGen OOPSLA'20 paper](https://users.cs.utah.edu/~regehr/yarpgen-oopsla20.pdf).
- PLDI 2023 (loop optimisations): 66 GCC, 28 LLVM, 16 Intel oneAPI DPC++ and 12 Intel ISPC — [PLDI'23 paper](https://www-old.cs.utah.edu/~regehr/pldi23.pdf); [PLDI'23 talk page](https://pldi23.sigplan.org/details/pldi-2023-pldi/76/Fuzzing-Loop-Optimizations-in-Compilers-for-C-and-Data-Parallel-Languages).
- The README claims more than 260 bugs across gcc, clang, ispc, dpc++, sde and alive2. GCC keeps a YARPGen meta-bug, PR 103035 — [intel/yarpgen GitHub](https://github.com/intel/yarpgen); [GCC bugzilla meta-bug](https://inbox.sourceware.org/gcc-bugs/bug-103035-4@http.gcc.gnu.org%2Fbugzilla%2F/).

**EMI / Orion (PLDI 2014, Distinguished Paper)**
- Orion only randomly deletes statements that are not executed on a given input (the program is equivalent "modulo that input"). In 11 months it produced 147 confirmed, unique bug reports for GCC and LLVM, mostly miscompilations, of which more than 100 were fixed — [MSR abstract](https://www.microsoft.com/en-us/research/publication/compiler-validation-via-equivalence-modulo-inputs/); [EMI paper](https://www.cs.ucdavis.edu/~su/publications/emi.pdf).
- The talk slides give 195 reported, 147 confirmed and 110 fixed. Follow-ups (Athena, Hermes, "live code mutation") take the EMI family to 1000+ GCC/LLVM bugs in about 3 years — [EMI talk slides](https://web.cs.ucdavis.edu/%7Esu/publications/emi-talk.pdf); [live code mutation](https://www.microsoft.com/en-us/research/publication/finding-compiler-bugs-via-live-code-mutation/); [EMI project overview](https://web.cs.ucdavis.edu/%7Esu/emi-project/emi-testing.pdf).

**Rustlantis (OOPSLA 2024): the closest analogue to PG**
- Rustlantis generates Rust MIR directly, so it skips the frontend and the borrow checker. Its programs are terminating, UB-free and deterministic, so any difference between backends is a bug in a backend (or in Rustlantis). It cannot find frontend bugs — [ralfj.de blog](https://ralfj.de/blog/2024/11/25/rustlantis.html); [cbeuw/rustlantis GitHub](https://github.com/cbeuw/rustlantis).
- It was the first fuzzer to find new correctness bugs in rustc: 22 new bugs, most fixed quickly, with root causes in rustc MIR passes (for example a MIR inlining bug, rust-lang/rust#117355), LLVM (CorrelatedValuePropagation, InstCombine) and Cranelift — [ETH Research Collection](https://www.research-collection.ethz.ch/items/6a750588-8b1f-46fb-93df-44d2d0fa58aa); [GitHub README](https://github.com/cbeuw/rustlantis).

**LLM-based fuzzers**
- Fuzz4All (ICSE 2024): one LLM-driven fuzzer for 9 systems in 6 input languages (C, C++, Go, SMT2, Java, Python). It found 98 bugs, 64 of them confirmed as previously unknown, in GCC, Clang, Z3, CVC5, OpenJDK and Qiskit — [Fuzz4All arXiv](https://arxiv.org/abs/2308.04748); [HTML v3](https://arxiv.org/html/2308.04748v3).
- WhiteFox (OOPSLA 2024): an "analysis LLM" reads the source of an optimisation pass and writes requirements, then a "generation LLM" writes test programs that trigger that pass. It found 101 bugs in PyTorch Inductor, TF-XLA and TFLite (92 confirmed new, 70 fixed) and exercises 2.5x more optimisations than the baselines. PyTorch adopted it into its workflow — [WhiteFox arXiv v3](https://arxiv.org/abs/2310.15991v3). Earlier versions report 96/80/51, so the numbers depend on the paper version.
- Mut4All (2025): uses an LLM to synthesise mutators from historical bug reports — [Mut4All arXiv](https://arxiv.org/html/2507.19275v2). (Bug counts not extracted.)

**Verifier soundness fuzzing (testing that "proved" means proved)**
- XDsmith generates random annotated Dafny programs whose correct verification outcome is known by construction. If the verifier accepts a program that should fail, that is a soundness bug. It also compiles the same programs to every Dafny backend for differential testing. It found 31 previously unknown bugs, all confirmed: 10 in the verifier and the rest in compilers. Its generator covers only a loop-free, heap-mutation-free subset — [Testing Dafny experience paper (Amazon Science)](https://cdn.amazon.science/d3/59/30251a9a487587b042c510007a33/testing-dafny-experience-paper.pdf).
- fuzz-d and DafnyFuzz cover more of the language and found 24 more Dafny compiler bugs beyond XDsmith's reach, 9 of them soundness issues — [ICST'24 paper](https://www.doc.ic.ac.uk/~afd/papers/2024/ICST.pdf); [Imperial publication page](https://multicore.doc.ic.ac.uk/publications/icst-24.html).
- An industry follow-up (ICST 2025) proposes a limited fuzzing campaign in CI on every Dafny pull request, using fuzz-d (the most effective tool in that comparison) — [ICST 2025 industry paper](https://www.doc.ic.ac.uk/~afd/papers/2025/ICST-Industry.pdf).

### Inferences
- **The PG generator should follow Rustlantis.** Build it as a separate crate or directory (for example `tools/pgsmith/`) that emits PG programs which are well-typed, terminating (bounded loops and recursion fuel), deterministic, and either free of runtime traps or trapping with a predicted outcome. They should print a checksum of all live values, as Csmith does. Every pair from {tcc -O0, gcc -O0, gcc -O2, clang -O2, clang -O2 -flto, WASI under wasmtime, an optional reference interpreter} must then agree on the checksum. Disagreement means a bug in PG codegen or the runtime, a UB leak in the emitted C, or a C-compiler bug.
- **UB in the emitted C is the main thing to catch.** gcc -O2 and tcc diverging is the classic symptom. Compile every generated program once with `-fsanitize=undefined,address`, and run the emitted C through a C UB checker as an oracle. (Tool suggestion from prior knowledge: Frama-C/Eva or Cerberus. Not sourced here.)
- **Checked arithmetic and bounds checks need their own oracles.** Generated programs should sometimes overflow or index out of range on purpose, with the generator computing the expected trap (kind and source location). All backends must trap identically, and the verifier must never remove a check that fires at runtime.
- **Soundness oracle for PG's verifier, modelled on XDsmith.** Generate contracts (pre/postconditions, index facts) whose truth is known by construction, and include deliberately false ones. The test fails if the verifier says "proved" for a false one. In addition, every check the verifier removes as "proved" should be re-enabled in a shadow build (a flag that keeps all checks). Run both builds on fuzzed inputs. If the shadow build traps where the optimised build does not, the verifier is unsound. This puts the owner's rule (never call runtime-checked "proved") under test.
- **EMI suits PG well because it needs no reference semantics.** Profile a generated program (or the 10 benchmarks) on an input, delete or insert dead blocks, and check that the output is unchanged. It also stresses the verifier and the RC/uniqueness passes, since dead code changes liveness.
- **Metamorphic relations specific to value semantics and RC:** (a) inserting `let tmp = x` copies, or passing through identity functions, must not change output (it only changes RC counts and COW behaviour); (b) monomorphised generic code must match a hand-specialised copy; (c) enabling or disabling the uniqueness optimisation must not change output; (d) a NaN/inf/-0.0 float pass. The memory note shows NaN handling is already a bug cluster and property tests never generate NaN.
- **LLM fuzzers are cheap to try but are not the main engine.** Their published counts come from mature, large systems over long campaigns. For a two-day-old compiler, a grammar/type-directed generator plus existing test programs is likely to find more bugs per hour. A WhiteFox-style prompt ("here is the source of pass X; write PG programs that exercise it") is a cheap add-on for the uniqueness, COW and verifier passes.

### Gaps
- I found no published effort figures (person-months) for building Csmith, YARPGen or Rustlantis, so I cannot give a cost estimate with numbers. Rustlantis was built by one PhD student with an advisor (per the blog), which suggests a feasible scope.
- No published bug counts specific to Mut4All or the 2025–2026 LLM fuzzers were extracted.
- I found no data on fuzzing languages that emit C (for example a Nim or Koka fuzzer). Whether "compile-to-C" compilers have published fuzzing campaigns is unknown.

## 2. Test-case reducers (C-Reduce and language-agnostic reducers)

### Takeaway
Reduction makes fuzzing usable: C-Reduce was evaluated on 98 Csmith bug-triggering programs, and grammar-guided reducers (Perses) work for any language that has a grammar, in 38–60% of C-Reduce's time on C. For PG, the cheapest route is a language-agnostic reducer on PG source (plus C-Reduce/C-Vise on the emitted C when the bug is in gcc/tcc), driven by an "interestingness test" script.

### Cited Findings
- The C-Reduce paper (PLDI 2012) calls test-case reduction the most important part of reporting compiler bugs and evaluates reducers on 98 bug-inducing Csmith programs — [PLDI'12 preprint](https://www-old.cs.utah.edu/~regehr/papers/pldi12-preprint.pdf). (I did not extract the size and time figures.)
- Perses (ICSE 2018) reduces using the grammar, so it only considers smaller, syntactically valid variants. On C it takes only 38–60% of C-Reduce's reduction time. It is language-agnostic via ANTLR grammars (C, Rust, Java 8, Go, SystemVerilog) — [Perses paper](https://web.cs.ucdavis.edu/%7Esu/publications/perses.pdf); [Perses project page](https://swag.uwaterloo.ca/publications/perses-syntax-guided-program-reduction.html); [GitHub (wgslsmith/perses)](https://github.com/wgslsmith/perses).
- C-Reduce's domain-specific passes (expression simplification, declaration cleanup) can shrink C further than purely grammar-guided removal can — [Program Reduction 101, ch. 11](https://yqtian-se.github.io/program-reduction-101/chapters/11-c-reduce-and-compiler-testcase-reduction.html).
- 2026 work proposes agentic-LLM, semantics-aware program reduction — [arXiv 2607.03766](https://arxiv.org/pdf/2607.03766). (Results not extracted.)

### Inferences
- **Build `tools/pgreduce/` in about 1–2 days** as a thin driver. It parses with PG's own parser (via a CLI or the MCP semantic API, without changing the core), then does hierarchical delta debugging over the AST: delete statements and items, replace expressions with literals or default values, inline single-use lets, drop unused functions and fields. Keep only variants that still type-check, and make the interestingness test a shell script, as in C-Reduce. Reusing PG's parser avoids writing an ANTLR grammar. Perses is the fallback if PG gets an ANTLR grammar.
- **Reduce at two levels.** PG source is the level that matters for PG bugs. For bugs that turn out to be in the emitted C (or in tcc/gcc), run C-Reduce or C-Vise (prior knowledge: a Python reimplementation of C-Reduce, not sourced here) on the generated `.c`, and reject reductions that introduce UB, which is the standard C-Reduce caveat.
- **Every reduced fuzzer finding should become a regression test** in a corpus directory, for example `tests/fuzz-regressions/`. It should be owned by the fuzzing tool, not the core, which keeps it free of conflicts with the session fixing bugs by hand.

### Gaps
- No quantitative head-to-head of current Perses against C-Vise or shrinkray was found.

## 3. Performance of RC and value-semantics languages (Koka/Perceus, Lean 4, Swift, Nim ARC/ORC, Hylo, Lobster, Vale)

### Takeaway
The largest measured wins come from (a) avoiding RC traffic by static ownership/borrowing plus moves, (b) in-place reuse when a runtime uniqueness check succeeds (Perceus, Lean), and (c) non-atomic RC for unshared data. In Perceus, its reuse and drop specialisations made the "no-opt" build more than 2x slower on rbtree, and atomic RC everywhere cost 5–59%. The known pitfalls are that reuse helps little when data is heavily shared, that held-for-reuse memory can raise peak memory, and that RC benchmarks such as rbtree are biased toward RC unless a sharing variant is included.

### Cited Findings
**Koka / Perceus (PLDI 2021, distinguished paper)**
- Setup: Koka 2.0.3 emitting C, compiled with gcc 9.3 and a customised mimalloc, against OCaml 4.08, GHC 8.6.5, Swift 5.3, Java 15 (G1) and C++ (gcc 9.3). Median of 10 runs, each 1–5 s — [Perceus TR v4](https://www.microsoft.com/en-us/research/uploads/prod/2020/11/perceus-tr-v4.pdf).
- rbtree (42M insertions): purely functional Koka is within 10% of C++ using in-place `std::map`. The authors attribute part of this to Koka's allocator using 8-byte alignment versus 16 for malloc. Java was close in time but used about 10x the memory (1.7 GiB vs 170 MiB) — [Perceus TR](https://www.microsoft.com/en-us/research/uploads/prod/2020/11/perceus-tr-v4.pdf).
- Ablation: the "no-opt" Koka (drop/reuse specialisation and reuse analysis off) is more than 2x slower on rbtree, but only slightly slower on deriv and nqueens, where heavy sharing pushes the code onto the slow path — [Perceus TR](https://www.microsoft.com/en-us/research/uploads/prod/2020/11/perceus-tr-v4.pdf).
- Pitfall: on cfold, "no-opt" used 11% less memory because reuse analysis holds on to memory for later reuse — [Perceus TR](https://www.microsoft.com/en-us/research/uploads/prod/2020/11/perceus-tr-v4.pdf).
- Benchmark-bias acknowledgement: rbtree has no shared subtrees and so favours RC. The authors added rbtree-ck, which keeps every 5th tree and so shares subtrees, to counter this — [Perceus TR](https://www.microsoft.com/en-us/research/uploads/prod/2020/11/perceus-tr-v4.pdf).
- Atomic RC everywhere instead of a thread-shared flag caused a 5% (rbtree) to 59% (nqueens) slowdown, consistent with Ungar et al.'s Swift experiment — [Perceus TR](https://www.microsoft.com/en-us/research/uploads/prod/2020/11/perceus-tr-v4.pdf).
- The authors' explanation of why Swift's RC is less effective: the best results need static optimisations combined with dynamic checks (is-unique), and Swift's static guarantees are too weak for some of them — [Perceus TR](https://www.microsoft.com/en-us/research/uploads/prod/2020/11/perceus-tr-v4.pdf).
- A Docker artifact reproduces the benchmarks. The authors note that absolute results depend on the host but relative results hold — [daanx/pldi-perceus](https://hub.docker.com/r/daanx/pldi-perceus).
- Follow-up work on frame-limited reuse and drop-guided reuse reports significant speedups on rbtree and parallel binarytrees — [FLReuse TR](https://www.microsoft.com/en-us/research/uploads/prod/2021/11/flreuse-tr-v1.pdf).

**Lean 4 ("Counting Immutable Beans", IFL 2019)**
- Lean 4 RC with reset/reuse and borrowed parameters is competitive with, and often outperforms, GHC, OCaml, MLton, MLKit and Swift 5.1. Lean was faster mainly where other systems spend significant time in GC, not because of fewer cache misses (only rbmap showed fewer misses). Performance drops on shared-tree variants as deallocation time grows — [arXiv 1908.05647](https://arxiv.org/abs/1908.05647); [IFL 2019 slides](https://lean-lang.org/talks/IFL2019.pdf).

**Swift ARC**
- Swift has no official published measurement of OSSA's runtime gain. On forums, one user reports 20–30% of hot-path time in retain/release, and OSSA removes redundant pairs in small examples but not always in real code. Apple's WWDC22 figures are about code size (retain/release calls 4 bytes instead of 8 on ARM64) — [Swift forums thread](https://forums.swift.org/t/why-retain-release-pair-is-not-removed-in-this-particular-case/77206); [WWDC22 session 110363](https://developer.apple.com/videos/play/wwdc2022-110363); [Swift OptimizationTips](https://github.com/apple/swift/blob/master/docs/OptimizationTips.rst). These are anecdotal.

**Nim ARC/ORC**
- According to Nim's ORC announcement, move semantics remove many RC operations when building data structures, and "cursor inference" removes them during traversals. The post also says the cycle collector's overhead "can be measurable" — [Introducing ORC](https://nim-lang.org/blog/2020/12/08/introducing-orc.html); [Intro to ARC/ORC](https://nim-lang.org/blog/2020/10/15/introduction-to-arc-orc-in-nim.html).
- The post's headline "ORC over 100x faster than M&S GC" comes from a benchmark the post says was designed to stress the differences, not to model real workloads — [Introducing ORC](https://nim-lang.org/blog/2020/12/08/introducing-orc.html). A contrary anecdote from 2020: a web server about 30% faster under refc than ORC — [nim-general mailing list](https://mail-archive.com/nim-general@lists.nim-lang.org/msg26164.html).
- Nim provides `ensureMove` to check that the compiler performs a move — [Nim destructors doc](https://nim-lang.org/docs/destructors.html).

### Inferences
- **PG already has the main ingredients** (RC, COW arrays, uniqueness). By the evidence above, the ordered list of likely wins is:
  - (1) Borrowed/inferred-borrow parameters and last-use moves, which eliminate inc/dec pairs (Lean, Nim cursor inference, Perceus).
  - (2) In-place reuse on unique values (Perceus: more than 2x on rbtree).
  - (3) Non-atomic RC by default, with an explicit shared flag (atomic cost 5–59%).
  - (4) Allocator choice and alignment (Koka's 8-byte mimalloc; part of the 10% gap).
- **Make RC cost observable before optimising.** A separate tool (for example `tools/rcstat/`) could compile with a counting runtime (number of inc/dec/COW copies/allocations per benchmark), then compare RC ops per benchmark across commits. This is deterministic and so CI-friendly. Swift's anecdotes show that unexplained retain/release dominating hot paths is the common failure mode.
- **Add sharing-heavy variants** (as rbtree-ck) to PG's benchmarks so the uniqueness optimisation cannot look better than it is. Report peak RSS next to time, since reuse can raise peak memory (Perceus cfold, -11%).
- **Pitfall (inference):** checked arithmetic plus bounds checks plus RC on every loop iteration is where compile-to-C languages lose to C. The benchmark harness should report a "checks off" build next to the default build, so the cost of safety is shown honestly rather than hidden.

### Gaps
- Hylo, Lobster and Vale were not researched in this budget (no numbers found or fetched). Lobster's compile-time RC elimination and Vale's generational references have public blog claims that would need verification.
- The full Lean 4 benchmark table (numbers per benchmark) was not extracted.

## 4. Compile-to-C lessons (Nim, Vala, Chicken, Koka, Lean, V, Haxe/hxcpp): aliasing, inlining, LTO/PGO, #line, compile speed

### Takeaway
Little primary, quantified evidence was found in this pass. Nim documents the standard switches: `--lineDir` emits `#line` directives for gdb, `-d:lto` enables backend LTO, and `-d:danger` turns off all runtime checks, as distinct from `-d:release`. That supports giving PG the same three knobs. Koka's case shows that generating C plus a good allocator (mimalloc) can come within about 10% of C++ on allocation-heavy code.

### Cited Findings
- Nim: `--lineDir:on` makes the generated C contain `#line` directives, which helps debugging with GDB; `--debugger:native` uses gdb — [Nim Compiler User Guide](https://nim-lang.org/docs/nimc.html).
- Nim: `-d:lto` enables link-time optimisation in the backend compiler and linker. `lto_incremental` currently works only with clang/vcc. `--opt:size -d:lto -d:strip` is recommended for size-constrained targets — [Nim Compiler User Guide](https://nim-lang.org/docs/nimc.html).
- Nim: `-d:release` turns on the optimiser, while `-d:danger` turns off all runtime checks as well. Default builds are debug builds — [Nim Compiler User Guide](https://nim-lang.org/docs/nimc.html).
- Nim's incremental compilation (`--incremental:on`) is still labelled experimental. Generated C goes to a nimcache directory — [Nim Compiler User Guide](https://nim-lang.org/docs/nimc.html).
- Koka compiles to C (gcc) with a customised mimalloc. That combination came within 10% of C++ std::map on rbtree — [Perceus TR](https://www.microsoft.com/en-us/research/uploads/prod/2020/11/perceus-tr-v4.pdf).

### Inferences (not backed by sources found in this pass; based on general C-compiler knowledge and to be verified)
- **`restrict`.** Value semantics with uniqueness means many PG array parameters cannot alias. Emitting `restrict` on unique or borrowed array pointers is the main way to let gcc/clang vectorise. It is also a soundness hazard: the fuzzer above must include aliasing-heavy programs and a check comparing builds with and without `restrict`.
- **Inlining across units.** Emitting a single translation unit for whole-program release builds (or `static inline` for small helpers, plus `-flto`) avoids the main penalty of separate compilation. For tcc debug builds, splitting into multiple units keeps compiles fast.
- **PGO.** `-fprofile-generate`/`-fprofile-use` (gcc/clang) needs no compiler-core changes. A wrapper script can measure it per benchmark, but PGO numbers should be reported separately, never as the headline.
- **`#line`.** Emitting `#line` in debug builds maps C-level crashes, sanitizer reports and perf samples back to PG source. That is also the fix for the memory note's `--profile` misses C-runtime time: profile at the C level with `perf`, then map back via `#line` and DWARF.

### Gaps
- I found no quantified sources for Vala, Chicken, V, Haxe/hxcpp or Lean's C backend on restrict, LTO, PGO gains or compile-time costs. A targeted follow-up search is needed if these numbers matter.
- No source on tcc compile speed relative to gcc -O0 was retrieved.

## 5. Realistic benchmark suites beyond the shootout, and avoiding rigged benchmarks

### Takeaway
Are We Fast Yet (AWFY) gives 14 benchmarks (CD, DeltaBlue, Havlak, Json, Richards, Bounce, List, Mandelbrot, NBody, Permute, Queens, Sieve, Storage, Towers) under strict "identical implementation" rules. Porting it to PG and C/Rust would give a much more credible suite than 10 small programs. On measurement, Mytkowicz et al. show that environment size and link order alone can shift results by about 33% (once about 300%), and can flip the sign of an -O2/-O3 comparison.

### Cited Findings
- AWFY (Marr, Daloze, Mössenböck, DLS 2016): 14 benchmarks and a methodology for comparing compiler effectiveness across languages, based on a core set of abstractions (objects, polymorphic methods, closures, arrays) — [DLS 2016 paper](https://stefan-marr.de/papers/dls-marr-et-al-cross-language-compiler-benchmarking-are-we-fast-yet/); [Marr blog](https://stefan-marr.de/2016/10/cross-language-compiler-benchmarking-are-we-fast-yet/).
- AWFY porting guidelines: implementations must be as identical as possible across languages, using a common subset of features. Arrays are treated as fixed-size even where dynamic arrays exist. Runs are deterministic so the same work is done. Identical code structure takes priority over 100% idiomatic code. Missing features become `NotImplemented`. C++ ports must not leak — [AWFY guidelines.md](https://github.com/smarr/are-we-fast-yet/blob/master/docs/guidelines.md).
- AWFY motivation: the Computer Language Benchmarks Game is the only widely recognised cross-language resource, and its implementations do not behave identically, so it does not isolate compiler quality — [search summary of DLS 2016 paper](https://conf.researchr.org/details/dls-2016/dls-2016-papers/11/Cross-Language-Compiler-Benchmarking-Are-We-Fast-Yet-).
- Mytkowicz et al. (ASPLOS 2009): changing the size of an unused environment variable changed performance by about 33% frequently and once by almost 300%. Lucky link orders made -O3 look 8% better than -O2, unlucky ones 7% worse. None of the 133 surveyed ASPLOS/PACT/PLDI/CGO papers adequately handled measurement bias. Proposed remedies: setup randomisation and causal analysis — [paper PDF](https://huang.isis.vanderbilt.edu/cs8395/readings/producing-wrong-data.pdf); [Cornell CS6120 summary](https://cs.cornell.edu/courses/cs6120/2019fa/blog/measurement); [Bornholt blog](https://cs.utexas.edu/~bornholt/post/performance-evaluation.html).
- Perceus itself documents its fairness choices: C++ baselines that do not free memory, Haskell strictness annotations, Swift tail recursion turned into loops, and an RC-biased benchmark plus a counter-benchmark (rbtree-ck) — [Perceus TR](https://www.microsoft.com/en-us/research/uploads/prod/2020/11/perceus-tr-v4.pdf).

### Inferences
- **Suggested `bench/` layout.** Have three tiers:
  - (a) AWFY ports to PG, C and Rust, following AWFY's identical-structure rules.
  - (b) Allocation/RC-stressing programs from the Koka/Lean suite (rbtree, rbtree-ck, deriv, nqueens, cfold, binarytrees). These are directly comparable to the published Perceus numbers.
  - (c) Two or three "application" benchmarks, for example a JSON parse/serialise round-trip, a ray tracer, and string building/formatting. These hit the slow spots the memory note found (StrBuilder, Float.to_str).
- **An honesty checklist for every published number:**
  - same algorithm and data structures in all languages, with the C version written idiomatically rather than deliberately slow;
  - checksum output verified identical;
  - report the default safe build and, separately, a checks-off build;
  - report peak RSS;
  - include benchmarks where PG is expected to lose;
  - publish compiler versions and flags;
  - randomise environment size and link order, or at least run with several layouts (Mytkowicz);
  - report median with confidence intervals over at least 10 runs, as in Perceus.
- **"0.5x of C" results** among PG's current numbers should be checked for dead-code elimination of the measured work (a checksum must be printed) or for C baselines that are unfair. Faster-than-C results usually mean the comparison is unequal.

### Gaps
- No published ray-tracer or JSON cross-language suite with strict rules was found in this pass. There are community ones (for example kostya/benchmarks), but they were not verified.

## 6. Continuous performance-regression tracking for small projects (tools, noise control, shared CI runners)

### Takeaway
On shared CI runners, gate on instruction counts measured by Cachegrind/Callgrind (or `perf stat` instructions on a self-hosted runner). They vary by about 0.01–0.6% on noisy hosts, while wall-clock medians can move by about 150%. Report wall-clock times without gating, and compare base and head on the same machine in the same job.

### Cited Findings
- Cachegrind instruction counts showed very low noise on VMs and scaled roughly with work — [pythonspeed.com: CI for performance](https://pythonspeed.com/articles/consistent-benchmarking-in-ci).
- The tak project measured instruction counts varying about 0.01–0.03% between quiet and loaded hosts, while wall-clock medians moved about 150%. It recommends gating CI only on instruction counts and reporting timings without gating. It describes itself as an unsupported experiment — [tak methodology](https://tak.jdx.dev/guide/methodology); [tak experiment](https://tak.jdx.dev/guide/experiment).
- In the Lean 4 community, instruction counts were not fully deterministic. Variance from address-dependent effects was around ±0.6% in one report — [Lean Zulip archive](https://leanprover-community.github.io/archive/stream/270676-lean4/topic/Highly.20nondeterministic.20instruction.20count.20in.20radar.3F.html).
- Rust's rustc-perf relies on instruction counts because Cachegrind is less sensitive to environmental noise than wall time — [Rust internals thread](https://internals.rust-lang.org/t/problem-running-rustc-perf-on-local-machine/15382).
- CodSpeed warns that shared runners do not guarantee the same physical CPU between jobs, and different CPU models change simulated cache behaviour. They recommend dedicated or pinned hardware. Their macro runners show about 0.56% average variance, about 5x less than GitHub-hosted runners — [CodSpeed regression causes](https://codspeed.io/docs/instruments/cpu/regression-causes.md); [CodSpeed blog](https://codspeed.io/blog/benchmarks-in-ci-without-noise).
- cbdr is a small tool that benchmarks base and head interleaved and reports confidence intervals — [asayers/cbdr](https://github.com/asayers/cbdr).

### Inferences
- **A concrete low-cost design for PG (`tools/perfci/` plus a workflow file).** On every pull request:
  - (1) build the benchmark set at gcc -O2 for base and head in the same job;
  - (2) run each under `valgrind --tool=cachegrind` (or callgrind) with reduced input sizes;
  - (3) fail if instructions regress by more than about 1–2% on any benchmark (above the ±0.6% noise floor);
  - (4) also record compile time for tcc and gcc, binary size, RC-op counts (the counting runtime from section 3) and peak RSS;
  - (5) write JSON to a results branch and plot it (for example github-action-benchmark or Bencher; prior knowledge, not sourced here).
- **Gate wall-clock only off shared runners.** Gate wall-clock on a self-hosted pinned runner, or a laptop with frequency scaling and turbo off, interleaving base and head runs as cbdr does.
- **Instruction counts miss cache and branch effects.** Every few days, a full wall-clock run with randomised layouts guards against optimising for instructions alone.

### Gaps
- No peer-reviewed study of CI benchmarking noise was found. The sources are blogs, vendor docs and forums.

## 7. What a small team can realistically build (synthesis, mostly inference)

### Takeaway
All of the highest-value items can live outside the compiler core, call the compiler as a black box (CLI/MCP), and be built in days rather than months, in this order: differential harness, generator, reducer, verifier-soundness oracle, perf CI.

### Cited Findings
- Rustlantis, a single generator for one IR with backend differential testing, found 22 real bugs in a heavily tested compiler — [ralfj.de](https://ralfj.de/blog/2024/11/25/rustlantis.html).
- XDsmith's verifier oracle, even on a loop-free subset, found 10 verifier bugs in Dafny — [Testing Dafny](https://cdn.amazon.science/d3/59/30251a9a487587b042c510007a33/testing-dafny-experience-paper.pdf).
- Orion's EMI needs only a profiler and a statement deleter, and found 147 bugs — [MSR abstract](https://www.microsoft.com/en-us/research/publication/compiler-validation-via-equivalence-modulo-inputs/).
- Fuzzing in CI on every pull request has been proposed and evaluated for Dafny — [ICST 2025 industry](https://www.doc.ic.ac.uk/~afd/papers/2025/ICST-Industry.pdf).

### Inferences: a parallel work plan with no conflicts with the core (new directories only)
1. **`tools/difftest/` (about 1 day).** For every `.pg` file in tests, examples and benchmarks, run tcc, gcc -O0/-O2, clang -O2 (+LTO), WASI/wasmtime and gcc with `-fsanitize=undefined,address`. Compare stdout, exit code and trap message. This immediately turns the existing corpus into a backend/optimisation-level differential test.
2. **`tools/pgsmith/` (about 3–7 days for a first version).** A type-directed random generator in the style of Csmith, YARPGen and Rustlantis:
   - it keeps an environment of typed variables and builds expressions top-down from the target type;
   - it bounds loops and recursion, and generates int ops that wrap or trap at predicted points;
   - it covers arrays (COW aliasing patterns: copy then mutate then compare), structs, generics (to exercise monomorphisation) and floats including NaN/inf/-0.0;
   - it ends with a checksum print, uses a seed for reproducibility, and grows its feature coverage in stages.
3. **`tools/pgreduce/` (about 1–2 days).** An AST-level delta debugger driven by an interestingness script, plus C-Vise/C-Reduce for bugs in the emitted C.
4. **`tools/soundness/` (about 2–4 days).** Generate contracts with known truth values. Assert that "proved" never covers a false claim, and that the shadow build with all checks kept never traps where the verified build has removed a check.
5. **`tools/emi/` (about 2 days).** Profile-guided dead-code insertion and deletion (needs per-statement coverage from the emitted C via gcov plus `#line`), and RC/copy metamorphic transforms.
6. **`bench/awfy/` plus `bench/rc/` plus `tools/perfci/` (about 3–5 days).** AWFY ports, the Koka/Lean RC suite with sharing variants, a cachegrind-gated CI with a counting RC runtime, and an honesty checklist in the README.
7. **Optional LLM fuzzing.** Prompt with the source of a specific pass (uniqueness, COW or the verifier's check elimination) to produce targeted programs, WhiteFox-style, and feed them through `difftest`.

### Gaps
- Effort estimates above are my own inferences and are not sourced. No paper reports the person-hours needed to build such tools for a new language.
