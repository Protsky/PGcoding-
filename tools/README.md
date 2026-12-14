# Tools

Testing and measurement tools that live outside the compiler. None of them is
needed to build or use PG; they look for bugs and measure.

`.github/workflows/nightly.yml` runs the long campaigns every night with a new seed each
day: `difftest`, `pgsmith`, `emi`, `soundness`, `doctest`, the three programs in `apps/`
against their Python models, and `perfci` (reporting only, until a baseline recorded on
the runner image is committed). Failing cases are uploaded as an artifact.

| Tool | What it does |
|---|---|
| `difftest/difftest.py` | builds every program in `tests/run` and `examples` in debug and release, with gcc and clang, with moves off, in 4 C units, without contracts, and under AddressSanitizer + UBSan; all outputs must match the expected output |
| `pgsmith/pgsmith.py`, `pgsmith/run.py` | generates random terminating programs that stress value semantics (aliasing, `inout`, last-use moves, slice patterns, copy-on-write, closures, `Map`) together with their expected output, computed by a reference interpreter; `run.py` checks them under every `difftest` configuration |
| `../skills/pg/` | an agent skill (`SKILL.md` + `reference/CARD.md`) for Claude Code and other agents that load skills; `card/check_card.py` fails if its copy of the card drifts from `docs/CARD.md` |
| `corpus/build.py`, `corpus/check.py` | build `corpus/pg_corpus.jsonl` from the PG-Eval references and agent runs, keeping what passes; re-run it against the current compiler to catch breaking changes (233 solutions pass today) |
| `habits/fix_habits.py` | prototype of the fix edits `pg fix` lacks: reads `pg check --json` and rewrites habits from other languages (`let mut`, `impl[T]`, `str(x)`, `Map()`, renamed methods, close variant names, `'c'`); `evals/run.py score --habits` measures it |
| `vacuity/vacuity.py` | flags contracts that are proved but say nothing: `requires` clauses that contradict each other (`ensures false` is then proved) and `ensures` clauses proved for any body (the body is replaced by a value the verifier cannot know). `cases/vacuous.pg` holds one of each. On the repository and the PG-Eval solutions: 42 contracts, 0 findings |
| `perfprobe/perfprobe.py` | runs 44 idiomatic loops (string building, push, maps, sort, slice patterns, json, iterator chains) in release at N and 4N and flags any whose time grows by more than 6x: the signature of a hidden copy or a quadratic container operation |
| `soundness/arrays.py` | the same oracle for array contracts: `requires forall`, loops over arrays, explicit and inferred invariants; prints, per shape of function, how many true claims are proved |
| `soundness/soundness.py` | checks the verifier: generated postconditions whose truth is known (a false one must never be reported as proved), and array-bounds and overflow cases where the build that drops proved checks must behave like `--no-contracts`, which keeps every check, and like a release build under AddressSanitizer |
| `doctest/doctest.py` | compiles the `pg` blocks of `README.md`, `docs/SPEC.md`, `docs/PRELUDE.md` and `docs/CARD.md` (ERRORS.md and QUICKREF.md are tested by `tests/e2e.rs`), trying each fragment as a program, as items, as statements in `main` and mixed, with the items of earlier blocks in scope; signature listings and `{ ... }` sketches are counted apart, and a block that names an error code must fail with it |
| `emi/emi.py` | equivalence-modulo-inputs mutants of pgsmith programs: keep-alive aliases, mutated local copies, branches that never run, round trips through by-value and `inout` functions, self-assignment; the expected output is unchanged, so `difftest` checks the ownership analysis (last use, moves, copy-on-write) under every configuration |
| `pgreduce/pgreduce.py` | shrinks a PG program while a shell test still holds (ddmin over brace-balanced chunks, block unwrapping, literal simplification); every candidate must pass `pg check`, and candidates that hang are killed after `--timeout`. A 106-line pgsmith program reduced to the 8 lines that compute one output value in 168 tests (62 s) |
| `perfci/perfci.py` | instruction counts (cachegrind, no cache simulation) of the 10 AWFY benchmarks at a hundredth of their timing iterations, for PG and for the C references; `--compare tools/perfci/baseline.json` fails on a PG count that grew by more than 1%. Counts repeat exactly from run to run, unlike wall-clock times; 14 s for the whole set |
| `card/check_card.py` | checks that `docs/CARD.md` fits in 8 KiB, that its examples compile, run and pass their tests, and that the claims of its table hold (`card/claims/`) |

Run from the repository root after `cargo build --release`.

Case studies in `../case_studies/`: `embedded/` (verified kernels against C) and `ffi/`
(`pg bindgen` on zlib, SQLite and `math.h`, with what the bindings cannot express).

## Runs (2026-12-14)

| Tool | Run | Result |
|---|---|---|
| `difftest` | 88 programs of `tests/run` and `examples` x 8 configurations | 0 failures |
| `pgsmith` | 480 random programs (seeds 2, 5, 6 and earlier) x 8 configurations | 0 failures |
| `emi` | 200 pgsmith programs (seed 21, size 40), 5611 mutations (aliases, local copies, dead branches, by-value and `inout` round trips, self-assignment) x 8 configurations | 0 failures |
| `soundness` | 300 programs (seeds 100-399): 1200 `ensures` with known truth, plus bounds and overflow functions | 358 true claims proved, **0 false claims proved**; the 16 programs with E0361 refutations re-checked: every refuted claim is false on every input |
| `soundness` | 600 more programs (seeds 1000-1599): 2350 `ensures` with known truth, plus bounds and overflow functions | 739 true claims proved, **0 false claims proved**, 0 issues in the bounds and overflow builds; 50 E0361 refutations, all correct |
| `soundness/arrays` | 100 programs, 500 array functions | 0 false proofs, 0 wrong refutations; 1 in 5 true claims proved (see `notes/FOR_COMPILER_SESSION.md` §7) |
| `perfprobe` | 44 probes | 5 super-linear, each with a linear form that the card names: front pop through `[x, ..rest]`, grouping through `get_or`/`set` (two maps), copy-modify-store on an array element and on an `Option` field (`notes/FOR_COMPILER_SESSION.md` §8-§10) |
| `bench/awfy` | 10 Are-We-Fast-Yet benchmarks, quiet machine | PG / C (gcc -O2): 1.02x (mandelbrot) and 1.06x (nbody) on Float code; 1.17x (storage) to 4.88x (list) on linked structures; see `bench/awfy/RESULTS.md` |
| `doctest` | 210 blocks | 52 compile, 1 fails with the code its text names, 143 signature listings, 5 sketches, 8 use names defined only in the prose; **1 failure**: `docs/SPEC.md` "if let Some(user) = find(id)" calls the prelude's `find`, which takes 2 arguments. `docs/PRELUDE.md` matches `pg doc std/prelude.pg` |
| `perfci` | 10 AWFY benchmarks, two runs | identical counts in both runs; PG / C in instructions: 0.88x (storage), 1.02x (mandelbrot), 1.03x (nbody), 1.57x (bounce), 2.00x (sieve), 2.78x (queens), 4.73x (permute), 5.35x (list), 5.79x (towers), 6.17x (richards); baseline in `tools/perfci/baseline.json` |
| `vacuity` | 42 contracts (repository and PG-Eval solutions) | 0 findings |
