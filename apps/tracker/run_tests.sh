#!/bin/sh
# End-to-end tests of tracker. Needs SQLite (libsqlite3-dev) and python3 (to write
# databases in old or foreign formats, and binary-ish data).
#
#   ./run_tests.sh [N]          N comments per writer in the concurrency test (default 50);
#                               the interrupted import uses 20*N issues (at least 20000)
#   SANITIZE=1 ./run_tests.sh   build with AddressSanitizer + UBSan instead of --release
#   COVERAGE=1 ./run_tests.sh   build with --coverage and report the lines of src/ that the
#                               end-to-end checks ran (needs gcc and gcov)
#   SKIP_UNIT=1 ./run_tests.sh  skip the `pg test` runs
set -e
cd "$(dirname "$0")"
PG=${PG:-../../target/release/pg}
N=${1:-50}
case "$N" in '' | *[!0-9]*) echo "usage: $0 [N]" >&2; exit 2 ;; esac
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT INT TERM

pass=0
ok() { pass=$((pass + 1)); }
fail() { echo "FAIL: $*" >&2; exit 1; }

# expect STATUS PATTERN CMD...: CMD exits with STATUS and its stderr matches PATTERN
expect() {
    want=$1; pat=$2; shift 2
    set +e
    "$@" > "$t/out" 2> "$t/err"
    got=$?
    set -e
    if grep -q "Sanitizer\|runtime error:" "$t/err"; then fail "$*: $(cat "$t/err")"; fi
    [ "$got" = "$want" ] || fail "$* exited $got, expected $want: $(cat "$t/err")"
    grep -q -- "$pat" "$t/err" || fail "$*: stderr does not match '$pat': $(cat "$t/err")"
    ok
}
# has PATTERN FILE
has() { grep -q -- "$1" "$2" || fail "'$1' not found in $2: $(head -c 600 "$2")"; ok; }
same() { cmp -s "$1" "$2" || fail "$1 and $2 differ"; ok; }

