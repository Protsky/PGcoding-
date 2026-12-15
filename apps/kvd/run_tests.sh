#!/bin/sh
# Builds kvd and kvload, runs the unit tests of every module and the end-to-end tests
# over localhost sockets. Exits non-zero if anything fails.
#
#     ./run_tests.sh [STRESS]
#
# STRESS (default 2000) scales the stress parts: STRESS*5 connections are opened and
# closed for the fd-leak check, kvload --check sends STRESS*10 requests, and the RSS
# sampling run lasts max(3 s, STRESS*3 ms).
set -e
cd "$(dirname "$0")"
PG=${PG:-../../target/release/pg}
STRESS=${1:-2000}
case $STRESS in
    ''|*[!0-9]*) echo "usage: $0 [STRESS]" >&2; exit 2 ;;
esac

WORK=$(mktemp -d "${TMPDIR:-/tmp}/kvd-tests.XXXXXX")
cleanup() {
    # stop any server the tests left behind, then remove the scratch files
    if [ -f "$WORK/e2e/pids" ]; then
        while read -r pid; do kill "$pid" 2>/dev/null || true; done < "$WORK/e2e/pids"
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT INT TERM

echo "== pg check and pg fmt --check"
for f in src/*.pg; do
    "$PG" check "$f" >/dev/null
    "$PG" fmt --check "$f"
done

echo "== unit tests"
for f in src/bytes.pg src/proto.pg src/store.pg src/crc.pg src/wal.pg src/server.pg src/client.pg src/kvload.pg; do
    out=$("$PG" test "$f" 2>&1) || { echo "$out"; echo "unit tests failed: $f" >&2; exit 1; }
    echo "$f: $(echo "$out" | tail -n 1)"
done

echo "== build"
"$PG" build --release src/main.pg -o "$WORK/kvd"
"$PG" build --release src/kvload.pg -o "$WORK/kvload"

echo "== command-line errors"
st=0; "$WORK/kvd" >/dev/null 2>&1 || st=$?
[ "$st" -eq 2 ] || { echo "kvd without --dir should exit 2, got $st" >&2; exit 1; }
st=0; "$WORK/kvd" --dir "$WORK/missing" --port 0 >/dev/null 2>&1 || st=$?
[ "$st" -eq 1 ] || { echo "kvd with a missing --dir should exit 1, got $st" >&2; exit 1; }
st=0; "$WORK/kvload" --port 99999 >/dev/null 2>&1 || st=$?
[ "$st" -eq 2 ] || { echo "kvload --port 99999 should exit 2, got $st" >&2; exit 1; }
st=0; "$WORK/kvload" --port 1 --mix 1:2 >/dev/null 2>&1 || st=$?
[ "$st" -eq 2 ] || { echo "kvload with a bad --mix should exit 2, got $st" >&2; exit 1; }

echo "== end-to-end tests (stress $STRESS)"
mkdir "$WORK/e2e"
python3 tests/integration.py "$WORK/kvd" "$WORK/kvload" "$WORK/e2e" "$STRESS"
echo "all tests passed"
