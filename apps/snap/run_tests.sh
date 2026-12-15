#!/bin/sh
# End-to-end tests for snap: builds it, runs the unit tests, then drives the binary on a
# generated tree (round trips, deduplication, diff, excludes, gc) and on damaged
# repositories and bad input (every failure must give the documented exit status and
# message).
#
#   ./run_tests.sh [SIZE_KB]     size of the generated tree (default 20000, i.e. ~20 MB;
#                                the stress run uses it, e.g. ./run_tests.sh 200000)
#
# Needs python3 (tree generator), diff, cmp. Set SNAP to test a prebuilt binary (for
# example one built with --sanitize) instead of building one.
set -e
cd "$(dirname "$0")"
PG=${PG:-../../target/release/pg}
size=${1:-20000}
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT INT TERM
pass=0
# with a --sanitize build, make any report fail loudly
export ASAN_OPTIONS=${ASAN_OPTIONS:-exitcode=99}
export UBSAN_OPTIONS=${UBSAN_OPTIONS:-halt_on_error=1:exitcode=98:print_stacktrace=1}

ok() {
    pass=$((pass + 1))
    echo "ok $pass - $1"
}

fail() {
    echo "FAIL: $1" >&2
    exit 1
}

# expect STATUS PATTERN CMD...: runs CMD, checks its exit status and that its combined
# output contains PATTERN
expect() {
    want=$1
    pat=$2
    shift 2
    set +e
    "$@" > "$t/out" 2>&1
    got=$?
    set -e
    if grep -q "Sanitizer\|runtime error:\|LeakSanitizer" "$t/out"; then
        cat "$t/out" >&2
        fail "$*: sanitizer report"
    fi
    if [ "$got" != "$want" ]; then
        cat "$t/out" >&2
        fail "$* exited $got, expected $want"
    fi
    if ! grep -q -- "$pat" "$t/out"; then
        cat "$t/out" >&2
        fail "$*: output lacks '$pat'"
    fi
}

# same_tree A B: same names, kinds and bytes (empty directories included)
same_tree() {
    diff -r "$1" "$2" > /dev/null || fail "trees differ: $1 $2"
    (cd "$1" && find . -type d | sort) > "$t/dirs1"
    (cd "$2" && find . -type d | sort) > "$t/dirs2"
    cmp -s "$t/dirs1" "$t/dirs2" || fail "directories differ: $1 $2"
}

# rehash FILE: renames a snapshot manifest after its (edited) content, so only the
# content checks can catch the edit
rehash() {
    h=$(sha256sum "$1" | cut -d' ' -f1)
    mv "$1" "$(dirname "$1")/$h.json"
    echo "$h"
}

if [ -z "$SNAP" ]; then
    "$PG" build --release src/main.pg -o "$t/snap"
    SNAP="$t/snap"
fi
S=$SNAP
ok "build"

# unit tests of every module (and of the packages they use)
"$PG" test src/main.pg > "$t/unit.txt" 2>&1 || { cat "$t/unit.txt"; fail "unit tests"; }
ok "unit tests: $(tail -1 "$t/unit.txt")"

python3 tests/gen_tree.py "$t/tree" "$size" 1
cp -r "$t/tree" "$t/tree0"

# ---------------------------------------------------------------- round trips
expect 0 "created repository" "$S" init "$t/r" --chunk-size 65536
expect 0 "snapshot .* saved" "$S" backup "$t/r" "$t/tree" --tag first -v
expect 0 "first" "$S" list "$t/r"
expect 0 "ünïcödé dir/naïve – “quoted” ☃.txt" "$S" ls "$t/r" latest
expect 0 "d            -  empty/nested empty/" "$S" ls "$t/r" latest
expect 0 "restored snapshot" "$S" restore "$t/r" latest "$t/out1"
same_tree "$t/tree" "$t/out1"
ok "cdc round trip is byte-for-byte (empty dirs, empty files, unicode names)"
expect 0 "no errors found" "$S" verify "$t/r"
ok "verify of a healthy repository"

# the same tree again: nothing new is stored
expect 0 "new: 0 chunks" "$S" backup "$t/r" "$t/tree"
first=$("$S" list "$t/r" | awk 'NR==2 {print $1}')
expect 0 "^0 difference" "$S" diff "$t/r" "$first" latest
ok "a second backup of an unchanged tree stores nothing"

