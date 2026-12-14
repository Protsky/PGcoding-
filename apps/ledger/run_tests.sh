#!/bin/sh
# Imports a generated journal and compares balance and report with the Python model;
# audit must find no unbalanced transaction. Needs SQLite (libsqlite3-dev).
#   ./run_tests.sh [N]      (N transactions, default 2000)
set -e
cd "$(dirname "$0")"
PG=${PG:-../../target/release/pg}
n=${1:-2000}
t=$(mktemp -d)
python3 tests/gen.py "$n" "$t/j"
"$PG" build --release src/main.pg -o "$t/ledger" --link -lsqlite3
"$PG" test src/money.pg --link -lsqlite3 > /dev/null
"$PG" test src/journal.pg --link -lsqlite3 > /dev/null
"$PG" test src/csv.pg --link -lsqlite3 > /dev/null
"$t/ledger" "$t/db" init
"$t/ledger" "$t/db" import "$t/j.csv" > /dev/null
"$t/ledger" "$t/db" balance > "$t/balance"
"$t/ledger" "$t/db" report 2026-03 expenses > "$t/report"
"$t/ledger" "$t/db" audit > /dev/null
cmp "$t/j.balance" "$t/balance" && echo "balance: ok"
cmp "$t/j.report" "$t/report" && echo "report: ok"
echo "audit: ok"
rm -rf "$t"
