# rex: a regular-expression engine and grep, in PG

Phase 3, F4. `rex` parses Python's regular-expression syntax and runs it with a Pike VM:
every thread moves through the text in step, so a search is linear in the text for every
pattern. There is no catastrophic backtracking. A lazily built DFA answers "is there a
match?" for `grep`. The results are Python's `re` results (with `re.ASCII`): the same
matches, the same groups, the same `sub` output. About 1,700 lines of PG.

```
rex find PATTERN TEXT [-f FLAGS]     every match and its groups (Python's finditer)
rex sub PATTERN REPL FILE            Python's re.sub: \1, \g<n>, \n, \t, \\, octal escapes
rex grep PATTERN FILE... [-i -v -c -n -o]
rex cases FILE                       differential testing: one JSON case per line
```

`FLAGS` is any of `i` (ignore ASCII case), `m` (multiline `^`/`$`), `s` (dot matches
newline). `grep` exits 0 when a line was selected, 1 when none was, and 2 on a bad pattern
or an unreadable file. Like GNU grep, it reports an unreadable file and still searches
the others.

## Design

- `src/syntax.pg`: the parser. It handles alternation, groups `(...)` and `(?:...)`,
  `* + ? {m} {m,} {,n} {m,n}` with lazy forms, classes with ranges and negation, `.`,
  and `^ $ \A \Z \b \B`. Escapes are `\d \w \s` and their negations, `\n \t \r \f \v \a`,
  `\xHH \uHHHH \UHHHHHHHH`, and octal. Errors follow Python's rules: `[\d-z]`, `a**`,
  `^*`, `x{3,2}` and `\q` are refused; `{` that is not a count is a literal; `(?:^)*` is
  allowed. The parser reads code points and limits nesting depth.
- `src/engine.pg`: the compiler to instructions, and the Pike VM. Threads are kept in
  priority order, which gives Python's leftmost-first choice between alternatives and
  greedy or lazy repeats.

  Python ends a repetition when an iteration matches the empty string, and keeps that
  iteration's groups (`(a|)*` on `aab`: group 1 is `(2, 2)`). A loop body that can match
  empty therefore records where its iteration began; at the end of the body,
  `PROGRESS` leaves the loop if the position has not moved. Bounded copies get the same
  check.

  A thread's future then depends on more than its instruction: it also depends on how
  many enclosing loops began their iteration at the current position. Duplicate threads
  are detected by that pair, not by the instruction alone.
- `src/dfa.pg`: for `grep`, a DFA built on demand from the same program. A state is a
  set of instructions waiting for a character, plus the kind of the previous character
  (start, newline, word, other). That is all the assertions need. A final newline is its
  own symbol, because Python's `$` holds just before it. Transitions on ASCII are in a
  table. Past 2,000 states the tables are dropped and rebuilt.
- `src/main.pg`: the command line (`std.cli`). `grep` first rejects lines that lack the
  pattern's required literal, if it has one.

## Testing (`./run_tests.sh [SCALE]`, `SANITIZE=1` for ASan + UBSan)

- Unit tests in each module.
- **Differential testing against Python's `re`** (`ref/oracle.py`). Random patterns mix
  groups, alternation, every quantifier (greedy and lazy), classes, anchors, escapes and
  malformed syntax. Flags, texts (with `é`, newlines and tabs) and replacement templates
  are also random. Every match span, every group span and the `sub` result must be equal,
  and so must the decision to refuse a pattern. Each run covers 12,000 cases. The final
  version passed over 45,000 cases with 0 differences. Cases where Python's backtracking takes
  more than 2 s are skipped (about 1 in 500), as are possessive repeats.
- On every case, the DFA must agree with the Pike VM about whether there is a match.
  This was also checked with the DFA forced to drop its tables every 3 states.
- Linear time on patterns that make backtracking explode: `(a*)*b`, `(a|aa)+$`,
  `(?:a+a+)+b` and `^(\w+\s?)*$x` on 30,000 `a`s each take 13-22 ms. Python takes
  exponential time on these.
- The command line against GNU `grep -P` (options, two files, exit statuses, a missing
  file), and `sub` against Python. Line counts on a generated log equal GNU grep's.

## Performance

Counting matching lines (`grep -c`) in a 28 MB, 400,000-line log, best of 5 runs:

| pattern | rex | GNU grep -E | Python `re` |
|---|---:|---:|---:|
| `ERROR` | 46 ms | 20 ms | 147 ms |
| `timeout response` | 44 ms | 23 ms | 110 ms |
| `[0-9]+\.[0-9]+\.[0-9]+\.25[0-5]` | 48 ms | 27 ms | 489 ms |
| `(admin\|user) (request\|response)` | 118 ms | 64 ms | 247 ms |
| `[a-z]+[0-9]+@example\.com` | 43 ms | 21 ms | 650 ms |
| `^2026-12-0[1-3] (WARN\|ERROR)` | 70 ms | 30 ms | 103 ms |
| `\bdelta\b.*\btimeout$` | 75 ms | 57 ms | 312 ms |

rex is 1.3-2.3x GNU grep and 1.5-15x faster than Python. Several things got it here:

- The Pike VM copies captures, so on its own it took 3.4 s on the alternation pattern.
  The DFA brought that to 118 ms.
- Two runtime fixes this app found (BUGS #109, #110) took the remaining cost of reading
  and splitting the file from 80 ms to 45 ms. GNU grep searches the buffer without
  splitting it into lines; rex makes a `Str` per line.

## Known differences from Python

- Backreferences (`\1` in a pattern) are refused: they are not regular, and a linear
  engine cannot have them.
- No named groups `(?P<name>...)`, no lookaround, no inline flags, and no possessive or
  atomic groups.
- `\B` matches an empty text, as in Python 3.14 (older Pythons do not; the oracle skips
  those cases when it runs on one).
- Case-insensitive matching folds ASCII only (`re.ASCII`).

See [FINDINGS.md](FINDINGS.md) for what building it found in PG.
