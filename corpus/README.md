# PG corpus

`pg_corpus.jsonl`: PG solutions that the compiler accepts, one JSON object per line,
built by `tools/corpus/build.py`, in the style of MultiPL-T (Cassano et al., 2024): solutions written
by models, kept only when they pass hidden tests. Uses: few-shot examples and retrieval
for agents, fine-tuning data, regression input for the compiler.

Fields: `set` (`easy`, `hard`, `holdout`, `verify`: the PG-Eval sets in `evals/`), `id`,
`prompt`, `signature`, `solution`, `tests` (the hidden tests it passes), `source`
(`reference` or the eval run it comes from, e.g. `hard-C-sonnet`), `verify` (the lines of
`pg verify` for the solution: `proved` or `runtime`, the obligation and where it comes
from).

A solution is kept when, followed by its task's hidden tests, it type-checks and
`pg test` passes. For the `verify` set it must also keep the given contract and have
every obligation of the function proved. Solutions identical up to white space are kept
once.

Built on 2026-12-14 from the references and 16 eval runs (Sonnet and Haiku, with and
without the card and the compiler): 233 solutions for 70 tasks. Rebuild it after a
language change to see which solutions stop compiling.
