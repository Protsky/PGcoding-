# Working on PG code as an AI agent

PG's tools answer in JSON and are available as commands and as MCP tools (`pg mcp`). This
page is the recommended loop for an agent changing a PG program. Every command below
also works by hand. New to PG? Read `pg guide` (MCP: `pg_guide`), the one-page
reference in [QUICKREF.md](QUICKREF.md), before writing code.

| Step | Command | MCP tool |
|---|---|---|
| 0. Reuse before writing | `pg search TERM`; `pg add NAME` | `pg_packages`; `pg_doc` with `module: "std"` |
| 1. Snapshot | `pg facts FILE.pg > before.json` | `pg_facts` |
| 2. Find your way | `pg query symbols/hover/definition/references/members/calls FILE.pg [LINE COL]` | `pg_query` |
| 3. Rename | `pg query rename FILE.pg LINE COL NEW --write` | `pg_rename` |
| 4. Edit, then check | `pg check --json FILE.pg` | `pg_check` |
| 5. Apply mechanical fixes | `pg fix FILE.pg` | `pg_fix` |
| 6. Test | `pg facts FILE.pg --compare before.json` gives `tests_to_run`; `pg test FILE.pg --filter T...`, then `pg test FILE.pg` | `pg_test` |
| 7. Review the change | `pg facts FILE.pg --compare before.json` | `pg_facts` with `compare` |

## 1. Snapshot before changing anything

`pg facts` records, for each function, its signature, visibility, capabilities,
`requires`/`ensures`, how many contract checks are proved or left to run time, and how
many overflow checks the compiler proved unnecessary; plus the program's test blocks and
`unsafe extern` functions. Keep it: step 7 compares against it.

## 2. Navigate by meaning, not by text

`pg query` answers from the type-checked program, so `references` finds every use of
*this* `x` (a local, a function across modules, or a field of one particular struct) and
nothing else with the same name. Positions are 1-based `line` and `col`.

`pg query calls FILE.pg LINE COL` shows who calls a function and what it calls, and lists
the `tests` that reach it through calls: run those first after changing it (`pg test
--filter`), then the whole suite. The list errs on the side of too many tests (generic code
counts as calling every implementation), but a user `eq`, `cmp`, `show` or `hash` reached only
through the derived one of a containing type is not followed: the list is never a reason
to skip the full run.

## 3. Rename with `pg query rename`, not with search and replace

PG allows shadowing, so a textual rename can compile and still change what the program
does: renaming `x` to `y` in `let y = 1; let x = 2; x + y` gives `y + y`. `pg query rename`
re-checks the renamed program and refuses unless the new name refers to exactly the
renamed places. Without `--write` it only reports the edits.

## 4. Check, and read the diagnostics

`pg check --json` prints one object per error (every independent error, not just the first
of each function): a stable `code` (`pg explain CODE` explains
it), the position, a `help` line and `fixes`: exact text edits (1-based `line`/`col` to
`end_line`/`end_col`, exclusive) that make that error go away. A fix is only offered when
the source says what the fix expects.

## 5. Apply mechanical fixes

`pg fix` applies the first fix of each error and checks again until the file checks or no
fix applies. Fixes are mechanical (`let` to `var`, a missing `&`, `2` to `2.0`, a misspelled name with one
close match): they make the code compile and do not decide that it does what was meant.

## 6. Test

`pg facts FILE.pg --compare before.json` lists `tests_to_run`: the tests that reach a
function whose body or signature changed (the snapshot keeps a fingerprint of each body)
or that is new. Run those first with one `--filter` each (`pg test FILE.pg --filter
"main: name" ...`), then the whole suite. `pg test` runs the `test` blocks and property
tests derived from contracts and refinement types. `pg verify` shows which contracts are proved statically and which remain run-time
checks.

## 7. Review what the change gave up

`pg facts --compare before.json` lists every change to what the program promises and may
do. Warnings (exit status 1) are the changes a reviewer must look at:

- a removed `test` block, or a removed `ensures`;
- a contract check that was proved and is now left to run time, or a violated one;
- fewer overflow checks proved unnecessary;
- a capability (`Io`, `Fs`, `Net`, ...) taken by a function that did not take it, or a new
  `unsafe extern`;
- a removed or changed `pub` function, or a `requires` added to one.

A warning is not an error: a change can be right and still weaken a promise. But a change
that makes the checks pass by deleting a test or a postcondition shows up here, so do not
make one silently; say why in the change's description.
