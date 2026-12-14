# PG-Eval

Measures how often coding agents write correct PG, and how much each aid helps:
no documentation, the one-page card (`docs/CARD.md`), and the card plus the compiler
(an agent that may run `pg check`, `pg fix`, `pg test`).

- `tasks.py`: 20 tasks (HumanEval/MBPP style, rewritten for PG's types), each with a
  reference solution and hidden tests.
- `tasks_hard.py` (20), `tasks_holdout.py` (15, written after the card revision, to
  check that card changes carry over): select with `--set hard|holdout`.
- `tasks_verify.py` (`--set verify`, PG-Vericoding): 15 tasks whose header and contract
  are given. A solution passes only if it keeps the header unchanged, passes the hidden
  tests, and `pg verify` reports every obligation of the function as proved (its
  `ensures`, the invariants it adds, termination, the `requires` of its calls);
  otherwise the status is `spec_changed` or `not_proved`.
- `run.py check-tasks`: every reference passes its hidden tests.
- `run.py prompt [--card | --skill]`: the task sheet given to an agent (`--skill`: `skills/pg/SKILL.md`, then the card).
- `run.py score DIR`: scores `DIR/<task id>.pg`; a solution passes when it, followed by
  the hidden tests, type-checks and passes `pg test`. Failures are split into compile
  errors (with their codes) and test failures.

Results are recorded in `RESULTS.md` with the model, the date and the condition.
