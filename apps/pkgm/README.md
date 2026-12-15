# pkgm: a package manager for a local registry

Phase 3, project F3 of the validation programme ([../ROADMAP.md](../ROADMAP.md)): a tool
with the parts every package manager has (semantic versions and ranges, a resolver that
backtracks, a lock file, content hashes, an archive format, atomic writes, refusal of
hostile archives), written in PG and checked against independent references.

| Command | What it does |
|---|---|
| `pkgm init-registry REG` | create an empty registry (`REG/index.json`, `REG/blobs/`) |
| `pkgm publish REG DIR` | pack `DIR` (which has a `pkg.toml`) into an archive, store it under its SHA-256, add the release to the index; publishing the same version twice is refused |
| `pkgm yank REG NAME VERSION`, `unyank` | hide a release from new resolutions (a lock that names it still installs it) |
| `pkgm resolve REG PROJECT [-u]` | print the versions `install` would pick |
| `pkgm install REG PROJECT [-u]` | resolve, fetch, check size and hash, unpack into `PROJECT/pkgs/NAME` (through a temporary directory and a rename) and write `PROJECT/pkgm.lock` |
| `pkgm verify PROJECT` | check every installed file against the lock |
| `pkgm tree REG PROJECT` | the dependency tree of the installed packages |
| `pkgm fsck REG` | check every blob of the registry against the index |

Exit status: 0 ok, 1 error (no solution, damaged blob or install, I/O), 2 usage.

```sh
pg build --release src/main.pg -o pkgm
./pkgm init-registry /tmp/reg
./pkgm publish /tmp/reg path/to/pkg      # pkg.toml: name, version, [dependencies]
./pkgm install /tmp/reg path/to/project  # project's pkg.toml lists its dependencies
./run_tests.sh                           # everything below; SANITIZE=1 for ASan + UBSan
```

## Parts

- `src/semver.pg`: versions with pre-release and build parts and the precedence of
  semver 2.0; ranges with `^`, `~`, `x`/`*`, hyphen ranges, `||` and npm's pre-release
  rule (a pre-release matches only a comparator on the same `major.minor.patch`).
- `src/resolve.pg`: depth-first search, newest version first, the lock's version
  preferred, yanked releases skipped unless the lock pins them; a step budget (200,000)
  so a hostile registry cannot make it run forever; on failure, a message naming the
  chain of requirements that conflict.
- `src/archive.pg`: `PKGM1` archives (path, mode, size, bytes per entry, sorted by path:
  one encoding per tree). Decoding never panics, refuses absolute paths, `..`, empty or
  repeated components and entries out of order; packing refuses symlinks.
- `src/registry.pg`, `src/lock.pg`: the index (JSON) and lock (text) formats, written to a
  temporary file, synced and renamed.

## How it is checked

- **Semver against Python**: `ref/semver_ref.py` is an independent implementation (written
  from the specification, not from the PG code). `run_tests.sh` generates random
  range/version pairs (40,000 at the default scale; 140,000 were run while writing it)
  and requires the same answer for each, including which inputs are errors.
- **Resolver against brute force**: `pkgm resolve-fuzz` builds random small registries
  and compares the resolver with an exhaustive search: same answer on whether a solution
  exists, and every solution returned satisfies every requirement (2,000 registries).
- **Archive decoder fuzzing**: `pkgm archive-fuzz` flips, cuts and inserts bytes in valid
  archives (250,000 were run): no panic, and whatever decodes encodes to the same bytes.
- **End-to-end scenarios** in `run_tests.sh`: backtracking, kept file modes, the lock
  keeping a version after a newer one is published, `--update`, yank with and without a
  lock, a tampered installed file (`verify` fails, `install` repairs it), a damaged blob
  (`fsck` and `install` fail), an archive with `../../escaped.txt` refused before anything
  is written, a conflict message, usage errors, a directory that is not a registry.

## Performance

A 50 MB package (shared 4-core VM): `publish` 0.30 s, `install` 0.28 s, `verify` 0.28 s
(1.23, 1.32 and 1.38 s before the compiler and library work this app caused, FINDINGS
#3-#6). Most of the time is SHA-256 and file I/O; `std.hash`'s SHA-256 now runs as fast
as portable C compiled with `-O3` (1.07x its instruction count, the same wall time).

## Findings

See [FINDINGS.md](FINDINGS.md).