echo "== static checks"
"$PG" check src/main.pg > /dev/null
for f in src/*.pg; do "$PG" fmt --check "$f" > /dev/null || fail "pg fmt --check $f"; done
ok

if [ -z "$SKIP_UNIT" ]; then
    echo "== unit tests"
    # main imports every module, so this runs all their test blocks; the others add
    # the property tests derived from each module's own contracts.
    for m in main store model bench; do
        "$PG" test "src/$m.pg" > "$t/unit" 2>&1 || { cat "$t/unit"; fail "pg test src/$m.pg"; }
        tail -1 "$t/unit"
    done
    ok
fi

echo "== build"
if [ -n "$SANITIZE" ]; then
    # a sanitizer report must never look like one of the expected exit statuses
    export ASAN_OPTIONS="exitcode=99:detect_leaks=1" UBSAN_OPTIONS="halt_on_error=1:exitcode=98:print_stacktrace=1"
    "$PG" build --sanitize src/main.pg -o "$t/tracker"
elif [ -n "$COVERAGE" ]; then
    CC=gcc "$PG" build --coverage src/main.pg -o "$t/tracker" 2> /dev/null
else
    "$PG" build --release src/main.pg -o "$t/tracker"
fi
T="$t/tracker"
export TRACKER_NOW=2026-12-15T10:00:00Z TRACKER_USER=tester
unset TRACKER_DB
db="$t/a.db"
tr() { "$T" --db "$db" "$@"; }

echo "== command line and missing database"
expect 2 "no command" "$T"
expect 2 "unknown command .bogus." "$T" --db "$db" bogus
expect 2 "unknown option --colour" "$T" --colour red list
expect 2 "needs a value" "$T" --db
expect 2 "invalid user name" "$T" --actor "Not Valid" list
expect 2 "invalid time" "$T" --now yesterday list
expect 1 "no database at" tr list
expect 1 "is a directory" "$T" --db "$t" list
"$T" help > "$t/help" && has "report status" "$t/help"

echo "== migrations"
tr migrate > "$t/m" && has "applied migration(s) 1, 2, 3, 4, 5" "$t/m"
tr migrate > "$t/m" && has "up to date" "$t/m"
tr migrate --status > "$t/m" && has "5  2026-12-15T10:00:00.000Z  indexes" "$t/m"
expect 2 "whole number" tr migrate --to x
expect 1 "between 0 and 5" tr migrate --to 9
expect 1 "not supported" tr migrate --to 2
# a database at version 3 with old-style rows (text priorities), upgraded in place
old="$t/old.db"
"$T" --db "$old" migrate --to 3 > /dev/null
expect 1 "version 3, this tracker needs 5" "$T" --db "$old" list
python3 - "$old" <<'EOF'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
db.executescript("""
INSERT INTO projects (id, key, name, created_at) VALUES (1, 'OLD', 'old', '2026-01-01T00:00:00.000Z');
INSERT INTO issues (id, project_id, title, status, priority, created_at, updated_at) VALUES
  (1, 1, 'was high', 'closed', 'high', '2026-01-01T00:00:00.000Z', '2026-01-09T00:00:00.000Z'),
  (2, 1, 'was urgent', 'in_progress', 'urgent', '2026-01-01T00:00:00.000Z', '2026-01-02T00:00:00.000Z');
INSERT INTO comments (issue_id, author, body, created_at) VALUES (2, 'ann', 'c', '2026-01-02T00:00:00.000Z');
INSERT INTO history (issue_id, at, actor, action, field, old_value, new_value) VALUES
  (1, '2026-01-01T00:00:00.000Z', 'ann', 'create', NULL, NULL, 'was high'),
  (1, '2026-01-03T00:00:00.000Z', 'ann', 'update', 'status', 'open', 'in_progress'),
  (1, '2026-01-05T00:00:00.000Z', 'ann', 'update', 'status', 'in_progress', 'closed'),
  (2, '2026-01-01T00:00:00.000Z', 'ann', 'create', NULL, NULL, 'was urgent'),
  (2, '2026-01-02T00:00:00.000Z', 'ann', 'update', 'status', 'open', 'in_progress'),
  (2, '2026-01-02T00:00:00.000Z', 'ann', 'comment', NULL, NULL, '1');
""")
db.commit()
EOF
"$T" --db "$old" migrate > "$t/m" && has "applied migration(s) 4, 5" "$t/m"
"$T" --db "$old" show 1 --json > "$t/s"
has '"priority":"high"' "$t/s"
has '"started_at":"2026-01-03T00:00:00.000Z","closed_at":"2026-01-05T00:00:00.000Z"' "$t/s"
"$T" --db "$old" show 2 --json > "$t/s"
has '"priority":"critical"' "$t/s"
has '"comments":\[{"id":1' "$t/s"
"$T" --db "$old" check > /dev/null
# a database from a newer tracker is refused, by every command and by migrate
python3 -c "import sqlite3,sys; d=sqlite3.connect(sys.argv[1]); d.execute(\"INSERT INTO schema_migrations VALUES (6, 'future', 'x')\"); d.commit()" "$old"
expect 1 "newer than this tracker" "$T" --db "$old" list
expect 1 "newer than this tracker" "$T" --db "$old" migrate
# a database of some other program
python3 -c "import sqlite3,sys; d=sqlite3.connect(sys.argv[1]); d.execute('CREATE TABLE other (x)'); d.commit()" "$t/other.db"
expect 1 "not created by tracker" "$T" --db "$t/other.db" migrate

echo "== issues, workflow, labels, comments"
tr project add WEB "Web site" > /dev/null
tr project add API "API" > /dev/null
expect 1 "already exists" tr project add WEB again
expect 1 "invalid project key" tr project add web x
expect 2 "expected KEY NAME" tr project add WEB
tr new -p WEB -t "Login fails" -a ann -l bug -l UI --priority high --due 2026-12-10 > "$t/o" && has "created #1" "$t/o"
tr new -p API -t "Slow search" -b "takes 10 s" -a bob -l perf > /dev/null
tr new -p WEB -t "Typo" > /dev/null
expect 2 "title is required" tr new -p WEB
expect 1 "title is empty" tr new -p WEB -t "   "
expect 1 "no project with key" tr new -p NOPE -t x
expect 1 "invalid date" tr new -p WEB -t x --due 2026-02-30
expect 1 "unknown priority" tr new -p WEB -t x --priority urgent
expect 1 "invalid label" tr new -p WEB -t x -l "has space"
expect 1 "invalid user name" tr new -p WEB -t x -a "Bob Smith"
expect 1 "control character U+0009" tr new -p WEB -t "$(printf 'tab\there')"
expect 1 "cannot move from open to closed" tr move 1 closed
expect 1 "unknown status" tr move 1 done
expect 2 "invalid issue id" tr move abc open
expect 1 "issue 99 not found" tr move 99 in_progress
tr move 1 in_progress > /dev/null
tr --now 2026-12-15T16:00:00Z move 1 closed > "$t/o" && has "in_progress -> closed" "$t/o"
expect 1 "already closed" tr move 1 closed
tr move 3 wontfix > /dev/null
tr label 2 --add backend --remove perf > "$t/o" && has "labels backend" "$t/o"
expect 1 "has no label" tr label 2 --remove nope
expect 2 "give --add or --remove" tr label 2
tr comment 2 "looking into it" --author bob > /dev/null
expect 1 "comment is empty" tr comment 2 "  "
tr edit 2 --priority critical --unassign --due 2026-12-01 > "$t/o" && has "3 field(s) changed" "$t/o"
tr edit 2 --priority critical > "$t/o" && has "0 field(s) changed" "$t/o"
expect 2 "nothing to change" tr edit 2
expect 2 "not both" tr edit 2 --due 2027-01-01 --no-due
tr history 2 > "$t/h"
has "priority: normal -> critical" "$t/h"
has "assignee: bob -> -" "$t/h"
has "labels: perf -> backend" "$t/h"
tr show 2 > "$t/o" && has "comment 1 by bob" "$t/o"
tr delete 3 > /dev/null
expect 1 "issue 3 not found" tr show 3
tr history 3 > "$t/h" && has "delete Typo" "$t/h"
expect 1 "no history" tr history 42

echo "== hostile strings (bound parameters, never spliced)"
i=0
python3 - > "$t/hostile" <<'EOF'
for s in ["'; DROP TABLE issues; --", "Robert'); DELETE FROM history; --",
          "\" OR 1=1 --", "%_%\\", "back\\slash and `tick` and $(echo no)",
          "Ünïcödé 中文 العربية עברית 🐛🚀", "​﻿‮ reversed", "\U0010ffff max",
          "x" * 200]:
    print(s)
EOF
while IFS= read -r line; do
    i=$((i + 1))
    tr new -p WEB -t "$line" -b "$line
second line" > /dev/null
    tr comment 1 "$line" > /dev/null
done < "$t/hostile"
tr list --json --limit 1000 > "$t/l"
python3 - "$t/l" "$t/hostile" <<'EOF'
import json, sys
got = json.load(open(sys.argv[1]))
want = open(sys.argv[2], encoding="utf-8").read().split("\n")[:-1]
titles = [i["title"] for i in got["issues"]]
for w in want:
    assert w in titles, w
    assert any(i["body"] == w + "\nsecond line" for i in got["issues"]), w
EOF
ok
tr list --text "'; DROP TABLE issues; --" --json > "$t/l" && has '"total":1' "$t/l"
tr list --text "%" --json > "$t/l" && has '"total":1' "$t/l"
tr list --text "🐛" --json > "$t/l" && has '"total":1' "$t/l"
expect 1 "unknown sort key" tr list --sort "title; DROP TABLE issues"
expect 1 "invalid label" tr list --label "x' OR '1'='1"
tr check > /dev/null
tr --actor "x.y-z_1" comment 1 "ok" > /dev/null

echo "== search, sort, pagination"
tr list --status open --status in_progress --json > "$t/l" && has '"total":10' "$t/l"
tr list --status open,in_progress --assignee none --json > "$t/l" && has '"total":10' "$t/l"
tr list --label backend --json > "$t/l" && has '"total":1' "$t/l"
tr list --label bug --label ui --json > "$t/l" && has '"total":1' "$t/l"
tr list --project API --json > "$t/l" && has '"total":1' "$t/l"
tr list --min-priority high --json > "$t/l" && has '"total":2' "$t/l"
tr list --due-to 2026-12-05 --json > "$t/l" && has '"total":1' "$t/l"
tr list --created-from 2026-12-15 --created-to 2026-12-15 --json > "$t/l" && has '"total":11' "$t/l"
tr list --created-from 2026-12-16 --json > "$t/l" && has '"total":0' "$t/l"
tr list --limit 4 --offset 8 --json > "$t/l" && has '"total":11' "$t/l" && has '"offset":8' "$t/l"
tr list --sort priority --desc --limit 1 > "$t/l" && has "#2  open         critical" "$t/l"
tr list --limit 3 > "$t/l" && has "3 of 11 issue(s), 1-3" "$t/l"
expect 1 "between 1 and 1000" tr list --limit 0
expect 1 "must not be negative" tr list --offset -1
expect 1 "search text is empty" tr list --text ""
expect 2 "unknown option" tr list --colour red

echo "== reports"
tr report status --json > "$t/r" && has '"open":10,"in_progress":0,"closed":1,"wontfix":0,"total":11' "$t/r"
tr report assignee > "$t/r" && has "ann" "$t/r"
tr report overdue --as-of 2026-12-15 --json > "$t/r" && has '"id":2' "$t/r" && has '"days_overdue":14' "$t/r"
tr report cycle --json > "$t/r" && has '"lead":{"count":1,"mean_h":6.0' "$t/r"
expect 2 "unknown report" tr report weekly
expect 1 "invalid date" tr report overdue --as-of 15/12/2026

echo "== export and import round trips"
tr export > "$t/e1.json"
tr export --format csv > "$t/e1.csv"
"$T" --db "$t/b.db" migrate > /dev/null
"$T" --db "$t/b.db" import "$t/e1.json" > "$t/o" && has "imported 11 issue(s)" "$t/o"
"$T" --db "$t/b.db" export > "$t/e2.json"
same "$t/e1.json" "$t/e2.json"
"$T" --db "$t/c.db" migrate > /dev/null
"$T" --db "$t/c.db" import "$t/e1.csv" > /dev/null
"$T" --db "$t/c.db" export --format csv --out "$t/e2.csv" 2> /dev/null
same "$t/e1.csv" "$t/e2.csv"
"$T" --db "$t/c.db" check > /dev/null
# importing twice conflicts and changes nothing
expect 1 "already exists" "$T" --db "$t/b.db" import "$t/e1.json"
"$T" --db "$t/b.db" export > "$t/e3.json"
same "$t/e1.json" "$t/e3.json"
# malformed input
printf '{"format": "tracker-export", "version": 1, "projects": [' > "$t/bad1.json"
expect 1 "not valid JSON" "$T" --db "$t/b.db" import "$t/bad1.json"
printf '[1, 2]' > "$t/bad2.json"
expect 1 "not a tracker export" "$T" --db "$t/b.db" import "$t/bad2.json"
sed 's/"title":"Login fails"/"title":"a\\u0000b"/' "$t/e1.json" > "$t/bad3.json"
expect 1 "U+0000" "$T" --db "$t/b.db" import "$t/bad3.json"
printf 'project,title\nWEB,ok\nWEB,"unterminated\n' > "$t/bad1.csv"
expect 1 "unterminated" "$T" --db "$t/b.db" import "$t/bad1.csv"
printf 'project,title,colour\nWEB,x,red\n' > "$t/bad2.csv"
expect 1 "unknown column .colour." "$T" --db "$t/b.db" import "$t/bad2.csv"
printf 'project,title\nWEB,fine\nWEB,bad \377 byte\n' > "$t/bad3.csv"
expect 1 "not valid UTF-8" "$T" --db "$t/b.db" import "$t/bad3.csv"
printf 'project,title,status\nWEB,first\nWEB,second,done\n' > "$t/bad4.csv"
expect 1 "line 2: 2 fields" "$T" --db "$t/b.db" import "$t/bad4.csv"
expect 1 "No such file\|cannot\|not found" "$T" --db "$t/b.db" import "$t/missing.json"
expect 2 "unknown format" "$T" --db "$t/b.db" export --format xml
"$T" --db "$t/b.db" export > "$t/e4.json"
same "$t/e1.json" "$t/e4.json"

echo "== bulk operations: all or nothing"
cat > "$t/bulk_bad.json" <<'EOF'
[{"op": "create", "project": "WEB", "title": "from bulk", "labels": ["bulk"]},
 {"op": "comment", "id": 1, "author": "bob", "body": "bulk comment"},
 {"op": "label", "id": 2, "add": ["triage"]},
 {"op": "update", "id": 2, "title": "renamed by bulk", "assignee": "carol"},
 {"op": "delete", "id": 4},
 {"op": "status", "id": 2, "to": "closed"}]
EOF
tr export > "$t/before.json"
expect 1 "item 6 (status): issue 2 cannot move from open to closed" tr bulk "$t/bulk_bad.json"
tr export > "$t/after.json"
same "$t/before.json" "$t/after.json"
sed 's/"to": "closed"/"to": "in_progress"/' "$t/bulk_bad.json" > "$t/bulk_ok.json"
tr bulk "$t/bulk_ok.json" > "$t/o" && has "applied 6 operation(s)" "$t/o"
tr show 2 --json > "$t/s" && has '"title":"renamed by bulk"' "$t/s" && has '"status":"in_progress"' "$t/s"
expect 1 "item 1: unknown key .colour." tr bulk /dev/stdin <<'EOF'
[{"op": "delete", "id": 1, "colour": 3}]
EOF
expect 1 "JSON array" tr bulk /dev/stdin <<'EOF'
{"op": "delete"}
EOF
tr check > /dev/null

echo "== damaged and foreign database files"
head -c 8192 /dev/urandom > "$t/junk.db"
expect 1 "corrupt or is not a tracker database" "$T" --db "$t/junk.db" list
expect 1 "corrupt or is not a tracker database" "$T" --db "$t/junk.db" check
: > "$t/empty.db"
expect 1 "version 0" "$T" --db "$t/empty.db" list
"$T" --db "$t/big.db" bench --issues 3000 --reps 1 > /dev/null
cp "$t/big.db" "$t/trunc.db"
python3 -c "import os,sys; p=sys.argv[1]; f=open(p,'r+b'); f.truncate(os.path.getsize(p)//2)" "$t/trunc.db"
expect 1 "corrupt" "$T" --db "$t/trunc.db" report status
cp "$t/big.db" "$t/mid.db"
python3 -c "import os,sys; p=sys.argv[1]; f=open(p,'r+b'); f.seek(os.path.getsize(p)//2); f.write(b'\xff'*8192)" "$t/mid.db"
set +e
"$T" --db "$t/mid.db" check > "$t/o" 2> "$t/err"; st=$?
set -e
[ "$st" = 1 ] || fail "check of a damaged file exited $st"
grep -q "FAIL  SQLite integrity_check\|corrupt" "$t/o" "$t/err" || fail "damage not reported"
ok

echo "== concurrency: 4 processes and 4 threads x $N comments each"
tr new -p WEB -t "contended" > "$t/o"
cid=$(sed 's/created #//' "$t/o")
pids=""
for w in p1 p2 p3 p4; do
    tr stress comments "$cid" --count "$N" --worker "$w" > "$t/$w.out" 2>&1 &
    pids="$pids $!"
done
tr stress comments "$cid" --count "$N" --threads 4 --worker th > "$t/th.out" 2>&1 &
pids="$pids $!"
for p in $pids; do wait "$p" || { cat "$t"/*.out; fail "a writer failed"; }; done
tr stress verify "$cid" > "$t/o"
has "$((8 * N)) comments, sequence 1..$((8 * N)) complete" "$t/o"
tr check > /dev/null

echo "== interrupted import (kill -9 while writing)"
K=$((20 * N)); [ "$K" -lt 20000 ] && K=20000
"$T" --db "$t/src.db" bench --issues "$K" --reps 1 > /dev/null
"$T" --db "$t/src.db" export --out "$t/big.json" 2> /dev/null
"$T" --db "$t/kill.db" migrate > /dev/null
"$T" --db "$t/kill.db" project add WEB "pre-existing" > /dev/null
"$T" --db "$t/kill.db" export > "$t/k_before.json"
"$T" --db "$t/kill.db" import "$t/big.json" > "$t/k.out" 2>&1 &
kp=$!
# wait until the import's transaction has written to the log, then kill it
n=0
while :; do
    s=$(stat -c %s "$t/kill.db-wal" 2> /dev/null || echo 0)
    [ "$s" -gt 600000 ] && break
    kill -0 "$kp" 2> /dev/null || break
    n=$((n + 1)); [ "$n" -gt 3000 ] && break
    sleep 0.01
done
kill -9 "$kp" 2> /dev/null || true
wait "$kp" 2> /dev/null || true
grep -q imported "$t/k.out" && fail "the import finished before it could be interrupted (use a larger N)"
"$T" --db "$t/kill.db" check > /dev/null
"$T" --db "$t/kill.db" export > "$t/k_after.json"
same "$t/k_before.json" "$t/k_after.json"
# the same import, uninterrupted, then succeeds
"$T" --db "$t/kill2.db" migrate > /dev/null
"$T" --db "$t/kill2.db" import "$t/big.json" > "$t/o" && has "imported $K issue(s)" "$t/o"
"$T" --db "$t/kill2.db" export > "$t/big2.json"
same "$t/big.json" "$t/big2.json"

echo "all $pass checks passed"
if [ -n "$COVERAGE" ]; then
    PG_COVERAGE_OUT="$t/e2e.lcov" "$PG" coverage "$t/tracker.coverage"
fi
