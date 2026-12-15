# snap: content-addressed backups in PG

`snap` backs up directory trees into a repository of deduplicated, compressed,
checksummed chunks, in the spirit of restic and borg (much smaller: no encryption, no
remote storage, no locking). It was written to test PG on real systems software; what
that found is in [FINDINGS.md](FINDINGS.md).

```
snap init REPO [--chunker cdc|fixed] [--chunk-size N] [--level N] [--pack-size N] [--exclude GLOB]...
snap backup REPO DIR [--tag T]... [--exclude GLOB]...
snap list REPO                    snapshots: id, time, files, size, tags
snap ls REPO SNAP                 entries of a snapshot
snap restore REPO SNAP DEST       DEST must not exist or be empty
snap diff REPO SNAP1 SNAP2        + added, - removed, M changed
snap verify REPO [--quick]        checks everything; exit 1 if anything is damaged
snap gc REPO [--dry-run]          deletes chunks no snapshot uses (rewrites partly used packs)
snap forget REPO SNAP             deletes a snapshot (its data goes at the next gc)
snap stats REPO                   sizes, dedup and compression ratios
snap rebuild-index REPO           rewrites the index from the packs (after losing it)
```

`SNAP` is `latest`, a snapshot id or a unique prefix of one (at least 4 digits). Every
command takes `-v/--verbose` (debug log lines on stderr, logfmt) and `--log-json`.
Exit status: 0 success; 1 error (missing or damaged repository, bad input, I/O error,
damage found by `verify`), with a message naming the file and the problem; 2 usage error;
3 backup saved but some entries could not be read (listed as warnings).

## Build and test

```
pg build --release src/main.pg -o snap       # needs zlib and OpenSSL 3 (zlib1g-dev, libssl-dev)
pg test src/main.pg                          # unit tests of every module (73, 26 of them the packages')
./run_tests.sh [SIZE_KB]                     # end to end, default tree of 20 MB
SNAP=/path/to/snap-built-with--sanitize ./run_tests.sh
tests/coverage.sh                            # line coverage, unit tests + CLI runs merged
bench/bench.sh [SIZE_KB] [RUNS]              # throughput vs tar | gzip
```

`run_tests.sh` builds snap, runs the unit tests, generates a tree with
`tests/gen_tree.py` (nested and empty directories, empty files, random binary and text
files, duplicates, names with spaces, quotes and non-ASCII characters, one large file)
and checks 23 things: byte-for-byte round trips (`diff -r` plus the list of
directories) for content-defined and fixed-size chunking, that an unchanged tree adds
nothing, `diff` after edits, the dedup ratio, excludes, usage errors (exit 2), bad
arguments, malformed `config.toml` (syntax, unknown key, version, values), malformed or
edited manifests (invalid JSON, wrong types, a `../` path that would escape the restore
target, content not matching the id), a flipped byte in a pack (`verify` and `restore`),
a truncated pack, a truncated index, a deleted index (`verify` and `restore` fail,
`rebuild-index` repairs), a missing pack, a dangling symlink (exit 3), `gc` (dry run,
deletion, rewriting partly used packs, every remaining snapshot still restores exactly,
empty repository). The size argument scales the tree for a stress run.

Dependencies (path dependencies on the first-party packages): `zlib` (compression,
CRC-32), `crypto` (SHA-256 through OpenSSL), `glob` (exclude patterns), `log`
(structured logging); from the standard library `std.json` (manifests), `std.toml`
(configuration), `std.cli`, `std.time`, `std.encoding`, `std.random` (tests).

## Architecture

| Module | Lines | Role |
|---|---|---|
| `main.pg` | 308 | command line: one `std.cli` spec per command, dispatch, output, exit status |
| `engine.pg` | 386 | backup (batches, chunking, parallel hashing and compression, packing), restore, `ls`, `diff` |
| `maint.pg` | 541 | `verify`, `gc`, `forget`, `stats`, `rebuild-index` |
| `repo.pg` | 223 | repository layout, opening, atomic saves, snapshot resolution, blob reads through a pack cache |
| `pack.pg` | 408 | pack file format: writer, record reader, strict and tolerant scans |
| `index.pg` | 114 | index file format |
| `snapshot.pg` | 214 | manifest (JSON via `@derive(Json)`), validation (paths, kinds, ids) |
| `config.pg` | 268 | `config.toml`: defaults, writing, strict reading and validation |
| `chunker.pg` | 184 | fixed-size and content-defined chunking (gear rolling hash) |
| `walk.pg` | 143 | directory walk with exclude globs |
| `binfmt.pg` | 224 | varints, little-endian words, hex ids, a bounds-checked `Reader` |
| `fsx.pg` | 105 | `mkdir`, `rename`, atomic writes (libc through `unsafe extern`: `Fs` lacks them) |
| `testkit.pg` | 94 | test helpers (temporary trees, byte flips) |

