# PG repository: current state, gaps, and where the concurrent session edits (as of 2026-12-14 ~07:00 UTC)

Method: read-only analysis of `origin/claude/funny-dirac-zu5dke` after `git fetch --depth=300` (tip `b0a6b1b`, 06:59 UTC; 172 commits in the whole history, first commit 2026-12-13 16:12 UTC; the history is complete, not truncated by the depth limit). Local checkout `/home/user/pgcoding-` was 7 commits behind (HEAD `7657333`) and was not modified; `cargo build --release` of that checkout was used for probes (binary reports `pg 0.5.0`). Probes ran in `/tmp/claude-0/s/694099058550/scratchpad/`. Sources below are repo paths (relative to `/home/user/pgcoding-`), commit hashes on that branch, or command output. Note: `FETCH_HEAD` was overwritten mid-analysis by fetching two other branches; every figure below was taken from the funny-dirac ref (either before that or via `origin/claude/funny-dirac-zu5dke`).

## (c) Which files and directories does the other session touch, and how hot are they?

### Takeaway
The other session commits about 8-16 times per hour (172 commits in ~15 h) and works on the core pipeline: `docs/SPEC.md`, `tests/e2e.rs`, `src/check.rs`, `src/codegen.rs`, `runtime/pg_runtime.h`, `docs/ERRORS.md`, `std/prelude.pg`, `src/check/calls.rs`, `docs/DESIGN.md` and `docs/PRELUDE.md` are each changed in 9 to 36 of the last 60 commits. Agent tooling (`src/mcp.rs`, `src/facts.rs`, `src/tools.rs`, `docs/AGENTS.md`), packaging/registry, site/playground, bindgen, debugger, editors, examples and the benchmark sources are cold: no change in the last 60 commits.

### Cited Findings
Commit counts per file: whole history (172) / last 60 / last 20, then last-touch time (UTC). Source: `git log --format= --name-only` on the branch.

**Hot (changed in at least 9 of the last 60 commits; merge conflicts very likely):**
- `docs/SPEC.md` 91 / 36 / 13, last 06:50 (now 06:59 too). The hottest file. Almost every feature or diagnostic commit updates it.
- `tests/e2e.rs` 73 / 24 / 8, last 06:56 (40 `#[test]` functions, 2,774 lines).
- `src/check.rs` 57 / 21 / 7, last 06:47 (4,644 lines).
- `src/codegen.rs` 57 / 17 / 10, last 06:54 (5,085 lines).
- `runtime/pg_runtime.h` 43 / 14 / 3, last 06:38 (2,660 lines; included into the compiler with `include_str!`, `src/codegen.rs:15`).
- `docs/ERRORS.md` 20 / 13 / 3, last 06:30 (92 `## Exxxx` entries; it is also compiled in as the `pg explain` index, `src/explain.rs:3`).
- `std/prelude.pg` 29 / 10 / 2 (1,950 lines, 203 `fn` lines); `docs/PRELUDE.md` 21 / 9 / 2 (generated from the prelude).
- `src/check/calls.rs` 32 / 10 / 2; `docs/DESIGN.md` 22 / 10 / 4.

**Warm (changed recently, or central enough that edits will collide):**
- `README.md` 44 / 7 / 0; `src/parser.rs` 21 / 6 / 0; `src/lexer.rs` 15 / 6 / 1; `src/tir.rs` 27 / 4 / 1; `src/lastuse.rs` 7 / 4 / 3; `.github/workflows/ci.yml` 18 / 4 / 0.
- `src/verify.rs` 13 / 3 / 3, last 06:43. Few commits, but all in the last 20 (Houdini loop invariants `7cb0782`, array-bounds proofs `8332245`, `41e8c24`). The verifier is an active front now.
- `src/check/patterns.rs` 9 / 3 / 1; `src/diag.rs` 8 / 3 / 0; `src/ast.rs` 12 / 2 / 0; `std/json.pg` 5 / 2 / 0; `bench/RESULTS.md` 8 / 2 / 0 (the other session reruns benchmarks after performance work: `c11a37b`, `cdc7c0f`, `3c74107`).
- `src/main.rs` 42 / 1 / 1. Cool lately, but it is the CLI dispatch and holds the `include_str!` list of std modules (`src/main.rs:37-46`), so adding a subcommand or a std module touches it.
- `src/lsp.rs` 20 / 1 / 0 (last 03:59); `src/fmt.rs` 9 / 1 / 0; `src/derive.rs` 5 / 1 / 0.
- Test data directories (file-touch counts): `tests/run` 186 total / 78 in the last 60 / 25 in the last 20; `tests/errors` 102 / 23 / 3; `tests/bounds` 17 / 17 / 17 (new this morning); `tests/trace` 12 / 5 / 3. The other session keeps adding files here. New, uniquely named files cause no textual conflict because the test harness discovers them with `read_dir` (`tests/e2e.rs:17,30,110`).

