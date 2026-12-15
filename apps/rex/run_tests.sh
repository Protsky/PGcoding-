#!/bin/bash
# rex's checks: unit tests, formatting, random patterns against Python's `re`, the DFA
# against the Pike VM, linear time on patterns that make backtracking explode, and the
# command line against GNU grep.
#
#   ./run_tests.sh [SCALE]      SCALE multiplies the random case counts (default 1)
#   SANITIZE=1 ./run_tests.sh   the same under AddressSanitizer + UBSan
set -u
cd "$(dirname "$0")"
PG=${PG:-../../target/release/pg}
SCALE=${1:-1}
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }

MODE=--release
[ "${SANITIZE:-0}" = 1 ] && MODE=--sanitize
$PG build $MODE src/main.pg -o "$T/rex" || { echo "build failed"; exit 1; }
R="$T/rex"

for f in src/*.pg; do $PG fmt --check "$f" > /dev/null || bad "fmt $f"; done
$PG check src/main.pg > /dev/null && ok "check" || bad "check"
$PG test src/main.pg > "$T/unit.txt" 2>&1 && ok "unit tests ($(grep -c ' ok$' "$T/unit.txt"))" || { cat "$T/unit.txt"; bad "unit tests"; }

# random patterns, flags, texts and replacements: the same matches, groups and sub
# results as Python (`cases` also checks the DFA against the Pike VM on each)
for seed in $(seq 1 $((3 * SCALE))); do
  for len in 16 200; do
    python3 ref/oracle.py gen "$seed" 2000 "$len" > "$T/c.jsonl"
    python3 -W ignore ref/oracle.py eval "$T/c.jsonl" > "$T/want.txt"
    "$R" cases "$T/c.jsonl" > "$T/got.txt" || bad "cases exit status"
    if python3 ref/compare.py "$T/c.jsonl" "$T/want.txt" "$T/got.txt" > "$T/cmp.txt"; then
      ok "vs Python re, seed $seed, texts up to $len ($(tail -1 "$T/cmp.txt"))"
    else
      bad "vs Python re, seed $seed, texts up to $len"; head -20 "$T/cmp.txt"
    fi
  done
done

# linear time where a backtracking engine takes exponential time
a=$(python3 -c "print('a' * 30000)")
for p in '(a*)*b' '(a|aa)+$' '(a|a?)+b' '(?:a+a+)+b' '^(\w+\s?)*$x'; do
  s=$(date +%s%N)
  "$R" find "$p" "$a" > /dev/null
  ms=$(( ($(date +%s%N) - s) / 1000000 ))
  [ "$ms" -lt 5000 ] && ok "linear time: $p on 30000 a's (${ms} ms)" || bad "slow: $p took ${ms} ms"
done

# ---- the command line ----
printf 'alpha beta\nGamma delta\nerror: disk 93%% full\nbeta again\n\nlast line é\n' > "$T/a.txt"
printf 'nothing here\nanother error\n' > "$T/b.txt"
for args in "beta" "-i gamma" "-v beta" "-c e" "-n error" "-o [a-z]+a\b" "-ci BETA" "\bdisk\s\d+%" "é$" "^$" "-v ." "-n -o \w+r\b"; do
  set -- $args
  want=$(LC_ALL=C.UTF-8 grep -P "$@" "$T/a.txt"); ws=$?
  got=$("$R" grep "$@" "$T/a.txt"); gs=$?
  [ "$want" = "$got" ] && [ "$ws" = "$gs" ] && ok "grep $args" || { bad "grep $args"; echo "want ($ws): $want"; echo "got ($gs): $got"; }
done
want=$(grep -P -n error "$T/a.txt" "$T/b.txt"); got=$("$R" grep -n error "$T/a.txt" "$T/b.txt")
[ "$want" = "$got" ] && ok "grep over two files" || { bad "grep over two files"; echo "$want"; echo "$got"; }
"$R" grep zzz "$T/a.txt" > /dev/null; [ $? = 1 ] && ok "exit 1 when nothing is selected" || bad "exit status without a match"
"$R" grep 'a(' "$T/a.txt" > /dev/null 2>&1; [ $? = 2 ] && ok "exit 2 on a bad pattern" || bad "exit status on a bad pattern"
out=$("$R" grep -c a "$T/missing.txt" "$T/b.txt" 2> /dev/null); [ $? = 2 ] && [ "$out" = "$T/b.txt:1" ] && ok "a missing file: reported, the others searched, exit 2" || bad "a missing file: $out"
[ "$("$R" find '(\w)(\d)?' 'a1 b')" = $'0-2 "a1" 0-1 1-2\n3-4 "b" 3-4 -' ] && ok "find" || bad "find: $("$R" find '(\w)(\d)?' 'a1 b')"
want=$(python3 -c "import re,sys; sys.stdout.write(re.sub(r'(\w+) (\w+)', r'\2 \1', open('$T/a.txt').read(), flags=re.ASCII))")
[ "$want" = "$("$R" sub '(\w+) (\w+)' '\2 \1' "$T/a.txt")" ] && ok "sub" || bad "sub"

# a large file: the same counts as GNU grep
python3 - "$T/big.log" "$SCALE" <<'PY'
import random, sys
r = random.Random(5)
words = "alpha beta gamma delta error warning info debug user admin request response timeout".split()
with open(sys.argv[1], "w") as f:
    for i in range(50000 * int(sys.argv[2])):
        ip = ".".join(str(r.randint(0, 255)) for _ in range(4))
        msg = " ".join(r.choice(words) for _ in range(r.randint(3, 9)))
        mail = f" contact {r.choice(words)}{r.randint(1, 99)}@example.com" if r.random() < 0.05 else ""
        f.write(f"2026-12-{r.randint(1, 28):02d} {r.choice(['INFO', 'WARN', 'ERROR'])} {ip} {msg}{mail}\n")
PY
for p in 'ERROR' '[0-9]+\.[0-9]+\.[0-9]+\.25[0-5]' '(admin|user) (request|response)' '[a-z]+[0-9]+@example\.com' '^2026-12-0[1-3] (WARN|ERROR)' '\bdelta\b.*\btimeout$'; do
  [ "$("$R" grep -c "$p" "$T/big.log")" = "$(LC_ALL=C grep -E -c "$p" "$T/big.log")" ] && ok "count of $p" || bad "count of $p"
done

[ $fail = 0 ] && echo "all rex checks passed" || echo "SOME REX CHECKS FAILED"
exit $fail
