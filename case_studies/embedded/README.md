# Case study: embedded-style integer kernels

`kernels.pg` holds four kernels of the kind found in firmware, each with the contract a
safety review would ask for:

- `crc16`: CRC-16/CCITT over bytes;
- `sat_add`: saturating 16-bit addition;
- a ring buffer of samples (`ring_push`, `ring_mean`);
- `pi_step`: a fixed-point PI controller with anti-windup and a saturated output.

`kernels.c` is the same code in plain C, with no checks. The question is whether PG's
verifier proves enough to give C's speed with PG's guarantees. Measured on 2026-12-14.

## What the verifier proves

| Function | Proved | Left to run time | Why |
|---|---|---|---|
| `sat_add` | ensures | | |
| `crc16` | ensures (via the invariant) | both loop invariants | `^`, `&` and `<<` are not modelled, not even `a & 65535` |
| `ring_push` | | ensures (head and count in range) | no `ensures` over an `inout` parameter is ever proved, not even `x += 1` ⇒ `x >= 1` |
| `ring_mean` | | invariant, ensures | an index `(head + k) % n` is proved in range (bounds check removed), but the `forall` of the precondition is not instantiated there |
| `pi_step` | | both ensures | `min` and `max` are not modelled; plus the `inout` gap |
| calls in `main` | | 7 `requires` | consequences of the rows above |

10 obligations proved, 16 left to run time. The verifier's gaps are reduced to
repros in `notes/repros/verify_bitops_minmax.pg` and `notes/repros/verify_inout_ensures.pg`
(`notes/FOR_COMPILER_SESSION.md` §12).

## Speed (3000 rounds, best of 3, gcc 13.3 -O2)

| Build | Time | Instructions (30 rounds, callgrind) |
|---|---|---|
| C | 185 ms | 24.5M |
| PG `--release` | 662 ms (3.6x) | 51.9M (2.1x) |
| PG `--release --no-contracts` (every check kept, none removed) | 614 ms | 69.8M |

The cost is checks the verifier could not remove: overflow checks on `+` and `*`
(29% and 12% of instructions in the build that keeps everything), bounds checks, the
division-by-zero test of `%`, and contract checks that run on every call or iteration.
Each unproved `forall` precondition runs a loop over the buffer on every call, and an
unproved invariant is evaluated on every iteration (`-32768 * k <= s` costs
overflow-checked multiplications). With the three gaps above closed, every check in
the kernels except `main`'s would have a proof.

Run it:

```
pg verify case_studies/embedded/kernels.pg
pg build --release case_studies/embedded/kernels.pg -o k && ./k 3000
gcc -O2 case_studies/embedded/kernels.c -o kc && ./kc 3000   # same output (444428 for 3000 rounds)
```
