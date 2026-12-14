# Tools

Testing and measurement tools that live outside the compiler. None of them is
needed to build or use PG; they look for bugs and measure.

| Tool | What it does |
|---|---|
| `difftest/difftest.py` | builds every program in `tests/run` and `examples` in debug and release, with gcc and clang, with moves off, in 4 C units, without contracts, and under AddressSanitizer + UBSan; all outputs must match the expected output |

| `pgsmith/pgsmith.py`, `pgsmith/run.py` | generates random terminating programs that stress value semantics (aliasing, `inout`, last-use moves, slice patterns, copy-on-write, closures, `Map`) together with their expected output, computed by a reference interpreter; `run.py` checks them under every `difftest` configuration |
| `../skills/pg/` | an agent skill (`SKILL.md` + `reference/CARD.md`) for Claude Code and other agents that load skills; `card/check_card.py` fails if its copy of the card drifts from `docs/CARD.md` |
| `vacuity/vacuity.py` | flags contracts that are proved but say nothing: `requires` clauses that contradict each other (`ensures false` is then proved) and `ensures` clauses proved for any body (the body is replaced by a value the verifier cannot know). `cases/vacuous.pg` holds one of each. On the repository and the PG-Eval solutions: 42 contracts, 0 findings |
| `perfprobe/perfprobe.py` | runs 32 idiomatic loops (string building, push, maps, sort, slice patterns, json, iterator chains) in release at N and 4N and flags any whose time grows by more than 6x: the signature of a hidden copy or a quadratic container operation |
| `soundness/arrays.py` | the same oracle for array contracts: `requires forall`, loops over arrays, explicit and inferred invariants; prints, per shape of function, how many true claims are proved |
| `soundness/soundness.py` | checks the verifier: generated postconditions whose truth is known (a false one must never be reported as proved), and array-bounds and overflow cases where the build that drops proved checks must behave like `--no-contracts`, which keeps every check, and like a release build under AddressSanitizer |
| `card/check_card.py` | checks that `docs/CARD.md` fits in 8 KiB, that its examples compile, run and pass their tests, and that the claims of its table hold (`card/claims/`) |

Run from the repository root after `cargo build --release`.