**Cold (no change in the last 60 commits):**
- `src/mcp.rs` 12 / 0 / 0, last 12-14 01:18 (553 lines). `src/tools.rs` 11 / 0 (last 12-13 21:37). `src/facts.rs` 2 / 0. `src/props.rs` 3 / 0. `src/site.rs` 3 / 0. `src/pkg.rs` 6 / 0. `src/registry.rs` 4 / 0. `src/json.rs` 2 / 0. `src/playground.rs` 2 / 0. `src/fiv.rs`, `src/uniq.rs`, `src/bindgen.rs`, `src/debugger.rs`, `src/build.rs`, `src/explain.rs`, `src/regserver.rs`, `src/ed25519.rs`, `src/check/consts.rs` were each touched only once, when created.
- `docs/AGENTS.md` 7 / 0 (last 01:50); `tests/fuzz.rs` 4 / 0 (last 12-13 23:18); `bench/run.py` 4 / 0; every `bench/{c,cpp,rust,zig,pg,py}/*` source 1-2 / 0 (since 12-13 22:40/23:18).
- `examples/*` (3 files) 1 / 0 each; `editors/vscode/*` 1 / 0 each, except the grammar `syntaxes/pg.tmLanguage.json` 3 / 1; `playground/*`, `deploy/compose.yml`, `Dockerfile`, `install.sh`, `install.ps1`, `.github/workflows/release.yml` 1-2 / 0.
- `std/time.pg`, `std/math.pg`, `std/path.pg`, `std/cli.pg`, `std/csv.pg` 1-2 / 0; `std/http.pg`, `std/regex.pg` 3 / 1.
- `tests/bindgen/*`, `tests/props/*`, `tests/verify/{smt,floats,structs}.pg`, `tests/test/{basics,properties}.pg` 1-3 / 0.

**Commit rate per hour (UTC):** 12-13 16h:14, 17h:11, 18h:9, 19h:8, 20h:8, 21h:12, 22h:8, 23h:9; 12-14 00h:16, 01h:16, 02h:16, 03h:14, 04h:11, 05h:9, 06h:11.

**Other branches:** `claude/brave-shannon-rv3npn` and `claude/tender-curie-rkj9a9` exist on the remote, both last committed 12-13 21:39. They share history with funny-dirac and their commits were merged into it (e.g. `9970bfd` MCP pg_run release). They are stale. Source: `git ls-remote --heads origin`.

### Inferences
- Anything that edits the type checker, code generator, runtime header, prelude, SPEC, ERRORS or `tests/e2e.rs` will conflict within hours, because the other session edits those files every few commits.
- `src/mcp.rs`, `src/facts.rs` and `docs/AGENTS.md` are cold now, but they are the "AI-native" front the owner set for the other session (the memory note, see below). It could come back to them. Changes there should be small and additive, or done as new files that the existing file only registers (one line), to keep any conflict trivial.
- `bench/RESULTS.md` and the README benchmark table are regenerated by the other session, so new benchmark programs should go into new files, and regenerating the results should be left to it (or the new results kept in a separate file).

### Gaps
- Counts are per commit, not per changed line; a file with few but large commits may be underweighted.
- I could not see the other session's uncommitted work or plans. "Cold" means "not committed recently", not "will not be touched".

