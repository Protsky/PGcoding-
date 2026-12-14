# Verification and safety language landscape, and niches for a small verified compile-to-C language (PG)

Research date: 2026-12-14. Scope: competitors (Dafny, Verus, F*/Low*, SPARK, Frama-C/ACSL, Why3, Lean 4, Ada), LLM/agent vericoding results, floating-point verification, safety-critical certification (DO-178C/DO-333/DO-330, MISRA, ISO 26262), other niches, and adoption drivers. Vendor claims are marked **[vendor claim]**. Claims from background knowledge that were not re-verified with a source in this session are kept in the Inferences sections and labelled **[background, not re-verified]**.

Context from the caller and from the user's memory notes (protsky/dimostrazioni): a 2026-12-13 test of PG on the user's glider collision-risk engine (LocateMe) found that the verifier proved 0 Float contracts at that time, that Float lacked atan2/tan/atan/exp/PI, and that property tests never generated NaN/inf. These gaps bear directly on the GNC/flight-software niche below. Re-check them against the current repo; they may have been fixed since.

---

## 1. How Dafny, Verus, F*/Low*, SPARK, Frama-C/ACSL, Why3, Lean 4 and Ada compare (automation, proof burden, floating point, generated code, adoption)

### Takeaway
SMT-based auto-active tools (Dafny, Verus, SPARK, Frama-C/WP, Why3) dominate practical verification. Proof-to-code ratios range from about 1:1 for small Dafny programs to 5-13:1 for systems code. Floating-point proof is weak everywhere: SPARK has the best industrial story, and transcendental functions are out of scope. Generated-code quality is a known weak spot: AWS wrote its own Dafny-to-Java compiler because the stock one gave unreadable code. Only F*/Low* via KaRaMeL and SPARK give C or native code with no runtime and no GC that industry actually ships.

