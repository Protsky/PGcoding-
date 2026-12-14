# PG-Eval

Measures how often coding agents write correct PG, and how much each aid helps:
no documentation, the one-page card (`docs/CARD.md`), and the card plus the compiler
(an agent that may run `pg check`, `pg fix`, `pg test`).

- `tasks.py`: 20 tasks (HumanEval/MBPP style, rewritten for PG's types), each with a
  reference solution and hidden tests.
- `run.py check-tasks`: every reference passes its hidden tests.
- `run.py prompt [--card]`: the task sheet given to an agent.
- `run.py score DIR`: scores `DIR/<task id>.pg`; a solution passes when it, followed by
  the hidden tests, type-checks and passes `pg test`. Failures are split into compile
  errors (with their codes) and test failures.

Results are recorded in `RESULTS.md` with the model, the date and the condition.
