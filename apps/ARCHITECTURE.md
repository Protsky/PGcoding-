# Architecture of the PG toolchain (as of the validation programme)

A map for whoever fixes what the apps find. Line counts from `wc -l` on 2026-12-15.

```
source.pg ─ lexer.rs ─ parser.rs ─ AST (ast.rs)
                                  │
            check.rs + check/*    │  names, modules, types, generics (monomorphised),
            (calls, consts,       │  traits, effects/capabilities, patterns, fusion of
             patterns, fuse)      ▼  array pipelines -> typed IR (tir.rs)
                        lastuse.rs, uniq.rs, uniqfn.rs: last-use moves, uniqueness,
                                  │  owned/borrowed parameters (RC traffic removal)
                        verify.rs │  contracts, bounds and overflow proofs (Fourier-Motzkin,
                                  │  DNF, Houdini loop invariants); proved checks are dropped
                        codegen.rs▼  C11 + runtime/pg_runtime.h (RC + copy-on-write values,
                                     slab pools, threads incl. `threads_io`, processes, I/O, sockets)
                        build.rs  ─  tcc (debug) / gcc -O3 or clang (release), cache
```

| Part | Files | Lines |
|---|---|---|
| Front end | lexer.rs, parser.rs, ast.rs, fmt.rs | ~3400 |
| Checker | check.rs, check/calls.rs, consts.rs, patterns.rs, fuse.rs, derive.rs | ~9000 |
| Ownership analyses | lastuse.rs, uniq.rs, uniqfn.rs | ~1700 |
| Verifier | verify.rs, props.rs, fiv.rs | ~7100 |
| Code generator | codegen.rs, runtime/pg_runtime.h | ~10100 |
| Driver and tools | main.rs, build.rs, pkg.rs, registry.rs, lsp.rs, mcp.rs, facts.rs, bindgen.rs, coverage.rs, site.rs, playground.rs | ~11000 |
| Standard library | std/*.pg (prelude + 15 modules) | ~9000 |
| Packages | packages/* (22 first-party, index.toml) | |

## Test infrastructure
- `tests/run` (229 programs with expected output), `tests/errors` (expected diagnostics),
  `tests/verify*` (proofs), `tests/props`, `tests/bounds`, `tests/trace`.
- Rust test files: `e2e.rs` (CLI end to end, ASan build of every run test with
  `PG_ASAN=1`, TSan for parallel programs), `fuzz.rs`/`fuzz_widths.rs` (random programs,
  differential), `pkg_libs.rs` (every package), `mcp_ext.rs`, `verify_ext.rs`, ...
- `tools/`: difftest (8 build configurations, ASan/UBSan), soundness oracles
  (soundness.py, arrays.py, fields.py, vacuity), EMI, pgsmith, pgreduce, doctest, perfci.
- `apps/*/run_tests.sh`: the real programs (this programme), run nightly.
