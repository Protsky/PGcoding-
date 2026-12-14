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

## 2026-12-14, hard set, 20 tasks (`tasks_hard.py`), one run per condition

| Condition | Model | Pass | Compile errors | Test failures |
|---|---|---|---|---|
| A. no documentation, no tools | Sonnet | 11/20 (55%) | 8 | 1 |
| B. card, no tools | Sonnet | 18/20 (90%) | 2 | 0 |
| B. card, no tools | Haiku | 19/20 (95%) | 1 | 0 |
| C. card + compiler | Sonnet | 19/20 (95%) | 0 | 1 |

The two test failures (A, C) are both `percent`, whose prompt was ambiguous ("reduced by
p percent, rounded down" can round the discount or the price); the prompt now gives an
example. Not counting it, C solved every task.

Failures, by cause:

| Cause | Conditions | Diagnostic today |
|---|---|---|
| `impl[T] Stack[T] { ... }` (Rust's generic impl syntax) | A, B-Sonnet, B-Haiku: all three | E0100 `expected type or trait name, found '['`, no help |
| `Array(items)` in a match on `json.Json` | A, B-Sonnet (C fixed it after three errors) | E0344 `unknown variant 'Array'`, help lists `Array` among the variants (misleading: it must be written `json.Array`) |
| `format_float(x, 2)`, `to_str(x)`, `parse_int(s)` as free functions | A | E0309 `unknown name ...`, no help |
| `'c'` character literals | A | E0001 with a good help |
| `split_whitespace` | A | E0333 with "PG calls this `words`" (good) |

The condition-C agent also reported what it had to guess because neither the card nor
the compiler said it: that `json.Object` holds `[(Str, Json)]`, that `chars()` gives
`Str` values, the loop `invariant` syntax, tuple access, and which `Str` methods exist.
