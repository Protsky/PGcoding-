#!/bin/sh
# Exit 0 (interesting) when the debug build and the release build of $1 print different
# output or one of them fails: the usual shape of a code-generation bug.
PG=${PG:-target/release/pg}
d=$(mktemp -d)
"$PG" build "$1" -o "$d/dbg" >/dev/null 2>&1 || { rm -rf "$d"; exit 1; }
"$PG" build --release "$1" -o "$d/rel" >/dev/null 2>&1 || { rm -rf "$d"; exit 1; }
a=$(timeout 20 "$d/dbg" 2>&1; echo "exit $?")
b=$(timeout 20 "$d/rel" 2>&1; echo "exit $?")
rm -rf "$d"
[ "$a" != "$b" ]