3212 lines of PG in total, 47 `test` blocks.

**Repository.** `REPO/config.toml`, `REPO/packs/<id>.pack`, `REPO/index/<id>.idx`,
`REPO/snapshots/<id>.json`. Every file is named by the SHA-256 of its content and
written through a temporary file and a rename. A backup writes its packs, then one index
file, then the snapshot, so an interrupted backup leaves only unreferenced packs, which
`gc` deletes.

**Pack format** (version 1): `"SNPK" version:u8`, then records
`0xB1 body_len:varint body crc32:u32le` with `body = id:32 raw_len:varint codec:u8 payload`
(codec 0 raw, 1 zlib; data that does not shrink is stored raw), then a trailer
`0xEE count:varint crc32-of-everything-before:u32le`. Each record can be found and
checked without the index, which is what `rebuild-index` and the tolerant scan of
`verify` use: a damaged record is skipped using its length field, so one flipped byte
costs one chunk. **Index format**: `"SNIX" version:u8 count:varint`, entries
`blob_id:32 pack_id:32 offset:varint length:varint raw_len:varint`, `crc32:u32le`.

**Backup data flow.** walk (sorted, excludes: a pattern without `/` matches a name at any
depth, one with `/` the path from the root) → read files into batches of up to 32 MiB /
512 files → cut chunks (CDC by default: average 1 MiB, min 256 KiB, max 4 MiB; the cut
depends only on the last 32 bytes, so an insertion moves only nearby boundaries) →
SHA-256 of every chunk with `par_map` → look the ids up in the index and in this run's
new chunks → zlib-compress the new chunks with `par_map` → append to the open pack, write
it when it reaches the target size (16 MiB) → index file → manifest. **Restore** reads
each file's chunks through a cache of 4 packs, checks every chunk against its id and
the file against its recorded size, and writes it. **verify** checks every index file
(checksum, name), every pack (name = hash of content, every record's CRC, trailer), every
chunk's content against its hash (unless `--quick`), that every index entry points at
an intact record, and that every snapshot is intact and has all its chunks. **gc**
refuses to run if any snapshot is unreadable or needs a chunk missing from the index;
it deletes packs without live chunks, copies the live records of partly used packs into
new packs (checking each first), writes one new index and then deletes the old index
files and packs.

Limits, following from what PG's `Fs` offers (FINDINGS.md #11): files are read and
restored whole (memory grows with the largest file); permissions, times and symbolic
links are not recorded (links are followed; a cycle stops at depth 64; a dangling link
is reported and skipped, exit 3); unchanged files are re-read and re-hashed on every
backup (dedup stores nothing new for them); a write error such as a full disk is not
reported by the runtime (FINDINGS.md #1), so such damage only shows up in `verify`;
a file whose name is not valid UTF-8 cannot be read from PG and is skipped (#9). There
is no lock: do not run `gc` while a backup runs.

## Performance

Measured with `bench/bench.sh 200000 5` (release build, 5 runs each) on a tree from
`tests/gen_tree.py`: 204,800,001 bytes (195.3 MiB) in 3,447 files, about half random
binary, half text, the largest file 65 MiB. Wall time, CPU time (user+sys) and peak RSS
come from `bench/measure.py` (`getrusage` of the child). The machine has 4 cores and was
shared with other jobs: load average 6.7 to 8.3 during the runs, so wall times vary by
±20%; CPU times are steadier. Default configuration (CDC 1 MiB, zlib level 6).

| Operation | Wall, median (range) | CPU | Peak RSS | Throughput |
|---|---|---|---|---|
| `snap backup`, new repository, 4 threads | 3.16 s (2.50-3.30) | 4.4 s | 197-211 MiB | 62 MiB/s |
| `snap backup`, `PG_THREADS=1` | 4.34 s (1 run) | 4.3 s | 186 MiB | 45 MiB/s |
| `snap backup` of the unchanged tree | 0.31 s | 0.29 s | 103 MiB | 630 MiB/s |
| `snap backup` after a small change | 0.28 s | 0.33 s | 104 MiB | |
| `snap restore` | 0.63 s (0.59-0.69) | 0.62 s | 150 MiB | 310 MiB/s |
| `snap verify` (decompresses and hashes all) | 0.95 s | 0.76 s | 73 MiB | |
| `tar -cf - \| gzip -6` | 5.70 s (5.54-5.94) | 5.5 s | 13 MiB | 34 MiB/s |
| `tar -cf - \| gzip -1` | 3.86 s (1 run) | 3.7 s | 13 MiB | 51 MiB/s |
| `gunzip -c \| tar -xf -` | 1.07 s (0.95-1.16) | 1.0 s | 13 MiB | 182 MiB/s |

Sizes: the first snapshot stores 135.3 MiB of chunk data (184.6 MiB of distinct chunks
after deduplicating the 10% of files that are exact copies; the random half does not
compress); `tar | gzip -6` gives 149,974,784 bytes and `gzip -1` 155,086,467. After three
snapshots (the tree, the same tree again, and the tree with one 20-byte edit in the
65 MiB file, a 9-byte insertion near the start of another file, one file deleted and
one added) the repository is 145,710,741 bytes: `stats` reports 585.9 MiB logical,
186.0 MiB unique, **dedup ratio 3.15**, compression 1.36, total 4.28. The changed
snapshot stored 3 new chunks (1.3 MiB): content-defined chunking found every other chunk
of the edited files again.

Where the time goes (`pg run --profile`, one thread): 81% in zlib compression, 5% in
SHA-256, 2% in CRC-32, about 1% in chunking (the gear hash runs at about 1.2 GB/s in PG)
and 3% in building and copying pack buffers. snap is faster than `tar | gzip -6` here
because it compresses chunks in parallel and skips duplicate files; with one thread it
used 4.3 s of CPU against gzip's 5.5 s (not investigated further). tar uses far less memory because it
streams; snap holds whole files and a batch (FINDINGS.md #11). On this busy machine 4
threads gave a 1.4x speedup over 1 (4.34 s → 3.16 s median); the serial part is reading
files, chunking and writing packs.

The numbers above were measured with the rebuilt compiler, after FINDINGS.md #8 (a
double copy in `read_bytes`) was fixed; before it, backup peaked at 212-220 MiB and
restore at 192 MiB on the same tree.

## Coverage

`tests/coverage.sh` merges `pg test --coverage` (unit tests) with `pg run --coverage` of
31 command lines (normal runs and error paths). It works around FINDINGS.md #10 (coverage
fails for any program using both `zlib` and `crypto`) by measuring a temporary copy of
the app whose `crypto` dependency has its native file renamed. Lines of code run at
least once:

| Module | Lines run | Coverage |
|---|---|---|
| binfmt | 131/131 | 100.0% |
| chunker | 105/107 | 98.1% |
| config | 134/137 | 97.8% |
| engine | 204/210 | 97.1% |
| fsx | 61/62 | 98.4% |
| index | 67/70 | 95.7% |
| main | 193/193 | 100.0% |
| maint | 342/347 | 98.6% |
| pack | 218/226 | 96.5% |
| repo | 107/113 | 94.7% |
| snapshot | 97/98 | 99.0% |
| testkit | 56/57 | 98.2% |
| walk | 71/73 | 97.3% |
| **total** | **1786/1824** | **97.9%** |

The unit tests alone cover every module but `main` at the same level; `main.pg` (the
command line) is reached only through the command-line runs (18.7% from unit tests).
Lines never run include the read-error branch of backup (`engine.pg` 171-173: the
tests run as root, who can read every file, and directories are filtered out before
reading), the last error message of `fsx.mkdir` (permission denied), and a few
defensive checks in the decoders.

## Memory safety

- `pg test --sanitize src/main.pg`: 73 passed, no report.
- `SNAP=<binary built with pg build --sanitize> ./run_tests.sh 50000` (50 MB tree;
  the script fails on any "Sanitizer" or "runtime error" line and sets
  `halt_on_error`): all 23 checks pass, no report.
- `valgrind --leak-check=full` on backup (3 MB tree, 4 threads), restore, verify and a
  one-thread backup: "definitely lost: 0 bytes", no invalid reads or writes; valgrind
  reports 2 "possibly lost" blocks (65,824 bytes) in each run, the runtime's entry-thread
  stack and an allocator slab, not leaks (FINDINGS.md #6; 8 blocks with par_map before the
  compiler was rebuilt).