## (c, cont.) How are the last ~60 commits split by type, and what is the trend?

### Takeaway
The last 60 commits (12-14 02:01 to 06:56 UTC) are mostly maintenance: about 16 bug fixes, 14 diagnostics, 13 performance, 11 features (mostly small language/stdlib additions plus two verifier features), 4 test-infrastructure and 2 docs. The newest ~10 commits (06:24-06:59) are almost all diagnostics and error placement; 05:27-06:24 was ownership/borrow performance; 04:40-05:30 was in-place performance and verifier work.

### Cited Findings
Classification by subject line (primary category; source: `git log -60 --format='%h %cd %s'`):
- **Bug fix (16):** `0e5ea12` dyn Show quoting; `41e8c24` spurious E0360/E0361; `e688219` leak of main's Result; `0d7b808` or-pattern guards; `95d2762` struct literal evaluation order; `3631839` compound-assignment index evaluated twice; `ff4f038` parse_int/parse_float strictness plus doc errors; `8d4e538` inout aliasing in one call (E0323); `a7614c6` trait default bodies checked once; `66c7b00` NaN equality in Option/Result; `860cbe7` checks kept on discarded values; `339836a` exact JSON integers; `2fa4996` "Fixes from an agent trial"; `6f83639` branch values dropped; `3598954` every allocation checked; `841e4b2` heap overflow in sort's scratch buffer (memory safety).
- **Diagnostics (14):** `1b0c059`, `a8147ef`, `cc56197`, `e74f9c4`, `efd7b34`, `076efdc` (names from other languages, `.length` to `.len()`), `3dae105` (E0328), `d972646` (E0326), `1e78c22`, `8f32c19` (with a `pg fix` rewrite), `9e33f3c`, `dd25d98`, `d24d0f6`, `77d86d5`.
- **Performance (13):** `7657333` Map as an AA tree (O(log n)); `f7d7701`, `9e6d3c3`, `639849f` (moves and borrows); `2a5ecfb` in-place `xs = xs + ys` (100k: 6.2 s to 0.004 s); `7a48189` HashMap.update; `1f6a2f6` closures take consumed parameters owned; `5affb7f` streaming lines; `66f0b1e`, `0dcd9fa`, `ce8693e` (pools); `c11a37b`, `cdc7c0f` (benchmark reruns).
- **Feature (11):** `8332245` verify proves array bounds, and release builds skip proved checks; `7cb0782` Houdini loop-invariant inference; `7233406` if let / while let; `e5bc7b0` `\u{...}`; `209de82` explicit type arguments on static calls; `578084d` Self in impls; `986fcec` Int.MIN/MAX/pow; `925d9ba` chr / utf8_lossy; `34f4d5f`, `6e694c7` padding; `bbf0e78` Float.to_fixed.
- **Tests (4):** `aeb064a`, `c2123a5`, `7a8c409` random stress programs checked against Python models (`tests/models/*.py`); `a990d7a`.
- **Docs (2):** `dd1e024`, `145eda0` (README: memory safety is "a tested design property, not a proof").
- Earlier history (commits 61-172, 12-13 16:12 to 12-14 01:55) was mostly breadth features: compiler, traits, parallelism, package manager, LSP, verifier, registry, WASI targets, bindgen, debugger, profiler, VS Code extension, MCP server, `pg facts`, `pg query`, `pg fix`, benchmarks (e.g. `01fd474`, `2e136ea`, `df4bbf9`, `fa53b32`, `31827fb`, `aed217f`, `2c4a704`, `4ce9456`).

### Inferences
- The session has moved from building breadth to hardening and tuning. Its work keeps landing in the checker, the code generator, the runtime and the docs. Parallel work in those files will keep colliding for as long as it runs.

### Gaps
- Some commits fit more than one category (e.g. `578084d` is both a feature and diagnostics; `8332245` is both verify and performance). The counts are approximate (about ±3 per category).

## (a) What does PG have today?

