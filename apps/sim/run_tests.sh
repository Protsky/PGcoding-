#!/bin/sh
# sim's checks: pg check and fmt, unit tests, each simulation's own check (exit 0), the
# parallel heat run against the sequential one, usage errors, and the outputs of the C
# and Rust references in ref/ (when cc and rustc are installed), which must be the same.
#
#   ./run_tests.sh [SCALE]       SCALE multiplies the problem sizes (default 1)
#   SANITIZE=1 ./run_tests.sh    build with AddressSanitizer + UBSan instead of --release
set -e
cd "$(dirname "$0")"
PG=${PG:-../../target/release/pg}
K=${1:-1}
case $K in
    '' | *[!0-9]*) echo "usage: $0 [SCALE]" >&2; exit 2 ;;
esac
WORK=$(mktemp -d "${TMPDIR:-/tmp}/sim-tests.XXXXXX")
trap 'rm -rf "$WORK"' EXIT INT TERM
fails=0
fail() { echo "FAIL: $*"; fails=$((fails + 1)); }

echo "== pg check, fmt --check, unit tests"
"$PG" check src/main.pg > /dev/null
for f in src/*.pg; do "$PG" fmt --check "$f"; done
out=$("$PG" test src/main.pg 2>&1) || { echo "$out"; echo "unit tests failed" >&2; exit 1; }
echo "$(echo "$out" | tail -n 1)"

echo "== build"
if [ -n "$SANITIZE" ]; then
    export ASAN_OPTIONS="exitcode=99:detect_leaks=1" UBSAN_OPTIONS="halt_on_error=1:exitcode=98:print_stacktrace=1"
    "$PG" build --sanitize src/main.pg -o "$WORK/sim"
else
    "$PG" build --release src/main.pg -o "$WORK/sim"
fi
SIM=$WORK/sim

echo "== checks"
bh="bh $((500 * K)) 40"
heat="heat $((60 * K)) 301"
queue="queue 4.5 1 5 $((200000 * K))"
"$SIM" $bh --energy > "$WORK/bh.pg" 2> /dev/null || fail "bh energy check"
"$SIM" $heat > "$WORK/heat.pg" 2> /dev/null || fail "heat check"
"$SIM" $heat -j 3 > "$WORK/heat3.pg" 2> /dev/null || fail "heat -j 3 check"
cmp -s "$WORK/heat.pg" "$WORK/heat3.pg" || fail "heat -j 3 differs from the sequential run"
"$SIM" $queue > "$WORK/queue.pg" 2> /dev/null || fail "queue check"
"$SIM" queue 0.7 1 1 50000 -s 3 > /dev/null 2>&1 || fail "M/M/1 check"
"$SIM" heat 40 100 --r 0.25 > /dev/null 2>&1 || fail "heat r = 1/4"
"$SIM" bh 300 10 --theta 0 > /dev/null 2>&1 || fail "bh theta 0"

echo "== usage errors"
expect() {
    want=$1; shift
    set +e
    "$SIM" "$@" > /dev/null 2>&1
    got=$?
    set -e
    [ "$got" = "$want" ] || fail "sim $* exited $got, expected $want"
}
expect 2
expect 2 bh 1 10
expect 2 bh 100 x
expect 2 heat 10 10 --r 0.3
expect 2 queue 5 1 5 1000
expect 2 queue 1 1 1 10
expect 2 nosuch
expect 0 --help

echo "== references (same bits)"
if [ -z "$SANITIZE" ] && command -v cc > /dev/null; then
    # each operation rounded on its own, as in PG and Rust (no FMA contraction)
    cc -O2 -ffp-contract=off -o "$WORK/sim_c" ref/sim.c -lm
    for run in "$bh" "$heat" "$queue"; do
        # the references take positional arguments only; bh without --energy
        "$SIM" $run > "$WORK/a" 2> /dev/null || true
        "$WORK/sim_c" $run > "$WORK/b" 2> /dev/null || true
        cmp -s "$WORK/a" "$WORK/b" || { fail "C reference differs on: $run"; diff "$WORK/a" "$WORK/b" | head -5; }
    done
else
    echo "(no cc, or a sanitizer build: skipped)"
fi
if [ -z "$SANITIZE" ] && command -v rustc > /dev/null; then
    rustc -C opt-level=2 -o "$WORK/sim_rs" ref/sim.rs 2> /dev/null
    for run in "$bh" "$heat" "$queue"; do
        "$SIM" $run > "$WORK/a" 2> /dev/null || true
        "$WORK/sim_rs" $run > "$WORK/b" 2> /dev/null || true
        cmp -s "$WORK/a" "$WORK/b" || { fail "Rust reference differs on: $run"; diff "$WORK/a" "$WORK/b" | head -5; }
    done
else
    echo "(no rustc, or a sanitizer build: skipped)"
fi

if [ $fails -ne 0 ]; then
    echo "$fails check(s) failed"
    exit 1
fi
echo "all checks passed"
