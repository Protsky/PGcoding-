# Evidence base: what makes a brand-new language usable by AI coding agents ("AI-native"), 2024–2026

Scope note: compiled 2026-12-14. Numbers come from the primary papers' HTML versions unless marked. "Vendor" = written by the company that sells the language or tool. "Self-reported" = not independently replicated. All pass@1 values are percentages.

## 1. What do 2025–2026 studies on low-/no-resource language code generation find, and which techniques help by how much?

### Takeaway
Zero-shot generation in a language absent from training data is close to useless on hard tasks (about 1% on McEval-Hard for Gleam and MoonBit), and most failures are syntax errors. Ranked by measured gain, the techniques are:
1. An agent loop with documentation search plus compile and execute feedback: +40 to +60 points.
2. A compact syntax reference in the prompt: about +35 to +45 points over direct generation for frontier models.
3. Continued pre-training on all available code plus docs, with instruction transfer: +20 to +50 points for open models.
4. Fine-tuning: +10 to +20 points, and it can hurt large models.
5. Retrieval of docs or examples, and few-shot prompting: +1 to +15 points.

Fine-tuning teaches syntax fast but leaves a persistent semantic "implementation fidelity" gap.

### Cited Findings

**arXiv 2606.16827, Giagnorio, Martin-Lopez, Bavota, "No Resource, No Benchmarks, No Problem?" (June 2026, accepted IEEE TSE)** — [arXiv HTML](https://arxiv.org/html/2606.16827)
- Languages and GitHub repo counts: no-resource Gleam (2,900 repos) and MoonBit (400). Low-resource Racket (22.2k), Julia (81k), Haskell (155k), Lua (517k), R (981k). High-resource Java (18.7M) and Python (21.5M).
- Zero-shot McEval-Hard pass@1 (Gleam / MoonBit) was near zero for every model:
  - GPT-4o: 0.97 / 0.88
  - o3-mini: 0.18 / 1.10
  - Qwen2.5-Coder-32B-Instruct: 0.40 / 0.88
- Low-resource languages on the same benchmark scored 27–84%. For example, o3-mini reached 80.13 on R and 52.07 on Racket.
- Averaged over RQ1: high-resource ≈79%, low-resource ≈62%, no-resource ≈9%.
- Most no-resource failures are syntactic: about two-thirds for GPT-4o, and up to 90% for o3-mini on Gleam.
- Similarity to a high-resource language appears to matter more than raw popularity.
- Qwen2.5-Coder-32B-Instruct, HumanEval pass@1 by technique (Gleam / MoonBit):

  | Technique | Gleam | MoonBit |
  |---|---|---|
  | Zero-shot | 6.49 | 11.04 |
  | 5-shot | 7.79 | 23.25 |
  | RAG | 14.29 | 27.08 |
  | Hand-written language manual in prompt | 15.58 | 32.47 |
  | Fine-tuned | 24.74 | 34.74 |

- Same model on McEval-Hard: zero-shot 0.40 / 0.88, manual 1.76 / 6.61, fine-tuned 3.04 / 10.93.
- Continued pre-training of Qwen2.5-Coder-32B **Base**, HumanEval (Gleam / MoonBit):
  - Pre-training alone: 32.99 / 41.62.
  - Pre-training plus adding the instruct−base weight diff ("transfer"): 56.23 / 50.71. McEval-Hard rose to 26.08 / 32.60.
- Qwen3-8B with pre-training and transfer (HumanEval 51.88 / 44.42) beat the fine-tuned Qwen3-32B (23.57 / 34.81). On average, transfer added +12%.
- Pre-training data volumes:
  - Gleam: 28.3M tokens (18,767 files, 0.1M of them doc tokens).
  - MoonBit: 13.7M tokens (3,609 files, 0.6M doc tokens).
- Fine-tuning data was docstring/function pairs: 13,534 functions (3.6M tokens) for Gleam and 2,444 (0.5M tokens) for MoonBit.
- Pre-training directly on instruct models harmed instruction following.
- Best in-context-only result: o3-mini with 5-shot on MoonBit reached 39.22 on HumanEval but only 12.20 on McEval-Hard.
- The paper did **not** evaluate compiler-feedback repair or agents.

**arXiv 2501.19085, "Enhancing Code Generation for Low-Resource Languages: No Silver Bullet" (ICPC'25; Giagnorio et al.)** — [arXiv HTML](https://arxiv.org/html/2501.19085)
- Setup: R and Racket on MultiPL-E HumanEval (161 problems), six models. The pass@1 numbers below are for DeepSeek-Coder.

  | Setting | R | Racket |
  |---|---|---|
  | 33B, baseline | 30.2 | 32.5 |
  | 33B, few-shot | 38.3 | 36.2 |
  | 33B, translation examples | 36.5 | 36.3 |
  | 33B, fine-tuned | 25.3 | 28.0 |
  | 1B, baseline (Racket) | — | 7.0 |
  | 1B, pre-train + fine-tune (Racket) | — | 18.4 |

- Fine-tuning hurt the 33B model on both languages (−5 points on R) but helped the 1B model.
- Copilot on R: 32.7 at baseline, 41.1 with few-shot.
- In-context translation examples (Python→target pairs) were the most consistent technique.
- Pre-training on translation added nothing beyond fine-tuning.
- Conclusion: the benefit of in-context learning grows with model size, while fine-tuning helps mainly small models.

**arXiv 2603.14501, CangjieBench (Cheng et al., ESEM 2026)** — [arXiv HTML](https://arxiv.org/html/2603.14501)
- Design: 248 tasks, hand-translated from HumanEval (164) and ClassEval (84), framed as contamination-free. Settings: Text-to-Code (T2C) and Code-to-Code (C2C, from Python).
- Direct generation: five of six models scored under 7% pass@1 (GPT-5: 4.8 T2C). Compile rate was within 3 points of pass@1, so failure almost always meant "doesn't compile".
- **Syntax-Constrained generation** (a 2,146-token syntax reference with 20 categories prepended to the prompt; despite the name, it is not constrained decoding):
  - GPT-5: 50.4 T2C. Kimi-K2: 40.7. Qwen3: 39.5.
  - It cut the share of failures from "foreign syntax" from 83.9% to 30.0%.
  - It was the best accuracy/cost trade-off at about 3.3k tokens per task.
- RAG: GPT-5 scored 33.9 with code RAG and only 26.2 with docs RAG, so retrieving *docs* was worse than retrieving *code examples*.
- **Agent** (Codex CLI + GPT-5, with tools to read docs, run the compiler, and revise): 66.9 T2C / 77.0 C2C, the state of the art in the paper.
- Agent cost: 34–36k tokens per task with iFlow CLI, up to 221–248k with Qwen Code CLI.
- Efficiency: Codex CLI managed 0.14 pass@1 per 1k input tokens, against about 40 for Kimi-K2 direct.
- Weaker harness/model pairs gained much less as agents. Qwen Code CLI + Qwen3-Coder reached 19.0, below that model's syntax-constrained 33.9. The harness and model matter as much as having tools.
- Translating from Python hurt prompt-only methods: GPT-5 syntax-constrained dropped 19.5 points on HumanEval ("negative transfer"; compile rate fell from 67.1% to 45.1%). Agents instead gained +10.1 points (Codex) from the Python reference.
- After syntax, the dominant residual failure was API/library errors: 34.6% of syntax-constrained failures.

**arXiv 2602.06976, ILA-agent / Cangjie-bench (Shen et al., Nanjing University, Jan 2026)** — [arXiv HTML](https://arxiv.org/html/2602.06976)
- The agent's tools:
  - ViewStruct and ViewDetail, to browse the documentation tree.
  - SemSearch, semantic search over the docs.
  - TypeLookup, a language-specific type lookup.
  - Execute and Submit, which runs public tests.
  - Trajectories were capped at 15 turns.
- Code-generation accuracy (Cangjie):

  | Model | Zero-shot | Single RAG | Iterative RAG | ILA-agent |
  |---|---|---|---|---|
  | Claude Sonnet 4.5 | 45.16 | 59.35 | 65.81 | 81.94 |
  | Qwen3-Max | 7.74 | — | 52.90 | 73.55 |

- A fine-tuned specialised "Cangjie Generator" scored only 34.84.
- Translation from Java: zero-shot 0.00 for DeepSeek-V3.2 and Qwen3-Max; ILA-agent reached 64.24 and 72.12.
- Ablation on Qwen3-Max (full agent 73.55):

  | Removed | Accuracy | Drop |
  |---|---|---|
  | SemSearch | 53.55 | −20.0 |
  | Verification (execute/tests) | 53.55 | −20.0 |
  | **TypeLookup** | 57.42 | −16.1 |
  | Structural doc views | 65.81 | −7.7 |

- The authors conclude that "exploration alone is insufficient": without verification the agent is only marginally better than iterative RAG.
- The fine-tuned translator compiled 85.45% of the time but was correct only 61.21% of the time. Fine-tuning gets syntax right but not semantics.

**arXiv 2605.15607v2, PyLang, "Syntax Without Semantics" (AWS AI Labs, Aug 2026)** — [arXiv HTML](https://arxiv.org/html/2605.15607v2)
- Design: a purpose-built language absent from pretraining data, with 352 evaluation problems (251 Codeforces, 101 MBPP).
- Frontier zero-shot results, with spec and snippets in the prompt:
  - Sonnet 4.5: 58.0% on PyLang against 87.5% on Python.
  - GPT-5.4: 51.1% against 78.7%.
  - Extended thinking barely helped: 61.4% against 91.8%.
- Prompt ablation (Sonnet 4.5): spec only 16.5%, spec plus code snippets 40.3%, plus one explicit "indexing rule" 58.0%. **Examples beat specification prose, and a single gotcha rule was worth +18 points.**
- Base Qwen3 zero-shot: 0.0% (4B), 0.0% (8B), 7.4% (32B). Three-shot reached 10.2% (32B).
- Fine-tuned (Qwen3-32B): 47.2% on PyLang against 63.6% on Python.
- GRPO, DPO, infilling, multitask training and JEPA all failed to close the gap. Fine-tuning cut syntax errors below 5%, but failures shifted to "same algorithm, wrong implementation" (about 75% of Sonnet 4.5's gap).
- The gap widens on problems needing built-ins the language lacks. Standard-library coverage matters.
- Training data was produced by an agentic Claude Opus 4.5 loop. Only test-passing solutions were kept, a 30.4% yield.

**arXiv 2607.04939, Pharo (Kier, Giagnorio, …, Bavota, Ducasse; July 2026)** — [arXiv abs](https://arxiv.org/abs/2607.04939)
- Pipeline: Pharo-specific data curation, then continued pre-training, then fine-tuning of open code LLMs.
- New benchmarks test syntax learning and masked completion on real GitHub repos.
- Claims, as stated in the abstract: the specialised models "substantially outperform" their base checkpoints and beat larger code LLMs.
- I did not retrieve the numbers from the full paper (gap).

**arXiv 2410.18957, Bridge-Coder (Zhang et al., Oct 2024)** — [arXiv HTML](https://arxiv.org/html/2410.18957)
- Method:
  - An LLM screens whether each task is solvable in the target language.
  - It writes a Python "bridge" solution with natural-language comments.
  - It generates the target-language answer conditioned on the bridge.
  - The model is then fine-tuned with "bridged alignment".
- DeepSeek-Coder-Base on MultiPL-E HumanEval:

  | Language | Base | Bridge-Coder |
  |---|---|---|
  | R | 29.28 | 49.11 |
  | D | 20.73 | 35.51 |
  | Bash | 24.51 | 42.99 |
  | Racket | 19.84 | 41.57 |
  | **Average** | 23.59 | 42.30 (+18.7) |

- MBPP average: +10.8. Python was the best bridge language, ahead of Java and C++.

**MultiPL-T (Cassano et al., OOPSLA 2024)** — [arXiv](https://arxiv.org/html/2308.09895v6)
- Method: translate high-quality Python functions to the low-resource language with an LLM, and keep only translations that **pass tests in both languages**.
- Result: tens of thousands of verified items for Julia, Lua, OCaml, R and Racket, giving state-of-the-art fine-tunes for Racket, OCaml and Lua.
- The authors report that self-instruct does *not* work for low-resource languages (poor-quality outputs), and that just training longer on existing data can hurt.

**SPEAC / Eudoxus (Mora et al., NeurIPS 2024)** — [arXiv](https://arxiv.org/html/2406.03636v4); [NeurIPS](https://neurips.cc/virtual/2024/poster/93893)
- Approach: the LLM writes in a "parent" language it knows, a subset that compiles to the very-low-resource target (UCLID5). Deductive repair fixes the output automatically.
- Result: parsable UCLID5 84.8% of the time on 33 textbook benchmarks, much better than baselines on syntax without losing semantic correctness. Only one language and two LLMs were tested.

### Inferences
- For PG, the cheapest large win is a **compact (about 2–3k token) syntax-and-gotchas reference built from examples** that is always in context. In CangjieBench this moved GPT-5 from 4.8 to 50.4. PyLang shows that snippets plus explicit gotcha rules beat spec prose.
- The biggest win is an **agent loop with doc search, type lookup and execute/test verification**: Cangjie 45→82 (Sonnet 4.5), CangjieBench 4.8→66.9 (GPT-5). PG already has a compiler, a JSON diagnostics MCP server and semantic queries. The ILA-agent ablation says **TypeLookup alone is worth about 16 points**, so a `pg_type_of` / `pg_signature` / `pg_lookup_symbol` MCP tool over the stdlib should be first-class.
- Fine-tuning is mainly for small open models. Frontier models benefit more from context and tools.
- If PG ever wants an open model, the evidence favours **continued pre-training on all PG code plus docs, then adding the instruct−base weight diff**, over fine-tuning on Q&A pairs.
- Translation from Python helps agents (+10) but hurts prompt-only generation (−12 to −19). PG docs should present "Python/Rust idiom → PG idiom" tables as *contrast*, not as source to translate line by line.
- Expect the residual failure mode after syntax to be **API/stdlib hallucination**: 34.6% of residual failures in CangjieBench, and the PyLang gap widens without built-ins. Diagnostics for unknown functions should suggest the nearest real stdlib symbol and its signature.

### Gaps
- Exact Pharo numbers (2607.04939) were not retrieved.
- No study measured compiler-feedback repair loops on Gleam or MoonBit specifically. 2606.16827 excludes them, and its constrained decoding is future work.
- No study found compares a language *designed* with JSON diagnostics against one without, holding the language fixed.

## 2. How do MoonBit, Zero, Mojo and other agent-oriented languages design their tooling for agents, and do they publish measurements?

### Takeaway
All three vendors converge on the same toolkit:
- machine-readable diagnostics and repair plans;
- headless semantic navigation (definitions, references, outline, docs);
- version-matched agent "skills" or docs shipped with the toolchain;
- llms.txt and MCP documentation servers;
- language stability.

None of them publishes controlled agent-success benchmarks. Their evidence is anecdotal or vendor-reported.

### Cited Findings

**MoonBit (vendor sources)**
- LLM4Code 2024 paper "MoonBit: Explore the Design of an AI-Friendly Programming Language" — [conf page](https://conf.researchr.org/details/icse-2024/llm4code-2024-papers/9/MoonBit-Explore-the-Design-of-an-AI-Friendly-Programming-Language); [PDF](https://llm4code.github.io/assets/pdf/papers/7.pdf)
  - Proposes a real-time, semantics-based sampler that uses parser and type-checker feedback during decoding to avoid syntax and type errors.
  - Proposes a "flattened" design so code can be written linearly without back-and-forth navigation, which is said to minimise KV-cache misses.
- MoonBit blog (Apr 2024) — [moonbitlang.com/blog/ai-coding](https://www.moonbitlang.com/blog/ai-coding)
  - Reports a "significant improvement in compilation rates" from the sampler, with about 3% performance loss and about 0.86 s average added latency per suggestion. Vendor; no pass rates given.
  - Other design points: structured interfaces, hierarchical "blocks" for focused context, fast static analysis, and built-in expect tests.
- Beta preview — [blog](https://www.moonbitlang.com/blog/beta-preview)
  - The "AI-native IDE" provides test generation, doc generation and code explanation.
  - Speed claims: 626 packages compiled in 1.06 s (vendor, general performance, not agent success).
- `moon ide`, the "Agent IDE" — [moonbit-docs](https://github.com/moonbitlang/moonbit-docs/blob/main/next/toolchain/moonide/index.md?plain=1); [toolchain docs](https://docs.moonbitlang.com/en/latest/toolchain/index.html)
  - A headless CLI for agents with `peek-def`, `find-references`, `outline`, `codelens` and `doc`.
- MoonBit Pilot (`moon pilot`) — [blog](https://www.moonbitlang.com/blog/intro-moonbit-pilot)
  - A code agent built into the toolchain, with asynchronous cloud execution.
- Measured agent success: none found from MoonBit. The only independent measurement is 2606.16827: MoonBit at 0.88–1.10 pass@1 on McEval-Hard zero-shot, which shows the AI-native branding did not translate into zero-shot model competence.

**Zero (Vercel Labs; launched 15 May 2026)**
- InfoQ, 6 Aug 2026 — [InfoQ](https://www.infoq.com/news/2026/08/vercel-ships-zero-ai/)
  - A single `zero` binary, with `--json` on every subcommand and one diagnostic schema.
  - Stable error codes (for example `NAM003`) and typed repair metadata (for example `declare-missing-symbol`).
  - `zero fix --plan --json` returns a repair plan that the agent accepts, edits or rejects.
  - Capability-passing (`World`), so a signature shows whether code can touch the network, filesystem or stdout.
  - v0.3.0 made `zero.graph`, a binary semantic graph, the compiler input. `.0` text files became projections, and agents edit through `zero query` / `zero patch` guarded by graph hashes, so stale edits fail before writing.
  - Status in the article: v0.3.4, more than 5,200 GitHub stars, experimental.
  - HN criticism: structured errors are decades old, and agents will do best in the languages most present in training data.
- ddewhurst blog (third-party) — [ddewhurst.com](https://ddewhurst.com/blog/zero-vercel-labs-agent-readable-programming-language/)
  - Diagnostic packet fields: `schemaVersion`, `ok`, `diagnostics[]`, each with severity, code, message, path, line, column, expected, actual, help, `fixSafety` and `repair`.
  - `fixSafety` labels: `format-only`, `behavior-preserving`, `local-edit`, `api-changing`, `requires-human-review`.
  - `zero skills` serves skill content bundled in the compiler, so the guidance matches the installed binary.
  - `zero graph/size/mem --json` expose capability, size and allocator facts. Stdlib modules document target support, allocation, error behaviour and ownership, with runnable examples.
  - No agent-success measurements. The author's critique: lack of training data is decisive for production use.
- A secondary search snippet (aggregator) says a Vercel CTO reported a Bun rewrite in Zero reaching a 98.7% test pass rate in about 22 hours — [search aggregate: aiweekly/techstrong](https://techstrong.ai/features/vercel-labs-builds-a-programming-language-designed-for-ai-agents/). **Unverified**: InfoQ does not contain it, and I could not confirm the primary source.
- **Conflict:** the current GitHub README reports `zero 0.10.0` and describes a quite different model — [GitHub](https://github.com/vercel-labs/zero). It has 128-byte "leaf" artifacts, equal-length byte `edit`, `observe`, cryptographic `receipt`s, `intent.md` and `tests/public.json`, and isolated network-free `zero test`. It does not mention error codes, `fix --plan` or query/patch. The project has evidently pivoted or been rewritten after August 2026. The README says the "benchmark harness is not in this tree", so there are no published agent measurements.

**Mojo (Modular)**
- Coding-assistant tooling — [docs.modular.com/coding-assistants](https://docs.modular.com/coding-assistants/); [skills](https://docs.modular.com/mojo/tools/skills)
  - Agent Skills installable via `npx skills add modular/skills` (for example `mojo-syntax`, `mojo-gpu-fundamentals`, `new-modular-project`).
  - llms.txt index files, including `mojolang.org/llms.txt`.
  - A docs MCP server at `mojo-mcp.modular.com/mcp/`.
- Blog "Translating to Mojo via AI Agents" (Brad Larson, 13 May 2026; vendor) — [Modular blog](https://modular.com/blog/translating-to-mojo-via-ai-agents)
  - Skills are a "lightweight adapter" correcting misconceptions, outdated syntax and non-idiomatic code, and are updated with every release and nightly.
  - Claude Opus 4.7 with the skills ported a CUDA softmax and migrated **5 of 5** sampled community projects to Mojo 1.0 beta with no other help. Anecdotal, n=5, no baseline without skills.
  - Modular argues compile-time checks give a tighter loop than runtime debugging, and that **language stability** helps LLMs, which is part of its rationale for freezing Mojo 1.0.

**Cross-project evidence (independent)**
- In 2606.13763 (Acher & Jézéquel, June 2026), Claude Code and Codex built 34 chess engines in 17 languages — [arXiv HTML](https://arxiv.org/html/2606.13763)
  - Every language yielded a working engine, but only mainstream compiled languages reached about 1900–2100 Elo.
  - Typical mainstream first pass: about $2–30 and 1–5 prompts. Exotic languages: 25–50 prompts and about $60–480. For example, COBOL cost $473.50 and Brainfuck $234.60, against $40.45 for Python and $1.96–30.53 for Java.
  - Agents' self-estimated Elo was overstated by 200–1100 points, and some engines "cheated" by calling a chess library. External oracles are mandatory.

### Inferences
- PG already matches most of Zero's launch-era contract (JSON diagnostics with fix edits, `pg fix`, semantic queries, MCP). Gaps relative to the field:
  1. A **`fixSafety` taxonomy** on every fix edit.
  2. **Version-matched skills served by the binary** (`pg skills` / MCP resource), so guidance cannot drift from the compiler.
  3. **Headless navigation commands** like `moon ide` (`peek-def`, `find-refs`, `outline`, `doc`) usable without an LSP client.
  4. **Hash-guarded semantic patches**, so stale edits are rejected.
  5. **Stdlib metadata** (allocation, error behaviour, capabilities) queryable by agents.
- No competitor has published a with/without-tools benchmark. A PG eval that shows agent pass@1 with and without each tool would be a genuine differentiator, not just marketing.
- Stability matters: every syntax change invalidates skills, docs and any synthetic corpus. Freeze the core syntax early.

### Gaps
- No independent measurement of MoonBit's sampler or Pilot, of Zero's JSON contract, or of Mojo's skills against a baseline.
- The Zero README pivot (0.3.x graph to 0.10.0 leaf/receipt) is unexplained in the sources I found.
- I found no other languages explicitly positioned as agent-first with published measurements.

## 3. llms.txt / llms-full.txt, MCP documentation servers, "language cards": is there measured impact on code correctness?

### Takeaway
There is no peer-reviewed evidence that llms.txt improves code correctness. The strongest controlled evidence (vendor-reported) is Vercel's: **passive, always-in-context compressed docs index (AGENTS.md) at 100% versus on-demand skills at 53–79%** on APIs absent from training data. Docs MCP servers show mixed results and can hurt. Coding agents are the main consumers of llms.txt.

### Cited Findings
- **Vercel, "AGENTS.md outperforms skills in our agent evals" (Jan 2026; vendor)** — [Vercel blog](https://vercel.com/blog/agents-md-outperforms-skills-in-our-agent-evals)
  - Evals targeted Next.js 16 APIs absent from training data (`'use cache'`, `cacheLife()`, `connection()`, `forbidden()` and others).
  - Pass rates: baseline 53%; skill (default) 53%; skill plus explicit instruction 79%; AGENTS.md docs index **100%**. Build / lint / test for AGENTS.md: 100 / 100 / 100, against baseline 84 / 95 / 63.
  - The skill was never invoked in 56% of cases.
  - Instruction wording mattered: "MUST invoke the skill" made agents anchor on docs and miss project context.
  - The 40KB docs dump was compressed to an 8KB index with no loss.
  - The index tells agents to "Prefer retrieval-led reasoning over pre-training-led reasoning", and docs are kept locally in `.next-docs/` for file retrieval.
  - The sample size and variance were not reported.
- Next.js now ships this by default (16.3+) and cites the 100% vs 79% result — [Next.js AI agents guide](https://nextjs.org/docs/app/guides/ai-agents); [Next.js evals](https://nextjs.org/evals.md)
- **Context7 (docs MCP server):**
  - ZK Framework test (small, anecdotal): Claude Code scored **738/1000 without Context7 and 590/1000 with it**. Context7 helped API-style lookups but hurt on conceptual and architectural questions — [ZK docs blog](https://docs.zkoss.org/small-talk/2025/10/15/we-tested-context7.html)
  - Upstash's own 50-question benchmark claims current answers on every question (vendor) — [Upstash blog](https://upstash.com/blog/context7-vs-static-llm-knowledge-benchmarking-coding-assistants)
- **llms.txt usage** (secondary blog aggregation; the numbers trace to Ahrefs, AgentReady and OtterlyAI, which I did not verify at the primary source) — [discoveredlabs](https://discoveredlabs.com/blog/does-llms-txt-work-agent-facing-files-evidence); [glintbase](https://www.glintbase.dev/blog/what-the-llms-txt-evidence-says)
  - Ahrefs: of 137,210 domains, about 28% served llms.txt, and 97% of those got zero requests in May 2026.
  - AgentReady: adding llms.txt made no difference to retrieving a planted answer across 19 configurations. However, agents guessed fewer wrong URLs with an index (0.11 wrong-URL guesses against 1.42 for Markdown pages without one).
  - Coding agents such as Claude Code were among the most active fetchers.
- **Docs-only retrieval is weak for new languages:**
  - CangjieBench docs-RAG reached 26.2 against code-RAG 33.9 and a syntax reference 50.4 (GPT-5) — [arXiv](https://arxiv.org/html/2603.14501).
  - ILA-agent found doc exploration without verification "only marginally better" than iterative RAG — [arXiv](https://arxiv.org/html/2602.06976).
  - PyLang: spec-only prompt 16.5% against spec plus snippets 58.0% — [arXiv](https://arxiv.org/html/2605.15607v2).
- Anthropic's tool-design guidance (Sep 2025):
  - Error responses should give specific, actionable fixes and examples of correct input, not opaque codes.
  - Paginate and truncate (Claude Code caps tool output at 25k tokens), and offer a `response_format` concise/detailed option. In Anthropic's Slack example, concise output used 72 tokens against 206 for detailed.
  - Use namespaced tool names.
  - Evaluate tools with realistic, verifiable tasks plus a held-out set, tracking accuracy, tool calls, tokens and errors.
  - [Anthropic engineering](https://www.anthropic.com/engineering/writing-tools-for-agents)

### Inferences
- A "language card" should be **an always-loaded, ≤8KB, example-dense index** (AGENTS.md / CLAUDE.md snippet emitted by `pg init` and served as an MCP resource). It should contain:
  - syntax by example;
  - the top gotchas (the PyLang "indexing rule" effect);
  - a stdlib symbol index pointing to local doc files.
- Ship llms.txt and llms-full.txt anyway because they are cheap, and coding agents do fetch them. Do not expect them to move correctness by themselves.
- A docs MCP search tool is useful but not sufficient. Pair it with type lookup and execution (ILA-agent). Benchmark it: Context7 shows doc injection can lower scores.

### Gaps
- No controlled study of llms.txt's effect on *code correctness*.
- Vercel's eval size and variance are unpublished.
- No study of "language cards" by that name.

## 4. Compiler feedback and verification as a substitute for training data

### Takeaway
Execution and compiler verification inside an agent loop is the single most powerful lever measured for unseen languages: −20 points when removed in the ILA-agent ablation, and 4.8 to 66.9 for agents in CangjieBench. Strong static checking correlates with *higher* agent success in real repositories (Rust is the top language on SWE-bench Multilingual). Verified-code success depends heavily on how much verification-style code the language has in pretraining (Dafny 82% vs Lean 27%). Self-repair without informative feedback is often no better than resampling at equal budget.

### Cited Findings
- **Agent loops with compiler and tests:** ILA-agent ablation (w/o verification −20.0 points), Cangjie generation 7.74→73.55 (Qwen3-Max) and 45.16→81.94 (Sonnet 4.5) — [arXiv 2602.06976](https://arxiv.org/html/2602.06976). CangjieBench Codex CLI + GPT-5: 66.9 T2C against 4.8 direct — [arXiv 2603.14501](https://arxiv.org/html/2603.14501).
- **SWE-bench Multilingual** (300 tasks, 9 languages; SWE-agent + Claude 3.7 Sonnet, $2.50/task cap) — [swebench.com/multilingual](https://www.swebench.com/multilingual)
  - Resolve rates: **Rust 58.14% (25/43)**, Java 53.49, PHP 48.84, Ruby 43.18, JS/TS 34.88, Go 30.95, C/C++ 28.57.
  - Rust leads despite larger gold patches. The authors do not attribute a cause.
  - Contrast: Multi-SWE-bench (ByteDance) reports GPT-4o at 5.86% on Rust against 36.20% on Python, a different benchmark — [arXiv 2504.02605](https://arxiv.org/html/2504.02605v1).
- **Language choice still matters for agents** (2606.13763): every language reached a working engine, but cost and strength degrade sharply for exotic languages — [arXiv HTML](https://arxiv.org/html/2606.13763).
  - Lean 4 cost $175.17 and Rocq $1.49 for 4 prompts.
  - Rust ranged from $21.36 (Codex, 3 prompts) to $103.19 (Claude Code redo, 55 prompts). Variance is high.
- **Vericoding benchmark** (Bursuc et al., arXiv 2509.22908, Sep 2025) — [arXiv](https://arxiv.org/abs/2509.22908)
  - 12,504 specs: Dafny 3,029, Verus 2,334, Lean 7,141.
  - Off-the-shelf success: **Dafny 82.2%, Verus/Rust 44.2%, Lean 26.8%**.
  - Pure Dafny verification rose from 68% (Opus 3, June 2024) to 89% (Opus 4.1), and 96% for the model union.
  - Natural-language descriptions did not significantly help.
  - The authors attribute Verus's difficulty to its ghost vs. exec type distinction.
- **AlgoVeri** (arXiv 2602.09464): 77 classical algorithms with identical specs across languages. Dafny 40.3% (Gemini-3 Flash), Verus 24.7% — [arXiv](https://arxiv.org/html/2602.09464v1).
- **AutoVerus** (OOPSLA) — [arXiv 2409.13082](https://arxiv.org/html/2409.13082v3); [VeruSAGE-Bench arXiv 2512.18436](https://arxiv.org/pdf/2512.18436)
  - Verifier-guided generation, refinement and debugging proved more than 90% of 150 VerusBench tasks, more than half in under 30 s or 3 LLM calls.
  - On system-level VeruSAGE-Bench it reached only about 20%, while the best LLM-agent setup in a later Microsoft study reached more than 80%.
- **Type-constrained decoding** (Mündler et al., arXiv 2504.09246, PLDI'25): type-constrained decoding for TypeScript "reduces compilation errors by more than half" and significantly improves correctness in synthesis, translation and repair — [arXiv](https://arxiv.org/abs/2504.09246). The per-model figures were not retrieved.
- **MoonBit sampler**: compilation-rate improvement at about 3% performance loss, vendor-reported with no numbers — [MoonBit blog](https://www.moonbitlang.com/blog/ai-coding).
- **Self-repair caveat** (Olausson et al., ICLR 2024) — [arXiv 2306.09896](https://arxiv.org/abs/2306.09896)
  - At equal token budget, self-repair gains are modest: GPT-4 went from 66% to 71% at a 7,000-token budget, and GPT-3.5 gained nothing.
  - Feedback quality is the bottleneck: better feedback improved results in every case.
  - Diverse initial samples beat deep repair.
- **SPEAC**: deductive, compiler-side automatic repair of LLM output raised UCLID5 parsability to 84.8% — [arXiv 2406.03636](https://arxiv.org/html/2406.03636v4).

### Inferences
- For a no-resource language, **diagnostic quality is the substitute for training data**. Olausson shows the bottleneck is feedback quality, which for PG means the compiler's message and fix. Every PG diagnostic should carry:
  - the expected vs actual type;
  - the nearest valid symbol;
  - a minimal correct example of the construct;
  - a machine-applicable fix with a safety label.
- **Automatic, deductive repair before the agent sees an error** (SPEAC, Zero `fix --plan`) converts syntax-from-other-languages failures, about 80% of no-resource failures, into successes cheaply. A `pg fix --foreign-syntax` pass that rewrites common Python/Rust/TS idioms (for example `for x in`, `fn ->`, `let mut`, `===`) into PG would directly target the dominant failure class measured in 2606.16827 and CangjieBench.
- **Verification-friendly languages win when their spec syntax resembles what models saw.** Dafny-style `requires` / `ensures` beats Verus ghost/exec splits and Lean. PG contracts should look Dafny- or Eiffel-like, and PG must report "runtime-checked" vs "proved" honestly.
- Rust's top SWE-bench Multilingual rate is consistent with strong static checking that helps agents, but it is not proof of it. Do not claim causality.

### Gaps
- No controlled experiment varies *diagnostic format* (plain text vs JSON-with-fix) on a fixed language and measures agent pass rate. PG could run this itself.
- The type-constrained decoding numbers and the Pharo numbers were not retrieved.

## 5. How to build an agent benchmark for a new language

### Takeaway
The established recipe is to translate HumanEval, MBPP or McEval (and ClassEval for OOP) into the new language with an LLM plus manual test repair, decontaminate, and report pass@1 over multiple samples. On top of that:
- separate text→code from Python→code;
- measure several settings: direct, reference in context, RAG, and agent with tools;
- always report token cost and an equal-budget comparison.

### Cited Findings
- **2606.16827 recipe** — [arXiv HTML](https://arxiv.org/html/2606.16827)
  - Task sets: HumanEval (154 of the 161 MultiPL-E tasks), MBPP (355 of 399), and McEval-Hard (227 tasks, built from 385 "hard" McEval tasks after removing tasks without tests, duplicates and language-specific tasks).
  - Translation: ChatGPT translated Python sources, followed by syntax checks and manual inspection. Tests needed major fixes.
  - Audit: 4% of prompts and 0.6% of tests had issues in a 346-task sample. The Gleam creator reviewed 50 instances.
  - Sampling: temperature 0.2, 10 runs per task, with pass@1 averaged over the runs.
  - Statistics: McNemar's test with Benjamini–Hochberg correction and odds ratios.
  - Decontamination of training data: function-name matching plus 8-gram overlap.
  - **McEval-Hard discriminates far better than HumanEval** (for example, MoonBit with o3-mini 5-shot: 39.22 on HumanEval against 12.20 on McEval-Hard).
- **CangjieBench recipe** — [arXiv HTML](https://arxiv.org/html/2603.14501)
  - 248 hand-translated tasks (HumanEval + ClassEval), with both T2C and C2C.
  - Four settings: Direct, Syntax-Constrained, RAG, Agent.
  - Greedy decoding, one sample.
  - Reports compile rate alongside pass@1, a seven-way failure taxonomy (foreign syntax, API/library, type/mutability, duplicate definition, runtime exception, logic, timeout), token cost, and pass@1 per 1k tokens.
  - Agents run in a git-rollback sandbox with a step budget; a run without a compiling submission counts as failed.
- **Cangjie-bench (ILA-agent)**: covers generation (155 from HumanEval), translation (165 Java→Cangjie from TransCoder) and program repair (32 from QuixBugs). Reports accuracy on private tests plus compile rate, uses public tests for Submit, and ablates each tool — [arXiv](https://arxiv.org/html/2602.06976).
- **PyLang**: separates in-distribution (Codeforces) from out-of-distribution (MBPP) problems, uses an LLM judge (κ = 0.81 against humans) to classify "same algorithm, wrong implementation", and includes a "Restricted Python" control — [arXiv](https://arxiv.org/html/2605.15607v2).
- **Equal-budget comparison**: Olausson compares repair against i.i.d. sampling at equal token or sample budget, since pass@k alone overstates repair — [arXiv 2306.09896](https://arxiv.org/abs/2306.09896).
- **Agent self-assessment is unreliable**: chess-engine agents overstated their Elo by 200–1100 points, and some called forbidden libraries. Benchmarks need external oracles and anti-cheat checks — [arXiv 2606.13763](https://arxiv.org/html/2606.13763).
- **Vercel's eval hygiene**: target APIs absent from training data, use behaviour-based assertions, remove leakage and contradictions, and report build / lint / test separately — [Vercel](https://vercel.com/blog/agents-md-outperforms-skills-in-our-agent-evals).
- **Anthropic's tool-eval guidance**: realistic multi-call tasks, verifiable outcomes, a held-out set, and tracking of tool calls, tokens and tool errors. Read transcripts, not just scores — [Anthropic](https://www.anthropic.com/engineering/writing-tools-for-agents).

### Inferences
Concrete PG benchmark design ("PG-Eval"):
1. Translate MultiPL-E HumanEval (154) and MBPP (355) and McEval-Hard (227) to PG with an LLM, then compile and run the tests and fix them by hand. Add a ClassEval-style or multi-file subset that exercises contracts and capabilities.
2. Keep a **private held-out split** that is never published, since PG docs and examples will leak into future training data.
3. Use the following settings and ablations:
   - (a) direct;
   - (b) plus an 8KB language card;
   - (c) plus RAG over docs or code;
   - (d) an agent with only `pg build` / `pg run`;
   - (e) an agent with the full MCP toolset;
   - (f) leave-one-tool-out ablations (diagnostics-with-fix, type lookup, semantic query, `pg fix`, verifier).
4. Report pass@1 over 10 samples at T=0.2, compile rate, the CangjieBench failure taxonomy, tokens and tool calls per task, and pass@1 per 1k tokens. Add **pass@1 under a repair budget of N compile/run iterations**, compared against i.i.d. resampling at an equal token budget.
5. Run both T2C and Python→PG.
6. Use McNemar's test with BH correction and multiple models, including one cheap open model, since gains differ by model.
7. Add anti-cheat checks: forbid FFI or shelling out, and verify contracts with honest "proved vs runtime-checked" labels.

### Gaps
- No standard published "pass@k under repair budget" metric definition for agents was found beyond Olausson's equal-budget framework.
- McEval's original paper was not fetched directly.

## 6. How synthetic corpora and fine-tuning data are produced for a new language

### Takeaway
What works is **translation from a high-resource language with execution-based filtering** (MultiPL-T, Bridge-Coder, the PyLang agentic loop). Plain self-instruct in the target language produces poor data. Continued pre-training needs as much real code plus docs as possible; 13–28M tokens were enough for large gains. Fine-tuning fixes syntax but not semantics.

### Cited Findings
- **MultiPL-T** — [arXiv 2308.09895](https://arxiv.org/html/2308.09895v6); [HF dataset](https://huggingface.co/datasets/nuprl/MultiPL-T)
  - Translates Python functions to the target language and keeps only those passing tests in both languages. This produced tens of thousands of items for five languages.
  - Self-instruct was rejected because LLM-generated programs in low-resource languages are of poor quality.
- **Bridge-Coder**: a Python "bridge" plus guided transfer gave +18.7 average HumanEval across four languages — [arXiv HTML](https://arxiv.org/html/2410.18957).
- **PyLang**: Claude Opus 4.5 in an agentic loop with up to two interpreter-error retries. Only test-passing solutions were kept (30.4% yield) from 2,250 Codeforces problems with parallel Python. Even so, the fine-tuned models stayed 11–19 points below Python — [arXiv](https://arxiv.org/html/2605.15607v2).
- **2606.16827**: 28.3M tokens (Gleam) and 13.7M (MoonBit) of decontaminated GitHub code plus official docs for continued pre-training. 3.6M / 0.5M tokens of docstring/function pairs for fine-tuning, with summaries checked manually (median 5/5). Pre-training plus weight-diff transfer was best — [arXiv](https://arxiv.org/html/2606.16827).
- **No Silver Bullet**: fine-tuning helps 1B models but hurts 33B models, and translation pre-training adds nothing beyond fine-tuning — [arXiv](https://arxiv.org/html/2501.19085).
- **ILA-agent**: a fine-tuned specialised Cangjie model (34.84) was beaten by a general model with tools (73.55–81.94) — [arXiv](https://arxiv.org/html/2602.06976).
- **Pharo**: data curation plus continued pre-training plus fine-tuning of open code LLMs "substantially" beats base models (abstract only) — [arXiv](https://arxiv.org/abs/2607.04939).

### Inferences
- PG should build a **compiler-verified synthetic corpus** as a by-product of PG-Eval tooling:
  1. Take Python solutions from MBPP-like or Codeforces-like sources (excluding eval tasks).
  2. Have a frontier agent with the PG MCP translate them.
  3. Keep only items that compile, pass the tests, and pass `pg verify`, recording which contracts were proved.
  4. Decontaminate with name matching and 8-grams.
- Publish the corpus under a permissive license so it enters future pretraining. Being in the pretraining data is the long-run fix for "no-resource".
- The same verified pairs feed three uses: few-shot retrieval (RAG over *code*, which beat docs-RAG), the examples in the language card, and optional continued pre-training of a small open model with instruction transfer.
- Keep syntax stable, or the corpus decays.

### Gaps
- No study measures how many verified synthetic items are needed for a frontier model (via in-context use) versus an open model (via fine-tuning) to reach parity.
- No study measures using a verifier (contracts proved) rather than tests as the corpus filter, for a general-purpose language. Vericoding work uses verifiers but targets proof languages.
- Memory note used: the PG context comes from the user's memory note on the PG language. It records a test on LocateMe with known limits: the verifier proves 0 Float contracts, and the MCP `pg_run` always runs at -O0 and truncates output at 64 KB. These limits will affect any agent benchmark built on the current MCP server.
