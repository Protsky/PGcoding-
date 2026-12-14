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

## 2026-12-14, held-out set, 15 tasks (`tasks_holdout.py`, written after the card revision)

| Condition | Model | Pass | + one `pg fix` pass |
|---|---|---|---|
| A. no documentation | Sonnet | 12/15 (80%) | 12/15 |
| B. card before the revision | Sonnet | 13/15 (87%) | 13/15 |
| B. revised card (generics, traits, std.json, invariants, Str methods) | Sonnet | 14/15 (93%) | 14/15 |
| B. revised card | Haiku | 14/15 (93%) | 14/15 |
| B. `skills/pg/SKILL.md` + revised card | Haiku | 14/15 (93%) | 14/15 |
| B. card listing the seven `Json` variants | Haiku | **15/15 (100%)** | 15/15 |

The revision carries over to tasks it was not written for (one task per condition,
small numbers). Remaining failures:

- `json.Bool(true)` (both models with the revised card, and Haiku with the skill):
  three runs out of three, the card naming `json.Array` and `json.Text` was not enough.
  With the card listing the seven `Json` variants, Haiku passed all 15 (one run). E0344 `unknown variant
  'json.Bool'`, whose help lists `Boolean` but offers no fix.
- `split_whitespace` (A, twice): E0333 with help "PG calls this `words`", but no fix edit.
- code after `while true { match ... { Nil => return t, ... } }` (A, old card): E0304
  "unreachable code" is an error, and its help talks about code after `return`, not
  about the infinite loop.

**`pg fix` recovered no task in any condition** (also on the easy and hard sets): the
hints that name the right spelling ("PG calls this `words`", the variant list) carry
no machine-applicable edit, and the habits without a hint (`let mut`, `impl[T]`,
`str(x)`) carry neither. Turning those hints into fix edits is the cheapest measured
gain available: it would have solved 2 of the 3 failures of condition A here, and
about 16 of the 18 in the easy set.

## 2026-12-14, PG-Vericoding, 15 tasks (`tasks_verify.py`)

The header and contract are given; a solution passes only if it keeps them, passes the
hidden tests, and `pg verify` proves every obligation of the function.

| Condition | Model | Pass | Not proved |
|---|---|---|---|
| B. card, no tools | Sonnet | 11/15 (73%) | 4 |
| C. card + compiler (`pg check`, `pg verify`, `pg test`) | Sonnet | **15/15** | 0 |
| C. card + compiler | Haiku | **15/15** | 0 |

Of the four not proved in condition B, two (`sum_to`, `sum_odd`) are correct solutions
with correct invariants, written as `while i <= n` / `while i < n` counting up. The
verifier proves the invariant but not the `ensures` at the exit, because it does not
substitute `i == n + 1` into `i * (i - 1)`
(`notes/FOR_COMPILER_SESSION.md` §11.3). With the compiler, both models hit the same
wall and got around it the same way, by counting down so that the last step is linear.
The other two: `isqrt` added `r <= 1000` to the invariant (true, but its preservation
needs non-linear reasoning), and `pow2` used `(2).pow(i)` in the invariant, which the
verifier does not interpret.

With `pg verify` in the loop, specification-given proofs of this size are within reach
of a small model. The cost is a workaround for one verifier gap, which a person would
have to know about.

## 2026-12-14, the fix edits `pg fix` lacks: `tools/habits/fix_habits.py`

`fix_habits.py` is a prototype of the fix edits proposed for the compiler. It reads the
JSON diagnostics and applies the rewrite that each one's own message or help points
to:

- `let mut` becomes `var`;
- `impl[T]` becomes `impl`;
- `str(x)` becomes `x.to_str()`, and likewise `parse_int`, `sqrt` and `format_float`;
- `Map()` becomes `Map.new()`;
- the method named by "PG calls this `m`" replaces the one written;
- `json.Bool` becomes `json.Boolean` (the closest variant);
- `'a'` becomes `"a"`.

The table re-scores the same saved solutions, with no agent in the loop:

| Set | Condition | Model | As written | + `pg fix` | + `fix_habits` |
|---|---|---|---|---|---|
| easy | A. no documentation | Sonnet | 2/20 | 2/20 | **20/20** |
| easy | B, C | Sonnet | 20/20 | 20/20 | 20/20 |
| hard | A. no documentation | Sonnet | 11/20 | 11/20 | **17/20** |
| hard | B. card | Sonnet | 18/20 | 18/20 | 19/20 |
| hard | B. card | Haiku | 19/20 | 19/20 | 20/20 |
| hard | C. card + compiler | Sonnet | 19/20 | 19/20 | 19/20 |
| held-out | A. no documentation | Sonnet | 12/15 | 12/15 | 14/15 |
| held-out | B. old card | Sonnet | 13/15 | 13/15 | 14/15 |
| held-out | B, the three later cards and the skill | Sonnet, Haiku | 14, 14, 14, 15 /15 | same | 15/15 each |

Caveat: the rules were written by looking at these failures, so the numbers are an
upper bound for what such fix edits buy on new tasks. Each rule fires only on a
diagnostic, and most rewrite exactly what the diagnostic's help already names. With
them, an agent without any documentation writes compiling PG for every easy task.
What remains on the hard set without documentation:

- one ambiguous task (`percent`);
- `json_names`, a type error after the variant fix;
- `tokenize`, a parse error from a `match` on characters.

### Unseen solutions: the overfitting check

To test the rules on solutions they were not written from, Haiku took condition A
(no documentation) on the hard and held-out sets after the rules were frozen. These
numbers are not an upper bound: no rule was changed after these runs.

| Set | Condition | Model | As written | + `pg fix` | + `fix_habits` |
|---|---|---|---|---|---|
| hard | A. no documentation | Haiku | 2/20 | 2/20 | **13/20** |
| held-out | A. no documentation | Haiku | 3/15 | 3/15 | **14/15** |

What the frozen rules miss, by first remaining diagnostic:

| Habit | Tasks | The compiler's message |
|---|---|---|
| `Map::new()` | 2 | E0100 already says "PG writes paths with `.`, not `::`" |
| `format("{:.2}", x)` | 2 | E0100 "expected expression, found `:`" (no hint) |
| `\|x: Int\| x + k` closures | 1 | E0100 "expected expression, found `\|`" (no hint) |
| `xs[0..n - 1]` slicing | 1 | E0316, help names `range(a, b)`, not `xs.slice(a, b)` |
| `ord(c)` | 2 | E0309 "unknown name `ord`" (no hint) |

The first row is a rewrite the message already spells out; the other four need a hint
in the diagnostic before a fix edit can be safe.