### Takeaway
PG 0.5.0 is a broad prototype: about 33.7k lines of Rust compiler and tools, a 2.7k-line C runtime, about 5k lines of PG standard library, 12 MCP tools, an LSP, a verifier with an optional SMT backend, a signed package registry, WASI targets, and about 230 test programs plus a fuzz/differential suite. On 10 benchmarks it runs between 0.65x and 1.66x of C's time (excluding a fib anomaly).

### Cited Findings
- **CLI:** `pg new/add/fetch/update/keygen/key/publish/owner/yank/registry serve/run/build/check/test/fmt/fix/doc/site/playground/audit/verify/facts/emit-c/explain/lsp/query/bindgen/debug/mcp/version` — `pg --help` output of the local build.
- **Size:** `src/*.rs` plus `src/check/*.rs` 33,715 lines; `std/*.pg` 4,950 lines; `runtime/pg_runtime.h` 2,660 lines — `wc -l` (local checkout, 7 commits behind).
- **Std modules:** `prelude`, `json`, `path`, `time`, `regex`, `http`, `csv`, `cli`, `math` — `git ls-tree std/`; embedded by `include_str!` in `src/main.rs:37-46`.
- **Tests (at the tip):** `tests/run` 83 `.pg` programs with `.out` files (167 files); `tests/errors` 101 expected-error programs; `tests/bounds` 17; `tests/trace` 12 (stack traces); `tests/verify` 4; `tests/test` 3 (`test` blocks); `tests/props` 1 (property tests); `tests/bindgen` 4 files (C header and PG); `tests/models` 4 Python reference models; `tests/memcheck_pools.sh`; `tests/e2e.rs` 40 `#[test]`s (run_programs, compile_errors, test_blocks, sources_are_formatted, benchmarks_check, parallel_programs_are_race_free, packages, language_server, fixes, call_graph, semantic_queries, facts_compare, wasm targets, registry, stack_trace, property_tests, proved_bounds_match_checked_builds, inferred_loop_invariants, float_contracts, refinements_and_smt, mcp_server, profiler, debugger, bindgen, stress_models_match, habit_hints, ...); `tests/fuzz.rs` 5 tests — `git ls-tree`, `grep '#[test]'`.
- **Fuzzing/differential testing exists:** `tests/fuzz.rs` mutates suite and std sources (`pg check` must not crash or hang), compares random integer expressions in debug and release builds against a reference evaluator, checks that verifier-proved Float postconditions hold on sampled inputs, and checks array value semantics against copied vectors (`PG_FUZZ_N`, `PG_FUZZ_SEED`) — `tests/fuzz.rs:1-18` (`1f0da0e`).
- **Benchmarks:** 10 programs in PG, C, C++, Rust and Zig (plus Python for fib and sieve), `bench/run.py`. Median PG/C ratios: fib 0.07x (GCC merges the repeated calls for the C that PG generates; RESULTS.md says to read this row as "what GCC makes of each program"), sieve 1.66x, nbody 1.06x, spectral 1.00x, mandelbrot 1.07x, fannkuch 1.06x, binarytrees 0.75x, hashmap 1.05x, strings 1.05x, sort 0.65x. PG release builds are C11 at -O2 with overflow, bounds and contract checks kept; Zig ReleaseFast removes its checks — `bench/RESULTS.md` (generated 2026-12-14).
- **Docs:** `docs/SPEC.md` 1,340 lines (the language reference); `docs/PRELUDE.md` 1,320; `docs/ERRORS.md` 1,210 (92 codes); `docs/DESIGN.md` 353 (rationale and roadmap); `docs/AGENTS.md` 81 (a 7-step agent loop: facts snapshot, query, rename, check --json, fix, test with `tests_to_run`, facts --compare); `README.md` 640 — `wc -l`.
- **MCP server (`pg mcp`, protocol 2025-06-18, tools capability only):** 12 tools — `src/mcp.rs:36-180` and a `tools/list` probe:
  - `pg_check(path|source)`: diagnostics as JSON lines with code, message, file, line, col, help and `fixes` (exact edits). Probe: `let x=1; x=2` gave E0310 with a `let`-to-`var` edit.
  - `pg_fix(path|source)`
  - `pg_run(path|source, args[], timeout_seconds=30, release: bool, stdin, max_output_bytes=1048576 keeping head and tail)`. A probe with `release: true` ran fine. The memory note's "-O0 only, truncates at 64 KB" is out of date (`9970bfd`).
  - `pg_test(path|source, filter, timeout_seconds=60)`
  - `pg_fmt(path|source, write)`
  - `pg_verify(path|source)`. Probe output: "2 proved, 0 left to run-time checks. Run-time checks removed: add (ensures), add (requires), 1 array bounds check".
  - `pg_explain(code)`
  - `pg_doc(path|source, module)`. The documented `module` values are `language`, `prelude`, `json`, `path`, `time`, `regex`, `http`, `math`; `csv` also works (probe) but is not listed, and neither is `cli`. `module: "language"` returns the whole SPEC: 75,309 bytes, 1,340 lines (probe).
  - `pg_query(path|source, query ∈ symbols/hover/definition/references/members/calls, line, col)`
  - `pg_rename(path|source, line, col, new_name, write)` (checked rename)
  - `pg_facts(path|source, compare)`
  - `pg_audit(path|source)`
  - Limits: every tool runs `pg` as a subprocess with a time limit clamped to 1-600 s (`src/mcp.rs:379-382,505,549-551`). `source` is a single file ("PG source code of a whole file"), so there is no inline multi-module input. `resources/list` and `prompts/list` return -32601 "method not found" (probe). There is no MCP resource for docs and no prompt templates.
  - The `initialize` reply carries `instructions` that describe the facts→query→rename→check→fix→test→facts-compare loop (`src/mcp.rs:245-249`).
