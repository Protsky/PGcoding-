#!/bin/sh
# Compares logstat (sequential and --par) with the Python reference on a generated log.
#   ./run_tests.sh [N]      (N lines, default 20000)
set -e
cd "$(dirname "$0")"
PG=${PG:-../../target/release/pg}
n=${1:-20000}
t=$(mktemp -d)
python3 tests/gen.py "$n" "$t/in.log"
python3 ref/logstat.py "$t/in.log" > "$t/ref.txt"
"$PG" build --release src/main.pg -o "$t/logstat"
"$t/logstat" "$t/in.log" > "$t/seq.txt"
"$t/logstat" "$t/in.log" --par > "$t/par.txt"
"$PG" test src/parse.pg > /dev/null
cmp "$t/ref.txt" "$t/seq.txt" && echo "sequential: ok"
cmp "$t/ref.txt" "$t/par.txt" && echo "--par: ok"
rm -rf "$t"
