# PG-Eval results

## 2026-12-14, pilot, 20 tasks (`tasks.py`), agent model: Claude Sonnet (one run per condition)

| Condition | Pass | Compile errors | Test failures |
|---|---|---|---|
| A. no documentation, no tools (only "PG is a language that compiles to C") | 2/20 (10%) | 18 | 0 |
| A + `let mut` → `var` applied mechanically | 14/20 (70%) | 6 | 0 |
| B. `docs/CARD.md` in the prompt, no tools | 20/20 (100%) | 0 | 0 |
| C. card + the compiler (`pg check`, `pg fix`, `pg test`) | 20/20 (100%) | 0 | 0 |

What the failures of condition A were (every one is a habit from another language
that the compiler reports without a hint or a fix):

| Written | Tasks | Diagnostic today | Wanted |
|---|---|---|---|
| `let mut t = 0` | 18 | E0100 `expected '=', found identifier 't'`, no help, no fix | "PG writes `var t`", with a machine-applicable fix |
| `str(i)` | 2 | E0309 `unknown name 'str'`, no help | hint `i.to_str()` (fix) |
| `Map()` | 2 | E0309 `unknown name 'Map'`, help "did you mean `map`?" (misleading) | hint `Map.new()` (fix) |
| `float(n)` | 1 | E0309 `unknown name 'float'`, no help | hint `n.to_float()` (fix) |
| `parse_int(t)` | 1 | E0309 `unknown name 'parse_int'`, help "did you mean `parse_ints`?" | hint `t.parse_int()` (method) |

Reading: the one-page card closes the gap completely on tasks of this difficulty,
and the compiler's fixes alone could take condition A from 10% to about 90%
(14/20 with the first fix, the remaining 6 are covered by the other four rows).
The tasks are too easy to separate B from C: harder tasks are needed (generics and
traits, custom error enums with `?`, contracts that must verify, capabilities,
iterators, `std.json`).

Caveats: one run per condition, one model family, 20 tasks; the condition-C agent
reported writing its own tests for 5 of the 20 tasks only.
