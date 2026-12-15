#!/bin/sh
# Builds kite, runs the unit tests of every module, runs every program in tests/ on both
# engines (the reference interpreter and the VM) against its expected output, checks that
# `kite fmt` keeps each program's meaning, and runs the differential fuzzer.
#
#   ./run_tests.sh [N]            N random programs for the fuzzer (default 3000)
#   SANITIZE=1 ./run_tests.sh     build with AddressSanitizer + UBSan instead of --release
#   UPDATE=1 ./run_tests.sh       rewrite tests/*.out from the interpreter (then review them)
set -e
cd "$(dirname "$0")"
PG=${PG:-../../target/release/pg}
N=${1:-3000}
case $N in
    '' | *[!0-9]*) echo "usage: $0 [N]" >&2; exit 2 ;;
esac

WORK=$(mktemp -d "${TMPDIR:-/tmp}/kite-tests.XXXXXX")
trap 'rm -rf "$WORK"' EXIT INT TERM

echo "== pg check and pg fmt --check"
"$PG" check src/main.pg > /dev/null
for f in src/*.pg; do "$PG" fmt --check "$f"; done

echo "== unit tests"
out=$("$PG" test src/main.pg 2>&1) || { echo "$out"; echo "unit tests failed" >&2; exit 1; }
echo "src/main.pg: $(echo "$out" | tail -n 1)"

echo "== build"
if [ -n "$SANITIZE" ]; then
    export ASAN_OPTIONS="exitcode=99:detect_leaks=1" UBSAN_OPTIONS="halt_on_error=1:exitcode=98:print_stacktrace=1"
    "$PG" build --sanitize src/main.pg -o "$WORK/kite"
else
    "$PG" build --release src/main.pg -o "$WORK/kite"
fi
KITE=$WORK/kite

# the output of one engine on one program: stdout, then stderr, then the exit status
result() {
    set +e
    "$KITE" "$1" "$2" > "$WORK/stdout" 2> "$WORK/stderr"
    code=$?
    set -e
    cat "$WORK/stdout" "$WORK/stderr"
    echo "[exit $code]"
}

echo "== programs"
fails=0
count=0
for t in tests/*.kt; do
    count=$((count + 1))
    want=${t%.kt}.out
    if [ -n "$UPDATE" ]; then
        result interp "$t" > "$want"
    fi
    for engine in interp run; do
        result $engine "$t" > "$WORK/got"
        if ! cmp -s "$WORK/got" "$want"; then
            echo "FAIL $t ($engine)"
            diff "$want" "$WORK/got" | head -n 20
            fails=$((fails + 1))
        fi
    done
    # the formatted program means the same: same output, errors at the same lines
    if "$KITE" check "$t" > /dev/null 2>&1; then
        "$KITE" fmt "$t" > "$WORK/fmt.kt"
        "$KITE" fmt "$WORK/fmt.kt" > "$WORK/fmt2.kt"
        cmp -s "$WORK/fmt.kt" "$WORK/fmt2.kt" || { echo "FAIL $t (fmt is not stable)"; fails=$((fails + 1)); }
        result run "$WORK/fmt.kt" | grep -v "runtime error" > "$WORK/a"
        result run "$t" | grep -v "runtime error" > "$WORK/b"
        cmp -s "$WORK/a" "$WORK/b" || { echo "FAIL $t (the formatted program prints something else)"; fails=$((fails + 1)); }
    fi
done
echo "$count programs, 2 engines each: $fails failures"

echo "== command line"
set +e
"$KITE" > /dev/null 2>&1; [ $? -eq 3 ] || { echo "FAIL: no arguments should exit 3"; fails=$((fails + 1)); }
"$KITE" run "$WORK/missing.kt" > /dev/null 2>&1; [ $? -eq 1 ] || { echo "FAIL: a missing file should exit 1"; fails=$((fails + 1)); }
"$KITE" gen 7 > "$WORK/g.kt"; "$KITE" check "$WORK/g.kt" > /dev/null || { echo "FAIL: a generated program does not check"; fails=$((fails + 1)); }
"$KITE" dis tests/fib.kt | grep -q "CMPKJF" || { echo "FAIL: dis shows no fused compare"; fails=$((fails + 1)); }
set -e

echo "== fuzz ($N random programs)"
# a few loops in a program can double a string; the cap in kite stops it, and this
# limit stops the test run if that cap ever breaks
set +e
if [ -n "$SANITIZE" ]; then
    # AddressSanitizer reserves its shadow memory up front: no address-space limit
    "$KITE" fuzz "$N" 1 > "$WORK/fuzz" 2>&1
else
    (ulimit -v 4000000 2> /dev/null; "$KITE" fuzz "$N" 1) > "$WORK/fuzz" 2>&1
fi
code=$?
set -e
if [ $code -eq 0 ]; then
    tail -n 1 "$WORK/fuzz"
else
    head -n 60 "$WORK/fuzz"
    echo "FAIL: the fuzzer found a disagreement (exit $code)"
    fails=$((fails + 1))
fi

[ $fails -eq 0 ] || { echo "$fails failures" >&2; exit 1; }
echo "all kite tests passed"
