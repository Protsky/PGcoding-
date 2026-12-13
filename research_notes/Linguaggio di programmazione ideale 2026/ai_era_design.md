# Language design in the age of AI coding assistants / LLM agents (2025-2026)

Notes for designing a "perfect" new programming language. Evidence (benchmarks, papers, measured data) is kept apart from opinion (designers, practitioners, vendors) in each section. Research ran on 2026-12-13 with about 20 search/fetch calls. Several figures come from search snippets or secondary write-ups; this is flagged where it applies.

## 1. Evidence on LLM code-generation accuracy by language (typed vs dynamic, benchmarks, Octoverse)

### Takeaway
The best measured evidence is about type errors, not about "typed languages in general." In LLM-generated TypeScript, about 94% of compilation errors are type-check failures, and constraining decoding with the type system cuts compilation errors by more than half. Older broad benchmarks (MultiPL-E) found no effect of static typing on pass rates. The TypeScript surge in Octoverse 2025 is real, but GitHub's link to AI is a correlation, not a measured cause.

### Cited Findings
**Evidence (measured)**
- In August 2025 TypeScript passed Python and JavaScript to become the most used language on GitHub by distinct monthly contributors: 2,636,006 contributors, about +66% YoY. GitHub calls it "the most significant language shift in more than a decade" and ties it to "correlations between the rapid adoption of AI tools and evolving language preferences." — [GitHub Octoverse 2025](https://github.blog/news-insights/octoverse/octoverse-a-new-developer-joins-github-every-second-as-ai-leads-typescript-to-1/)
- Confounders behind the TypeScript rise: framework defaults (Next.js, Astro scaffold TypeScript). Python still leads AI work; nearly half of new AI repos in 2025 started in Python. — [Octoverse 2025](https://github.blog/news-insights/octoverse/octoverse-a-new-developer-joins-github-every-second-as-ai-leads-typescript-to-1/); [Visual Studio Magazine](https://visualstudiomagazine.com/Articles/2025/10/31/TypeScript-Tops-GitHub-Octoverse-as-AI-Era-Reshapes-Language-Choices.aspx)
- Other Octoverse follow-up figures: JavaScript grew 24% YoY; shell-script usage in AI-generated projects rose 206% (attributed to AI lowering friction); 1.1M+ public repos use LLM SDKs; about 80% of new GitHub developers use Copilot in their first week. — [GitHub blog, A. Griffiths](https://blog.github.com/news-insights/octoverse/how-ai-is-reshaping-developer-choice-and-octoverse-data-proves-it/)
- Type-constrained decoding (Mündler, He, Wang, Sen, Song, Vechev; PLDI 2025, DOI 10.1145/3729274) builds prefix automata plus type inference and a search over inhabitable types, so the LLM can only emit well-typed TypeScript. It cuts compilation errors by more than half: -75.3% on HumanEval synthesis and -52.1% on MBPP translation. It also improves functional correctness. — [arXiv 2504.09246](https://arxiv.org/abs/2504.09246); [PLDI 2025 page](https://pldi25.sigplan.org/details/pldi-2025-papers/25/)
- Same paper: about 94% of compilation errors in LLM-generated TypeScript were type-check failures, and only about 6% were syntax errors. Syntax-only constrained decoding therefore leaves most errors in place. — [arXiv 2504.09246v2 PDF](https://arxiv.org/pdf/2504.09246v2.pdf)
- An earlier version by the same group (ICLR 2025 workshop) reports a 70.9% average reduction in compilation errors and +16.2% functional correctness. The numbers differ by setup and version. — [ICLR 2025](https://iclr.cc/virtual/2025/34835)
- MultiPL-E (HumanEval/MBPP translated into 18+ languages, Codex/InCoder era, 2022): "static type-checking neither helps nor hinders code generation model performance." Codex did best on JavaScript and equally well on C++, Scala and TypeScript. Results were sensitive to prompt design. — [MultiPL-E, arXiv 2208.08227](https://arxiv.org/pdf/2208.08227)
- SWE-bench Multilingual (300 tasks, 9 languages; C 30, C++ 12, Go 42, Java 43, JS/TS 43, PHP 43, Ruby 44, Rust 43). At launch, SWE-agent with Claude 3.7 Sonnet scored about 43% overall, with Rust the highest resolve rate and C/C++ the lowest. — [swebench.com/multilingual](https://swebench.com/multilingual); [leaderboard](https://swebench.com/multilingual-leaderboard.html)
- One third-party per-language breakdown on SWE-bench Multilingual: Rust 74.4%, Java 72.9%, C 60.0%, Go 34.1% (baseline agent). With 12-44 tasks per language, this is noisy. — [SWE-Trail, arXiv 2611.02074](https://arxiv.org/pdf/2611.02074) (via search snippet)
- Multi-SWE-bench (ByteDance; Java, TS, JS, Go, Rust, C, C++) reports much lower scores, about 12% for the best agent on Rust. It is a different benchmark and should not be mixed with SWE-bench Multilingual. — [arXiv 2504.02605](https://arxiv.org/pdf/2504.02605)

**Opinion**
- Andrea Griffiths (GitHub): strong typing gives AI "much clearer constraints," but passing type checks "isn't the same as expressing correct business logic." She cites no study for the first claim. — [GitHub blog](https://blog.github.com/news-insights/octoverse/how-ai-is-reshaping-developer-choice-and-octoverse-data-proves-it/)
- Anders Hejlsberg (TypeScript lead): when humans and machines both write code, types act as verification rather than overhead ("truth checkers"). He also says the language best suited to AI is the one AI saw most in training. — [GitHub blog interview](https://github.blog/developer-skills/programming-languages-and-frameworks/typescripts-rise-in-the-ai-era-insights-from-lead-architect-anders-hejlsberg); [Pragmatic Engineer podcast](https://newsletter.pragmaticengineer.com/p/typescript-c-and-turbo-pascal-with) (secondary summary)

### Inferences
- The defensible claim is narrower than "typed languages are better for LLMs." When a type checker exists, it catches most of the mechanical errors LLMs make, and a type system that can be decided incrementally on prefixes can be enforced at generation time. A new language should have a type system that is (a) sound, (b) checkable incrementally on partial programs, and (c) cheap enough to run inside a decoder or agent loop.
- Rust scoring high on SWE-bench Multilingual despite less training data than C/C++ fits the "strong compiler feedback helps agents" hypothesis. The sample sizes are too small to treat this as proof.

### Gaps
- I found no controlled 2025-2026 study that isolates static vs dynamic typing on modern frontier models with training-data volume held constant. MultiPL-E is from 2022 and pre-agentic.
- I could not get exact per-language numbers from the SWE-bench Multilingual launch chart (it is an image).
- HumanEval-X and 2025-2026 MultiPL-E leaderboards were not retrieved.

## 2. Does static typing / strong compiler feedback help agents? Rust and verification languages (Lean, Dafny, Verus)

### Takeaway
Compiler-in-the-loop repair works well. The first feedback round gives the largest gain, and feedback loops shrink the gaps between models. But fixing compile errors does not ensure the program does what was intended, and raw compiler hints can mislead models. For verified code generation ("vericoding"), the language matters a lot. On one large benchmark Dafny reached 82%, Verus/Rust 44% and Lean 27% (union of models). The authors' hypothesis is that Dafny's uniform mathematical types and automation (SMT) make it the easiest target.

### Cited Findings
**Evidence: compiler feedback loops (Rust)**
- RustAssistant (Microsoft; ICSE 2025): LLM plus compiler iteration fixes real-world Rust compilation errors with peak accuracy of about 74% on errors from popular open-source repos. — [Microsoft Research](https://www.microsoft.com/en-us/research/publication/rustassistant-using-llms-to-fix-compilation-errors-in-rust-code/); [arXiv 2308.05177](https://arxiv.org/pdf/2308.05177.pdf)
- C-to-Rust feedback-loop study (late 2025): the first feedback loop has the largest effect on success. Without feedback loops, the choice of LLM strongly affects success; with them, differences between models shrink. — [arXiv 2512.02567](https://arxiv.org/html/2512.02567v1)
- SafeTrans (C-to-Rust, 2025): repair rates for failed compilations are 93.5% for GPT-4o and 89.8% for DeepSeek-V3. Models often lose the original intent and functional equivalence even when they fix compile errors. — [arXiv 2505.10708](https://arxiv.org/pdf/2505.10708)
- AdaTrans (2026): raw compiler suggestions mislead models; for example, rustc's "add `.clone()`" hint pushes models toward unnecessary cloning. The authors propose error-adaptive, retrieval-augmented repair. — [arXiv 2606.31706](https://arxiv.org/pdf/2606.31706) (via search snippet)
- Trellis (2026): builds compiler checking into agentic generation, with incremental feedback and rollback-based search, so repairs stay local within generation turns. — [arXiv 2605.15238](https://arxiv.org/pdf/2605.15238) (via search snippet)

**Evidence: verified code generation**
- "A benchmark for vericoding" (Bursuc et al., arXiv 2509.22908, Sep 2025): 12,504 formal specs (3,029 Dafny, 2,334 Verus, 7,141 Lean; 6,174 new). Union-of-models success: Dafny 82.2%, Verus 44.3%, Lean 26.8%. — [arXiv 2509.22908](https://arxiv.org/html/2509.22908v1)
- Per-model results (Dafny / Verus / Lean): Claude Opus 4.1 67.5 / 24.6 / 10.7; GPT-5 66.1 / 30.9 / 17.9; Claude Sonnet 4 64.6 / 19.9 / 11.9; Gemini 2.5 Pro 55.0 / 24.1 / 10.9; DeepSeek-chat-v3.1 36.2 / 6.1 / 0.0. — [arXiv 2509.22908](https://arxiv.org/html/2509.22908v1)
- On DafnyBench (782 tasks), state of the art rose from 68% in June 2024 (Opus 3) to 89% (Opus 4.1), and 96.8% for the union of models. — [arXiv 2509.22908](https://arxiv.org/html/2509.22908v1)
- Authors' hypotheses, not tested:
  - Verus splits ghost/spec types from native Rust types and must handle machine-level details such as overflow, which LLMs often get wrong. Verus is also newer and has less training data.
  - Lean models are trained mostly on math theorem proving, not code verification, and the scaffolding showed the proof state only five times per task.
  - Dafny benefits from uniform mathematical types.
  — [arXiv 2509.22908](https://arxiv.org/html/2509.22908v1)
- Spec-quality caveat: among successful outputs, about 9% of specs were too weak and 15% were poor translations. Adding informal natural-language descriptions gave no significant improvement. — [arXiv 2509.22908](https://arxiv.org/html/2509.22908v1)
- AlgoVeri (2026, the same classical algorithms in all three languages): Gemini-3 Flash scores Dafny 40.3%, Verus 24.7%, Lean 7.8%. The ranking matches, but absolute rates are much lower on harder, aligned tasks. — [AlgoVeri, arXiv 2602.09464](https://arxiv.org/html/2602.09464v1); figures as quoted in [Goedel-Code-Prover, arXiv 2603.19329](https://arxiv.org/pdf/2603.19329)
- Goedel-Code-Prover, a specialized Lean framework with hierarchical proof search, reaches 62.3% on the same AlgoVeri tasks, versus 7.8% for off-the-shelf Lean. Tooling and scaffolding can reverse the language ranking. — [arXiv 2603.19329](https://arxiv.org/pdf/2603.19329)

**Opinion**
- Armin Ronacher: TypeScript's ability to run code that fails type checks "can gaslight the agent." He wants a single failure mode: code either runs or fails cleanly. — [A Language For Agents, Feb 2026](https://lucumr.pocoo.org/2026/2/9/a-language-for-agents/)
- Andrej Karpathy (Software 3.0 keynote, YC AI Startup School, June 2025): the bottleneck is the generate-then-verify loop; humans should "keep AI on the leash" with small, incremental diffs and fast verification aids. — [Latent Space transcript/notes](https://www.latent.space/p/s3); [Business Insider](https://www.businessinsider.nl/keep-ai-on-the-leash-because-its-far-from-perfect-says-openais-cofounder-andrej-karpathy/)

### Inferences
- Design implications:
  - Compiler errors are an API for the agent. They should be precise, machine-readable and conservative; a "quick fix" suggestion that is locally valid but globally bad (`.clone()`) is harmful to agents.
  - Make the compiled-and-checked state the only runnable state, with no "runs despite type errors."
  - Specs and contracts should use one uniform math-friendly type layer (Dafny-style) rather than a split ghost/native world (Verus-style), or the split should be very ergonomic.
  - Verification should be automation-first (SMT) with interactive proof as a fallback. Proof state must be cheap to query in a loop.
- The fact that typed output still misses intent (SafeTrans, the weak-spec rate) argues for first-class specs, tests and contracts in the language, not just types.

### Gaps
- I did not retrieve primary details on VerusBench, Clever, DeepSeek-Prover-V2 or AlphaProof for this note. The vericoding and AlgoVeri numbers cover the main comparison.
- I found no direct head-to-head study of agent success in Rust vs Go vs Python with matched tasks and compiler-feedback ablation.

## 3. Training-data problem for new/niche languages and mitigations

### Takeaway
LLMs do measurably worse on low-resource languages (R, Racket, Julia, Zig, even Rust historically). The remedies people use are in-context docs and examples (big models), fine-tuning (small models), tool use and compiler feedback, and documentation served at inference time (llms.txt, MCP docs servers). A new language competes against the training-data advantage of incumbents, which both Lattner and Hejlsberg flag as decisive. Measured evidence that a new language can close the gap through design alone is thin.

### Cited Findings
**Evidence**
- Giagnorio et al. ("No Silver Bullet," arXiv 2501.19085, R and Racket, six LLMs): fine-tuning helps smaller models most; in-context learning helps larger models most. Very large models sometimes got worse after fine-tuning, likely because the low-resource data was too scarce. — [arXiv 2501.19085](https://arxiv.org/html/2501.19085v1); [HF summary](https://huggingface.co/papers/2501.19085)
- Survey of LLM code generation for low-resource and domain-specific languages (Joel, Wu, Fard; v3 Sep 2025): performance drops consistently for these languages, and the gap affects millions of developers, including Rust users. — [arXiv 2410.03981](https://arxiv.org/html/2410.03981v3)
- Microsoft Research (NeurIPS DL4Code 2025 workshop): tool calling works especially well for low-resource languages, sometimes beating results on high-resource ones. — [Microsoft Research](https://www.microsoft.com/en-us/research/?p=1159600) (via search snippet)
- Benchmarks for "no-resource" languages built from two recently proposed languages exist. I could not confirm the publication date. — [arXiv 2606.16827](https://huggingface.co/papers/2606.16827.md) (via search snippet)
- A compile-feedback loop narrows model differences (Section 2). This points to tight feedback as a partial substitute for prior knowledge. — [arXiv 2512.02567](https://arxiv.org/html/2512.02567v1)
- llms.txt (Jeremy Howard / Answer.AI): a markdown file at `/llms.txt` gives LLMs a curated, parseable overview of docs. v2 adds `rel="alternate" type="text/markdown"` and `rel="describedby"` links. The author reports thousands of sites, auto-generation by doc platforms, and llms.txt files from OpenAI, Anthropic and Gemini, with use concentrated in software docs that coding agents read at inference time. It has no standards-body status, and the adoption figure is self-reported. — [llmstxt.org](https://llmstxt.org/); [GitHub AnswerDotAI/llms-txt](https://github.com/AnswerDotAI/llms-txt)
- Unison ships an MCP "AI Agent Server" for agents. — [Unison docs/README](https://raw.githubusercontent.com/unisonweb/unison/trunk/README.md) (via search snippet)

**Opinion and anecdote**
- Chris Lattner (2023): an AI-era language needs abundant training data. Popular languages such as Python let LLMs perform better than niche ones, which is why Mojo is a Python superset. — [Modular blog, Jun 2023](https://www.modular.com/blog/do-llms-eliminate-the-need-for-programming-languages)
- Hejlsberg: the best language for AI is the one AI has seen most. — [Pragmatic Engineer](https://newsletter.pragmaticengineer.com/p/typescript-c-and-turbo-pascal-with) (secondary summary)
- Armin Ronacher (practitioner anecdote): Zig is under-represented in weights and changes fast, so it is usable with the right docs but "not great." Swift is well represented, but its painful build tooling still makes agents struggle. He now picks TypeScript over Python because agents do "much better with TypeScript." — [A Language For Agents](https://lucumr.pocoo.org/2026/2/9/a-language-for-agents/)

### Inferences
- Implications for a new language:
  - Familiar surface syntax lets models transfer prior knowledge; a Python-, Rust- or TS-like look beats novel notation.
  - A small, regular grammar and a stable spec avoid version churn (the Zig problem).
  - Ship official llms.txt and llms-full.txt, an MCP docs/semantic-search server and a compact "language card" for prompts from day one.
  - Make compiler feedback rich enough that in-context learning plus repair loops make up for missing pretraining data.
  - Publish a large permissively licensed corpus and benchmarks early (MultiPL-E-style ports) so future models train on it.
- Tooling quality (build and test friction) can matter as much as training-data volume, per the Swift anecdote.

### Gaps
- I found no controlled evidence that small or regular grammars improve LLM accuracy, apart from vendor claims (MoonBit, Section 4). This remains plausible but unproven.
- I found no measurement of llms.txt or MCP-docs impact on code correctness.

## 4. Proposed "AI-native" languages and features

### Takeaway
There are two camps. (a) Purpose-built AI-friendly languages and toolchains: MoonBit has a parser- and type-guided sampler, flat syntax and built-in tests. Klabnik's Rue is a language built largely by Claude, not for it. (b) Practitioners list features agents benefit from: explicit effects, local reasoning, greppable fully qualified names, one-to-one module mapping, no macros or barrel files, deterministic tests and builds, uniform tooling, results over exceptions, a single failure mode. Content-addressed code (Unison) and effect systems fit well in principle, but I found no agent-specific evidence for them.

### Cited Findings
**Vendor claims (MoonBit), not independently verified**
- MoonBit (2024 blog): structured types and interfaces; real-time static analysis to catch hallucinated methods; WebAssembly sandboxing; built-in expect tests; a sampler that uses parser and static-analyzer feedback during token generation, with local and global resampling, to keep outputs syntactically valid and free of obvious type errors; hierarchical "blocks" to simplify context. — [MoonBit blog, Apr 2024](https://www.moonbitlang.com/blog/ai-coding)
- Quantitative vendor claims: "significantly" improved compilation rates at about 3% performance loss, and about 0.86 s average delay per enhancement, with no baseline given. — [MoonBit blog](https://www.moonbitlang.com/blog/ai-coding)
- The MoonBit team's LLM4Code 2024 paper describes syntax and frontend designed to reduce LLM latency and cost, plus a sampler that combines static analysis with the LLM. MoonBit also argues that a language without deep nesting is easier to read and more KV-cache friendly. MoonBit Pilot is an agent toolchain with native semantic search instead of grep. — [LLM4Code paper](https://llm4code.github.io/assets/pdf/papers/7.pdf); [MoonBit Pilot](https://www.moonbitlang.com/blog/intro-moonbit-pilot) (via search snippets)

**Practitioner proposal (opinion): Armin Ronacher, "A Language For Agents" (Feb 2026)** — [lucumr.pocoo.org](https://lucumr.pocoo.org/2026/2/9/a-language-for-agents/)
- Features he says help agents:
  - Works without an LSP or running tooling: "one unified way of working."
  - Explicit effects, such as marking functions that touch time or the DB, so the agent learns from errors what to mock.
  - Greppable, package-prefixed symbols (Go's `context.Context`), giving "fewer false positives."
  - Declaration location equals import location; no barrel files or free re-exports; discourage import aliasing.
  - Local reasoning: "agents really like local reasoning."
  - No import cycles and cached test results (Go).
  - Uniform tooling with mechanical auto-fixes.
  - Determinism, making non-flaky tests easy.
  - Typed results over exceptions.
- Features he says hurt agents:
  - Heavy type inference, because types are invisible without an LSP.
  - Significant whitespace.
  - Long runs of closing brackets (Lisp).
  - Macros (generics and comptime are better).
  - Multi-line constructs and trailing-comma reformatting that destabilize diffs.
  - Multiple failure modes (TS runs ill-typed code).

**Unison (design facts; the agent link is my inference)**
- Every definition is identified by a hash of its syntax tree and stored as an AST in a database, so renames are cheap and code ships by hash. — [Unison: The big idea](https://www.unison-lang.org/docs/the-big-idea/); [README](https://raw.githubusercontent.com/unisonweb/unison/trunk/README.md)
- Abilities (algebraic effects) track in the type system what code needs to run, which in principle allows running untrusted code that only gets the abilities it is given. — [Unison README](https://raw.githubusercontent.com/unisonweb/unison/trunk/README.md) (via search snippet)

**Klabnik / Rue (fact)**
- Steve Klabnik (Rust veteran) is building Rue, a memory-safe systems language without GC that aims to be more ergonomic than Rust or Zig. Claude writes most of the code; Klabnik makes architecture decisions and reviews. His question: "Without funding or a team, can a single person still build a programming language?" — [The Register, Jan 2026](https://www.theregister.com/2026/01/03/claude_copilot_rue_steve_klabnik/); [InfoQ](https://infoq.com/news/2026/01/steve-klabnik-rue-language-ai/)

### Inferences
- Candidate "AI-era" feature list, combined from the sources above. Items not directly measured are marked (hyp).
  1. A sound static type system that can be checked incrementally on prefixes (evidence: Section 1).
  2. One failure mode: code that does not check does not run (opinion).
  3. Contracts, specs and refinement types as first class, with SMT-backed automatic verification and a uniform spec/exec type layer (evidence: vericoding gap; Section 2).
  4. Explicit effects/capabilities in signatures, for local reasoning, mockability and sandboxing agent-written code (opinion and hyp).
  5. Explicit types at module boundaries, with inference limited to function bodies (opinion, Ronacher).
  6. Greppable, fully qualified names; one canonical import path; no re-exports or aliases; no macros (opinion).
  7. Structured, machine-readable diagnostics (JSON) with conservative, semantics-aware fix suggestions (evidence that naive hints mislead: AdaTrans).
  8. Built-in deterministic tests (expect/snapshot), hermetic reproducible builds, cached test results, no import cycles (opinion and hyp).
  9. A canonical formatter with diff-stable layout, plus semantic diffs or content-addressed definitions so reviewers see meaning rather than reformatting churn (hyp, Unison).
  10. Familiar braces-based syntax with shallow nesting (opinion and vendor claim).
  11. Documentation designed for agents from day one: llms.txt and an MCP server (practice; impact unmeasured).

### Gaps
- I found no benchmark that measures the effect of any single feature (effects, no inference, content addressing, JSON diagnostics) on agent success. All of these are design hypotheses.
- I did not check whether Rust/rustc or Gleam offer JSON diagnostics specifically for agents (rustc has `--error-format=json`, but I did not source it in this session).

## 5. Opinions from language designers and prominent engineers

### Takeaway
Designers mostly do not call for an "LLM-only" language. They say readability for human review, abundant training data, strong types, explicitness and fast verification loops matter more in the AI era. Klabnik shows a designer using agents to build a language. Ronacher gives the most concrete agent-centric feature list.

### Cited Findings (all opinion)
- **Chris Lattner (Modular/Mojo):**
  - Languages exist for human to computer, human to human, and humans reviewing machine-generated code. "One of the major concerns about language models today is trust." A language "should be designed to be read, not just written." Clever syntax is a cost. — [Modular blog, 2023](https://www.modular.com/blog/do-llms-eliminate-the-need-for-programming-languages)
  - With more agents writing code, the most powerful languages will be expressive and readable. Asked about a programming language designed for LLMs, he answered "No thanks." — [Pragmatic Engineer podcast](https://newsletter.pragmaticengineer.com/p/from-swift-to-mojo-and-high-performance) (episode chapter title and summary; wording approximate)
  - He warns that AI tools can duplicate code in different places, creating maintenance nightmares, and stresses craftsmanship. — [fast.ai "Build to Last," Oct 2025](https://www.fast.ai/posts/2025-10-30-build-to-last.html)
- **Anders Hejlsberg:**
  - Types are "truth checkers" when machines write code. — [GitHub blog](https://github.blog/developer-skills/programming-languages-and-frameworks/typescripts-rise-in-the-ai-era-insights-from-lead-architect-anders-hejlsberg)
  - "AI could not write our compiler... We've tried it." For the Go port he preferred having AI write a deterministic translation program over having it translate directly: "we want a very deterministic outcome here." — [Analytics India Magazine](https://analyticsindiamag.com/ai-news/ai-cant-write-the-typescript-compiler); [DevClass, Jan 2026](https://www.devclass.com/ai-ml/2026/01/28/typescript-inventor-anders-hejlsberg-ai-is-a-big-regurgitator-of-stuff-someone-has-done/4079582)
- **Andrej Karpathy:** "Software 3.0" means English is "the hottest new programming language." Verification is the bottleneck, so keep AI "on the leash" with small diffs and partial-autonomy UIs. — [Latent Space](https://www.latent.space/p/s3); [Business Insider](https://www.businessinsider.nl/keep-ai-on-the-leash-because-its-far-from-perfect-says-openais-cofounder-andrej-karpathy/)
- **Steve Klabnik:** moved from AI skeptic to agentic coding and is building Rue with Claude writing most of the code. "If nobody ever uses it, that's fine by me." — [The Register](https://www.theregister.com/2026/01/03/claude_copilot_rue_steve_klabnik/); [Practical AI podcast, Mar 2026](https://share.transistor.fm/s/7e1ca2c8)
- **Armin Ronacher (Flask creator):** argues for designing new languages around agents (feature list in Section 4) and reports agents doing better in TypeScript and Go than in Python, Zig or Swift. — [A Language For Agents](https://lucumr.pocoo.org/2026/2/9/a-language-for-agents/)
- **Andrea Griffiths (GitHub) and the "convenience loop":** reduced friction becomes preference, and preferences at scale shift ecosystems. This is conceptual, not measured. — [GitHub blog](https://blog.github.com/news-insights/octoverse/how-ai-is-reshaping-developer-choice-and-octoverse-data-proves-it/)

### Inferences
- Lattner, Hejlsberg and Karpathy agree on human verifiability. The language should optimize for reading and reviewing LLM output (explicit, local, typed, specified), not for writing speed.
- There is tension between "use what the model knows" (Lattner, Hejlsberg) and "design for agents" (Ronacher, MoonBit). A new language can resolve it partly with familiar syntax, agent-oriented semantics and tooling, and inference-time docs.

### Gaps
- I found no sourced 2025-2026 statements from the Gleam core team or the Rust project leadership on language design for AI. A search on Klabnik surfaced Rue only.
- Karpathy's remarks are known through secondary summaries. I did not verify a direct statement from him on static typing or specific languages.
