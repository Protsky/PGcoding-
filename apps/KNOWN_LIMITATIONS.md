# Known limitations (validated scope)

What PG does not do, or does with a caveat, as met by real programs. Each has a
reason; items that are bugs go to [BUGS.md](BUGS.md) instead.

## Soundness: what is guaranteed, enforced, tested, proven

| Property | Status |
|---|---|
| Memory safety of PG code (no use-after-free, no out-of-bounds, no data race on shared values) | **by design and enforced by the compiler** (value semantics, no references, bounds checks unless proved, RC with atomic counts in threaded programs); **tested** by ASan/UBSan runs (difftest, apps under `--sanitize`), TSan e2e test; **not formally proven** |
| Integer overflow | **enforced**: every arithmetic overflow panics unless the verifier proved it cannot happen; checked/wrapping operations are explicit |
| Contracts (`requires`/`ensures`/`invariant`) | **checked at run time** unless the verifier proved them; the verifier (Fourier-Motzkin + DNF + Houdini) is **tested** against oracles (soundness.py, arrays.py, fields.py, vacuity) with no false proof found; **not formally proven sound** |
| Generated C free of undefined behaviour | **tested** (UBSan on difftest's random programs and on the apps); not proven |
| `unsafe extern` C code | **outside the guarantee**: capability `unsafe` must be granted; `pg audit` lists it |

## Language and library limitations
- Enum variants are module-global: two enums in one module cannot share a variant name (E0205).
- `{` always starts interpolation in a string literal; write `{{` for a brace.
- A package function can shadow a prelude method of the same name.
- The verifier proves no Float contracts; Float contracts are checked at run time.
- `Map` (ordered) is an AA tree with one entry per node: on 800k Int keys, random lookups
  are 3.7x and removals 6-8x slower than Rust's `BTreeMap` (cache misses). `HashMap` is
  the fast map (bench `hashmap`: 1.22x C). A B-tree `Map` is on the roadmap.