# a changed tree: few new chunks, diff names the changes
python3 tests/gen_tree.py --mutate "$t/tree" 1
"$S" backup "$t/r" "$t/tree" --tag second > "$t/b2.txt"
grep -q "snapshot .* saved" "$t/b2.txt" || fail "second backup"
expect 0 "M data/large.bin" "$S" diff "$t/r" "$first" latest
grep -q "^+ src/new file.txt" "$t/out" || fail "diff: added file"
grep -q "^+ new dir/" "$t/out" || fail "diff: added dir"
grep -q "^- " "$t/out" || fail "diff: removed file"
ok "diff lists added, removed and changed entries"
"$S" stats "$t/r" > "$t/stats.txt"
ratio=$(awk '/dedup ratio/ {print $3}' "$t/stats.txt")
python3 -c "import sys; r=float(sys.argv[1]); sys.exit(0 if r > 2.5 else 1)" "$ratio" \
    || { cat "$t/stats.txt"; fail "dedup ratio $ratio <= 2.5 for three near-identical snapshots"; }
ok "dedup ratio $ratio over three snapshots of nearly the same tree"
expect 0 "restored" "$S" restore "$t/r" latest "$t/out2"
same_tree "$t/tree" "$t/out2"
expect 0 "restored" "$S" restore "$t/r" "$first" "$t/out3"
same_tree "$t/tree0" "$t/out3"
ok "both versions restore exactly"

# fixed-size chunks, no compression
expect 0 "fixed chunks" "$S" init "$t/rf" --chunker fixed --chunk-size 100000 --level 0
expect 0 "saved" "$S" backup "$t/rf" "$t/tree"
expect 0 "restored" "$S" restore "$t/rf" latest "$t/outf"
same_tree "$t/tree" "$t/outf"
ok "fixed-size, uncompressed round trip"

