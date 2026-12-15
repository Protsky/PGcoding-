#!/bin/sh
# colq integration tests: builds colq, runs the unit tests, then drives the binary end
# to end: CSV edge cases, every query feature with known answers, error paths
# (malformed CSV, malformed queries, damaged colq files), the external sort against the
# in-memory sort, the differential test against SQLite, and a stress run.
#
#   ./run_tests.sh [STRESS_ROWS]     (default 200000)
#   SANITIZE=1 ./run_tests.sh ...    the same with AddressSanitizer + UBSan: any report
#                                    makes colq exit 99/98, which every check treats as
#                                    a failure
set -e
cd "$(dirname "$0")"
PG=${PG:-../../target/release/pg}
ROWS=${1:-200000}
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT INT TERM
fails=0

ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fails=$((fails + 1)); }

# expect NAME EXPECTED_OUTPUT COMMAND... : stdout must equal EXPECTED_OUTPUT, exit 0
expect() {
    name=$1; want=$2; shift 2
    if got=$("$@" 2>"$t/err"); then
        if [ "$got" = "$want" ]; then ok "$name"; else
            bad "$name"; printf '  want: %s\n  got:  %s\n' "$want" "$got"; fi
    else
        bad "$name (exit $?)"; cat "$t/err"
    fi
}

# fails NAME SUBSTRING COMMAND... : must exit 1 with SUBSTRING in stderr
fails() {
    name=$1; want=$2; shift 2
    set +e
    "$@" >"$t/out" 2>"$t/err"
    code=$?
    set -e
    if [ "$code" -eq 1 ] && grep -qF -- "$want" "$t/err"; then ok "$name"; else
        bad "$name (exit $code)"; printf '  want stderr containing: %s\n  got: ' "$want"; cat "$t/err"; fi
}

