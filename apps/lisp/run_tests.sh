#!/bin/sh
# Runs every tests/*.scm with the interpreter and compares with tests/*.out.
# errors.scm must also fail with exit status 1.
cd "$(dirname "$0")"
PG=${PG:-../../target/release/pg}
out=$(mktemp -d)
"$PG" build --release src/main.pg -o "$out/lisp" || exit 1
fail=0
for t in tests/*.scm; do
    n=${t%.scm}
    "$out/lisp" "$t" > "$out/got" 2>/dev/null
    code=$?
    if ! diff -q "$n.out" "$out/got" >/dev/null; then echo "FAIL $t"; diff "$n.out" "$out/got" | head -5; fail=1
    elif [ "$(basename "$n")" = errors ] && [ $code -ne 1 ]; then echo "FAIL $t: exit $code, expected 1"; fail=1
    else echo "ok   $t"; fi
done
rm -rf "$out"
exit $fail