# file names that are not UTF-8 (and one holding a character snap's names use to escape
# bad bytes) back up and restore under their exact bytes; the manifest stays valid JSON
mkdir -p "$t/nu"
python3 -c "
import os, sys
d = os.fsencode(sys.argv[1])
open(d + b'/bad\xffname', 'w').write('A')
open(d + b'/bad\xfename', 'w').write('B')
open(d + b'/ok\xf4\x8f\xba\x80x', 'w').write('C')
os.mkdir(d + b'/dir\xc3')
open(d + b'/dir\xc3/in', 'w').write('D')
" "$t/nu"
expect 0 "created" "$S" init "$t/rnu"
expect 0 "saved" "$S" backup "$t/rnu" "$t/nu"
expect 0 "restored" "$S" restore "$t/rnu" latest "$t/outnu"
same_tree "$t/nu" "$t/outnu"
for m in "$t"/rnu/snapshots/*.json; do
    python3 -c "import json, sys; json.load(open(sys.argv[1], encoding='utf-8'))" "$m" \
        || fail "manifest $m is not UTF-8 JSON"
done
ok "names that are not UTF-8 round-trip"

# excludes from the configuration and the command line
expect 0 "created" "$S" init "$t/rx" --exclude '*.bin' --exclude 'docs/**'
expect 0 "saved" "$S" backup "$t/rx" "$t/tree" --exclude 'with space'
"$S" ls "$t/rx" latest > "$t/ls.txt"
# (`docs/**` also matches `docs` itself: `**` matches zero components in the glob package)
if grep -q '\.bin$\|  docs\|with space' "$t/ls.txt"; then fail "excluded files were backed up"; fi
grep -q "  src/lib/" "$t/ls.txt" || fail "a directory that is not excluded is missing"
ok "exclude patterns (config and --exclude)"

# ---------------------------------------------------------------- usage errors (2)
expect 2 "usage:" "$S"
expect 2 "unknown command" "$S" frobnicate
expect 2 "missing argument <dir>" "$S" backup "$t/r"
expect 2 "unknown option" "$S" list "$t/r" --bogus
expect 2 "unexpected argument" "$S" stats "$t/r" extra
expect 0 "usage: snap restore" "$S" restore --help
ok "usage errors exit 2"

# ---------------------------------------------------------------- errors (1)
expect 1 "does not exist" "$S" list "$t/nowhere"
expect 1 "not a snap repository" "$S" list "$t/tree"
expect 1 "already a snap repository" "$S" init "$t/r"
expect 1 "not empty" "$S" init "$t/tree"
expect 1 "chunker.size must be a power of two" "$S" init "$t/bad" --chunk-size 1000
expect 1 "expects a whole number" "$S" init "$t/bad" --level x
expect 1 "no snapshot" "$S" ls "$t/r" ffffffff
expect 1 "too short" "$S" ls "$t/r" ab
expect 1 "is not empty" "$S" restore "$t/r" latest "$t/out1"
expect 1 "not a directory" "$S" restore "$t/r" latest "$t/tree/one byte"
expect 1 "no such file or directory" "$S" backup "$t/r" "$t/nowhere"
expect 1 "not a directory" "$S" backup "$t/r" "$t/tree/one byte"
ok "bad arguments exit 1 with a message"

# malformed configuration files
cp -r "$t/r" "$t/rc"
printf '[repository\nversion = 1\n' > "$t/rc/config.toml"
expect 1 "config.toml: line 1" "$S" list "$t/rc"
id=$(grep '^id' "$t/r/config.toml")
printf '[repository]\nversion = 1\n%s\n[compression]\nlevell = 3\n' "$id" > "$t/rc/config.toml"
expect 1 "unknown key compression.levell" "$S" stats "$t/rc"
printf '[repository]\nversion = 9\n%s\n' "$id" > "$t/rc/config.toml"
expect 1 "unsupported repository version 9" "$S" verify "$t/rc"
printf '[repository]\nversion = 1\n%s\n[chunker]\nmode = "rabin"\n' "$id" > "$t/rc/config.toml"
expect 1 "chunker.mode" "$S" backup "$t/rc" "$t/tree"
rm "$t/rc/config.toml"
expect 1 "no config.toml" "$S" verify "$t/rc"
ok "malformed configuration is refused, naming the problem"

# malformed manifests (renamed to match their content, so the parser must catch them)
cp -r "$t/r" "$t/rm"
for m in "$t/rm"/snapshots/*.json; do victim=$m; break; done
sed -i 's/"format": 1/"format": 1,/' "$victim"
h=$(rehash "$victim")
expect 1 "invalid JSON" "$S" ls "$t/rm" "$h"
expect 1 "invalid JSON" "$S" verify "$t/rm"
sed -i 's/"format": 1,/"format": 1/; s/"path": "data\/large.bin"/"path": "..\/..\/escape"/' "$t/rm/snapshots/$h.json"
h=$(rehash "$t/rm/snapshots/$h.json")
expect 1 "unsafe path" "$S" restore "$t/rm" "$h" "$t/out-evil"
[ ! -e "$t/escape" ] || fail "restore wrote outside its target"
sed -i 's/"path": "..\/..\/escape"/"path": "data\/large.bin"/; s/"kind": "file"/"kind": 7/' "$t/rm/snapshots/$h.json"
h=$(rehash "$t/rm/snapshots/$h.json")
expect 1 "malformed manifest" "$S" ls "$t/rm" "$h"
echo " " >> "$t/rm/snapshots/$h.json"
expect 1 "content does not match its id" "$S" ls "$t/rm" "$h"
ok "malformed or edited manifests are refused (also a path escaping the target)"

# a flipped byte in a pack
cp -r "$t/r" "$t/rb"
for p in "$t/rb"/packs/*.pack; do pk=$p; break; done
python3 -c "
import sys; p = sys.argv[1]; b = bytearray(open(p, 'rb').read())
b[len(b) // 2] ^= 0x01; open(p, 'wb').write(b)" "$pk"
expect 1 "record checksum mismatch" "$S" verify "$t/rb"
grep -q "the repository is damaged" "$t/out" || fail "verify summary"
expect 1 "record checksum mismatch" "$S" verify "$t/rb" --quick
set +e
"$S" restore "$t/rb" latest "$t/outb" > "$t/out" 2>&1; st=$?
"$S" restore "$t/rb" "$first" "$t/outb2" >> "$t/out" 2>&1; st2=$?
set -e
[ "$st" = 1 ] || [ "$st2" = 1 ] || fail "restore from a damaged pack succeeded"
grep -q "checksum mismatch" "$t/out" || fail "restore error does not name the checksum"
ok "a flipped byte in a pack is detected by verify and restore"

# a truncated pack
cp -r "$t/r" "$t/rt"
for p in "$t/rt"/packs/*.pack; do pk=$p; break; done
python3 -c "
import sys; p = sys.argv[1]; b = open(p, 'rb').read(); open(p, 'wb').write(b[:len(b) - 1000])" "$pk"
expect 1 "truncated\|cannot find the next record\|does not match its name" "$S" verify "$t/rt"
ok "a truncated pack is detected"

# a truncated and a corrupted index file
cp -r "$t/r" "$t/ri"
for p in "$t/ri"/index/*.idx; do ix=$p; break; done
head -c 100 "$ix" > "$ix.cut" && mv "$ix.cut" "$ix"
expect 1 "index .*: content does not match its name" "$S" verify "$t/ri"
expect 1 "index" "$S" restore "$t/ri" latest "$t/outi"
ok "a truncated index is detected"

# a deleted index: verify, restore fail; rebuild-index repairs it
cp -r "$t/r" "$t/rd"
rm "$t/rd"/index/*.idx
expect 1 "not in the index" "$S" verify "$t/rd"
grep -q "rebuild-index" "$t/out" || fail "verify does not suggest rebuild-index"
expect 1 "not in the index" "$S" restore "$t/rd" latest "$t/outd"
expect 1 "gc refused" "$S" gc "$t/rd"
expect 0 "index rebuilt" "$S" rebuild-index "$t/rd"
expect 0 "no errors found" "$S" verify "$t/rd"
rm -rf "$t/outd"
expect 0 "restored" "$S" restore "$t/rd" latest "$t/outd"
same_tree "$t/tree" "$t/outd"
ok "a deleted index is detected and rebuilt from the packs"

# a missing pack
cp -r "$t/r" "$t/rp"
for p in "$t/rp"/packs/*.pack; do rm "$p"; break; done
expect 1 "in a missing pack" "$S" verify "$t/rp"
ok "a missing pack is detected"

# files that cannot be read: a dangling symbolic link (and, if not root, a mode 000 file)
mkdir "$t/odd"
echo fine > "$t/odd/fine"
ln -s "$t/odd/nowhere" "$t/odd/dangling"
if [ "$(id -u)" != 0 ]; then
    echo secret > "$t/odd/locked" && chmod 000 "$t/odd/locked"
fi
expect 3 "the snapshot is incomplete" "$S" backup "$t/r" "$t/odd"
grep -q "dangling" "$t/out" || fail "no warning for the dangling link"
ok "unreadable entries: backup completes, warns, exits 3"

# ---------------------------------------------------------------- gc
cp -r "$t/r" "$t/rg"
"$S" stats "$t/rg" > "$t/s1.txt"
chunks1=$(awk '/^chunks:/ {print $2}' "$t/s1.txt")
expect 0 "removed 0 chunk" "$S" gc "$t/rg"
second=$("$S" list "$t/rg" | grep second | awk '{print $1}')
odd=$("$S" list "$t/rg" | tail -2 | head -1 | awk '{print $1}')
expect 0 "removed snapshot" "$S" forget "$t/rg" "$second"
expect 0 "removed snapshot" "$S" forget "$t/rg" "$odd"
expect 0 "would remove" "$S" gc "$t/rg" --dry-run
[ "$(awk '/^chunks:/ {print $2}' "$t/s1.txt")" = "$chunks1" ] || fail "dry run changed something"
expect 0 "removed [1-9]" "$S" gc "$t/rg"
"$S" stats "$t/rg" > "$t/s2.txt"
chunks2=$(awk '/^chunks:/ {print $2}' "$t/s2.txt")
[ "$chunks2" -lt "$chunks1" ] || fail "gc removed nothing ($chunks1 -> $chunks2)"
grep -q "(0 unreferenced)" "$t/s2.txt" || fail "unreferenced chunks left after gc"
expect 0 "no errors found" "$S" verify "$t/rg"
expect 0 "restored" "$S" restore "$t/rg" "$first" "$t/outg"
same_tree "$t/tree0" "$t/outg"
ok "gc frees $((chunks1 - chunks2)) chunks and keeps every remaining snapshot intact"
# forgetting the oldest snapshots leaves packs that are partly garbage: gc rewrites them
cp -r "$t/r" "$t/rr"
untagged=$("$S" list "$t/rr" | awk 'NR == 3 {print $1}')
expect 0 "removed snapshot" "$S" forget "$t/rr" "$first"
expect 0 "removed snapshot" "$S" forget "$t/rr" "$untagged"
expect 0 "repacked into [1-9]" "$S" gc "$t/rr" -v
grep -q "[1-9][0-9]* repacked" "$t/out" || fail "gc did not repack"
expect 0 "no errors found" "$S" verify "$t/rr"
second=$("$S" list "$t/rr" | grep second | awk '{print $1}')
expect 0 "restored" "$S" restore "$t/rr" "$second" "$t/outr"
same_tree "$t/tree" "$t/outr"
ok "gc rewrites partly used packs; the remaining snapshot restores exactly"
for s in $("$S" list "$t/rg" | awk 'NR > 1 && length($1) == 8 {print $1}'); do
    "$S" forget "$t/rg" "$s" > /dev/null
done
expect 0 "0 chunk(s) in use" "$S" gc "$t/rg"
[ -z "$(ls "$t/rg/packs")" ] || fail "packs left after forgetting everything"
ok "gc of a repository without snapshots deletes every pack"

echo "all $pass checks passed (tree of ${size} KB)"