- **LSP:** diagnostics, hover, definition, completion, symbols, formatting, references, rename, inlay hints, quick fixes, call hierarchy (`09e3353`, `a667908`, `6b27142`); VS Code extension in `editors/vscode` (`bacffa0`).
- **Verifier:** linear integer prover (Fourier-Motzkin), loop invariants, forall/exists, termination measures, lemmas with induction, sound Float interval bounds, optional SMT (z3), refinement types, Houdini invariant inference, array-bounds proofs; proved checks are removed and the rest stay as run-time checks (`2e136ea`, `c882069`, `e4ed568`, `3f66e4c`, `25fca0f`, `7cb0782`, `8332245`).
- **CI:** `.github/workflows/ci.yml` has jobs test (Linux: WASI SDK, wasmtime, tcc, z3, `cargo test`, ASan), macos, windows and vscode; `release.yml` runs on `v*` tags. **But CI does not currently run.** The newest runs (e.g. 49231469730, 06:59) fail in 1-2 s with the annotation "The job was not started because recent account payments have failed or your spending limit needs to be increased." The last green run was 2026-12-14T00:08:16Z. The last 200 runs: 65 success, 92 failure, 11 cancelled — `gh run list/view -R Protsky/PGcoding-`.
- **Repo metadata:** private, created 2026-12-13T16:03Z, default branch `claude/funny-dirac-zu5dke`, `license: null` — `gh api repos/Protsky/PGcoding-`.

### Inferences
- Nothing has been verified by CI for about 7 hours (around 90 commits). The only guard is whatever `cargo test` the other session runs locally. Independent re-running of the full suite (including ASan, WASI, macOS and Windows) is a real gap.
- An agent "language card" would have to be much smaller than `pg_doc language`, which costs about 19k tokens (75 KB ÷ ~4 bytes per token, an estimate).

### Gaps
- I did not run `cargo test` (the suite is long and has many external tool dependencies), so I cannot say whether the tip passes locally.
- Probes used a binary 7 commits behind the tip. The MCP tool list is unchanged since `src/mcp.rs` was last touched at 01:18, so the MCP findings hold for the tip.

## (b) What is weak or missing? (each checked concretely)

### Takeaway
Missing: llms.txt or a compact language card, MCP resources/prompts, an agent evaluation benchmark, a large example corpus, any published packages or a public registry/playground, a LICENSE, CHANGELOG, a versioning/stability policy, a `main` branch and release tags, and working CI. Present (so not gaps): fuzzing and differential tests, `pg_run` release mode and output limits, structured diagnostics with fixes, change review (`pg facts --compare`).

