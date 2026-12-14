# Case study: binding real C libraries with `pg bindgen`

`pg bindgen` was run, unchanged, on three system headers: zlib 1.3, SQLite 3.45 and
glibc's `math.h`. The goal was to see how far the generated bindings go before a C shim
is needed, and whether the safety story still holds at the boundary.

| Header | Functions bound | Not bound | Usable as generated |
|---|---|---|---|
| `zlib.h` | 77 | 4 (`gzprintf`, variadic, and 3 others listed in the file) | checksums yes; `compress`/`uncompress` no (see below) |
| `sqlite3.h` | 238 | 56 | open, prepare, step, integer bind and columns yes; text no |
| `math.h` | 0 | 1 | only with `--also .../bits/mathcalls.h` (then 70 functions) |

The bindings in this directory were generated with:

    pg bindgen /usr/include/zlib.h -o zlib.pg
    pg bindgen /usr/include/sqlite3.h -o sqlite3.pg
    pg bindgen native/sqlite_text.h -o sqlite_text.pg

## Programs

| File | What it shows | Run |
|---|---|---|
| `crc.pg` | zlib's `crc32` against a CRC-32 written in PG, over five inputs: they agree | `pg run --link -lz crc.pg` |
| `db.pg` | an in-memory SQLite table filled through a prepared statement with bound integers, then `count`/`sum` | `pg run --link -lsqlite3 db.pg` |
| `words.pg` | text in and out of SQLite through bound parameters (no SQL built from strings), via a two-function C shim | `pg run --link native/sqlite_text.c --link -lsqlite3 words.pg` |

All three give the expected output (`db.pg`: `count 334 sum 111277611`, checked in
Python). `words.pg` built with `pg build` runs clean under `valgrind --leak-check=full`.

## What the generated bindings cannot express

1. **Output byte buffers.** `compress(Bytef *dest, uLongf *destLen, ...)` binds `dest` as
   an opaque `CPtr`, and a hand-written `inout dest: [UInt8]` is E0209: `inout` arrays may
   only be `[Int]` or `[Float]`. Every API that fills a caller's buffer (`compress`,
   `uncompress`, `read`, `recv`, `sqlite3_blob_read`) needs a C shim today. Allowing
   `inout [UInt8]` (pointer plus length, C may change elements, not the length, as for
   `[Int]`) would cover them.
2. **`const unsigned char *` results.** `sqlite3_column_text` returns one and is bound
   as `CPtr`, with no way to read it from PG. Treating `const unsigned char *` like
   `const char *` (a copied `Str`) would make text columns work.
3. **Destructor callbacks.** `sqlite3_bind_text(stmt, i, text, n, void (*)(void *))` is
   not bound, because the callback is not followed by a `void *` context. SQLite's own
   idiom passes the constant `SQLITE_TRANSIENT` there. Without it, the only way to put
   text in a query from PG is to build SQL strings, which invites injection; the shim in
   `native/sqlite_text.c` is four lines.
4. **`int *` out-parameters** (`frexp(double, int *)`): bound as `CPtr` because `int` is
   `Int32` and `inout` takes only `Int`, `Float` and `Bool`.
5. **`math.h` binds nothing.** Its functions are declared in `bits/mathcalls.h`, so the
   output is constants only, with no hint that `--also` is needed. A note in the output
   ("0 functions; the header includes N others that declare functions: try `--also`")
   would help. `float` functions (`sinf`) are refused with a clear reason.

## The capability audit at the boundary

`pg audit` lists every `unsafe extern`, but it labelled a module whose only items are
externs "pure: cannot touch files, network, clock or console". A module declaring
`unsafe extern fn c_remove(path: Str) -> Int32 = "remove"` deletes files with no `Io`
in sight. This branch changes that line for modules with externs to "none through `Io`,
but its unsafe extern functions run C code, which can do anything" (`src/tools.rs`,
test in `tests/audit_ext.rs`).

Two further findings, reported in `notes/FOR_COMPILER_SESSION.md`:

- The audit prints module `sqlite_text` as `sqlite.text`, because it turns the internal
  prefix back into a path by replacing `_` with `.`.
- That prefix is the cause of a real miscompilation: `a/b.pg` and `a_b.pg` both get the
  prefix `a_b`, so importing both silently binds the second name to the first module.
  Repro: `notes/repros/module_prefix_collision/`.
