# Stability policy (draft)

> **Draft for the owner's approval.** Nothing here is a promise until this line is removed.

PG is at version 0.5. Before 1.0, any release may change the language, but changes follow
the rules below so that code written today keeps working or fails with a clear error and,
where possible, an automatic fix.

## What is covered

| Surface | Where it is defined | Promise |
|---|---|---|
| Source language | `docs/SPEC.md` | A program accepted by one release is accepted by the next minor release with the same meaning, unless the change is listed under "Breaking" in `CHANGELOG.md` |
| Prelude and `std/*` | `docs/PRELUDE.md`, `pg doc` | Public names are deprecated for at least one minor release before removal; a removed name gets a diagnostic that names its replacement |
| Error codes | `docs/ERRORS.md`, `pg explain` | A code keeps its meaning forever; a retired code is never reused |
| Command line | `pg --help` | Commands and flags are deprecated for one minor release before removal |
| `pg facts` JSON, `pg.toml`, `pg.lock` | `pg facts`, `src/pkg.rs` | New fields may be added; existing fields are not renamed or removed within 0.x minor releases |
| Contract semantics | `docs/SPEC.md` | A contract that is checked at run time today is never silently dropped: a check leaves run time only when the verifier proves it |

## What is not covered

- The generated C, the runtime header and its ABI (`runtime/pg_runtime.h`).
- Which contracts the verifier can prove. Proofs may only become more numerous; a
  release that proves fewer checks of a program than the previous one is a regression.
- Performance numbers, diagnostic wording, `pg fmt` output details and the MCP tool
  descriptions (their names and parameters are covered like command-line flags).
- Anything marked experimental in the docs.

## How a breaking change is made

1. It is listed under "Breaking" in `CHANGELOG.md`, with the reason.
2. Where the rewrite is mechanical, `pg fix` performs it (as it does today for `{{` in
   strings); the old form produces a diagnostic with that machine-applicable fix.
3. `pg facts --compare OLD.json` reports the API break, so packages can check their own
   releases the same way.

## Checks that back these promises

- `cargo test` (end-to-end programs, diagnostics, packages, LSP, MCP).
- `tools/doctest`: every code block in the docs compiles and runs as shown.
- `tools/difftest`: every test program gives the same output in all build configurations.
- `tools/soundness`: the verifier never proves a false claim.
- `tools/perfci`: instruction counts against `tools/perfci/baseline.json`.

## After 1.0

Breaking changes to the source language only in a new edition, chosen per package in
`pg.toml`, with both editions supported by the same compiler and `pg fix --edition`
migrating code. (To be decided before 1.0.)
