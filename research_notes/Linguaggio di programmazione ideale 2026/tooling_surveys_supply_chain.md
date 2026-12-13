# What developers value and complain about in languages and tooling (2025-2026): surveys, tooling, compile times, supply-chain security

Research date: 2026-12-13. All data is 2025-2026 unless marked otherwise. Numbers were taken from primary sources (official survey and blog pages) where possible. Secondary or unverified numbers are flagged.

## 1. Developer survey data (Stack Overflow 2025, JetBrains 2025, State of Rust 2025, Go 2025, Octoverse 2025, TIOBE)

### Takeaway
Rust is still the most "admired" language (72% in SO 2025). Other small languages close behind are Gleam (70%), Elixir (66%) and Zig (64%), so developers reward languages with strong correctness guarantees, a clean design and good tooling. By GitHub contributors, TypeScript became the #1 language in August 2025, overtaking Python. GitHub explicitly links this to AI-assisted coding favouring typed languages. Python remains dominant for AI work and for learners. Slow compile times remain Rust's top non-trivial complaint for yet another year.

### Cited Findings
**Stack Overflow Developer Survey 2025** (about 49k respondents, implied from segment sizes; the page does not state the total)
- Most admired: Rust 72%, Gleam 70%, Elixir 66%, Zig 64%. Gleam appears for the first time — [SO Survey 2025 / summary via search](https://survey.stackoverflow.co/2025/technology/); [byteiota on Gleam 70%](https://byteiota.com/gleam-hits-70-developer-admiration-in-2025-stack-overflow-survey/)
- Sources disagree on Rust's admired streak: one says 10 consecutive years, another says 9 — [SD Times](https://sdtimes.com/softwaredev/report-rust-takes-the-crown-in-stack-overflow-developer-survey/); [InfoWorld](https://www.infoworld.com/article/3699788/rust-most-admired-language-stack-overflow-survey-says.html) (unresolved conflict)
- Usage, all respondents (31,771 answered): JavaScript 66%, HTML/CSS 61.9%, SQL 58.6%, Python 57.9%, Bash/Shell 48.7%, TypeScript 43.6%, Rust 14.8%, Elixir 2.7%, Zig 2.1%, Gleam 1.1% — [SO Survey 2025 Technology](https://survey.stackoverflow.co/2025/technology)
- Usage, professional developers: JavaScript 68.8%, Python 54.8%, TypeScript 48.8%. Among people learning to code, Python is 71.8% — [SO Survey 2025 Technology](https://survey.stackoverflow.co/2025/technology)
- Python usage rose 7 percentage points from 2024 to 2025, which SO calls a notable jump — [SO Survey 2025 Technology](https://survey.stackoverflow.co/2025/technology)
- Build and package tools (usage): Cargo 14.4% overall (28.2% among learners); uv 9.5% overall, even though it is a young tool (first released in 2024) — [SO Survey 2025 Technology](https://survey.stackoverflow.co/2025/technology)
- IDEs: VS Code 75.9%, Cursor 17.9%, Claude Code 9.7%, Windsurf 4.9%. Of the LLMs used for development, OpenAI GPT is used by 81.4% and Claude Sonnet by 42.8% — [SO Survey 2025 Technology](https://survey.stackoverflow.co/2025/technology)

**JetBrains State of Developer Ecosystem 2025** (24,534 respondents, 194 countries, April-June 2025)
- On the "Language Promise Index" (5-year growth, stability, and share planning to adopt), TypeScript, Rust and Go are the most promising. TypeScript grew the most. PHP, Ruby and Objective-C are "in long-term decline" — [JetBrains Research blog](https://blog.jetbrains.com/research/2025/10/state-of-developer-ecosystem-2025/); [heise](https://heise.de/-10771317); [The Register](https://www.theregister.com/2025/10/21/massive_jetbrains_dev_survey)
- 85% regularly use AI tools and 62% rely on AI coding assistants. These figures come from a secondary summary and were not verified in JetBrains' own text — [daily.dev summary](https://app.daily.dev/posts/the-state-of-developer-ecosystem-2025-coding-in-the-age-of-ai-new-productivity-metrics-and-changi-basmjrpk0)

**State of Rust Survey 2025** (published 2026-03-02; 7,156 completed responses, down from 7,310 in 2024; 9,389 started; 76.2% completion rate)
- "Resource usage (slow compile times and storage usage)" is still the top non-trivial problem, little changed from 2024. Debugging fell from 2nd to 4th place (about 2 pp) — [Rust Blog 2025 survey](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results)
- The most-wanted features are generic const expressions and improved trait methods. Let chains and async closures, stabilized in 2025, are popular. Worry that the language is getting more complex persists. Concern about developer and maintainer support rose slightly — [Rust Blog 2025 survey](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results)
- Editors: Zed made a notable jump, with Helix second. Agentic editors are rising while VS Code and IntelliJ lose share. Attendance at community events fell about 3 pp, which the post partly attributes to questions moving to LLMs. Official docs remain the preferred reference — [Rust Blog 2025 survey](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results)
- Secondary sources say over 27% call slow compilation a significant problem and that it is the #1 complaint "for the third year running". These are unverified, because the exact percentages appear only in the PDF and charts — [search summary of TheNewStack/byteiota coverage](https://thenewstack.io/rust-enterprise-developers/)

**Go Developer Survey 2025** (5,379 valid responses, September 9-30, 2025; published 2026-01-21)
- 91% are satisfied with Go and 62% are "very satisfied", down from 93% in 2024 H2 — [go.dev/blog/survey2025](https://go.dev/blog/survey2025)
- Top frustrations: making sure code follows best practices and idioms (33%), a feature valued in another language is missing (28%), finding trustworthy modules (26%). Open-text answers name error handling, enums and sum types, nil pointer safety, and verbosity — [go.dev/blog/survey2025](https://go.dev/blog/survey2025)
- Praise is described as the "gestalt" of the platform: simplicity, tooling and the standard library. No percentages are given — [go.dev/blog/survey2025](https://go.dev/blog/survey2025)
- Excluding `go test`, 15-25% often have to check the docs for `go` subcommands — [go.dev/blog/survey2025](https://go.dev/blog/survey2025)
- AI: 53% use AI tools daily, but only 55% are satisfied with them (13% very satisfied). The top problem, cited by 53%, is that AI produces non-functional code — [go.dev/blog/survey2025](https://go.dev/blog/survey2025)
- Editors: VS Code 37%, GoLand 28%, Zed 4%, Cursor 4% — [go.dev/blog/survey2025](https://go.dev/blog/survey2025)

**GitHub Octoverse 2025** (period: September 2024 to August 2025)
- TypeScript: 2,636,006 monthly contributors, +1,054,015 YoY (+66.6%), making it the most used language on GitHub for the first time (August 2025). Python: about 2.6M (+48.78%). JavaScript: 2.15M (+24.79%) — [GitHub Blog Octoverse 2025](https://blog.github.com/news-insights/octoverse/octoverse-a-new-developer-joins-github-every-second-as-ai-leads-typescript-to-1/)
- GitHub cites a 2025 academic study finding that "94% of LLM-generated compilation errors" were type-check failures. This is its argument for typed languages in the AI era — [GitHub Blog Octoverse 2025](https://blog.github.com/news-insights/octoverse/octoverse-a-new-developer-joins-github-every-second-as-ai-leads-typescript-to-1/)
- Fastest-growing languages (at least 1,000 contributors): Luau >194%, Typst >108%, Astro >78%, Blade >67%, TypeScript >67%. Python has 582,196 AI-tagged repos (+50.7%) — [GitHub Blog Octoverse 2025](https://blog.github.com/news-insights/octoverse/octoverse-a-new-developer-joins-github-every-second-as-ai-leads-typescript-to-1/)
- 180M+ developers, 36M+ new in the year. 1.1M+ public repos import an LLM SDK (+178%). About 80% of new developers use Copilot in their first week — [GitHub Blog Octoverse 2025](https://blog.github.com/news-insights/octoverse/octoverse-a-new-developer-joins-github-every-second-as-ai-leads-typescript-to-1/)

**TIOBE**
- C# was TIOBE Language of the Year 2025. In January 2026: Python 22.61%, C 10.99%, Java 8.71% — [TechRepublic Jan 2026](https://www.techrepublic.com/article/news-tiobe-commentary-jan-2026/); [ITmedia](https://atmarkit.itmedia.co.jp/ait/spv/2601/15/news060.html)
- Rust was #17 in December 2025. In late 2026 it moved in and out of the top 10: November 2026 headline "Go Knocks Rust Out of Top 10", then December 2026 "Rust and PHP Return to the Top 10", with Rust at a record #9 — [TechRepublic Dec 2026](https://www.techrepublic.com/article/news-tiobe-december-2026-rust-php/); [TechRepublic Nov 2026](https://www.techrepublic.com/fr/article/news-tiobe-november-2026-java-overtakes-cpp/) (headlines only, not fully read)

### Inferences
- The admired list (Rust, Gleam, Elixir, Zig) shares four traits: one official toolchain, strong static guarantees or clear semantics (Gleam and Elixir also have a BEAM concurrency story), modern ergonomics, and small, coherent designs. "Admired" measures retention among current users and is biased toward niche enthusiasts, as Gleam's 1.1% usage shows.
- AI-assisted coding now drives language choice: typed languages make LLM errors catchable at compile time. A new language should have a strong static type system with fast type-checking feedback and machine-readable diagnostics.
- Go's frustrations (idioms, missing sum types, error handling, finding trustworthy modules) and Rust's (compile time, complexity) mark the trade-off space. Simplicity and fast builds come at the cost of expressiveness, and expressiveness and safety come at the cost of build time and complexity.

### Gaps
- Exact SO 2025 "desired" percentages, the admired ranking for tools (cargo, uv), and the exact SO respondent total were not retrieved, because the page was truncated.
- Exact State of Rust 2025 percentages (compile-time share, satisfaction, use at work) appear only in the PDF and charts, not in the blog text.
- RedMonk rankings (2025/2026) were not checked.
- JetBrains' 85% AI figure is secondary.

## 2. Tooling expectations (single toolchain, package manager, lockfiles, formatter, LSP, error messages)

### Takeaway
The survey data supports an integrated official toolchain. Cargo is used by 14.4% of SO respondents and 28.2% of learners. uv reached 9.5% within about a year of launch. Go users praise the toolchain as part of the platform's "gestalt". Editor and IDE responsiveness is now a pain point in its own right: Rust analyzer and cargo block each other. AI-agent integration is reshaping editor choice (Zed, Cursor, Claude Code).

### Cited Findings
- Cargo is used by 14.4% of all SO 2025 respondents and 28.2% of learners. uv is used by 9.5% overall and 9.7% of professionals — [SO Survey 2025](https://survey.stackoverflow.co/2025/technology)
- Go developers credit the platform's overall "gestalt": simplicity, tooling, standard library — [go.dev/blog/survey2025](https://go.dev/blog/survey2025)
- Even in Go, 15-25% often have to look up docs for `go` subcommands, so CLI discoverability still matters — [go.dev/blog/survey2025](https://go.dev/blog/survey2025)
- Rust IDE latency: about 87% use inline editor annotations, about 33% of them call waiting for annotations a big blocker, and more than 35% say IDE and Cargo blocking each other is a big problem. PGO builds of rust-analyzer gave 15-20% speedups — [Rust compiler performance survey 2025](https://blog.rust-lang.org/2025/09/10/rust-compiler-performance-survey-2025-results)
- In Rust, editors with agentic support are rising and Zed jumped. In Go, Zed and Cursor are at 4% each. In SO, Cursor is at 17.9% and Claude Code at 9.7% — [Rust survey 2025](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results); [Go survey 2025](https://go.dev/blog/survey2025); [SO 2025](https://survey.stackoverflow.co/2025/technology)
- "Finding trustworthy modules and packages" is a top-3 Go frustration at 26%, which makes package discovery and trust signals a tooling requirement — [go.dev/blog/survey2025](https://go.dev/blog/survey2025)
- Official docs remain the preferred canonical reference for Rust users, followed by reading the source — [Rust survey 2025](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results)
- Cargo in Rust 1.90 gained native workspace publishing — [AlternativeTo on Rust 1.90](https://alternativeto.net/news/2025/9/rust-1-90-released-with-default-ldd-linker-native-workspace-publishing-in-cargo-and-more)

### Inferences
- The baseline expectation is one binary with build, test, bench, doc, format, lint, package and LSP, as in cargo, go and zig build, with uv following the same pattern for Python. The LSP must stay responsive while builds run: separate locks or a shared query database, so the IDE and CLI never block each other.
- Diagnostics should serve both humans (Elm/Rust-style explanations) and machines (structured JSON for AI agents), given the 94% type-error statistic and the shift to agentic editors.

### Gaps
- I found no 2025-2026 quantitative study of the gofmt effect, the impact of Elm or Rust error-message quality, or reproducible-build adoption rates. Those claims rest on well-known design history (gofmt, Elm's "compiler errors for humans", Cargo.lock), which was not re-verified in this session.
- uv-specific benchmarks and adoption beyond the SO usage figure were not retrieved.

## 3. Compile times (Rust/C++ pain, Go, Zig self-hosted backends and incremental compilation, Cranelift, parallel frontend, hot reload)

### Takeaway
Compile time is a measurable reason people leave a language. In the 2025 Rust compiler performance survey, about 45% of former Rust users named long compile times among their reasons for stopping. Incremental rebuilds are the main pain: 55% wait more than 10 seconds. The most effective fixes are custom fast debug backends and linkers, which means not running LLVM on the edit-compile loop. Examples are Zig's self-hosted x86_64 backend and incremental compilation, Rust's LLD default, and the Cranelift plans.

### Cited Findings
- Rust compiler performance survey 2025 (over 3,700 respondents): average satisfaction with build performance is 6/10. About 45% of those who stopped using Rust cite long compile times as at least one reason — [Rust Blog](https://blog.rust-lang.org/2025/09/10/rust-compiler-performance-survey-2025-results)
- Incremental rebuilds are the top complaint: 55% wait more than 10 seconds for a rebuild of their worst project. About 20% call clean builds a significant blocker. Of 1,495 CI users, about 25% call CI build time a big blocker, and about 36% of those use no caching — [Rust Blog](https://blog.rust-lang.org/2025/09/10/rust-compiler-performance-survey-2025-results)
- About 42% have never tried any build-speed technique. The most effective ones are trimming dependencies and features and splitting crates. Alternative linkers (mold, LLD) are the most common no-code fix. Derive proc-macro expansion is not cached. Setting debuginfo to line-tables-only gives a 2-30% cycle improvement — [Rust Blog](https://blog.rust-lang.org/2025/09/10/rust-compiler-performance-survey-2025-results)
- Rust 1.90 (September 2025) made LLD the default linker on x86_64-unknown-linux-gnu. For an incremental ripgrep debug rebuild, linking became 7x faster and end-to-end time fell 40%. From-scratch debug builds improved about 20%. Before the change, roughly half of build time went to the linker — [Rust Blog: rust-lld on 1.90](https://blog.rust-lang.org/2025/09/01/rust-lld-on-1.90.0-stable)
- Stabilizing the Cranelift backend and the parallel frontend are stated Rust goals, with no timeline. Longer-term ideas are "relink, don't rebuild" and incremental linkers such as wild — [Rust Blog](https://blog.rust-lang.org/2025/09/10/rust-compiler-performance-survey-2025-results)
- Zig 0.15: the self-hosted x86_64 backend is the default for debug builds. On Ghostty, rebuilding after a one-line change of libghostty-vt (which uses the self-hosted backend) dropped from 2.9s to under 1s. The full Ghostty executable, which still goes through LLVM, went from 19s to 16s — [Mitchell Hashimoto, "Zig builds are getting faster"](https://mitchellh.com/writing/zig-builds-getting-faster)
- Zig incremental compilation (`--watch -fincremental`) produced rebuilds of about 139ms on a Jetzig project (nightly). It is still partial and not on by default — [Ziggit](https://ziggit.dev/t/making-jetzig-project-compilation-over-10000-faster/7515)
- Bun reported 4x faster compilation with its Zig fork — [Ziggit thread](https://ziggit.dev/t/bun-s-zig-fork-got-4x-faster-compilation-times/15183)
- An unverified claim says the self-hosted backend compiles 5-20x faster than LLVM but produces code 1.5-3x slower — [personal notes page](https://tamnd.github.io/brain/research/assembly/aot/03_zig_self_hosted/) (low reliability)

### Inferences
- Design implications: (a) a fast non-LLVM debug backend from day one; (b) fine-grained incremental compilation at the function or declaration level, with in-place binary patching or hot reload; (c) a fast default linker or no separate link step; (d) cached, sandboxed and deterministic macros and compile-time code; (e) a module and compilation-unit model that parallelizes, unlike Rust's crate-as-unit model. A sub-second edit-compile-run loop is the goal; Zig's reported times on its self-hosted backend (about 139ms incremental on one project, under 1s on Ghostty's library) suggest it is reachable.
- Dependency weight drives Rust build times, so the language's packaging culture (a rich standard library, fewer micro-crates) affects compile time as well as supply-chain risk.

### Gaps
- No 2025-2026 quantitative data was found on C++ compile-time pain, Go compile speed, or Jai's claims. Jai remains unreleased and its claims are unverifiable.
- The current status and benchmarks of Cranelift and the Rust parallel frontend in 2026 were not checked.

## 4. Supply-chain security (npm/PyPI incidents, xz, Shai-Hulud, capabilities, sigstore/trusted publishing, build-script sandboxing)

### Takeaway
2025 was the year of self-propagating registry worms. Shai-Hulud (September 2025) and Shai-Hulud 2.0 (November 2025, about 600-800 npm packages and 25k+ GitHub repos) spread by stealing tokens and running code via install scripts (`preinstall`). Registries responded with trusted publishing (OIDC), shorter token lifetimes, phishing-resistant 2FA and attestations. Runtime capability sandboxes (Deno) exist but have documented escape hatches, and dependencies in the static import graph load without permission checks.

### Cited Findings
- Shai-Hulud 2.0 (November 21-23, 2025): Datadog counts 796 backdoored npm packages with over 20M weekly downloads. Check Point counts 621 packages, 25,000+ GitHub repos, and 14,206 leaked secrets, of which 2,485 were valid. Zscaler counts 700+ packages, 27,000+ malicious repos, and about 14,000 secrets across 487 orgs. Vendor counts conflict — [Datadog Security Labs](https://securitylabs.datadoghq.com/articles/shai-hulud-2.0-npm-worm/); [Check Point](https://blog.checkpoint.com/research/shai-hulud-2-0-inside-the-second-coming-the-most-aggressive-npm-supply-chain-attack-of-2025/); [Zscaler](https://www.zscaler.com/de/blogs/security-research/shai-hulud-v2-poses-risk-npm-supply-chain)
- BleepingComputer reports up to about 400,000 raw secrets exposed, published in about 30,000 GitHub repos — [BleepingComputer](https://www.bleepingcomputer.com/news/security/shai-hulud-20-npm-malware-attack-exposed-up-to-400-000-dev-secrets/)
- Mechanism: the worm injects `setup_bun.js` and `bun_environment.js` and adds a new **preinstall script**. It has a "dead man's switch" that shreds the home directory — [Datadog](https://securitylabs.datadoghq.com/articles/shai-hulud-2.0-npm-worm/); [Invicti](https://www.invicti.com/es/blog/web-security/shai-hulud-2-worm-supply-chain-attack-on-npm-dependencies)
- The first Shai-Hulud wave (mid-September 2025) infected 180+ packages. It followed the September 8, 2025 chalk/debug compromise via maintainer phishing — [SecurityWeek](https://www.securityweek.com/640-npm-packages-infected-in-new-shai-hulud-supply-chain-attack/amp/); [safeguard.sh](https://safeguard.sh/resources/blog/npm-mandatory-2fa-publishing-rollout-2026)
- GitHub's npm plan (September 2025): local publishing only with required 2FA, granular tokens limited to 7 days, trusted publishing, tokens disallowed by default, TOTP deprecated in favour of FIDO. A November 2025 revision relaxed the token limit to a 90-day maximum for granular write tokens — [GitHub Blog plan](https://blog.github.com/security/supply-chain-security/our-plan-for-a-more-secure-npm-supply-chain/); [GitHub community discussion #178140](https://github.com/orgs/community/discussions/178140); [The Hacker News](https://thehackernews.com/2025/09/github-mandates-2fa-and-short-lived.html)
- PyPI trusted publishing: about 10% of uploaded files in February 2024, more than 25% of monthly uploads in October 2025. More than 50,000 projects used it by the end of 2025. Attestations are on by default with the PyPA GitHub publish action, and attestations from all trusted-publishing providers are now supported — [PyPI blog, trusted publishers for orgs](https://blog.pypi.org/posts/2025-11-10-trusted-publishers-coming-to-orgs/); [PyPI 2025 in review](https://blog.pypi.org/posts/2025-12-31-pypi-2025-in-review); [Socket](https://socket.dev/blog/pypi-expands-trusted-publishing-to-gitlab-self-managed)
- PyPI attestations (Sigstore-based, PEP 740) launched in November 2024 [older] — [PyPI blog 2024-11-14](https://blog.pypi.org/posts/2024-11-14-pypi-now-supports-digital-attestations/)
- crates.io is also targeted. Socket reported a Rust typosquat, `finch-rust` loading `sha-rust`, that stole credentials — [search summary of Socket coverage](https://socket.dev/blog/pypi-expands-trusted-publishing-to-gitlab-self-managed) (secondary; details not verified)
- xz backdoor (CVE-2024-3094, CVSS 10.0) [2024, older]: versions 5.6.0 and 5.6.1, inserted by the "Jia Tan" maintainer persona over about 2 years. Andres Freund found it on March 29, 2024 by noticing roughly 500ms of SSH latency (some sources say 600ms) and high CPU. The malicious code was only in release tarballs, not the git repo, and most stable distros were not affected — [Wikipedia](https://en.wikipedia.org/wiki/XZ_Utils_backdoor); [Rapid7](https://blog.rapid7.com/2024/04/01/etr-backdoored-xz-utils-cve-2024-3094/); [CSO Online](https://www.csoonline.com/article/2077692/dangerous-xz-utils-backdoor-was-the-result-of-years-long-supply-chain-compromise-effort.html/amp/)
- GitHub ecosystem security (Octoverse 2025): Dependabot is enabled in 2.668M+ projects (+24%), and repos with dependabot.yml grew 137% to 846k. Only about 1 in 3 Dependabot fixes ships in the month it is proposed. Average time to fix a critical vulnerability fell from 37 to 26 days. Broken Access Control is now the top CodeQL alert (151k+ repos, +172%) — [GitHub Octoverse 2025](https://blog.github.com/news-insights/octoverse/octoverse-a-new-developer-joins-github-every-second-as-ai-leads-typescript-to-1/)
- Deno's capability model is deny-by-default, with `--allow-read/write/net/env/run/ffi/import` scoped per host, path or variable, `--deny-*` overrides, runtime `Deno.permissions` query/request/revoke, and `NotCapable` errors. Documented escapes: `--allow-run` subprocesses run outside the sandbox, `--allow-ffi` bypasses the checks, and write plus run lets code overwrite an allowed binary. Permissions are process-wide, not per package, and npm modules in the static graph load without permission checks — [Deno docs: Security](https://docs.deno.com/runtime/fundamentals/security/)

### Inferences
- Concrete design requirements for a new language's package system:
  - no arbitrary install-time code execution (no npm-style `preinstall`). Build scripts and macros run in a WASM or capability sandbox with no network and no file access outside their own scope;
  - per-package capabilities declared in the manifest, enforced at compile time where possible (cap-std style, no ambient authority) and visible in diffs on update;
  - publishing only via OIDC trusted publishing, with Sigstore provenance and attestations on by default, phishing-resistant 2FA, and no long-lived tokens;
  - lockfiles with content hashes, reproducible builds verified against the source repo (xz hid its payload in tarballs that did not match git), and SBOMs generated by the toolchain;
  - an optional cooldown or minimum release age before new versions are used. Worms spread within hours (Shai-Hulud 2.0 did its damage in about 2 days).
- Deno shows the limit of process-level permissions. A compromised dependency inherits all grants of the host program, so per-dependency (module-level) capabilities are the gap a new language could fill.

### Gaps
- No consolidated 2025 count of malicious packages across npm, PyPI and crates.io was retrieved (Socket, Sonatype and ReversingLabs annual reports were not fetched).
- No data was found on adoption of cap-std, WASM component-model sandboxing for build scripts, or SBOM mandates (EU CRA, US EO 14028).
- The exact state of npm's 2026 rollout (TOTP removal, token defaults) was not verified.

## 5. Learnability / ergonomics (Python, Go, Gleam; readability; one way to do it; backwards compatibility and editions)

### Takeaway
Simplicity strongly drives satisfaction (Go 91%; Python is the default for learners at 71.8%). Users of simple languages still ask for expressiveness: Go users miss sum types and better error handling, and struggle to know what is idiomatic. Rust users worry about growing complexity. Gleam (70% admired on debut) suggests a small, typed, one-way-to-do-it language is valued highly.

### Cited Findings
- Python is used by 71.8% of people learning to code, and overall usage grew 7 pp in one year — [SO 2025](https://survey.stackoverflow.co/2025/technology)
- Go: 91% satisfied. The biggest frustration (33%) is ensuring code follows best practices and idioms, despite Go's small surface. 28% miss a feature from another language (open text: error handling, enums and sum types, nil safety, verbosity) — [go.dev/blog/survey2025](https://go.dev/blog/survey2025)
- Rust: persistent concern that the language is "becoming too complex". The most-wanted features are generic const exprs and better trait methods — [Rust survey 2025](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results)
- Gleam: 70% admired (#2) but only 1.1% usage in its first SO appearance — [SO 2025](https://survey.stackoverflow.co/2025/technology/); [byteiota](https://byteiota.com/gleam-hits-70-developer-admiration-in-2025-stack-overflow-survey/)
- Let chains and async closures, ergonomic fixes stabilized in 2025, are popular and widely used — [Rust survey 2025](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results)
- People increasingly learn through LLMs: Rust community event attendance fell about 3 pp, attributed partly to questions moving to LLM tools. 80% of new GitHub developers use Copilot in their first week — [Rust survey 2025](https://blog.rust-lang.org/2026/03/02/2025-State-Of-Rust-Survey-results); [Octoverse 2025](https://blog.github.com/news-insights/octoverse/octoverse-a-new-developer-joins-github-every-second-as-ai-leads-typescript-to-1/)

### Inferences
- The ideal is Go-level simplicity and toolchain, plus sum types, exhaustive matching, and ergonomic error propagation (a `?`-like operator), without Rust-level type-system complexity. That covers the main 2025 complaints of both communities.
- Even in a small language, "what is idiomatic" is a top frustration. Built-in linters and formatters that enforce idioms, plus canonical docs and examples, reduce it. LLM training data quality also benefits from one canonical style.
- Backwards compatibility should be designed in: Go's compat promise or Rust-style editions, which let a language fix syntax without splitting the ecosystem.

### Gaps
- No 2025-2026 quantitative studies were retrieved on readability, Python's or Gleam's learnability, or the effect of Go 1 compatibility and Rust editions on adoption. The edition and compat design history (Rust 2024 edition shipped in Rust 1.85, February 2025; Go 1 compatibility promise and GODEBUG/toolchain directives) is background knowledge that was not re-verified in this session.
