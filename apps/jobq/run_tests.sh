#!/bin/sh
# Builds jobq, runs the unit tests of every module and the end-to-end tests (a real
# server over localhost: auth, every route, jobs, retries, timeouts, priorities, cancel,
# SIGTERM and SIGKILL recovery, a slow client, a concurrent stress run). Needs python3.
#
#   ./run_tests.sh [STRESS]       STRESS jobs in the stress run (default 400)
#   SANITIZE=1 ./run_tests.sh     build with AddressSanitizer + UBSan instead of --release
#   COVERAGE=1 ./run_tests.sh     build with --coverage and report the lines of src/ that
#                                 the end-to-end tests ran (needs gcc and gcov)
set -e
cd "$(dirname "$0")"
PG=${PG:-../../target/release/pg}
STRESS=${1:-400}
case $STRESS in
    '' | *[!0-9]*) echo "usage: $0 [STRESS]" >&2; exit 2 ;;
esac

WORK=$(mktemp -d "${TMPDIR:-/tmp}/jobq-tests.XXXXXX")
cleanup() {
    # stop any server the tests left behind, then remove the scratch files
    if [ -f "$WORK/it/pids" ]; then
        while read -r pid; do kill -9 "$pid" 2> /dev/null || true; done < "$WORK/it/pids"
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT INT TERM

echo "== pg check and pg fmt --check"
"$PG" check src/main.pg > /dev/null
for f in src/*.pg; do "$PG" fmt --check "$f"; done

echo "== unit tests"
# main imports every module, so this runs all their test blocks
out=$("$PG" test src/main.pg 2>&1) || { echo "$out"; echo "unit tests failed" >&2; exit 1; }
echo "src/main.pg: $(echo "$out" | tail -n 1)"

echo "== build"
if [ -n "$SANITIZE" ]; then
    export ASAN_OPTIONS="exitcode=99:detect_leaks=1" UBSAN_OPTIONS="halt_on_error=1:exitcode=98:print_stacktrace=1"
    "$PG" build --sanitize src/main.pg -o "$WORK/jobq"
elif [ -n "$COVERAGE" ]; then
    CC=gcc "$PG" build --coverage src/main.pg -o "$WORK/jobq" 2> /dev/null
else
    "$PG" build --release src/main.pg -o "$WORK/jobq"
    # the same sources give the same binary
    "$PG" build --release src/main.pg -o "$WORK/jobq2"
    cmp -s "$WORK/jobq" "$WORK/jobq2" || { echo "the release build is not reproducible" >&2; exit 1; }
    echo "reproducible: $(sha256sum "$WORK/jobq" | cut -c1-16)"
fi

echo "== end-to-end tests (stress $STRESS)"
mkdir "$WORK/it"
python3 tests/integration.py "$WORK/jobq" "$WORK/it" "$STRESS"
if [ -n "$COVERAGE" ]; then
    "$PG" coverage "$WORK/jobq.coverage"
fi
echo "all tests passed"
