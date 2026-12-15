# Progress journal

One entry per iteration: what was built, found, fixed and measured. Commits are on
`claude/funny-dirac-zu5dke`.

## Iteration 0 (2026-12-15): baseline and tooling

- Baseline: full Rust test suite green (e2e 44, pkg_libs 28, mcp_ext, verify_ext,
  modules, deep_stack, fuzz); apps lisp/logstat/ledger pass.
- Added `--sanitize` / `--sanitize=thread` (6978329) so every app can be run under
  ASan+UBSan or TSan with one flag; e2e `sanitize_flag` checks that an overflow in
  linked C code is caught.
- `pg fmt` no longer touches or passes unparsable files (BUGS #3).
- Constants may hold struct literals (BUGS #4, c6de7cd).
- Started phase 1: four apps (snap, tracker, kvd, colq) written independently, each
  reporting findings with reproducers.
