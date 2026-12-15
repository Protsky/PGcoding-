# What writing `snap` found in PG

`snap` is a content-addressed backup tool (about 3200 lines of PG in 13 modules, see
README.md). Everything below was met while writing, testing and measuring it with the
compiler at `target/release/pg` (pg 0.5.0) on 2026-12-15. Each finding has a reproducer
in `repro/`; the command to run is in the file's header comment, together with the
expected and the actual result.

**Status after the compiler was rebuilt (later on 2026-12-15):** #3, #4, #5 and #8 are
**fixed** (re-checked with their reproducers and with snap's tests; the workaround for #5
was removed from snap and the sanitizer runs are still clean); #9 is **partly fixed**.
The others still reproduce with the rebuilt compiler.

| # | Kind | Severity | Finding | Repro |
|---|---|---|---|---|
| 1 | runtime bug | high | `Fs.write_bytes`, `write_file` and `append_file` return `Ok(())` when the write fails (disk full, I/O error): `fwrite`/`fclose` results are ignored | [repro/01_write_errors_ignored.pg](repro/01_write_errors_ignored.pg) |
| 2 | runtime bug | high | `Fs.read_bytes` / `read_file` on a directory return `Ok` with empty content; `fread` errors are never checked, so a read error mid-file returns truncated data as `Ok` | [repro/02_read_dir_ok_empty.pg](repro/02_read_dir_ok_empty.pg) |
| 3 | performance (**fixed**) | medium | `buf = buf.concat(part)` in a loop is quadratic, while `buf = buf + part` is linear (50 MB: 7865 ms vs 24 ms) | [repro/03_concat_quadratic.pg](repro/03_concat_quadratic.pg) |
| 4 | diagnostics (**fixed**) | medium | An `unsafe extern` for a libc function whose prototype the generated C already includes, with a parameter type that is not exactly C's (`mode_t` as `Int32`), passes `pg check` and fails in the C compiler ("conflicting types for 'mkdir'") | [repro/04_extern_libc_conflict.pg](repro/04_extern_libc_conflict.pg) |
| 5 | compiler bug (**fixed**) | critical | A string used in an interpolation on an early-`return` path and then captured by two closures is *moved* into the first closure; the second gets a NULL string and the program segfaults (debug and release). `--no-moves` fixes it. The crash message blames "a stack overflow" | [repro/05_closure_capture_moved_twice.pg](repro/05_closure_capture_moved_twice.pg) |
| 6 | runtime bug | low | Every PG program shows "possibly lost" blocks under `valgrind --leak-check=full` (the entry thread is never joined; per-thread node slabs are not released), so `--error-exitcode` fails on leak-free programs | [repro/06_valgrind_possibly_lost.pg](repro/06_valgrind_possibly_lost.pg) |
| 7 | tooling bug | low | `pg fmt` re-indents the continuation lines of an expression broken after `\|` to the statement's level (after `+` it keeps them indented) | [repro/07_fmt_dedents_bitor_continuation.pg](repro/07_fmt_dedents_bitor_continuation.pg) |
| 8 | performance (**fixed**) | medium | `Fs.read_bytes` needs twice the file size in memory and is 2.3x slower than Python's `read()` (8 KiB `fread` loop into a string buffer, then a full copy into the array) | [repro/08_read_bytes_double_copy.pg](repro/08_read_bytes_double_copy.pg) |
| 9 | runtime bug (**FIXED**) | medium | `Fs.list_dir` returned names that are not valid UTF-8 as `Str`, breaking the "every `Str` is UTF-8" rule; after a first fix (U+FFFD) such files could not be opened, so a backup had to skip them. Bad bytes are now escaped reversibly | [repro/09_list_dir_invalid_utf8.pg](repro/09_list_dir_invalid_utf8.pg) |
| 10 | tooling bug | high | `pg test --coverage` fails ("stamp mismatch", no report) for any program that uses two packages whose native file is called `native/shim.c` (e.g. `zlib` and `crypto`): both objects get the same `.gcda` name | [repro/10_coverage_two_native_shims.pg](repro/10_coverage_two_native_shims.pg) |
| 11 | missing API | high | `Fs` has no `mkdir`, `rename`, `stat`/`lstat`, `readlink`/`symlink`, `chmod`, `fsync`, nor partial reads/writes (`open`, `seek`, `read(n)`, `append_bytes`); `unsafe extern` calls cannot read `errno` | [repro/11_fs_missing_api.pg](repro/11_fs_missing_api.pg) |
| 12 | diagnostics | low | `xs.sorted_by_key(f)` gets no "did you mean `sort_by_key`" (the prelude pairs `sorted` with `sort_by_key`, both returning copies) | [repro/12_no_did_you_mean_sorted_by_key.pg](repro/12_no_did_you_mean_sorted_by_key.pg) |
| 13 | missing API | low | `std.cli` has no subcommands; diagnostics name its types `std_cli.Spec` (internal name) | [repro/13_cli_no_subcommands.pg](repro/13_cli_no_subcommands.pg) |
| 14 | missing API | low | FIXED: `std.toml` reads TOML but cannot write it | [repro/14_toml_no_writer.pg](repro/14_toml_no_writer.pg) |

