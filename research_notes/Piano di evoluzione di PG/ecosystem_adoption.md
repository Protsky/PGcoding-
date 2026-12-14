# Ecosystem and adoption of young programming languages (2015–2026): lessons for PG

Scope: how Zig, Gleam, Rust, Go, Mojo, MoonBit, Odin, Nim, V, Carbon, Roc and others built libraries, interop, docs, community and stability; what failed; implications for PG, a memory-safe language that compiles to C. Research date: 2026-12-14. Sources were web-searched and fetched in this session. Secondary sources are marked as such.

## 1. Zig: C interop, zig cc, the build system and killer apps

### Takeaway
Zig's ecosystem did not start from Zig libraries. It started from being useful to C/C++ projects: `zig cc` as a cross-compiling drop-in C toolchain, plus direct use of C libraries. Its legitimacy came from three flagship apps: Bun, TigerBeetle and Ghostty. Their companies now fund most of the foundation, and in December 2025 one of them (Bun) was bought by an AI company. Zig is still pre-1.0 and has no central registry. Its breaking changes are tolerated because the killer apps absorb the cost.

### Cited Findings
- Uber's `hermetic_cc_toolchain` is a Bazel C/C++ toolchain built on `zig cc`. It bundles clang-17, musl and glibc 2.17–2.38 in a ~40 MB package. It began as the community project bazel-zig-cc and was later moved into Uber's GitHub — [uber/hermetic_cc_toolchain](https://Github.com/uber/hermetic_cc_toolchain)
- Uber used this hermetic toolchain to bring up its arm64 hosts — [Uber blog: Bootstrapping Uber's infrastructure on arm64 with Zig](https://www.uber.com/en-TR/blog/bootstrapping-ubers-infrastructure-on-arm64-with-zig)
- Third-party projects still adopt it. RVO2 merged a switch from toolchains_llvm to hermetic_cc_toolchain in May 2026 — [snape/RVO2 PR #64](https://github.com/snape/RVO2/pull/64)
- Every Zig installation ships source from musl libc and mingw-w64. The ZSF report says "Zig has great cross-compiling abilities" and ties that to its investment in testing infrastructure — [ZSF 2025 Financial Report](https://ziglang.org/news/2025-financials/)
- ZSF figures for 2024: income $670,672.59, expenses $520,748.91, contractors $306,362.09 at $60/hour. The report claims 92% of spending went to contributors, but its own table works out to about 88% — [ZSF 2025 Financial Report](https://ziglang.org/news/2025-financials/)
- The same report says donations show "overall a slow decline" and that, at current recurring income, ZSF "will not be able to renew everyone's contracts" — [ZSF 2025 Financial Report](https://ziglang.org/news/2025-financials/)
- Maintainer load is visible in the same report. Average time to close an issue is 7 months all-time and 11 months over the past year. Average time to close a PR is 16 days all-time, 30 days over the past year and 2 months over the past month. The gap between issues opened and closed is "widening" — [ZSF 2025 Financial Report](https://ziglang.org/news/2025-financials/)
- Corporate donors in that report: Bun $60,000, TigerBeetle $60,000, ZML $33,000, Blacksmith $14,000 — [ZSF 2025 Financial Report](https://ziglang.org/news/2025-financials/)
- Synadia and TigerBeetle pledged $512,000 to ZSF over two years (October 2025) — [TigerBeetle blog](https://tigerbeetle.com/blog/2025-10-25-synadia-and-tigerbeetle-pledge-512k-to-the-zig-software-foundation/)
- Mitchell Hashimoto, author of Ghostty, pledged $300,000 in October 2024 and another $400,000 in June 2026, $700,000 in total — [mitchellh.com](https://mitchellh.com/writing/zig-donation-2026); [ziglang.org news](https://ziglang.org/news/300k-from-mitchellh/)
- The community explicitly calls TigerBeetle, Bun and Ghostty Zig's "killer apps" — [Ziggit: Ghostty 1.0 released](https://ziggit.dev/t/terminal-emulator-ghostty-1-0-released/7533)
- Ghostty is "100% Zig" except the macOS app runtime, which is partly Swift — [Mitchell Hashimoto: Ghostty and useful Zig patterns](https://mitchellh.com/writing/ghostty-and-useful-zig-patterns)
- Bun reportedly builds its macOS, Linux and Windows binaries from one host with `zig cc`. This is a secondary source — [youngju.dev summary](https://www.youngju.dev/blog/culture/2026-05-16-modern-zig-2026-zig-0-14-andrew-kelley-bun-tigerbeetle-ghostty-comptime-zon-roc-deep-dive.en)
- Anthropic acquired Bun on 2–3 December 2025, its first acquisition. Bun stays MIT-licensed and open source. Anthropic had been using it for Claude Code since July 2025 — [Anthropic announcement](https://anthropic.com/news/anthropic-acquires-bun-as-claude-code-reaches-usd1b-milestone); [Simon Willison](https://simonwillison.net/2025/Dec/2/anthropic-acquires-bun/)
- Bun's author moved from unsafe Rust to Zig because Zig "is a language that understands that you are going to be doing memory-unsafe things." Ghostty's author describes his choice as a matter of taste: "When I write and read Rust, I'm not having fun" — [sxlijin: Zig case studies](https://sxlijin.github.io/2025-12-05-zig-case-studies)
- Roc rewrote its compiler, reportedly ~300k lines, from Rust to Zig. The main stated drivers were compile speed and architecture. Secondary outlets report 35 ms incremental rebuilds against ~3.4 s in Rust, and that Feldman used Claude to classify 3,027 bug reports across both versions. These numbers are unverified against the primary post-mortem — [Feldman's rewrite gist](https://gist.github.com/rtfeldman/77fb430ee57b42f5f2ca973a3992532f); [byteiota (secondary)](https://byteiota.com/roc-rewrites-300k-lines-from-rust-to-zig-35ms-rebuilds-fewer-bugs/); [Weekly Rust](https://weeklyrust.substack.com/p/why-roc-is-moving-away-from-rust)
- The Zig package manager has been built into the `zig` binary since 0.11 (August 2023). There is no central registry: dependencies are URLs, usually GitHub tarballs, pinned by a content hash in `build.zig.zon` — [nesbitt.io: Unboxed Zig](https://nesbitt.io/2026/07/09/unboxed-zig.html)
- Criticism of that model: only the repository owner or the source host can remove a malicious version. Neither has a way to signal downstream `.zon` files that already pin its hash — [nesbitt.io: Zig and the M×N supply chain problem](https://nesbitt.io/2026/01/29/zig-and-the-mxn-supply-chain-problem)
- Zig is reported as still pre-1.0 (0.16, April 2026). This is a secondary source — [youngju.dev](https://www.youngju.dev/blog/culture/2026-05-16-modern-zig-2026-zig-0-14-andrew-kelley-bun-tigerbeetle-ghostty-comptime-zon-roc-deep-dive.en)
- Stack Overflow 2025 "admired" ranking: Zig 64%, behind Rust 72%, Gleam 70% and Elixir 66% — [Stack Overflow 2025 survey](https://survey.stackoverflow.co/2025/technology/)

### Inferences
- Zig's route in was "a better tool for C programmers today", not "rewrite your world in Zig". PG compiles to C, so its natural equivalent is two things. First, make `pg bindgen` plus a PG-wrapped C library work as well as `@cImport`. Second, emit readable C that a C project can vendor.
- A single killer app does more than hundreds of small packages. A small team should dog-food PG on one visible, useful program rather than seed a broad registry.
- Zig survives breaking changes because its users pin a version and upgrade deliberately. PG has no tags at all, so nobody can even pin a version. That is a step below Zig.

### Gaps
- No primary source fetched on the history of `@cImport` or on how many Zig packages wrap C libraries.
- Zig has no registry, so no package count exists. Ecosystem size can only be seen through proxies such as GitHub topics.
- The Roc rewrite figures were not checked against the primary write-up.

## 2. Gleam: reusing the Erlang and JS ecosystems, v1.0, package count

### Takeaway
Gleam began life with a large inherited ecosystem: it publishes to Hex and can call any Erlang/Elixir package, and it also targets JavaScript. Its v1.0 in March 2024 drew a clear line around what is stable. By end-2024, 8% of survey respondents ran it in production. It has about 1,811 native packages, and it hit 70% "admired" on Stack Overflow 2025, yet only 1.1% of respondents had done extensive work in it. Funding comes from GitHub Sponsors, about half of it from a single company, Fly.io, and there is one full-time developer.

### Cited Findings
- The Gleam package index shows "1811 packages are available!" (fetched December 2026) — [packages.gleam.run](https://packages.gleam.run/)
- Total Gleam package downloads: 34,965,743. Top packages: gleam_stdlib 3.08M, gleeunit 1.85M, gleam_erlang 1.40M, gleam_otp 1.14M, gleam_json 1.08M. The creator, lpil, owns 106 packages — [packages.gleam.run/internet-points](https://packages.gleam.run/internet-points)
- An older, undated secondary source put native Gleam packages at ~200, against more than 20,000 Hex packages that Gleam can use. Taken with the 1,811 above, this implies several-fold growth after v1 — [dev.to (secondary)](https://dev.to/pullflow/gleam-the-new-functional-language-developers-actually-want-to-use-5h6p)
- What v1.0 (4 March 2024) covers: language design, compiler, build tool, package manager, formatter, language server, and the WASM and JS APIs. The stdlib got its own v1 soon after. "Gleam follows semantic versioning, so maintaining backwards compatibility is now a priority." Security and soundness fixes are exempt. New features will be added "extremely conservatively" — [Gleam v1 announcement](https://gleam.run/news/gleam-version-1/)
- The v1 post says Gleam would ask popular packages to relax their version constraints so the ecosystem could move to v1 smoothly — [Gleam v1 announcement](https://gleam.run/news/gleam-version-1/)
- Funding and team: "one full-time developer working on Gleam (me!)". Fly.io provides "approximately half the funding". The creator earns less than half the median London lead developer salary — [Gleam v1 announcement](https://gleam.run/news/gleam-version-1/)
- Post-v1 priorities: the language server first, then web-development libraries, then docs and tutorials — [Gleam v1 announcement](https://gleam.run/news/gleam-version-1/)
- 2024 developer survey, the first one: 841 responses. 632 currently use Gleam. 52 use it in production, about 8%. By target, 571 use Erlang and 297 JavaScript. 228 use it in web browsers — [Gleam developer survey 2024 results](https://gleam.run/news/developer-survey-2024-results)
- Where respondents follow Gleam news: Discord 238, gleam.run 197, Gleam Weekly newsletter 193, Reddit 147, Twitter 124, lobste.rs 82, Hacker News 57 — [Gleam developer survey 2024 results](https://gleam.run/news/developer-survey-2024-results)
- Projects: 574 respondents build applications and 200 build libraries. Only 1 production respondent's organisation sponsors Gleam (1 yes, 37 no) — [Gleam developer survey 2024 results](https://gleam.run/news/developer-survey-2024-results)
- Improvement requests from the survey: easier JSON decoding, OTP expansion, LSP rename, more docs (video and production guidance), single-binary compilation, and stable core libraries including a time library. The team explicitly declined a larger stdlib and a Rails-style framework — [Gleam developer survey 2024 results](https://gleam.run/news/developer-survey-2024-results)
- Stack Overflow 2025: Gleam debuted at 70% admired, second only to Rust's 72%. Only about 1.1% of respondents reported extensive work in it. The 1.1% figure comes via secondary coverage — [Stack Overflow 2025](https://survey.stackoverflow.co/2025/technology/); [byteiota (secondary)](https://byteiota.com/gleam-hits-70-admiration-in-stack-overflow-survey-2025/)
- Gleam's 2025 survey was open in late 2025. No results were found — [developer-survey.gleam.run](https://developer-survey.gleam.run/)

### Inferences
- "Reuse a host ecosystem" is Gleam's key move. For PG, the host is C: every C library is a potential PG package through bindgen, the way Hex was for Gleam.
- Gleam kept its stdlib deliberately small and pushed web, JSON and time work into separate first-party packages that one prolific maintainer owns. That spreads load, but it leaves the bus factor at about one.
- Admiration does not equal usage (70% against ~1.1%). Do not read "people love the demo" as adoption.
- A newsletter and a single chat community (Discord) beat Hacker News as ongoing channels: 193 and 238 against 57.

### Gaps
- The packages.gleam.run count is undated. It is assumed current as of December 2026.
- No Gleam 2025 survey results were found.
- No data on how many Gleam projects call Erlang/Elixir packages directly through FFI.

## 3. Rust, Go, Swift: stability guarantees, tooling (rustup/cargo/crates.io), learning materials

### Takeaway
Rust 1.0 (2015) and Go 1 (2012) both turned "it keeps changing" into an explicit contract. Rust's contract is six-week release trains, a stable/nightly split and later editions. Go's is the Go 1 promise, formalised further with GODEBUG and the go.mod `go` line in 1.21. Both shipped the package manager and build tool in or alongside the compiler. Ten years on, Cargo is the most admired cloud and infrastructure tool on Stack Overflow, crates.io holds hundreds of thousands of crates, and Go users cite the stdlib, tooling and "boring is good" stability as the reasons for 91% satisfaction.

### Cited Findings
- Rust 1.0 (15 May 2015): "The 1.0 release marks the end of that churn." Breaking changes are "largely out of scope", with caveats such as compiler bugs. Releases moved to a six-week train model. 1.0 had about 214 distinct contributors. Cargo and crates.io had been announced about six months earlier and were presented as core — [Rust 1.0 announcement](https://blog.rust-lang.org/2015/05/15/Rust-1.0/)
- crates.io reportedly held 369,255 crates and ~531.9 billion all-time downloads in November 2026. This is a secondary source citing the registry counter — [commandlinux (secondary)](https://commandlinux.com/statistics/package-manager-downloads-npm-pypi-cargo/). A separate analysis covered 200,650 crates as of October 2025 — [00f.net](https://00f.net/2025/10/17/state-of-the-rust-ecosystem/). The two counts differ widely, possibly because of different methods.
- lib.rs reports 39,024 users or teams owning crates — [lib.rs/stats](https://lib.rs/stats)
- State of Rust survey 2024: 7,310 completed responses. 38% use Rust for most of their work coding, 45% say their organisation makes non-trivial use of it, and 53% use it daily. Learning is mainly from the official docs and the Book. Slow compilation is the top productivity limiter. Among non-users, about 31% cite perceived difficulty. Almost a third use latest nightly. Edition 2024 shipped with Rust 1.85 — [2024 State of Rust Survey](https://blog.rust-lang.org/2025/02/13/2024-State-Of-Rust-Survey-results/)
- Stack Overflow 2025: Cargo is the most admired cloud development and infrastructure tool at 71%. uv is the most admired SO-tag technology at 74% — [Stack Overflow 2025](https://survey.stackoverflow.co/2025/technology/)
- The Go 1 promise (2012): programs written to the Go 1 spec "will continue to compile and run correctly, unchanged". "There will not be a Go 2 that breaks Go 1 programs." Go 1.21 formalised GODEBUG opt-outs, kept for at least two years, and tied default behaviour to the go.mod `go` line. Google tests toolchain changes against its internal Go code and rolls back breakage — [go.dev/blog/compat](https://go.dev/blog/compat)
- Go developer survey 2025: 5,379 valid responses. 91% satisfied and 62% very satisfied, stable since 2019. Satisfaction is attributed to the stdlib and built-in tooling. 26% list "finding trustworthy Go modules" among their top three frustrations. The top frustration (33%) is making sure code follows Go idioms — [Go Developer Survey 2025](https://go.dev/blog/survey2025)
- In the same survey, 53% use AI tools daily, but 53% name non-functional code as the main problem with them and 30% name poor-quality working code. Only 13% are very satisfied with AI tools, against 62% for Go itself — [Go Developer Survey 2025](https://go.dev/blog/survey2025)
- JetBrains Developer Ecosystem 2025 (24,534 respondents): languages developers plan to adopt next are Go 11%, Rust 10%, Python 7%, Kotlin 6%, TypeScript 6%. The "Language Promise Index" ranked TypeScript, Rust and Go highest — [JetBrains Research 2025](https://blog.jetbrains.com/research/2025/10/state-of-developer-ecosystem-2025/). In the 2026 edition Rust leads intent to adopt within six months at 10%, Go 8%, Python 5% (secondary) — [TechRepublic](https://www.techrepublic.com/article/news-jetbrains-2026-python-javascript-rust-survey/)

### Inferences
- In both cases a versioned contract preceded the ecosystem. PG has no tags, so a 0.x tag with a written "what may break and how you'll be told" policy is a cheap way to signal trust. Go's GODEBUG idea maps well onto PG: per-module `pg = "0.x"` behaviour pinning.
- Tooling inside the main binary (cargo, `go` subcommands) is a top-admired feature. PG already has `pg` with pkg, bindgen, LSP and MCP, so the priority is making it reliable and documented, not adding scope.
- Go's survey shows AI tools produce non-idiomatic or broken code even for a mainstream language. For a language with no training data the problem is worse, so PG must supply idioms machine-readably: a style guide, lints with fixes, examples.

### Gaps
- No quantitative data found on Rust by Example or Rustlings usage. The 2024 Rust survey gives no percentages per learning resource.
- No source fetched on Swift: ABI stability in Swift 5, Swift 3's source-breaking change, Apple as sponsor. Not covered.
- No exact crate count at the 2015 1.0 release.
- Two crates.io counts (200k in October 2025, 369k in November 2026) are hard to reconcile. Treat them as an order of magnitude.

## 4. Other young languages: Mojo, MoonBit, Odin, Nim, V, Carbon, Roc (and Crystal, Hare, Vale, Hylo)

### Takeaway
What helped: an anchor product from the language's own creators (Odin and JangaFX), corporate backing with a credible open-source path (Mojo), and honest timelines (Carbon). What hurt: a bus factor of one with no foundation (Nim), and marketing features before they work (V's autofree). The AI-native pitch is already taken by MoonBit, which built AI-specific sampling into its toolchain, and by Mojo, which ships official agent "skills".

### Cited Findings
- **Mojo:** 1.0 shipped 11 August 2026 (Modular 26.5): "During the 1.x timeframe, changes should primarily be additive". Breaking changes would follow mature-language practice. Nearly 200 contributors, more than 1,100 PRs and more than 1,000 issue filers. Installed via `uv pip install mojo`. It ships official "Mojo AI Skills" for coding agents, with 7.2K+ downloads via skills.sh — [Modular: Mojo 1.0 is here](https://modular.com/blog/modular-26-5-mojo-1-0-is-here)
- Mojo open-sourced in stages: core stdlib in March 2024, full stdlib in May 2025 (25.3). The 1.0 post says the compiler and toolchain "will" be open-sourced in 2026. Other sources say this happened at 1.0 and link it to Qualcomm's acquisition of Modular. The sources conflict on whether the compiler release has already happened — [Modular 25.3](https://www.modular.com/blog/modular-platform-25-3-450k-lines-of-open-source-code-and-pip-install-modular); [Phoronix](https://www.phoronix.com/news/Modular-Mojo-Open-Source)
- **MoonBit** markets itself as an "AI native" toolchain. Its design features: separate top-level and local definitions, mandatory signatures on top-level definitions, and structural interfaces. The stated aims are linear generation and fewer KV-cache misses. Its sampler does "local sampling" for syntax and "global sampling" for types, with backtracking. The team claims "significantly" improved compile rates at a ~3% speed cost, with no figures in the text — [MoonBit AI blog](https://moonbitlang.com/blog/moonbit-ai)
- MoonBit 0.10.0 (June 2026) targets 1.0 for Q3 2026. The registry (mooncakes.io) size is unverified. A Chinese media figure of ~16,000 packages cites ChatGPT as its source and is unreliable — [MoonBit 0.10.0 release](https://www.moonbitlang.com/updates/2026/06/08/moonbit-0-10-0-release); [mooncakes intro](https://dev.to/moonbitlang/introducing-moonbit-package-manager-mooncakesio-2l9b)
- **Odin:** JangaFX's EmberGen, GeoGen and LiquiGen are written entirely in Odin. EmberGen is claimed to be used by 150+ studios, and by 200+ in a later company claim. Odin's docs still say "The Odin compiler is still in development" — [odin-lang.org](https://odin-lang.org/); [EmberGen showcase](https://odin-lang.org/showcase/embergen/); [80.lv](https://80.lv/partners/jangafx)
- **Nim:** community threads put Nim's lack of adoption down to bus factor and perception, e.g. "one developer with a high bus-factor". The project refused to set up a foundation and is funded via Patreon and Open Collective. Nim 2.0 shipped 1 August 2023. These are anecdotal forum sources — [r/nim: why Nim is not popular](https://redlib.hbubli.cc/r/nim/comments/1i2z942/why_nim_is_not_popular); [Open Collective](https://opencollective.com/Nim); [InfoQ 2018](https://www.infoq.com/articles/got-nim)
- **V:** the official docs now say "Autofree is still WIP. Until it stabilises and becomes the default, please avoid using it." V uses a GC "for now", even though autofree was an early headline feature planned as default for 0.3. Critics point to a gap between promises and delivery; the fairness of some criticism is disputed — [V docs: memory management](https://docs.vlang.io/memory-management.html); [V review 2023](https://n-skvortsov-1997.github.io/reviews); [HN thread](https://news.ycombinator.com/item?id=37291607)
- **Carbon** (Google-backed): 0.1 was pushed to "at the soonest, the end of 2026" after memory safety was added to its scope. The project frames its dates as lower bounds. 0.1 is an evaluation MVP focused on C++ interop — [Carbon roadmap](https://docs.carbon-lang.dev/docs/project/roadmap.html); [Proposal p4880](https://docs.carbon-lang.dev/proposals/p004880-safety-milestones-and-a-2025-roadmap.html)
- **Roc:** rewrote its compiler from Rust to Zig (see section 1). In March 2024 Feldman had said the plan was "to stick with Rust indefinitely", which shows a young language can still make a large, disruptive change — [Weekly Rust](https://weeklyrust.substack.com/p/why-roc-is-moving-away-from-rust)

### Inferences
- PG's "AI-native" claim has to beat MoonBit (constrained sampling inside the toolchain) and Mojo (official agent skills). PG's MCP server and structured diagnostics are comparable. An agent-skills or `llms.txt` bundle plus measured LLM pass rates would separate PG from the rest.
- V shows that headline claims ("memory-safe", "near-C fast", "proved") that are not yet true cost trust for years. This is directly relevant to PG's verification claims.
- Nim shows that a bus factor of one with no governance is a visible adoption blocker. PG run mostly by AI agents needs documented human ownership, a governance note and reproducible builds so outsiders don't read it as a "one-person or bot project".

### Gaps
- No sources fetched for Crystal (Manas sponsorship, 1.0 in 2021), Hare (deliberately no package manager, distro packaging), Vale or Hylo (research-stage languages). These are not covered by evidence here.
- No verified current package count for mooncakes.io or for Odin's ecosystem.

## 5. Rosetta Code, Exercism, Advent of Code, playgrounds and "tour of" sites (onboarding and LLM training data)

### Takeaway
Exercism exercises are now the basis of a widely cited LLM coding benchmark, so a language's Exercism track also feeds AI evaluation and training. Research shows LLM accuracy tracks training-data volume, and that synthetic, test-validated translated corpora can double performance on low-resource languages. For a brand-new language this is the strongest evidence-backed lever.

### Cited Findings
- The Aider "polyglot" benchmark uses the 225 hardest of the 697 Exercism exercises in C++, Go, Java, JavaScript, Python and Rust. It replaced an earlier benchmark of all 133 Python Exercism exercises — [Aider blog: polyglot](https://aider.chat/2024/12/21/polyglot.html); [Epoch AI](https://epoch.ai/benchmarks/aider-polyglot)
- Code LLMs "struggle with low-resource languages, like OCaml and Racket". The Stack holds 64 GB of Python against ~1 GB of OCaml and 0.5 GB of Scheme/Racket — [Cassano et al., MultiPL-T](https://arxiv.org/html/2308.09895v6)
- MultiPL-T builds semi-synthetic data by having an LLM translate Python into the target language and keeping only translations that pass tests. This doubled MultiPL-E performance for Racket and OCaml, and brought Lua to the base model's Python level — [Cassano et al.](https://arxiv.org/html/2308.09895v6)
- "No Silver Bullet" (2025): across six LLMs, the gap between high- and low-resource languages is large for R and Racket and smaller for Julia and Lua. No single fix works uniformly — [Giagnorio et al.](https://arxiv.org/html/2501.19085v1)
- Advent of Code community survey: Python 3 leads (e.g. 43.2% in one year's data). A Reddit comment lists Python, Rust and C++ as the 2024 top 3; this is unverified — [AoC surveys](https://jeroenheijmans.github.io/advent-of-code-surveys); [r/adventofcode 2024 results](https://redlib.hbubli.cc/r/adventofcode/comments/1hkybho/2024_unofficial_aoc_2024_survey_results)
- Gleam lists improved docs (including video) as a top community request, and the LSP as its first post-v1 priority — [Gleam survey 2024](https://gleam.run/news/developer-survey-2024-results); [Gleam v1](https://gleam.run/news/gleam-version-1/)

### Inferences
- PG starts at "no-resource" level: LLMs have never seen it. The MultiPL-T recipe fits PG's agent-heavy team well: translate a test-validated corpus (Exercism problem specs, Rosetta tasks, MultiPL-E/HumanEval) into PG, check it with the compiler and tests, and publish it under an open licence. The result is examples, a regression suite, a benchmark and future training data all at once.
- An Exercism track (it needs a test runner, ~20+ exercises and mentors) gives a public, versioned dataset that benchmark authors already mine.
- A playground already exists. Linking every docs example to a "run in playground" button makes the docs executable and self-checking.

### Gaps
- No quantitative data found on Rosetta Code's effect on adoption or on "tour of" sites (A Tour of Go, Gleam's language tour).
- No exact per-language Advent of Code 2024 percentages for Zig, Gleam or Rust.
- No published measurement found of how LLM accuracy on a new language changes after it gains an Exercism track.

## 6. Documentation practices: Diátaxis, examples-first, doc tests, cookbooks

### Takeaway
Diátaxis splits docs into four kinds: tutorials, how-to guides, reference and explanation. It is the most widely adopted framework (Canonical uses it company-wide, and Gatsby and Python have adopted or discussed it). Young-language users mostly ask for production-oriented guides and stable core libraries. In surveys, official docs and the Book are the main ways people learn.

### Cited Findings
- Diátaxis's four kinds are tutorials, how-to guides, reference and explanation — [diataxis.fr](https://diataxis.fr/)
- Canonical announced in December 2021 that it is adopting Diátaxis. "All of Canonical's product documentation is adopting (or will adopt) Diátaxis" — [Canonical blog](https://canonical.com/blog/diataxis-a-new-foundation-for-canonical-documentation)
- Gatsby reorganised its open-source docs with Diátaxis as "our go-to resource" — [diataxis.fr](https://diataxis.fr/)
- Python core devs discussed adopting Diátaxis for Python's docs — [discuss.python.org](https://discuss.python.org/t/adopting-the-diataxis-framework-for-python-documentation/15072.md)
- Rust users learn mainly from the official docs and the Book, and many read crate source code — [2024 State of Rust Survey](https://blog.rust-lang.org/2025/02/13/2024-State-Of-Rust-Survey-results/)
- Even Go veterans need docs: 15–25% often look up documentation for core `go` subcommands other than `go test` — [Go survey 2025](https://go.dev/blog/survey2025)
- Gleam users asked for more docs, especially video and production guidance — [Gleam survey 2024](https://gleam.run/news/developer-survey-2024-results)

### Inferences
- For PG, doc tests are the most valuable practice: every code block in docs and std module docs is compiled and run in CI, and also via MCP. This matters even more when agents write the docs. Untested examples in a new language are the main source of LLM hallucinations about it.
- A "PG for C programmers" how-to and a cookbook (read a file, parse JSON, call a C library, HTTP GET, CLI tool) map to the std modules PG already has.

### Gaps
- No quantitative study found linking Diátaxis or doc tests to adoption.
- Not researched: how Rust's rustdoc doctests or Elixir's doctests affect library quality.

## 7. Supply chain and trust for a registry: Sigstore, TUF, trusted publishing, cargo-vet

### Takeaway
The industry baseline set in 2025 is "trusted publishing": OIDC from CI, no long-lived tokens, with Sigstore provenance attestations. PyPI, npm, crates.io, NuGet, Packagist and RubyGems all have it. cargo-vet's shared, importable audit files are a cheap trust layer that does not need a registry operator. Zig's hash-only decentralised model is criticised for having no revocation path.

### Cited Findings
- PyPI attestations reached GA in November 2024 and are on by default for Trusted Publishing via the canonical GitHub Action. At launch, just over 5% of the top 360 projects published attestations — [PyPI blog](https://blog.pypi.org/posts/2024-11-14-pypi-now-supports-digital-attestations/); [Sigstore blog](https://blog.sigstore.dev/pypi-attestations-ga/); [Trail of Bits](https://blog.trailofbits.com/2024/11/14/attestations-a-new-generation-of-signatures-on-pypi/)
- By end-2025, more than 20% of PyPI file uploads came through trusted publishers and 17% carried an attestation. This figure comes via search summary — [PyPI blog: trusted publishers for orgs](https://blog.pypi.org/posts/2025-11-10-trusted-publishers-coming-to-orgs/)
- npm trusted publishing launched 31 July 2025. With it, provenance is published by default. GitHub revoked all classic npm tokens on 9 December 2025 — [socket.dev](https://socket.dev/blog/npm-trusted-publishing); [npm/provenance](https://github.com/npm/provenance)
- crates.io added trusted publishing in July 2025. No source confirms that crates.io issues Sigstore attestations — [crates.io development update](https://blog.rust-lang.org/2026/01/21/crates-io-development-update)
- cargo-vet has been fully operational in mozilla-central since June 2022. Google publishes its crate audits openly so others can import them. A vendor blog claims joint audits covered ~14,140 crates by March 2025 (unverified) — [Mozilla dev-platform](https://groups.google.com/a/mozilla.org/g/dev-platform/c/j6cKDRP7jWY); [Google Open Source Blog](https://opensource.googleblog.com/2023/05/open-sourcing-our-rust-crate-audits.html); [mozilla/cargo-vet](https://github.com/mozilla/cargo-vet)
- On Zig's decentralised hash-pinned model, a malicious version cannot be revoked for downstream users who already pinned its hash — [nesbitt.io](https://nesbitt.io/2026/01/29/zig-and-the-mxn-supply-chain-problem)
- 26% of Go developers list finding trustworthy modules among their top three frustrations. That holds even with sum.golang.org and pkg.go.dev in place — [Go survey 2025](https://go.dev/blog/survey2025)

### Inferences
- A minimal but credible stack for PG's signed registry, in order:
  1. Lockfile with content hashes. Most likely already there; verify.
  2. Publishing only from CI via OIDC trusted publishing, with Sigstore keyless signatures and a transparency-log entry.
  3. Yank and advisory support, i.e. revocation, which Zig lacks.
  4. Optional cargo-vet-style audits stored as `audits.toml` in the repo, which agents can produce and humans can sign off.
- Full TUF is heavyweight for a registry with zero packages. Signed index snapshots with key rotation cover the main threats until there is real traffic.

### Gaps
- No primary source fetched on TUF deployment status (PyPI PEP 458/480, RubyGems).
- No adoption data for Go's checksum database or for crates.io trusted publishing.

## 8. Signals developers and companies look for before adopting a new language

### Takeaway
Survey data points to production users, ecosystem and libraries, tooling (package manager and LSP), stability and backward compatibility, and visible sustainability (funding, more than one maintainer). Admiration scores are high for young languages but say little about usage. Trust in AI output is falling, so verifiable correctness signals (tests, CI, honest benchmarks) matter more.

### Cited Findings
- Stack Overflow 2025: 46% of developers do not trust the accuracy of AI tool output, up from 31% in 2024 — [Stack Overflow press release](https://stackoverflow.co/company/press/archive/stack-overflow-2025-developer-survey/)
- Rust non-users: the most common reason is not having had a chance to try it, and ~31% cite perceived difficulty. Former users: 36% cite factors outside their control, and 63% would use Rust again — [State of Rust 2024](https://blog.rust-lang.org/2025/02/13/2024-State-Of-Rust-Survey-results/)
- Rust organisational use: 45% of respondents' organisations make non-trivial use of Rust, up 7 points year on year — [State of Rust 2024](https://blog.rust-lang.org/2025/02/13/2024-State-Of-Rust-Survey-results/)
- Gleam: 8% of survey respondents ran it in production within a year of v1, yet only 1 of 38 production organisations sponsors it — [Gleam survey 2024](https://gleam.run/news/developer-survey-2024-results)
- Go: 26% struggle to find trustworthy modules, and the top frustration (33%) is following idioms — [Go survey 2025](https://go.dev/blog/survey2025)
- Comments on Nim's adoption cite the lack of "a good corporate sponsor and a couple of widely known success stories" — [HN via hn.svelte.dev](https://hn.svelte.dev/item/44931415)
- ZSF warns publicly that it may not be able to renew contracts. Visible funding fragility is itself a public signal — [ZSF 2025](https://ziglang.org/news/2025-financials/)

### Inferences
- The checklist an evaluator applies, roughly in order:
  - Is there a tagged release with a changelog and a stability policy?
  - Who else uses it in production?
  - Can I call my existing C libraries?
  - Are there an LSP, formatter, package manager and docs that compile?
  - Who maintains it, and will it exist in 3 years?
  - Are the benchmarks reproducible?
- PG currently fails the first, second and fifth. These cost little to fix compared with compiler work.

### Gaps
- No HN-thread quantitative analysis of adoption signals was performed.
- The JetBrains 2026 language-migration study (blog.jetbrains.com/research/2026/08/programming-language-migration/) returned HTTP 403, so its findings on migration drivers are missing.

## 9. Synthesis: prioritized ecosystem work for PG (small, mostly-AI team, in parallel with compiler fixes)

### Takeaway
On the evidence above, the highest-leverage, lowest-cost moves are, in order:
- Trust signals: tags, a stability policy, a changelog.
- Executable docs and test-validated example corpora, which double as LLM training and evaluation data.
- A polished C-interop story, Zig's route in.
- One real flagship program.
- Registry trust via CI trusted publishing.

Broad package seeding and a large stdlib come last: Gleam declined to grow its stdlib, and admiration without production users does not build an ecosystem.

### Cited Findings
- Stability contracts preceded ecosystem growth in Rust and Go — [Rust 1.0](https://blog.rust-lang.org/2015/05/15/Rust-1.0/); [Go compat](https://go.dev/blog/compat)
- Gleam's v1 scoped stability precisely and was followed by roughly 1,811 packages and 8% production use among survey respondents — [Gleam v1](https://gleam.run/news/gleam-version-1/); [packages.gleam.run](https://packages.gleam.run/); [Gleam survey 2024](https://gleam.run/news/developer-survey-2024-results)
- Test-validated synthetic translation doubles LLM performance on low-resource languages — [MultiPL-T](https://arxiv.org/html/2308.09895v6)
- Exercism exercises underpin a major LLM coding benchmark — [Aider polyglot](https://aider.chat/2024/12/21/polyglot.html)
- `zig cc` and its hermetic C toolchain gave Zig industrial use (Uber) before Zig 1.0 — [Uber hermetic_cc_toolchain](https://Github.com/uber/hermetic_cc_toolchain)
- Killer apps fund and legitimise a language: Bun, TigerBeetle and Ghostty pledged or donated over $1.2M in total to ZSF — [ZSF](https://ziglang.org/news/2025-financials/); [TigerBeetle](https://tigerbeetle.com/blog/2025-10-25-synadia-and-tigerbeetle-pledge-512k-to-the-zig-software-foundation/); [mitchellh](https://mitchellh.com/writing/zig-donation-2026)
- Trusted publishing with Sigstore became the cross-registry norm in 2025 — [PyPI](https://blog.pypi.org/posts/2024-11-14-pypi-now-supports-digital-attestations/); [npm](https://socket.dev/blog/npm-trusted-publishing)
- Competing AI-native languages already ship agent skills (Mojo) and AI-specific sampling (MoonBit) — [Modular](https://modular.com/blog/modular-26-5-mojo-1-0-is-here); [MoonBit](https://moonbitlang.com/blog/moonbit-ai)

### Inferences
Prioritized list. Each item can be worked on in parallel by an agent and is independent of compiler bug-fixing unless noted.

**P0: trust basics (days)**
1. Cut `v0.1.0`, then tag regularly (e.g. every 2–4 weeks).
2. Write `STABILITY.md`, modelled on Gleam v1's scoping and Go's compat doc. Say what is stable, what may break, and how breaks are announced. Consider an edition or `pg-version` field in the manifest, GODEBUG-style.
3. Keep a CHANGELOG generated from commits.
4. Publish release binaries with checksums and Sigstore signatures.
5. Add governance and ownership notes: named human owner, how agents contribute, and a security contact. This answers the Nim bus-factor objection.
6. Publish an honest status page: what is proved, what is runtime-checked, known bugs. This avoids V's credibility trap.

**P0: executable documentation (ongoing, very agent-friendly)**
7. Doc tests: every code block in the docs and std module docs compiles and runs in CI.
8. Restructure the docs along Diátaxis lines:
   - a "Tour of PG" tutorial tied to the playground;
   - how-to cookbook recipes for each std module (json, regex, http, time, path, math, csv, cli);
   - generated API reference;
   - explanation pages on memory safety, capabilities and verification.
9. Publish `llms.txt` / `llms-full.txt`, plus an agent skills bundle (as Mojo does) that encodes PG idioms. Go's data shows idioms are the top pain even in mainstream languages.

**P1: corpus as examples, tests, benchmark and training data (weeks, ideal for agents)**
10. Port a test-validated corpus to PG, MultiPL-T style: MultiPL-E/HumanEval-style problems, Exercism problem specs and Rosetta Code tasks. Accept only programs that pass tests. Publish under an open licence in a public repo. This grows "3 examples" to hundreds and doubles as a compiler regression suite.
11. Prepare an Exercism track. Its requirements are a test runner (Docker), exercises and docs; mentors can come later.
12. Measure and publish LLM pass rates on PG, with and without docs or skills in context. That gives an "AI-native" claim backed by numbers, which no rival language has published yet (MoonBit gives no figures).

**P1: C-interop story (Zig's route in)**
13. Make `pg bindgen` robust on 5–10 popular C libraries, e.g. zlib, sqlite3, libcurl, raylib, a JSON or crypto library. Publish each wrapper as a first-party package. This seeds the registry with useful packages instead of toy ones, the way Gleam reused Hex.
14. Write a "use PG inside an existing C project" guide. Emitted C is vendorable, and the build integrates with Make, CMake and Meson.
15. Show cross-compilation if the C backend allows it.

**P1: registry trust (minimal credible)**
16. CI-only publishing via OIDC trusted publishing, with Sigstore keyless signatures and a transparency log.
17. Lockfile with content hashes.
18. Yank and security advisories: the revocation Zig lacks.
19. Optional cargo-vet-style `audits.toml` that agents draft and humans approve.
20. Defer full TUF until there is real traffic.

**P2: flagship and community**
21. Build one useful flagship program in PG, e.g. a fast CLI tool, a small HTTP service, or a port of the LocateMe geometry kernel already tested for bit-identity. Write it up with reproducible benchmarks against C, Rust and Zig. Killer apps were Zig's adoption engine.
22. Pick one community channel (Discord or Zulip) and a monthly newsletter or "This month in PG". Gleam data shows these beat HN as ongoing channels: 238 and 193 respondents against 57.
23. Run an Advent of Code repo in PG each December. Accept Rosetta Code submissions.
24. Hold a launch post on HN or lobste.rs only once P0 and P1 are done, because the first impression is hard to redo.

**Deprioritise**
- Growing the stdlib broadly; Gleam explicitly declined to.
- Many third-party-style packages written by agents with no users.
- A 1.0 label before stability can actually be honoured, the Mojo, Gleam and Carbon lesson. 1.0 should follow a period of tagged 0.x releases with no unannounced breakage.

### Gaps
- No direct evidence on adoption of languages whose teams are mostly AI agents. This is unprecedented, and the effect of "AI-written" perception on trust is unknown.
- The effect of doc tests and Diátaxis on adoption is argued from practice, not measured.
- Crystal, Hare, Vale, Hylo and Swift were not researched with sources in this pass.