### Cited Findings
- **llms.txt / llms-full.txt:** absent. `grep -rIl llms` outside `research_notes/` and `target/` finds nothing.
- **Compact language card:** absent. The only agent-facing language text is `pg_doc module=language` = the full 75 KB SPEC (probe), plus `docs/AGENTS.md` (workflow only, no syntax).
- **MCP resources/prompts:** not implemented (probe: -32601).
- **Agent evaluation benchmark:** absent. There is no eval/task directory in `git ls-tree`. The only trace of agent testing is commit `2fa4996` "Fixes from an agent trial" (pg fmt and multi-line strings, an E0303 span, task docs), with no committed tasks or scores.
- **Fuzzer/differential:** present (`tests/fuzz.rs`, `tests/models/*.py`). There is no coverage-guided fuzzer (no cargo-fuzz/`fuzz/` directory) and no whole-program random generator (Csmith-style) beyond integer expressions, Float contracts and array programs — `tests/fuzz.rs:1-18`, `git ls-tree`.
- **Example corpus:** `examples/` has 3 files: `hello.pg` (6 lines), `calc.pg` (246), `csvstat.pg` (58), all untouched since 12-13. The `tests/run` programs (83) are the de facto corpus.
- **Registry packages:** the registry code exists (`src/registry.rs`, `src/regserver.rs`, `src/pkg.rs`), but there is no public instance, no default registry URL (the template's dependency URLs point to `example.com`, `src/pkg.rs:968`), and no packages. DESIGN's "Still open" item 5 says: "The registry server and playground are ready to deploy; none is run for the public yet." — `docs/DESIGN.md` (tip).
- **Versioning/stability policy, CHANGELOG, LICENSE:** no files matching `changelog|stability|versioning|license|copying` in the tree; `Cargo.toml` version 0.5.0; GitHub reports `license: null`.
- **`main` branch / tags:** remote heads are only the three `claude/*` branches, with no tags (`git ls-remote --heads --tags origin`). So `release.yml` (triggered by `v*` tags) has never run, and the install scripts (`install.sh`, `install.ps1`) have no release to download.
- **Grammar for constrained decoding / prefix checking:** no GBNF/EBNF/Lark grammar or "constrained decoding" text in `src`, `docs` or `README` (`git grep`).
- **Snapshot/golden tests in the language:** no `expect`-style snapshot test feature found (`git grep` for snapshot/golden/expect_eq: nothing). `expect_panic` exists (`860cbe7`).
- **Watch mode / hot reload:** none (`git grep` for watch/hot reload in `src`: 0).
- **Open items in DESIGN's own roadmap ("Still open"):** (1) a native debug backend (tcc is optional; Cranelift suggested); (2) deeper verification (data structures beyond arrays, recursive enums, maps, mutual recursion); (3) WASI 0.3 async; (4) user-defined derives; (5) a public registry and playground instance — `docs/DESIGN.md` (tip).
- **Performance gaps:** sieve is the slowest at 1.66x of C (median), with mandelbrot, nbody and fannkuch at about 1.06x. PG keeps bounds and overflow checks in release builds, and only checks the verifier proves are dropped (`bench/RESULTS.md`; `8332245`).
- **Memory note (user's Claude memory, `project_pg_language.md`, saved 2026-12-13) lists issues found when the user ported LocateMe:** NaN sort/Map/min/max, quadratic StrBuilder, slow Float.to_str, the profiler missing runtime time, 0 Float contracts proved, missing atan2 etc., property tests without NaN/inf, MCP pg_run -O0 only with a 64 KB cut. The later history addresses each one: Float cmp total order `c85ef9e`; Float formatting 4x faster `f6224c2`; profiler runtime attribution `3ed39a0`; Float contract proofs `3f66e4c`; Float math `be81137`; property tests with NaN/inf `433c47a`; pg_run release/max_output_bytes `9970bfd`; linear string building `c85ef9e`/`e539757`. I did not re-test them one by one.

### Inferences
- The largest gaps toward "AI-native" are about measurement and distribution, not about compiler features. There is no benchmark showing that agents write correct PG, no compact prompt-sized documentation, no corpus, and no public install or release path.
- Honest verification is already a stated value (README `145eda0`; `pg verify` reports "proved" vs "left to run-time checks"). An independent audit tool that cross-checks "proved" claims (beyond `tests/fuzz.rs float_proofs_hold` and `proved_bounds_match_checked_builds`) would fit without touching the verifier.

### Gaps
- I did not measure agent success rates, so I cannot rank which missing item helps agents most.
- I did not check LSP feature completeness against the LSP spec, or WASI targets in practice (they need wasi-sdk and wasmtime).

## Which recommendations of the original design research were implemented?

### Takeaway
Most of the language and tooling recommendations in `research_notes/Linguaggio di programmazione ideale 2026/` are implemented. The distribution and training-data recommendations are not: llms.txt, a language card, a corpus, benchmarks for models, and a stability policy.

### Cited Findings
- The research recommends (`ai_era_design.md` §4 list items 1-11; §3 inferences; `tooling_surveys_supply_chain.md`; `memory_safety.md`; `concurrency_interop.md`; `new_languages.md`):
  - **Implemented:** a sound static type system with exhaustive matching; "code that does not check does not run"; first-class contracts and refinement types with automatic (SMT-optional) verification; explicit effects as capabilities (`Io` split into Fs/Net/Clock/Rand/Env/Console/Proc, `c6a965d`); one module per file with names reached through the module (DESIGN §7); no macros, no operator overloading, no implicit conversions (DESIGN §7); JSON diagnostics with conservative machine-applicable fixes (`31827fb`); built-in tests and contract-derived property tests; a canonical formatter; one binary with build/test/doc/fmt/package/LSP; an MCP server; Perceus-style RC plus last-use moves and uniqueness (`24e8306`, `uniq.rs`); `inout` instead of first-class references (the Hylo direction); structured concurrency with cancellation and `concurrently`/`race`/`with_timeout` (`ffef5c4`); a fast debug backend via optional tcc (`5547e10`); a content-addressed build cache (`src/build.rs`); a supply chain with signed releases and per-dependency capability grants (`df4bbf9`, `cccfb86`); semantic review of changes, partly (`pg facts --compare`).
  - **Not implemented:** llms.txt / llms-full.txt and a compact "language card" (ai_era_design §3: "Ship official llms.txt and llms-full.txt, an MCP docs/semantic-search server and a compact 'language card' for prompts from day one"); a large permissively licensed corpus and MultiPL-E-style benchmark ports (same section); a stable spec / stability policy to avoid version churn (ai_era_design §3, new_languages "stability and transition cost"); parser/type-guided constrained decoding or prefix-incremental checking (ai_era_design §1, §4 MoonBit); content-addressed definitions (Unison, §4 item 9, hypothesis); a native non-tcc debug backend and hot reload (tooling_surveys "fast non-LLVM debug backend ... in-place binary patching or hot reload"); deterministic snapshot/expect tests (§4 item 8); a public package ecosystem.

### Inferences
- The unimplemented items are mostly new artifacts (text files, eval harnesses, corpora, policies, release plumbing). They can be built without editing the hot compiler files.

### Gaps
- The research notes were skimmed (Takeaways and Inferences only), as instructed. Detailed recommendations in the type-system and memory-safety notes were not checked item by item.

## Which work is safe to do in parallel, and which would conflict?

### Takeaway
Work is safe when it lives in new files or directories, in separate tools that use `pg` only through its CLI/JSON/MCP interfaces, or in cold files (`src/mcp.rs`, `src/facts.rs`, `src/tools.rs`, registry/pkg/site/playground/bindgen/debugger, `bench/` sources, `examples/`, `editors/`, `deploy/`, `.github/workflows/release.yml`). Any change to the checker, codegen, runtime, prelude, SPEC, ERRORS, DESIGN, README or `tests/e2e.rs` will almost certainly conflict.

### Cited Findings (basis: churn table above)
- **Safe: new files or directories only** (no existing file edited, or only a one-line registration):
  - `llms.txt` / `llms-full.txt` / a compact language card (e.g. `docs/CARD.md`), generated from SPEC with a script, not by editing SPEC.
  - An agent evaluation harness and task set in a new directory (e.g. `evals/` with tasks, reference solutions, a runner that drives `pg mcp`, and scoring).
  - A large example corpus in `examples/` (cold; the e2e `sources_are_formatted` test already formats-checks `examples/`, `tests/e2e.rs:154`, so new examples must be `pg fmt`-clean).
  - New benchmark programs under `bench/<lang>/` (cold), but leave `bench/RESULTS.md` and the README table to the other session.
  - New fuzz targets in new files (e.g. a `fuzz/` cargo-fuzz crate, or a new `tests/fuzz_programs.rs`, rather than editing `tests/fuzz.rs`, although that file is also cold); a whole-program random generator; a differential runner (debug vs release vs tcc vs wasm).
  - A "proof audit" tool that cross-checks `pg verify`/`pg facts` claims by running the program with checks forced on, as a separate script or test file.
  - Policy and repo files: `LICENSE`, `CHANGELOG.md`, `STABILITY.md`/versioning policy, `CONTRIBUTING.md`, `SECURITY.md`. These need the owner's decisions (license choice, branch/tag policy); creating `main` or tags is a remote operation for the owner to approve.
  - New test files in `tests/run`, `tests/errors` and so on, with unique names (auto-discovered; but expected outputs can break when the other session changes messages, so it is safer to keep them in a separate directory with their own test file).
- **Safe-ish: cold existing files, additive edits:** `src/mcp.rs` (new tools, `resources/list` serving docs, `prompts/list`, listing `csv`/`cli` in `pg_doc`, multi-file `files` input); `src/facts.rs`; `src/tools.rs`; `docs/AGENTS.md`; `editors/vscode/*`; `playground/*`; `deploy/*`, `Dockerfile`, `release.yml`, install scripts; `src/registry.rs`/`src/regserver.rs`/`src/pkg.rs`; `src/bindgen.rs`; `src/debugger.rs`. The risk is that a new MCP tool or subcommand usually also needs a line in `src/main.rs` (CLI dispatch) and, by the other session's habit, a `tests/e2e.rs` test and a SPEC/README mention. Those last three are hot, so keep those touches to a minimum and expect small rebases.
- **Conflict almost certain:** `src/check.rs`, `src/check/calls.rs`, `src/check/patterns.rs`, `src/codegen.rs`, `src/lastuse.rs`, `src/tir.rs`, `src/parser.rs`, `src/lexer.rs`, `src/diag.rs`, `src/verify.rs` (active right now), `runtime/pg_runtime.h`, `std/prelude.pg` (and the generated `docs/PRELUDE.md`), `std/json.pg`, `docs/SPEC.md`, `docs/ERRORS.md` (adding error codes means editing this file, which is compiled into `pg explain`), `docs/DESIGN.md`, `README.md`, `tests/e2e.rs`, `.github/workflows/ci.yml`, `bench/RESULTS.md`. Areas of work that imply these files: new diagnostics, new language syntax, prelude APIs, performance in codegen or the runtime, verifier extensions, error-message wording.

### Inferences
- The best parallel work for the owner's goals: (1) agent-facing documentation artifacts (llms.txt, a language card, MCP resources that serve them); (2) an agent evaluation benchmark that measures whether the other session's diagnostics work actually helps; (3) an example and idiom corpus; (4) independent testing (fuzzing, differential testing, a proof audit, running the full CI suite locally while GitHub CI is down because of billing); (5) release and packaging plumbing (LICENSE, CHANGELOG, stability policy, tags, a public registry or playground deployment), which needs the owner.
- Findings from parallel work that need a compiler change (e.g. a miscompile found by a fuzzer, an eval failure caused by a bad diagnostic) should be filed as issues or notes for the other session, not patched in the hot files.

### Gaps
- Whether GitHub billing will be fixed (which would re-enable CI) is unknown and depends on the owner.
- The other session may change focus at any time. This map is a snapshot as of 07:00 UTC on 2026-12-14.