What worked well, for balance: the program type-checked, built and passed its first
end-to-end run with few changes; `@derive(Json)` gave manifest encoding and decoding
with precise error paths for free; the `E0326` diagnostic caught a dropped `concat`
result; `par_map` over chunk hashing and compression needed no other change and stays
free of data races by construction; AddressSanitizer/UBSan found nothing in snap itself
(the crash of #5, now fixed, was a compiler bug).

## 1. Write errors are ignored (high)

`pg_io_write_bytes`, `pg_io_write_file` and `pg_fs_append` (runtime/pg_runtime.h) call
`fwrite` and `fclose` and return success without looking at either result. Writing
100 KB to `/dev/full` returns `Ok(())` three times. For a backup tool this is data loss
waiting to happen: a full disk during `snap backup` produces truncated pack files that
the program believes were written; the snapshot is saved and refers to them.

Root cause: missing checks. Fix: compare `fwrite`'s count with the length, check
`fclose` (and `ferror`) and return `pg_errno_err(...)`.

Workaround in snap: none possible from PG (there is no `stat` to check the size
afterwards, #11). Damage of this kind is caught later by `snap verify`, which checks
every pack against its name (the SHA-256 of its content). Documented in the README.

## 2. Reading a directory succeeds (high)

`pg_io_read_file` opens with `fopen` (which succeeds on a directory on Linux) and loops
`while ((n = fread(...)) > 0)`; the first `fread` fails with `EISDIR` and the loop ends
as if at end of file. `read_bytes` and `read_file` return `Ok([])` / `Ok("")`. The same
loop turns an `EIO` in the middle of a file into a silently truncated `Ok`.

Fix: check `ferror(f)` after the loop. Workaround in snap: the walker asks `is_dir`
before reading, so directories never reach `read_bytes`; a mid-file read error would
still go unnoticed (not testable here).

## 3. `concat` in a loop is quadratic (medium)

`a = a + part` appends in place when `a` is unique (documented in SPEC §3), but
`a = a.concat(part)` copies the whole accumulated array every time. 400 appends of
64 KiB: 13 ms with `+`, 1830 ms with `concat` (release). Both spellings mean the same, so
users cannot guess which one is linear; PERFORMANCE.md lists `xs = xs + [x]` as linear but
says nothing about `concat`. Fix: give `concat` the same in-place path as `+` (or lower
it to `+`). Workaround: snap uses `+` everywhere.

**Fixed** in the rebuilt compiler: the reproducer prints `plus 11 ms, concat 10 ms`.

## 4. `unsafe extern` to libc conflicts with system headers (medium)

The generated C includes `<sys/stat.h>` (for the runtime), so
`unsafe extern fn c_mkdir(path: Str, mode: Int32) -> Int32 = "mkdir"` emits
`extern int32_t mkdir(const char *, int32_t);`, which conflicts with the header's
`int mkdir(const char *, mode_t)`. `pg check` accepts the program; `pg run` fails in
`cc` with a C error and the generic hint about linking libraries. With `mode: UInt32`
it compiles. Suggested fix: declare externs under a private alias (or with
`__asm__("mkdir")`) so a near-miss signature cannot clash, or recognise a clash in the
C output and say which PG type to use. Workaround: `UInt32` (src/fsx.pg).

**Fixed** in the rebuilt compiler: the reproducer (with `Int32`) builds and runs. snap
keeps `UInt32`, which is `mode_t`'s actual type, so there is nothing to undo.

## 5. Last-use move into a closure that is not the last use (critical)

```pg
fn f(a: Str) -> Result[Str, Str] {
    let what = "w{a}"
    if a.is_empty() { return Err("{what}") }
    let x = Ok(a).map_err(fn(e: Str) -> Str { what + e })?
    let y = Ok(a).map_err(fn(e: Str) -> Str { what + e })?
    Ok(x + y)
}
```

segfaults when called with `"x"`. The generated C moves `what` into the first closure's
environment (`PgStr* t15 = what_2; what_2 = NULL;`) as if that capture were its last
use, so the second closure captures NULL and releasing its environment dereferences it
(`--sanitize`: "member access within null pointer of type 'struct PgStr'"). With
`return Err(what)` instead of `return Err("{what}")` the program works, and so does
`--no-moves`, so the liveness used by last-use moves is wrong when an earlier branch
reads the variable without consuming it. It hit snap's real code (the manifest decoder
reported errors through three `map_err` closures sharing one context string), first
as a segfault in a unit test. The panic message "segmentation fault (most likely a
stack overflow from too deep recursion)" pointed the wrong way.

