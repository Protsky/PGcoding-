#!/bin/bash
# Runs every tests/run program, built with the pooled runtime (--release, no sanitizer),
# under valgrind memcheck. Sanitizers bypass the node free lists, so this is what checks
# that blocks handed out from a list are as large as their users need. PG_NO_SLAB=1
# gives each block its own malloc call (no slabs), so memcheck sees every block's bounds.
# Usage: tests/memcheck_pools.sh   (from the repository root; needs valgrind and a release build)
cd "$(dirname "$0")/.." || exit 2
pg=./target/release/pg
out=$(mktemp -d)
bad=0; n=0
for f in tests/run/*.pg; do
  b=$(basename "$f" .pg)
  "$pg" build --release "$f" -o "$out/$b" >/dev/null 2>&1 || continue
  n=$((n+1))
  PG_NO_SLAB=1 timeout 120 valgrind -q --error-exitcode=9 "$out/$b" > "$out/$b.out" 2> "$out/$b.err" < /dev/null
  if [ $? -eq 9 ] || grep -q "Invalid\|uninitialised" "$out/$b.err"; then
    echo "memcheck error in $f:"; head -20 "$out/$b.err"; bad=$((bad+1))
  fi
done
rm -rf "$out"
echo "checked $n programs, $bad with memcheck errors"
[ $bad -eq 0 ]
