#!/bin/bash
# pkgm's checks: unit tests, formatting, semver against a Python reference, the resolver
# against brute force, damaged archives, and end-to-end scenarios on a scratch registry.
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
$PG build $MODE src/main.pg -o "$T/pkgm" || { echo "build failed"; exit 1; }
P="$T/pkgm"

for f in src/*.pg; do $PG fmt --check "$f" > /dev/null || bad "fmt $f"; done
$PG check src/main.pg > /dev/null && ok "check" || bad "check"
$PG test src/main.pg > "$T/unit.txt" 2>&1 && ok "unit tests ($(grep -c ' ok$' "$T/unit.txt"))" || { cat "$T/unit.txt"; bad "unit tests"; }

# versions and ranges: the same answers as the Python reference
for seed in $(seq 1 $((2 * SCALE))); do
  python3 ref/semver_ref.py gen "$seed" 20000 > "$T/cases.txt"
  python3 ref/semver_ref.py eval "$T/cases.txt" > "$T/py.txt"
  "$P" match-file "$T/cases.txt" > "$T/pg.txt" || bad "match-file"
  if cmp -s "$T/py.txt" "$T/pg.txt"; then ok "semver vs Python, seed $seed (20000 cases)"; else
    bad "semver vs Python, seed $seed"; paste "$T/py.txt" "$T/pg.txt" "$T/cases.txt" | awk -F'\t' '$1!=$2' | head -5; fi
done
"$P" resolve-fuzz 7 $((1000 * SCALE)) && ok "resolver vs brute force" || bad "resolver vs brute force"
"$P" archive-fuzz 7 $((20000 * SCALE)) && ok "damaged archives" || bad "damaged archives"

# ---- end to end ----
R="$T/reg"; W="$T/work"; mkdir -p "$W"
"$P" init-registry "$R" || bad "init-registry"
mkpkg() { # NAME VERSION [DEP RANGE]...
  local d="$W/src-$1-$2"; mkdir -p "$d/src"
  { echo "[package]"; echo "name = \"$1\""; echo "version = \"$2\""; echo; echo "[dependencies]"
    shift 2; while [ $# -gt 0 ]; do echo "$1 = \"$2\""; shift 2; done; } > "$d/pkg.toml"
  echo "code of $(basename "$d")" > "$d/src/lib.txt"
  printf '#!/bin/sh\necho hi\n' > "$d/run.sh"; chmod +x "$d/run.sh"
  echo "$d"
}
"$P" publish "$R" "$(mkpkg log 1.0.0)" > /dev/null
"$P" publish "$R" "$(mkpkg log 1.4.2)" > /dev/null
"$P" publish "$R" "$(mkpkg log 2.0.0)" > /dev/null
"$P" publish "$R" "$(mkpkg json 0.3.1 log '^1.2')" > /dev/null
"$P" publish "$R" "$(mkpkg json 0.4.0 log '^2')" > /dev/null
"$P" publish "$R" "$(mkpkg http 1.0.0 json '~0.3' log '>=1')" > /dev/null
"$P" publish "$R" "$(mkpkg log 1.4.2)" > /dev/null 2>&1 && bad "a release published twice" || ok "a release cannot be published twice"

APP="$W/app"; mkdir -p "$APP"
printf '[package]\nname = "app"\nversion = "0.1.0"\n\n[dependencies]\nhttp = "^1"\n' > "$APP/pkg.toml"
# http needs json ~0.3, which needs log ^1.2: log 2.0.0 is newer but does not fit
"$P" install "$R" "$APP" > /dev/null || bad "install"
[ "$("$P" resolve "$R" "$APP" | tr '\n' ' ')" = "http 1.0.0 json 0.3.1 log 1.4.2 " ] && ok "resolution (backtracks past log 2.0.0)" || bad "resolution: $("$P" resolve "$R" "$APP" | tr '\n' ' ')"
[ -x "$APP/pkgs/http-1.0.0/run.sh" ] && [ -f "$APP/pkgs/log-1.4.2/src/lib.txt" ] && ok "unpacked, modes kept" || bad "unpacked files"
"$P" verify "$APP" > /dev/null && ok "verify a clean install" || bad "verify a clean install"
"$P" tree "$R" "$APP" > "$T/tree.txt"
grep -q "^      log 1.4.2$" "$T/tree.txt" && ok "tree" || { cat "$T/tree.txt"; bad "tree"; }

# the lock file keeps versions until --update
"$P" publish "$R" "$(mkpkg log 1.5.0)" > /dev/null
"$P" install "$R" "$APP" > /dev/null
grep -q "^log 1.4.2 " "$APP/pkgm.lock" && ok "lock keeps log 1.4.2" || bad "lock kept"
"$P" install --update "$R" "$APP" > /dev/null
grep -q "^log 1.5.0 " "$APP/pkgm.lock" && [ ! -d "$APP/pkgs/log-1.4.2" ] && ok "--update takes log 1.5.0, removes 1.4.2" || bad "--update"

# yanked releases are skipped by new resolutions
"$P" yank "$R" log 1.5.0
[ "$("$P" resolve --update "$R" "$APP" | grep log)" = "log 1.4.2" ] && ok "yank" || bad "yank"
[ "$("$P" resolve "$R" "$APP" | grep log)" = "log 1.5.0" ] && ok "a locked yanked release stays" || bad "locked yanked"
"$P" unyank "$R" log 1.5.0

# tampering with an installed file
echo changed >> "$APP/pkgs/json-0.3.1/src/lib.txt"
"$P" verify "$APP" > "$T/v.txt"; [ $? = 1 ] && grep -q "changed  json 0.3.1" "$T/v.txt" && ok "verify finds a changed file" || bad "verify after tampering"
rm -rf "$APP/pkgs/json-0.3.1"
"$P" install "$R" "$APP" > /dev/null && "$P" verify "$APP" > /dev/null && ok "install restores it" || bad "restore"

# a damaged blob: install fails and leaves no directory behind; fsck names it
sha=$(grep -o '"sha256": "[0-9a-f]*"' "$R/index.json" | head -1 | cut -d'"' -f4)
cp "$R/blobs/$sha" "$T/blob.bak"; printf 'X' | dd of="$R/blobs/$sha" bs=1 seek=40 conv=notrunc 2> /dev/null
"$P" fsck "$R" > "$T/fsck.txt"; [ $? = 1 ] && grep -q "is damaged" "$T/fsck.txt" && ok "fsck finds a damaged blob" || bad "fsck"
APP2="$W/app2"; mkdir -p "$APP2"; cp "$APP/pkg.toml" "$APP2/"
"$P" install "$R" "$APP2" > /dev/null 2> "$T/err.txt"; rc=$?
[ $rc = 1 ] && grep -q "damaged" "$T/err.txt" && ok "install refuses a damaged blob" || bad "install with a damaged blob (rc $rc)"
cp "$T/blob.bak" "$R/blobs/$sha"

# a hostile archive (a path that leaves the package directory), hash and size made to fit
python3 - "$R" "$T" <<'EOF'
import hashlib, json, struct, sys
reg, tmp = sys.argv[1], sys.argv[2]
def entry(path, data):
    p = path.encode()
    return struct.pack("<H", len(p)) + p + b"\0" + struct.pack("<Q", len(data)) + data
blob = b"PKGM1\n" + entry("../../escaped.txt", b"owned") + struct.pack("<H", 0)
sha = hashlib.sha256(blob).hexdigest()
open(f"{reg}/blobs/{sha}", "wb").write(blob)
ix = json.load(open(f"{reg}/index.json"))
ix["packages"]["evil"] = [{"version": "1.0.0", "deps": {}, "sha256": sha, "size": len(blob), "yanked": False}]
open(f"{reg}/index.json", "w").write(json.dumps(ix))
EOF
APP3="$W/app3"; mkdir -p "$APP3"
printf '[package]\nname = "app3"\nversion = "0.1.0"\n\n[dependencies]\nevil = "*"\n' > "$APP3/pkg.toml"
"$P" install "$R" "$APP3" > /dev/null 2> "$T/err.txt"; rc=$?
[ $rc = 1 ] && [ ! -e "$W/escaped.txt" ] && [ ! -e "$APP3/escaped.txt" ] && grep -q "component" "$T/err.txt" && ok "a path out of the package is refused" || bad "hostile archive (rc $rc): $(cat "$T/err.txt")"

# no solution: the message names the package and the requirements
printf '[package]\nname = "app4"\nversion = "0.1.0"\n\n[dependencies]\njson = "^0.4"\nhttp = "1"\n' > "$W/pkg4.toml"; mkdir -p "$W/app4"; mv "$W/pkg4.toml" "$W/app4/pkg.toml"
"$P" resolve "$R" "$W/app4" > /dev/null 2> "$T/err.txt"; rc=$?
[ $rc = 1 ] && grep -q "json" "$T/err.txt" && ok "no solution: $(cat "$T/err.txt")" || bad "conflict (rc $rc)"

# usage errors
"$P" > /dev/null 2>&1; [ $? = 2 ] && ok "no command: exit 2" || bad "no command"
"$P" install "$R" > /dev/null 2>&1; [ $? = 2 ] && ok "missing argument: exit 2" || bad "missing argument"
"$P" resolve "$T/nothere" "$APP" 2> "$T/err.txt"; [ $? = 1 ] && grep -q "not a registry" "$T/err.txt" && ok "not a registry" || bad "not a registry"

[ $fail = 0 ] && echo "all pkgm checks passed" || echo "SOME CHECKS FAILED"
exit $fail