Workaround (while the bug existed): a plain function `binfmt.ctx(r, what)` instead of
`map_err` closures capturing a context string.

**Fixed** in the rebuilt compiler: the reproducer prints `Ok("xx")`. The workaround was
removed: snap's manifest decoder, `repo.open_config`, `repo.read_index` and `restore`
are back to `map_err` closures (the decoder in exactly the shape that crashed), and the
unit tests and the integration run under `--sanitize` are clean.

## 6. valgrind reports "possibly lost" blocks (low)

`main` runs on a thread created by `pg_run_entry` (with a 256 MiB stack) that is still
running when the process exits, so its TLS block and the node allocator's 64 KiB slabs
of that thread (and of each `par_map` worker) are reported as "possibly lost". snap's
backup shows 2 blocks / 65,824 bytes single-threaded and 8 blocks / 1.2 MB with
`par_map` on 4 threads; "definitely lost" is 0 in every run. Not a leak, but every PG
program fails `valgrind --error-exitcode`. With the rebuilt compiler snap's backup on 4 threads shows 2
blocks / 65,824 bytes as well (the per-worker slabs are no longer reported); the entry
thread's blocks remain. Fix: join the entry thread (or exit from
it), free the slabs at exit, or ship a valgrind suppression file.

## 7. `pg fmt` and `|` continuations (low)

`let v = a | b << 8 |` followed by indented continuation lines is reformatted with the
continuations at the `let`'s own column, as if they were separate statements; the same
layout after `+` keeps the extra indentation. Workaround: snap splits the expression into
two statements (src/binfmt.pg, `Reader.u32`).

Fixed upstream: a line ending in `|` or `&` continues one level deeper when it is an
expression (a `let`, `var`, `return`, assignment or continuation line); a pattern
alternative `A |` in a match arm is left alone. `tests/run/fmt_continuations.pg`.

## 8. `read_bytes` copies the file twice (medium)