echo "== build"
"$PG" check src/main.pg
for f in src/*.pg; do "$PG" fmt --check "$f"; done
if [ -n "$SANITIZE" ]; then
    "$PG" build --sanitize src/main.pg -o "$t/colq"
    ASAN_OPTIONS=exitcode=99:detect_leaks=1
    UBSAN_OPTIONS=halt_on_error=1:exitcode=98:print_stacktrace=1
    export ASAN_OPTIONS UBSAN_OPTIONS
else
    "$PG" build --release src/main.pg -o "$t/colq"
fi
C="$t/colq"

echo "== unit tests"
"$PG" test src/main.pg > "$t/unit.txt" || { cat "$t/unit.txt"; exit 1; }
tail -1 "$t/unit.txt"

echo "== CSV edge cases"
printf 'id,name,note,price,ok\r\n1,"Smith, J","said ""hi""",1.5,true\r\n2,,"two\nlines",,false\r\n\r\n3,"",plain,-2e3,TRUE\r\n4,é,"",7,\r\n' > "$t/e.csv"
expect "ingest reports types" "ingested 4 rows, 5 columns [id:Int, name:Str, note:Str, price:Float, ok:Bool] in 2 blocks" \
    sh -c "'$C' ingest '$t/e.csv' '$t/e.colq' --block-rows 3 --chunk-bytes 16 | head -1"
expect "quoted fields, embedded newline, CRLF, NULL vs empty string" "$(printf 'id,name,note,price,ok\n1,"Smith, J","said ""hi""",1.5,true\n2,NULL,"two\nlines",NULL,false\n3,"",plain,-2000.0,true\n4,é,"",7.0,NULL')" \
    "$C" query "$t/e.colq" "select * from t" --null NULL
expect "nulls are not empty strings" "1,2" "$C" query "$t/e.colq" "select count(*) - count(name), count(*) - count(nullif(name, '')) from t where id > 1" --no-header
printf '\357\273\277id, id ,\n1,2,3\n' > "$t/bom.csv"
expect "BOM, duplicate and empty header names" "ingested 1 rows, 3 columns [id:Int, id_2:Int, col3:Int] in 1 blocks" \
    sh -c "'$C' ingest '$t/bom.csv' '$t/bom.colq' | head -1"
printf 'x\n' > "$t/h.csv"
expect "header only" "ingested 0 rows, 1 columns [x:Str] in 0 blocks" sh -c "'$C' ingest '$t/h.csv' '$t/h.colq' | head -1"
expect "query on an empty table" "0,NULL" "$C" query "$t/h.colq" "select count(*), max(x) from t" --no-header --null NULL
printf '' > "$t/empty.csv"
fails "empty CSV" "the file is empty" "$C" ingest "$t/empty.csv" "$t/x.colq"
printf 'a,b\n1,2\n3\n' > "$t/rag.csv"
fails "ragged row" "line 3: expected 2 fields, found 1" "$C" ingest "$t/rag.csv" "$t/x.colq"
printf 'a,b\n1,"open\n2,3\n' > "$t/unterm.csv"
fails "unterminated quote" "line 2: unterminated quoted field" "$C" ingest "$t/unterm.csv" "$t/x.colq"
printf 'a\n\377\376\n' > "$t/bin.csv"
fails "invalid UTF-8" "invalid UTF-8" "$C" ingest "$t/bin.csv" "$t/x.colq"
fails "missing CSV" "nosuch.csv" "$C" ingest "$t/nosuch.csv" "$t/x.colq"
fails "bad option" "--block-rows must be a positive integer" "$C" ingest "$t/e.csv" "$t/x.colq" --block-rows 0

echo "== queries with known answers"
printf 'id,city,price,qty,active\n1,Rome,1.5,10,true\n2,Milan,0.25,,false\n3,Rome,3.0,5,true\n4,,2.75,7,true\n5,Turin,,3,false\n6,Milan,4.5,12,true\n' > "$t/s.csv"
"$C" ingest "$t/s.csv" "$t/s.colq" --block-rows 2 -q
cat > "$t/o.csv" <<'CSV'
city,country,pop
Rome,IT,2800
Milan,IT,1400
Paris,FR,2100
Rome,VA,1
CSV
"$C" ingest "$t/o.csv" "$t/o.colq" -q
Q() { "$C" query "$t/s.colq" "$@" --no-header; }
expect "projection and arithmetic" "$(printf '1,15.0\n3,15.0\n4,19.25\n6,54.0')" Q "select id, price * qty from t where price * qty > 14 order by id"
expect "group by with every aggregate" "$(printf 'NULL,1,7,2.75,2.75,2.75,1\nMilan,2,12,0.25,4.5,2.375,2\nRome,2,15,1.5,3.0,2.25,1\nTurin,1,3,NULL,NULL,NULL,0')" \
    Q "select city, count(*), sum(qty), min(price), max(price), avg(price), count(distinct price > 1) from t group by city order by city nulls first" --null NULL
expect "having and order by aggregate desc" "$(printf 'Milan,2\nRome,2')" Q "select city, count(*) c from t group by city having count(*) > 1 order by c desc, city"
expect "order by hidden expression, nulls last, limit/offset" "$(printf '6\n3\n4')" Q "select id from t order by price desc nulls last limit 3"
expect "offset" "$(printf '4\n5')" Q "select id from t order by id limit 2 offset 3"
expect "string functions" "$(printf 'ROME!,om,4,1\nMILAN!,il,5,0')" Q "select upper(city) || '!', substr(city, 2, 2), length(city), instr(city, 'R') from t where id in (1, 2)"
expect "between, like, not, is null" "$(printf '2\n4\n6')" Q "select id from t where (price between 0 and 2.9 and not city like 'r%') or city is null or id = 6 order by id"
expect "case and coalesce" "$(printf 'cheap,10\ncheap,0\ndear,5')" Q "select case when price < 2 then 'cheap' else 'dear' end, coalesce(qty, 0) from t where id <= 3 order by id"
expect "distinct" "$(printf 'false\ntrue')" Q "select distinct active from t order by 1"
expect "global aggregate over no rows" "0,NULL,0.0" Q "select count(*), sum(qty), total(qty) from t where id > 100" --null NULL
expect "hash join" "$(printf '1,IT,2800\n1,VA,1\n2,IT,1400\n3,IT,2800\n3,VA,1')" \
    Q "select t.id, o.country, o.pop from t join '$t/o.colq' o on t.city = o.city where t.id <= 3 order by t.id, o.country"
expect "join with group by" "$(printf 'IT,4\nVA,2')" Q "select country, count(*) from t join '$t/o.colq' o on t.city = o.city group by country order by 1"
expect "self join" "$(printf '1,3\n3,1')" Q "select a.id, b.id from t a join t b on a.city = b.city where a.city = 'Rome' and a.id != b.id order by 1"
expect "table format" "$(printf 'city  | n\n------+--\nMilan | 2\nRome  | 2\n(2 rows)')" \
    "$C" query "$t/s.colq" "select city, count(*) n from t where city like 'm%' or city = 'Rome' group by city order by 1" --format table
expect "tsv format" "$(printf 'id\tcity\n1\tRome')" "$C" query "$t/s.colq" "select id, city from t limit 1" --format tsv
expect "block skipping is reported" "blocks: 3 read or skipped, 2 skipped by min/max; rows scanned: 2" \
    sh -c "'$C' query '$t/s.colq' 'select id from t where id >= 5' --stats 2>&1 >/dev/null | head -1"
expect "explain shows the plan" "  skip blocks by min/max: (id >= 5)" sh -c "'$C' explain '$t/s.colq' 'select id from t where id >= 5' | sed -n 2p"
expect "info" "  city: Str, 1 nulls, 40 bytes, encodings str-plain/str-dict" sh -c "'$C' info '$t/s.colq' | sed -n 3p"
printf 'g,v\na,9223372036854775807\na,9223372036854775807\nb,9223372036854775807\nb,-9223372036854775807\nb,5\n' > "$t/big.csv"
"$C" ingest "$t/big.csv" "$t/big.colq" -q
expect "exact integer sum through overflow" "5,1.6666666666666667" "$C" query "$t/big.colq" "select sum(v), avg(v) from t where g = 'b'" --no-header
fails "integer sum overflow is reported with the exact value" "the exact sum is 18446744073709551619" "$C" query "$t/big.colq" "select sum(v) from t"
fails "arithmetic overflow" "integer overflow" "$C" query "$t/big.colq" "select v + v from t"

echo "== malformed queries"
fails "unknown column" "unknown column \`prise\` (did you mean \`price\`?)" Q "select prise from t"
fails "syntax error position" "column 23: expected an expression, found the end of the query" Q "select id from t where"
fails "type error" "cannot compare Str with Int" Q "select id from t where city = 3"
fails "aggregate in where" "aggregate function \`sum\` is not allowed in WHERE" Q "select id from t where sum(qty) > 1"
fails "ungrouped column" "column \`city\` must appear in GROUP BY" Q "select city, count(*) from t"
fails "unknown function" "unknown function \`median\`" Q "select median(price) from t"
fails "bad join" "needs an equality" Q "select * from t join '$t/o.colq' o on t.id < o.pop"
fails "subquery" "subqueries are not supported" Q "select * from t where id in (select 1)"
fails "trailing garbage" "expected the end of the query" Q "select id from t limit 1 2"
fails "unterminated string" "unterminated string" Q "select 'abc from t"
fails "bad format option" "--format must be csv, tsv or table" "$C" query "$t/s.colq" "select 1 from t" --format xml
fails "unknown command" "unknown command" "$C" frobnicate

echo "== damaged files"
fails "not a colq file" "bad magic" "$C" query "$t/s.csv" "select * from t"
fails "missing file" "No such file" "$C" query "$t/nope.colq" "select * from t"
python3 tests/corrupt.py "$C" "$t/s.colq" "$t" && ok "every damaged byte and truncation is detected" || bad "corruption test"

echo "== external sort agrees with the in-memory sort"
python3 tests/gen_data.py 30000 "$t/m.csv" 3
"$C" ingest "$t/m.csv" "$t/m.colq" --block-rows 4096 -q
"$C" query "$t/m.colq" "select id, category, score, note from t order by category desc, score, id" > "$t/mem.txt"
"$C" query "$t/m.colq" "select id, category, score, note from t order by category desc, score, id" --mem-budget 64K --stats > "$t/ext.txt" 2> "$t/ext.err"
if cmp -s "$t/mem.txt" "$t/ext.txt" && grep -q "sort: external" "$t/ext.err"; then ok "external sort (64K budget, $(grep -o '[0-9]* runs' "$t/ext.err"))"; else bad "external sort"; fi
"$C" ingest "$t/m.csv" "$t/m2.colq" --block-rows 256 -q
"$C" query "$t/m2.colq" "select id from t order by note nulls last, id" --mem-budget 4K --stats > "$t/ext2.txt" 2> "$t/ext2.err"
"$C" query "$t/m2.colq" "select id from t order by note nulls last, id" > "$t/mem2.txt"
if cmp -s "$t/mem2.txt" "$t/ext2.txt" && grep -q "extra merge passes" "$t/ext2.err" && ! grep -q " 0 extra merge passes" "$t/ext2.err"; then ok "multi-pass merge (4K budget)"; else bad "multi-pass merge"; cat "$t/ext2.err"; fi

echo "== differential test against SQLite"
python3 tests/diff.py "$C" "$t" 6 80 11 && ok "differential" || bad "differential"

echo "== stress: $ROWS rows"
python3 tests/gen_data.py "$ROWS" "$t/big.csv" 5
"$C" ingest "$t/big.csv" "$t/big.colq"
"$C" verify "$t/big.colq"
python3 tests/stress_check.py "$C" "$t/big.csv" "$t/big.colq" && ok "stress results match SQLite" || bad "stress"

if [ "$fails" -ne 0 ]; then
    echo "$fails test(s) failed"
    exit 1
fi
echo "all tests passed"
