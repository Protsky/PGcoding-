# ledger: double-entry bookkeeping on SQLite

    pg build --release src/main.pg --link -lsqlite3 -o ledger
    ./ledger books.db init
    ./ledger books.db add 2026-12-01 "Groceries" expenses:food=45.20 assets:bank
    ./ledger books.db import journal.csv     # date,memo,"account=amount;account..."
    ./ledger books.db balance
    ./ledger books.db report 2026-03 expenses
    ./ledger books.db audit

Amounts are whole cents in `Int` (`money.pg`, with a contract on `format_amount` that
`pg test` turns into 100 generated cases). A transaction must balance; one posting may
omit its amount and receives the rest (`journal.pg`). An import is one SQLite
transaction: a bad line rolls everything back. CSV fields may be quoted, with doubled
quotes inside (`csv.pg`). SQLite is reached through the bindings `pg bindgen` writes
(`src/sqlite3.pg`) plus a two-function C shim for text (`native/`).

## Checks

- `./run_tests.sh [N]`: all of the below in one step (unit tests, import of N generated
  transactions, comparison with the Python model, audit).
- `pg test src/journal.pg --link -lsqlite3`: unit tests of amounts, dates, postings, CSV.
- `python3 tests/gen.py N PREFIX` writes a reproducible journal of N transactions (quoted
  memos, thousands separators, open postings) and the balances and March report
  computed in Python from the CSV alone. For N = 2,000 and N = 100,000 the program's
  `balance` and `report` output is byte-for-byte the same, and `audit` finds the
  postings summing to zero.

## Speed

Importing 100,000 transactions (about 230,000 postings) into a new database: 0.82 s,
against 1.20 s for the same import in Python with the `csv` and `sqlite3` modules
(`tests/ref_import.py`). Most of the time is SQLite's. `balance` over the result: 0.17 s.
