#!/bin/sh
# Line coverage of snap: the unit tests (`pg test --coverage`) plus the command line
# driven through `pg run --coverage` (normal runs and error paths), merged.
#
# `pg test --coverage` cannot handle snap as it is (FINDINGS.md #10: the zlib and crypto
# packages both link `native/shim.c`, and their coverage files collide), so this runs on
# a temporary copy of the app whose crypto dependency is a copy of packages/crypto with
# the file renamed. The PG sources measured are snap's own, unchanged.
#   tests/coverage.sh
set -e
cd "$(dirname "$0")/.."
PG=${PG:-../../target/release/pg}
PG=$(cd "$(dirname "$PG")" && pwd)/$(basename "$PG")
pkgs=$(cd ../../packages && pwd)
here=$(pwd)
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT INT TERM
mkdir -p "$t/app/vendor"
cp -r src "$t/app/"
cp -r "$pkgs/crypto" "$t/app/vendor/"
mv "$t/app/vendor/crypto/native/shim.c" "$t/app/vendor/crypto/native/crypto_shim.c"
sed -i 's#native/shim.c#native/crypto_shim.c#' "$t/app/vendor/crypto/pg.toml"
sed "s#\.\./\.\./packages#$pkgs#; s#crypto = { path = \"[^\"]*\"#crypto = { path = \"vendor/crypto\"#" \
    pg.toml > "$t/app/pg.toml"
cd "$t/app"
PG_COVERAGE_OUT="$t/unit.lcov" "$PG" test --coverage src/main.pg > "$t/unit.txt" 2>&1 || { cat "$t/unit.txt"; exit 1; }
n=0
run() {
    n=$((n + 1))
    PG_COVERAGE_OUT="$t/cli$n.lcov" "$PG" run --coverage src/main.pg "$@" > "$t/run$n.txt" 2>&1 || true
}
python3 "$here/tests/gen_tree.py" "$t/tree" 2000 5
R="$t/r"
run
run help
run nope
run init "$R" --chunk-size 65536 --exclude '*.tmp'
run init "$R"
run init "$t/bad" --chunk-size 1000
run init "$t/bad" --level x
run backup "$R" "$t/tree" --tag one -v
run backup "$R" "$t/tree" --log-json -v
run backup "$R"
run backup "$R" "$t/nowhere"
run list "$R"
run list "$t/nowhere"
run ls "$R" latest
run ls "$R" zz
run restore "$R" latest "$t/out"
run restore "$R" latest "$t/out"
run restore --help
run diff "$R" latest latest
run stats "$R"
run verify "$R"
run verify "$R" --quick
run gc "$R" --dry-run
run gc "$R"
mkdir "$t/odd" && ln -s "$t/odd/none" "$t/odd/dangling"
run backup "$R" "$t/odd"
run forget "$R" latest
run gc "$R"
run rebuild-index "$R"
for p in "$R"/packs/*.pack; do printf 'XXXX' | dd of="$p" bs=1 seek=100 conv=notrunc 2> /dev/null; break; done
run verify "$R"
run rebuild-index "$R"
run stats "$t/nowhere"
python3 - "$t" <<'EOF'
import glob, os, sys
t = sys.argv[1]
hits = {}
for f in glob.glob(os.path.join(t, "*.lcov")):
    cur = None
    for line in open(f):
        line = line.strip()
        if line.startswith("SF:"):
            cur = line[3:]
            if ("/src/" in cur or cur.startswith("src/")) and "vendor" not in cur and "packages" not in cur:
                cur = cur[cur.rindex("src/"):]
            else:
                cur = None
        elif line.startswith("DA:") and cur:
            ln, c = line[3:].split(",")[:2]
            d = hits.setdefault(cur, {})
            d[int(ln)] = d.get(int(ln), 0) + int(c)
tot = run = 0
for f in sorted(hits):
    d = hits[f]
    r = sum(1 for c in d.values() if c > 0)
    tot += len(d)
    run += r
    missed = sorted(l for l, c in d.items() if c == 0)
    print(f"  {f:18} {r:4}/{len(d):4} lines {100.0 * r / len(d):5.1f}%  not run: {missed}")
print(f"  total (snap's own modules) {run}/{tot} lines {100.0 * run / tot:.1f}%")
EOF