Reading a 65 MiB file: 77 ms and 133 MiB peak RSS in PG (release), 34 ms and 76 MiB with
Python's `open().read()`. `pg_io_read_bytes` calls `pg_io_read_file`, which grows a
buffer 8 KiB at a time, then allocates an array and `memcpy`s the whole content. Since
there is no partial read (#11), this sets the peak memory of a backup: snap's 195 MiB
benchmark tree, whose largest file is 65 MiB, peaked at about 215 MiB. Fix: `fstat` the
file, allocate the array once and `fread` into it.

**Fixed** in the rebuilt compiler: the same read takes 27 ms with a peak RSS of 68 MiB
(the README's benchmark numbers were measured again with it).

## 9. Non-UTF-8 file names become invalid `Str` values (medium)

`list_dir` builds each name with `pg_str_new` from the raw bytes. A name containing byte
0xFF prints as `bad�name`, and `n.bytes().utf8()` is `None`: the value breaks the
invariant that every `Str` is UTF-8, which the rest of the language relies on (slices,
`chars`, `chr`). `json.Text(n).stringify()` writes the raw byte, so snap's manifest for
such a tree is not valid UTF-8 JSON (Python's `json` rejects it). snap happens to
round-trip such names (the bytes pass through unchanged), but only because nothing
checks. Fix options: return names as `[UInt8]`, or escape/refuse invalid names, and
have `stringify` escape invalid bytes.

**Partly fixed** in the rebuilt compiler: `list_dir` now returns `bad\u{fffd}name`, a
valid `Str`, and `read_file` refuses non-UTF-8 content. But the replaced name does not
name the file, so `read_bytes`/`exists` on it fail: such a file cannot be read at all
from PG, and two names that differ only in invalid bytes look the same. snap now reports
it ("vanished or a dangling symbolic link, skipped") and exits with status 3, so the gap
is visible rather than silent. What is still missing is paths as bytes (`[UInt8]`).

**Fixed upstream:** names from the OS keep each bad byte b as U+10FF00 + b, and every
`Fs` path turns those characters back into bytes (SPEC, "Strings"), so a listed name opens
its file and names that differ only in bad bytes stay apart; `pg run` also passes the
program's arguments on unchanged (it used to panic on one that was not UTF-8). snap's
`fsx` now creates directories and renames through `Fs` instead of libc (whose `mkdir`
would receive the escaped bytes). End-to-end check 10 backs up and restores a tree with
`bad\xffname`, `bad\xfename`, a directory `dir\xc3` and a name holding an escape
character, compares the trees byte for byte and parses every manifest as UTF-8 JSON.

## 10. Coverage breaks with two native shims of the same name (high)

`zlib` and `crypto` (both first-party packages) each link `native/shim.c`. Under
`--coverage` both are compiled to objects named `<program>-shim`, so they share one
`.gcda` file: libgcov reports "overwriting an existing profile data with a different
checksum", then `gcov` fails with "stamp mismatch with notes file" and no report is
produced, although every test passed. Any program using both packages (snap needs
compression and SHA-256) cannot get coverage. Fix: name objects after the package
(`zlib-shim.o`, `crypto-shim.o`).

Workaround used for the numbers in the README: a scratch copy of the app whose `crypto`
dependency is a vendored copy with the file renamed to `native/crypto_shim.c`; the PG
sources measured are identical.

## 11. Missing file-system API (high for this kind of program)

`Fs` offers whole-file `read_*`/`write_*`, `append_file` (text only), `exists`, `is_dir`,
`list_dir` and `remove_file`. A backup tool also needs:

- `mkdir` (restore must create directories) and `rename` (atomic replacement of index
  and snapshot files). snap binds both to libc with `unsafe extern` (src/fsx.pg); since
  an extern cannot read `errno`, the error messages have to guess the reason from
  `exists`/`is_dir`.
- `stat`/`lstat`: without them snap cannot keep permissions or modification times, cannot
  skip unchanged files by mtime/size (it re-reads and re-hashes everything; dedup still
  stores nothing new), and cannot tell a symbolic link from its target: links are
  followed, a link cycle is stopped by a depth limit (64), a dangling link is reported
  as unreadable.
- `readlink`/`symlink`, `chmod`, `fsync` (durability of packs before the index refers to
  them).
- partial I/O (`open`, `read(n)`, `seek`, `append_bytes`): every file is read whole and
  restored by assembling it in memory first, so memory grows with the largest file.

## 12. No "did you mean" for `sorted_by_key` (low)

The prelude has `sorted()` and `sort_by_key(f)`, both returning a sorted copy.
`xs.sorted_by_key(f)` is a natural guess and gets a bare E0333 without the "did you mean"
the diagnostics give for other close names.

## 13. `std.cli` has no subcommands (low)

snap dispatches on `args[0]` by hand, builds one `cli.Spec` per command and keeps a
hand-written top-level usage text. The E0333 message for the missing method names the
type `std_cli.Spec`, the internal module name, while other messages say `std.Fs`.

Fixed upstream: `spec.command(...)` (shared options, nested commands, "did you mean",
`help_for`); snap now has one spec with eleven commands and no hand-written usage text.
Types of std modules are shown as `std.cli.Spec`
(`tests/errors/std_module_type_name.pg`).

## 14. `std.toml` cannot write TOML (low)

snap writes `config.toml` with its own TOML string quoting (`config.quote`/`render`)
and tests that the output parses back with `std.toml`.

Fixed upstream (BUGS.md 59): `Toml.stringify()` writes a document that `parse` reads
back unchanged (tested on 300 random documents), and `toml.quote` / `value_text` write
single values. snap keeps its commented template for `config.toml` but uses
`toml.quote` and `value_text` for the values; its own `quote` is gone. The round-trip
test found a crash in `toml.parse` on valid documents with 4-byte characters (BUGS.md 60).

## Smaller observations (no separate finding)

- `pg test FILE` also runs the tests of every imported package (`crypto`, `glob`, `log`,
  `zlib`): snap's 47 own test blocks show up as 73 tests (26 belong to the packages). Handy for a full check, noisy
  for a quick one; `--filter` helps.
- `log.Logger` cannot stamp each line with the current time by itself (it cannot hold a
  `Clock`); `.at(ms)` fixes one time per logger value. snap logs without timestamps.
- The verifier leaves `requires is_pow2(n)` unproved for `log2(1)` and `log2(1 << 20)`
  (literal arguments; the predicate uses `&`), see `pg verify src/main.pg`.
- `zlib.crc32` cannot continue a checksum (no `crc32_update`), so checksumming a record
  that is built in pieces needs a copy of the whole record (`slice`).
