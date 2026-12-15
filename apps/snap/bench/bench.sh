#!/bin/sh
# Backup/restore throughput of snap against tar|gzip on the same generated tree.
#   bench/bench.sh [SIZE_KB] [RUNS]     (default 200000 KB, 3 runs)
# Prints wall time and peak RSS (getrusage of the child) for every run.
set -e
cd "$(dirname "$0")/.."
PG=${PG:-../../target/release/pg}
size=${1:-200000}
runs=${2:-3}
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT INT TERM
M="python3 bench/measure.py"
"$PG" build --release src/main.pg -o "$t/snap"
python3 tests/gen_tree.py "$t/tree" "$size" 42
echo "tree: $(du -sb "$t/tree" | cut -f1) bytes, $(find "$t/tree" -type f | wc -l) files"
for i in $(seq "$runs"); do
    rm -rf "$t/r" "$t/out"
    "$t/snap" init "$t/r" > /dev/null
    echo "snap backup (run $i)"
    $M "$t/snap" backup "$t/r" "$t/tree" | sed -n 2,4p
    echo "snap restore (run $i)"
    $M "$t/snap" restore "$t/r" latest "$t/out" > /dev/null
    diff -r "$t/tree" "$t/out" > /dev/null || { echo "restore differs"; exit 1; }
done
echo "snap backup, 1 thread (PG_THREADS=1)"
rm -rf "$t/r1"; "$t/snap" init "$t/r1" > /dev/null
PG_THREADS=1 $M "$t/snap" backup "$t/r1" "$t/tree" > /dev/null
echo "snap backup of the unchanged tree (everything deduplicated)"
$M "$t/snap" backup "$t/r" "$t/tree" | sed -n 3p
echo "snap verify (reads and checks every chunk)"
$M "$t/snap" verify "$t/r" | tail -1
python3 tests/gen_tree.py --mutate "$t/tree" 42
echo "snap backup after a small change"
$M "$t/snap" backup "$t/r" "$t/tree" | sed -n 3p
"$t/snap" stats "$t/r"
echo "repository size: $(du -sb "$t/r" | cut -f1) bytes"
for i in $(seq "$runs"); do
    echo "tar | gzip -6 (run $i)"
    $M sh -c "tar -C '$t' -cf - tree | gzip -6 > '$t/tree.tar.gz'"
    echo "gunzip | tar (run $i)"
    rm -rf "$t/untar"; mkdir "$t/untar"
    $M sh -c "gunzip -c '$t/tree.tar.gz' | tar -C '$t/untar' -xf -"
done
echo "tar.gz size: $(stat -c %s "$t/tree.tar.gz") bytes"
echo "tar | gzip -1"
$M sh -c "tar -C '$t' -cf - tree | gzip -1 > '$t/tree1.tar.gz'"
echo "tar.gz (-1) size: $(stat -c %s "$t/tree1.tar.gz") bytes"