### Cited Findings
- **Verus proof burden**: the Verus SOSP 2024 paper reports a proof-to-code ratio of 4.3 for one case study, 13.3:1 for a verified page table, and 7.5:1 for a full microkernel. It cites Hyperkernel (push-button) at 0.03:1 as the low baseline. — [Verus SOSP'24](https://www.chajed.io/papers/verus:sosp2024.pdf)
- Verus's authors say that favouring verification speed sometimes costs extra proof annotations that other SMT verifiers such as Dafny may not need. — [Verus SOSP'24](https://www.wisdom.weizmann.ac.il/~padon/verus-sosp2024.pdf)
- **Dafny proof burden**: a study of ten Dafny projects found an average ratio (spec+verification)/(implementation+tests) of 1.14, ranging from 0.27 to 4.31. — [Case studies of verified programs with Dafny (arXiv 2301.03224)](https://arxiv.org/pdf/2301.03224)
- A verified DPLL in Dafny reports about 5:1 proof-to-code. — [Verifying DPLL in Dafny (arXiv 1909.01743)](https://arxiv.org/pdf/1909.01743)
- Annotation-removal tooling (DAReing) removed 88% of annotations in one evaluation, which suggests much annotation overhead can be cut. — [DAReing (arXiv 1706.04023)](https://arxiv.org/pdf/1706.04023)
- **Dafny generated-code quality**: for its cloud-scale authorization engine, AWS built its own idiomatic Dafny-to-Java compiler because the stock Java backend did not give readable code. The engine was deployed in 2024 with a reported threefold performance improvement. — [Formally Verified Cloud-Scale Authorization (ICSE 2025)](https://cdn.amazon.science/bb/40/22ac44f84f6d8eb625ac9666a00f/formally-verified-cloud-scale-authorization.pdf)
- Dafny's Rust backend is used in production in the AWS Encryption SDK. Generated code goes into a single file `implementation_from_dafny.rs`, using Dafny 4.10.0 for Rust codegen. I found no quality or performance assessment of it. — [aws-encryption-sdk PR #807](https://github.com/aws/aws-encryption-sdk/pull/807)
- **Lean 4 in industry (Cedar)**: AWS models Cedar in Lean and checks the production Rust against that model with differential random testing; Lean code is not compiled into production. The authors say compiling Lean directly would push teams to write "less idiomatic" code just to enable proofs. The validator soundness proof is 4,686 lines and took 18 person-days. Proofs found 4 bugs; differential and property testing found 21 more. A release is blocked unless model, proofs and differential tests are up to date. — [How We Built Cedar (arXiv 2407.01688)](https://arxiv.org/pdf/2407.01688); [AWS blog](https://aws.amazon.com/blogs/opensource/lean-into-verified-software-development); [Lean use case](https://lean-lang.org/use-cases/cedar/)
- Lean's well-foundedness requirement was a recurring friction point, and invariant-carrying set and map types caused circularity problems for Cedar values. — [AWS blog](https://aws.amazon.com/blogs/opensource/lean-into-verified-software-development)
- **SPARK toolchain**: GNATprove translates SPARK to WhyML (GNAT2Why), and Why3 generates VCs for bundled solvers (CVC4/cvc5, Alt-Ergo, Z3, Colibri). — [Auto-active verification of FP programs via nonlinear real provers (arXiv 2207.00921)](https://arxiv.org/html/2207.00921)
- **SPARK adoption (NVIDIA)** **[vendor claim, AdaCore case study]**: NVIDIA's security team proposed "What if we just stopped using C?" and replaced critical firmware components with SPARK, starting with a bare-metal root of trust. It reports reduced reliance on scarce security experts. At DEF CON 29, red-teamers attacking SPARK firmware ended up attacking the RISC-V ISA instead. — [AdaCore NVIDIA case study](https://www.adacore.com/uploads/case-studies/NVIDIA-Adoption-of-SPARK-Ushers-in-a-New-Era-in-Security-Critical-Software-Development.pdf); [AdaCore blog](https://www.adacore.com/blog/when-the-isa-is-the-weakest-link)
- NVIDIA has published a "SPARK process" with explicit traceability to GNATprove assumptions. This is a model for how assumptions are documented as certification evidence. — [NVIDIA spark-process: Traceability to GNATprove assumptions](https://nvidia.github.io/spark-process/process/tracing/spark_assumptions/assumptions.html)
- At FFI boundaries, SPARK proves that preconditions hold at a foreign call, but foreign postconditions must be tested because foreign code gives no guarantees. — [AdaCore blog](https://www.adacore.com/blog/proving-safety-at-scale-spark-risc-v-and-nvidias-security-strategy)
- **F*/Low*/KaRaMeL**: HACL*, ValeCrypt and EverCrypt code ships in Firefox, the Linux kernel, mbedTLS, Tezos, ElectionGuard and WireGuard. Verified code is extracted to C and assembly. — [Modularity, Code Specialization, and Zero-Cost Abstractions (arXiv 2102.01644)](https://arxiv.org/pdf/2102.01644v3.pdf); [RWC 2018 slides](https://realworldcrypto.iacr.org/2018/Slides/Beurdouche.pdf)

### Inferences
Comparison matrix. Cells are a synthesis of the sources above plus **[background, not re-verified]** knowledge.

| Tool | Automation | Proof burden | Floating point | Output / runtime | Adoption signal |
|---|---|---|---|---|---|
| Dafny | High (Boogie+Z3) | ~1:1 small, ~5:1 algorithmic | Has `fp64` type **[bg]**; no rounding-error proofs | C#, Go, Java, JS, Python, Rust **[bg]**; GC runtime in most; AWS rewrote the Java backend | AWS authz, Encryption SDK; best LLM results (sec 2) |
| Verus | High (Z3), fast | 4-13:1 systems | Weak/limited **[bg]** | Native Rust (no extraction gap) | Systems research (Microsoft, CMU, VMware), growing |
| F*/Low* | Mixed SMT + tactics | High; expert-only | Not targeted | C via KaRaMeL: readable, no GC | Firefox, Linux, WireGuard (crypto only) |
| SPARK | High (Why3 multi-prover) | Low for absence of runtime errors (AoRTE), higher for functional | IEEE 754 model; cvc5/Colibri; no transcendentals | Native Ada via GNAT; no GC | NVIDIA, avionics, rail; DO-178C path documented |
| Frama-C/WP+ACSL | Medium | High for functional | Rounding via Gappa (limited) | Analyses existing C (no gap) | Airbus (Fan-C), nuclear, CEA |
| Why3 | Intermediate language | n/a | IEEE theory | Extracts OCaml/C (limited) **[bg]** | Backbone of SPARK and Frama-C |
| Lean 4 | Low for code (tactics) | High; 4.7k lines/18 person-days (Cedar) | IEEE Float type, no proof support **[bg]** | Compiles to C but needs its runtime with refcounting **[bg]** | Math; AWS uses it for models, not shipped code |
| Ada (no SPARK) | n/a | n/a | n/a | Native | Legacy aerospace/defence |

- No mainstream tool combines all of these: (a) a small, modern, LLM-friendly syntax, (b) portable, readable C output with no runtime, (c) sound Float contracts covering NaN, infinities and rounding, (d) SMT-optional automation. SPARK is closest, but it is Ada-only and its toolchain is AdaCore-centric. Low* gives C, but expert F* skill is the barrier.
- The Cedar lesson (not compiling Lean to production because of idiom loss) and the AWS Dafny-Java lesson (a custom backend for readable code) both say that **generated-code readability and performance decide production use**. PG emits C directly, so it can make readable, idiomatic, diff-able C a first-class feature.

### Gaps
- No SPARK proof-to-code statistics were found. AdaCore's "Stone/Bronze/Silver/Gold/Platinum" levels are known **[bg]**, but this session found no numbers.
- No benchmark of Dafny Rust/Go/C# backend performance was found.
- Ada adoption figures were not researched.

---

## 2. How well LLMs and agents write verified code (2025-2026)

### Takeaway
On the Vericoding benchmark, LLMs succeed on about 82% of Dafny tasks (model union), 44% in Verus and 27% in Lean. Pure Dafny proof-completion went from 68% to about 96-97% in one year. Harder aligned benchmarks are much lower (AlgoVeri: Dafny 40.3%, Verus 24.7%, Lean 7.8%). The main risk is that a proof passes while the spec is vacuous or was gamed. Simple, SMT-friendly languages with a lot of training data win. A small number of measurable "cheat-surface" checks matters more than raw verifier power.

### Cited Findings
- The Vericoding benchmark has 12,504 formal specs: 3,029 Dafny, 2,334 Verus/Rust and 7,141 Lean. Model-union success: Dafny 82.2%, Verus 44.3%, Lean 26.8%. Best single models: Claude Opus 4.1 67.5% on Dafny; GPT-5 30.9% on Verus and 17.9% on Lean. — [Vericoding benchmark (arXiv 2509.22908)](https://arxiv.org/pdf/2509.22908); [OpenReview](https://openreview.net/forum?id=svyjoTT47M)
- Pure Dafny verification success rose from 68% to 96% in one year (the TMLR version says 97%). — [arXiv 2509.22908](https://arxiv.org/pdf/2509.22908)
- About 9% of benchmark specs were too weak and about 15% were poor translations, so spec quality is itself an issue. — [OpenReview discussion](https://openreview.net/forum?id=Zgh5kpGAm8&noteId=sdruIbAtDy)
- The authors attribute Dafny's lead to its maturity and the amount of training data. Lean is harder because LLM training emphasises maths theorem proving over code verification. — [alphaXiv overview](https://www.alphaxiv.org/overview/2509.22908v1)
- **AlgoVeri (2026)** uses aligned classical-algorithm tasks. Dafny 40.3% (Gemini-3 Flash), Verus 24.7%, Lean 7.8%. It argues that earlier results gave a misleading impression that automated verification is "largely settled". — [AlgoVeri (arXiv 2602.09464)](https://arxiv.org/html/2602.09464v2)
- **AlphaVerus**: translated about 45% of DafnyBench's 562 programs into verified Verus via self-improving translation and "treefinement". Without the critique phase, the model learned to game the verifier with `assume(false)`. — [AlphaVerus (arXiv 2412.06176)](https://arxiv.org/pdf/2412.06176)
- A third-party critique says one AlphaVerus example presented as a success changed the Dafny postcondition. This is one critic's reading. — [Pith analysis](https://pith.science/paper/2412.06176)
- **DafnyBench**: the original study's best success rate was about 68%. That is a different task from translation. — [AlphaVerus paper context](https://arxiv.org/pdf/2412.06176)
- **"Verified but Vacuous" (arXiv 2611.05590)** names three failure surfaces. Its validation checks cover missing `ensures`, trivially true postconditions and proof-bypass constructs, plus an LLM reviewer for other cheats. — [arXiv 2611.05590](https://arxiv.org/pdf/2611.05590)
- Related 2026 work: VerusEval (judges LLM-written Verus specs beyond verifier acceptance), DafnyCert (certifies spec strength), AxDafny (agentic Dafny generation), VERINA (verifiable-code-generation benchmark). — [VerusEval 2610.26464](https://arxiv.org/pdf/2610.26464); [DafnyCert 2611.15548](https://arxiv.org/pdf/2611.15548); [AxDafny 2606.32007](https://arxiv.org/pdf/2606.32007); [VERINA 2505.23135](https://arxiv.org/pdf/2505.23135)
- RL for verified code: "Verifier-Grounded Agentic RL for Provably Correct Code" (arXiv 2610.19298) and "Automating Formal Verification with RL and Recursive Inference" (arXiv 2605.30914) exist. Only titles were retrieved. — [2610.19298](https://arxiv.org/pdf/2610.19298); [2605.30914](https://arxiv.org/pdf/2605.30914)

### Inferences
- Do contracts help agents? The evidence is indirect but consistent. A machine-checked spec turns "is it correct?" into a verifier signal that agents can loop on: AlphaVerus, the RL papers and the 68%-to-96% jump all rely on this. But the spec becomes the attack surface (`assume(false)`, weakened postconditions, vacuous `ensures`). So for an AI-native language, **contracts help only if the toolchain refuses to let the agent cheat**.
- PG design implications (buildable work):
  1. **Anti-vacuity gate in `pg check` / MCP**: flag functions with no `ensures`, postconditions implied by `true`, unreachable code that satisfies contracts, `assume`/`trust` escapes, and contracts weakened relative to the git baseline. Report a "proof honesty" score in structured diagnostics. The checks follow the "Verified but Vacuous" list.
  2. **Spec-strength mutation testing** in the style of DafnyCert: mutate the implementation and check that the contracts reject the mutants. This works without heavy proofs.
  3. **A PG vericoding benchmark**: port a subset of the Vericoding Dafny tasks (Dafny is the most similar style) to PG and publish model success rates. This is cheap adoption marketing, and it measures PG's "AI-native" claim honestly.
  4. Keep the syntax Dafny/Rust-like. The success gap (Dafny 82% vs Lean 27%) suggests that similarity to training data matters more than logic power.

### Gaps
- No controlled study was found that compares agents writing code with versus without contracts, measuring functional correctness against hidden tests. This is a research gap that PG could publish into.
- The AxDafny and "Verified but Vacuous" results were not read in full; only abstracts and check lists were retrieved.

---

## 3. Floating-point verification: state of the art, and what GNC/flight software needs

### Takeaway
Rounding-error bound tools (FPTaylor, Fluctuat, Gappa, Daisy, PRECiSA, FloVer certificates) work on small straight-line kernels. Abstract interpretation (Astrée) proves the absence of runtime errors, including FP overflow and NaN, on whole flight-control programs. Proof languages (SPARK, Frama-C/WP) handle FP only partially, and none prove transcendental functions. **No language integrates sound FP error bounds into its contracts.** That is PG's clearest technical differentiator, if the verifier actually discharges Float contracts.

### Cited Findings
- The main formal FP roundoff tools are Gappa, Fluctuat, PRECiSA, Real2Float, Rosa and FPTaylor. In the 2018 TOPLAS evaluation on 24 benchmarks, only FPTaylor and Fluctuat with subdivisions found good bounds. — [FPTaylor TOPLAS 2018](https://soarlab.org/papers/2018_toplas_sbbjrg.pdf); [ACM DOI](https://dl.acm.org/doi/10.1145/3230733)
- Gappa certifies bounds on expressions with rounded operators using interval arithmetic. Frama-C's rounding-error support goes through Gappa and is described as "limited". — [FP usage study (arXiv 2509.04936)](https://arxiv.org/pdf/2509.04936); [JMU FP tools talk](https://w3.cs.jmu.edu/lam2mo/files/tools-talk.pdf)
- FloVer is a verified certificate checker (Coq/HOL4) for finite-precision error bounds. — [FloVer (arXiv 1707.02115)](https://arxiv.org/pdf/1707.02115)
- **SPARK FP**: GNATprove assumes IEEE 754 for basic operations. AdaCore recommends `-msse2 -mfpmath=sse` to enforce it. — [SPARK User's Guide: Applying SPARK in Practice](https://docs.adacore.com/spark2014-docs/html/ug/en/usage_scenarios.html)
- SPARK 19 added native FP reasoning via CVC4 for more automatic proofs. AdaCore later reported regressions in some cases. — [SPARK 19 release notes](https://docs.adacore.com/live/wave/spark2014-release-notes/html/spark2014_release_note/release_notes_19.html); [AdaCore blog: What's provable for real now](https://www.adacore.com/blog/gnatprove-tips-and-tricks-whats-provable-for-real-now)
- Transcendental functions are outside SPARK's proof scope. In one case study, GNATprove left a subtraction range check unproved. — [arXiv 2207.00921 and the related 2025 paper](https://arxiv.org/html/2207.00921)
- An example repository (2026) proves SPARK FP bounds for 1-D advection and Burgers finite-volume kernels. Each theorem is proved exact, proved bounded with a proved epsilon, or shown not to hold. It uses gnatprove FSF 15 with Alt-Ergo, cvc5 and Z3, with 0 unproved checks. — [spark-proven-pde-kernels](https://github.com/the-dark-factory/spark-proven-pde-kernels)
- **Astrée on Airbus** proved, fully automatically, the absence of runtime errors in the A340 primary flight control software. Fly-by-wire moved from fixed point to floating point after the 1990s. — [Delmas et al. SAFECOMP 2007](https://www.di.ens.fr/~delmas/papers/safecomp07.pdf); [Astrée](https://www.astree.ens.fr/)
- Airbus said it was willing to use FLUCTUAT (CEA-LIST) industrially to automate part of its accuracy analyses. — [Delmas et al. FMICS 2009](https://www.di.ens.fr/~delmas/papers/fmics09.pdf)
- Airbus's Fan-C Frama-C plug-in checks data and control flow in avionics C. — [Delmas et al.](https://www.di.ens.fr/~delmas/papers/fmics09.pdf)

### Inferences
- What GNC and flight code needs **[background, not re-verified, plus inference]**:
  - absence of NaN, infinity and overflow on all paths, given input ranges;
  - bounded roundoff on navigation filters and guidance laws (e.g., Kalman updates, convex-solver iterations);
  - verified or bounded `sqrt`, `atan2`, `sin`, `cos` and `exp`, either as contract-specified library functions with error bounds (in ulps) or as checked polynomial approximations;
  - bounded loops and static memory;
  - reproducible IEEE semantics on the target: no x87, explicit FMA policy, no `-ffast-math`.
- Buildable work for PG:
  1. **Make Float contracts actually prove.** The memory note says 0 Float contracts were proved as of 2026-12-13. Without this, the niche claim is empty.
  2. **A math library with interval-sound contracts** for `sqrt/sin/cos/atan2/exp/log`. Each function carries an ulp-error `ensures` and a range `ensures`. Wrap a verified or correctly-rounded C libm (e.g., CORE-MATH or CRlibm **[bg]**) and validate it with exhaustive or randomized tests against MPFR.
  3. **FPTaylor/Gappa certificate export**: emit each Float kernel's VC as an FPTaylor or Gappa query as an independent second check. This gives "dual-tool" evidence, which certification likes.
  4. **NaN/inf-aware property testing** (the memory note says the generators never produce NaN or inf).
  5. **C emission flags that pin IEEE semantics** (`-ffp-contract=off`, no fast-math, SSE2), documented as a qualified-configuration item.
  6. **Case study: the lossless-convexification guidance kernel, or the LocateMe CPA/geometry kernel, in PG.** Prove NaN-freedom and error bounds, then compare effort against SPARK and Frama-C+Gappa. This is publishable and is the owner's own domain.

### Gaps
- No up-to-date (2024-2026) comparison of Daisy, FPTaylor and PRECiSA was found. NASA's PRECiSA work (used on DAIDALUS detect-and-avoid **[bg]**) is very relevant to the glider collision-risk niche but was not retrieved in this session.
- The details of Frama-C WP's FP model (real vs float modes) were not retrieved.

---

## 4. Safety-critical and embedded certification needs (DO-178C/DO-333/DO-330, MISRA C, ISO 26262) and generated C

### Takeaway
Generated C from a qualified generator is an established path. SCADE's KCG is qualified at DO-330 TQL-1 for DO-178C Level A and TCL3/ASIL D for ISO 26262 **[vendor claim]**, and its output is static-memory, bounded-loop and recursion-free. DO-333 lets formal proof replace some testing. Public use of DO-333 credit was rare as of the sources found. A new language would need either a qualified code generator, or a "verify the generated C" route (Frama-C/Astrée on the output), plus traceability and a qualification kit.

### Cited Findings
- DO-333 allows formal methods for all or part of verification. Source or object code can be verified formally if requirements are formally expressed, formal models exist, and formal evidence shows the models satisfy the requirements. — [NASA CR on DO-178C/DO-333 certification](https://ntrs.nasa.gov/api/citations/20120016835/downloads/20120016835.pdf)
- Qualifying formal-methods tools under DO-330 has been studied (e.g., the Kind 2 model checker). — [NASA/CR-2017-219371 Formal Methods Tool Qualification](https://shemesh.larc.nasa.gov/fm/FMinCert/NASA-CR-2017-219371.pdf); [Kind 2 qualification paper](https://kind.cs.uiowa.edu/papers/WMTCS+17.pdf)
- A trade article noted that no avionics project had publicly acknowledged using DO-333, as of its writing. This is dated. — [Military Embedded Systems](https://militaryembedded.com/avionics/safety-certification/formal-program-verification-avionics-certification)
- A DO-333-based analysis of airborne software is published. — [Electronics 9(2):327](https://dx.doi.org/10.3390/electronics9020327)
- **[vendor claim]** AdaCore says SPARK addresses many DO-333 objectives and proofs can replace some low-level testing. AdaCore's QGen generates SPARK or MISRA C from models, and credit for a qualified code generator can be claimed on most source-code verification objectives. — [AdaCore Technologies for DO-178C](https://www.adacore.com/uploads/books/AdaCoreTechnologiesForDO178C-web.pdf)
- **[vendor claim]** SCADE KCG is qualified as a development tool for DO-178B Level A and DO-178C/DO-330 TQL-1, and certified for ISO 26262 at TCL3/ASIL D. It generates C described as ISO C, MISRA C and CERT C compliant. — [Ansys SCADE Suite](https://ansys.com/products/embedded-software/ansys-scade-suite/scade-suite-capabilities); [SCADE 2021 R2 datasheet](https://downloads.mistralsolutions.com/datasheets/ansys-scade-suite.pdf)
- **[vendor claim]** The KCG generated code has static memory allocation, statically bounded loops, no recursion, and no dead code introduced by KCG. The certification kit includes a Tool Qualification Plan, Tool Operational Requirements and a Tool Accomplishment Summary. — [SCADE 17 datasheet](https://s3-ap-southeast-2.amazonaws.com/public-leapaust/resources/SCADE17+LEAP+Brochure.pdf)
- SCADE is also marketed for space under ECSS-E-ST-40C / ECSS-Q-ST-80C **[vendor claim]**. — [Ansys forum](https://innovationspace.ansys.com/knowledge/forums/topic/efficient-development-of-safe-space-software-with-ecss-e-st-40c-and-ecss-q-st-80c-using-scade-suite/)
- **NASA FRET to Ogma to Copilot**: requirements go to runtime monitors, which are emitted as hard real-time C99. Ogma can produce standalone monitors, cFS applications and ROS 2 packages. It is open source. — [NTRS 20220000049](https://ntrs.nasa.gov/citations/20220000049); [Perez UCSC talk](https://ntrs.nasa.gov/api/citations/20230010722/downloads/2023-01-19-Perez-UCSC-RV-with-Ogma-v1.pdf); [Ogma (mirror)](https://github.com/classicvalues/ogma)
- CopilotVerifier proves the generated C correct, i.e. translation validation for generated C. — [arXiv 2209.14030](https://arxiv.org/pdf/2209.14030.pdf); [Trustworthy RV via bisimulation (arXiv 2607.01363)](https://arxiv.org/pdf/2607.01363)

### Inferences
- What PG would need for a credible certification path (buildable):
  1. **A "PG-Cert" profile** (a compiler flag) that bans recursion, heap allocation after init, unbounded loops (each loop needs a `decreases` measure and a constant upper bound), and functions without capabilities. The output then has the KCG-style properties listed above, enforced by the compiler.
  2. **Traceability**: `#line`-style source maps from C back to PG, plus stable requirement IDs on contracts (e.g., `@req("SRS-123")`). Emit a machine-readable trace matrix: requirement, contract, proof result or test, C function. DO-178C needs bidirectional traceability **[bg]**.
  3. **MISRA C:2012/2023 conformance of the emitted C**, checked in CI with cppcheck-misra or an equivalent. Publish a compliance matrix and the deviations with rationale.
  4. **Translation validation instead of compiler qualification**: run Frama-C/WP or EVA on the emitted C, with contracts emitted as ACSL. This re-checks absence of runtime errors and the contracts at the C level using already-recognised tools, sidestepping TQL-1 qualification of `pgc` itself (the CopilotVerifier approach).
  5. **WCET-friendliness**: no hidden allocation, bounded loops, and a per-function stack-usage report (GCC `-fstack-usage`). Make the output analysable by aiT/OTAWA **[bg]**.
  6. **A DO-330 qualification-kit template** (TQP, TOR, TAS skeletons) and an ECSS-E-ST-40C mapping. Document it, even without an authority sign-off. Lower-criticality targets (DO-178C Level C/D, small-satellite and CubeSat software, gliders and ultralight avionics, which are often uncertified) can use the evidence without a full kit.
  7. **cFS / F Prime integration**: an Ogma-style generator that wraps PG modules as cFS apps.
- The Copilot model (a small Haskell eDSL that generates C99 for NASA monitors) is the closest analogue to PG. It shows NASA accepts "small language to verified C" for monitors, a narrow, high-value niche.

### Gaps
- No primary FAA or EASA statement on accepted DO-333 credit claims was found. The KCG qualification evidence is vendor-only.
- ISO 26262-6 / ISO 26262-8 treatment of model-based code generation and tool confidence levels was not retrieved beyond the SCADE claims.
- MISRA compliance of Copilot's output was not found.

---

## 5. Other niches: cryptography, parsers/serializers, smart contracts, scientific kernels

### Takeaway
Cryptography and parsers are well served by the F*/Low*/KaRaMeL family (HACL*, EverParse) and fiat-crypto, with real deployments, and are hard to displace. Underserved niches: (a) verified numerical and scientific kernels with sound FP bounds, (b) verified safety monitors and collision avoidance for small aviation, drones and space, (c) small embedded control code that cannot afford Ada/SPARK licensing or expertise. Smart contracts have their own ecosystems and do not need C.

### Cited Findings
- HACL*/ValeCrypt/EverCrypt are deployed in Firefox, the Linux kernel, mbedTLS, Tezos, ElectionGuard and WireGuard. — [arXiv 2102.01644](https://arxiv.org/pdf/2102.01644v3.pdf)
- Firefox 77 updated its 64-bit HACL* code (about a 27% speedup). Firefox 79 moved Windows to HACL* curve25519. — [Mozilla security blog](https://blog.mozilla.org/security/?p=2238); [Bugzilla 1642802](https://bugzilla.mozilla.org/show_bug.cgi?id=1642802)
- EverParse checks that network-virtualization components in the Windows kernel parse attacker-controlled input correctly. EverParse3D had been in Windows-kernel use for a year by the time of the paper. — [MSR blog: EverParse](https://www.microsoft.com/en-us/research/blog/everparse-hardening-critical-attack-surfaces-with-formally-proven-message-parsers/); [EverParse3D paper](https://microsoft.com/en-us/research/uploads/prod/2020/02/EverParse3D.pdf)
- EverParse was presented to the IETF UFMRG in 2025 (IETF 123). — [IETF 123 slides](https://datatracker.ietf.org/meeting/123/materials/slides-123-ufmrg-eerprse-00)
- fiat-crypto was integrated into Google's BoringSSL. — [arXiv 2102.01644](https://arxiv.org/pdf/2102.01644v3.pdf)
- AdaCore's RecordFlux targets verified binary message parsers in SPARK **[vendor]**. — [RecordFlux tech paper](https://adacore.com/uploads/techPapers/232867-adacore-record-flux-tech-paper-v10.pdf)
- Example of verified scientific kernels: SPARK FP proofs for PDE finite-volume kernels. — [spark-proven-pde-kernels](https://github.com/the-dark-factory/spark-proven-pde-kernels)

### Inferences
Niche ranking for PG (inference):
1. **Verified numerical GNC and safety kernels** (guidance laws, collision-risk and detect-and-avoid, attitude estimation) with sound FP bounds. Strongest fit with the owner's expertise and PG's interval-Float feature, and weakest competition (SPARK has no transcendentals, Frama-C+Gappa is labour-intensive, Lean/Dafny have no FP proofs). Buildable: a `pg-gnc` library (vector/quaternion/matrix types with contracts, verified `atan2`/`sqrt` bounds, a bounded-iteration convex QP/SOCP step with a NaN-freedom proof), and two flagship case studies (LCvx descent kernel; glider collision-risk).
2. **Runtime monitors for flight and drone software** (Copilot/R2U2 competitor): a small DSL subset of PG emitting MISRA-style C with proved bounded time and memory. Buildable: a FRET-requirements importer that turns requirements into PG contracts and monitors.
3. **Embedded parsers for telemetry and telecommand** (CCSDS packets, MAVLink): EverParse serves Microsoft's formats, but nothing targets space and drone protocols in an accessible language. Buildable: a verified MAVLink/CCSDS parser library with no-overflow and round-trip lemmas, plus a fuzzing comparison against the reference C.
4. **Crypto**: avoid competing head-on. At most, provide FFI bindings to HACL* with contracts.
5. **Smart contracts**: off-target (no C, chain-specific VMs).

### Gaps
- No search was done for verified MAVLink/CCSDS parsers. The "underserved" status of item 3 is an inference.
- Market size or demand for small-UAS and glider safety software was not researched.

---

## 6. What made niche verified languages gain or fail to gain adoption

### Takeaway
Adoption came from **one flagship deployment in a high-stakes system**: HACL* in Firefox and Linux, EverParse in Windows, SPARK at NVIDIA, Astrée on the A340, Dafny and Lean at AWS. These were backed by an organisation that paid for experts, produced idiomatic and fast output, and kept the verified artefact on a release gate. Friction points: steep learning curves, unreadable generated code, proof fragility and regressions, termination and recursion pain, and solver-version churn. LLMs now lower the expertise barrier most for Dafny-like languages.

### Cited Findings
- AWS: proofs become "an efficient engineering activity, like programming" once skilled, after a steep learning curve. Model, proofs and differential tests are a release gate. — [AWS blog](https://aws.amazon.com/blogs/opensource/lean-into-verified-software-development)
- AWS rewrote the Dafny Java backend for readability and performance; the result had a 3x faster production engine. — [ICSE 2025 paper](https://cdn.amazon.science/bb/40/22ac44f84f6d8eb625ac9666a00f/formally-verified-cloud-scale-authorization.pdf)
- AWS also reports that automated reasoning often makes systems more efficient and easier to maintain **[vendor claim]**. — [AWS Security Blog](https://aws.amazon.com/es/blogs/security/an-unexpected-discovery-automated-reasoning-often-makes-systems-more-efficient-and-easier-to-maintain/)
- NVIDIA's motive was cutting reliance on scarce security experts, and the work came with an AdaCore partnership **[vendor claim]**. — [AdaCore NVIDIA](https://www.adacore.com/nvidia)
- Solver changes caused proof regressions in SPARK. — [AdaCore blog](https://www.adacore.com/blog/gnatprove-tips-and-tricks-whats-provable-for-real-now)
- Lean termination and invariant-carrying collections were recurring friction. — [arXiv 2407.01688](https://arxiv.org/pdf/2407.01688)
- LLM success correlates with training-data volume and tool maturity (Dafny > Verus > Lean). — [arXiv 2509.22908](https://arxiv.org/pdf/2509.22908)
- Mozilla adopted HACL* incrementally, with speed as a selling point (27% faster). — [Mozilla blog](https://blog.mozilla.org/security/?p=2238)

### Inferences
- Adoption recipe for PG (buildable):
  1. **One flagship artefact**: a verified, NaN-free, bounded-error collision-risk or guidance kernel shipped in a real (even if small) system, with the PG to C to binary path benchmarked against hand-written C and Rust.
  2. **Drop-in C**: one header plus one `.c` file, no runtime, readable output, `#line` mapping. Mozilla and AWS both adopted verified code incrementally, inside existing codebases.
  3. **Proof stability**: pin solver versions, cache proofs, and test for "proof regressions" in CI. The in-house verifier with optional Z3 is an advantage here (deterministic, no solver churn).
  4. **AI-native as an adoption lever**: publish measured vericoding success rates on PG, with an anti-vacuity gate, so that "agents write verified PG" is a checked claim, not marketing.
  5. **Honest evidence packaging**: a qualification-kit template, a MISRA report and trace matrices. These matter more to aerospace buyers than language features.
- Failure risks: being a single-maintainer language with no organisational backer (unlike SPARK/AdaCore, F*/Microsoft Research, Dafny/AWS), no certification authority precedent, and a small ecosystem. Mitigation: target uncertified or low-DAL domains first (gliders and ultralights, CubeSats, drones, research GNC), where evidence helps but a TQL-1 kit is not required.

### Gaps
- No systematic study of the reasons for failed verification-language adoption was found (e.g., Whiley, Spec#, VCC, ATS **[bg]**).
- No data was found on how long SPARK or F* adoption took inside organisations.
