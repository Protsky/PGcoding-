# colq: findings about PG

Problems found while building colq, each with a minimal program under `repro/`. The
commands are run from `apps/colq`, with `pg` meaning `../../target/release/pg`. All of
them were checked against the current compiler, std and docs on this machine.

No compiler crashes, wrong-output bugs, C compiler errors, sanitizer reports or hangs
came up. The memory errors seen during development (a double `fclose`, and nulls lost
when an empty column was appended) were mistakes in colq, not in PG, and are fixed.

| # | kind | severity | finding | repro |
|---|------|----------|---------|-------|
| 1 | missing API | medium | `Fs` reads and writes whole files only: no handles, partial reads, seek, byte appends or temporary files, so streaming I/O needs C | `repro/01_fs_whole_file_only.pg` |
| 2 | missing API | low | `Float` has no `to_bits` / `from_bits`, so a binary format cannot store doubles without C | `repro/02_no_float_bits.pg` |
| 3 | missing API | low | no wrapping shift-left or logical shift-right; `<<` panics on lost bits, and std keeps private `lsr`/`shl` helpers | `repro/03_no_wrapping_shift.pg` |
| 4 | tooling bug | low | FIXED: `pg bindgen` refused `uint8_t *buf, int64_t len` ("only [Int] and [Float] can be inout"), although `extern` supports `inout [UInt8]` | `repro/04_bindgen_inout_bytes.pg` (+ `.h`) |
| 5 | missing API | low | `collections.Heap` needs `T: Ord`; there is no heap with a run-time comparator, as `sort_by` has for arrays | `repro/05_heap_no_comparator.pg` |
| 6 | runtime bug | low | every PG executable fails `valgrind --leak-check=full --error-exitcode=N`: 288 bytes of the entry thread's TLS are "possibly lost"; without the undocumented `PG_NO_SLAB=1` every node slab is reported too | `repro/06_valgrind_possibly_lost.pg` |
| 7 | diagnostics | low | `import m.{A}` gives "expected module name, found `{`" with no hint that names must be qualified | `repro/07_selective_import_message.pg` |
| 8 | performance | medium | `Float.to_str` takes about 1 µs for values that need 16-17 digits (9.5x Rust's shortest round trip); it is 22% of a 100,000-group GROUP BY | `repro/08_float_to_str_slow.pg` |

## 1. `Fs` is whole-file only (missing API, medium)

The documented `Fs` methods are `read_file`, `write_file`, `append_file` (Str),
`read_bytes`, `write_bytes`, `remove_file`, `exists`, `is_dir` and `list_dir`. colq
needs three things they cannot do:

- read a CSV a chunk at a time, since the spec requires never holding the whole CSV;
- read the trailer, the footer and then single column chunks of a `.colq` file at their
  offsets;
- write sorted runs to temporary files and read them back a page at a time (the
  external sort).

`std.csv` also parses only a whole `Str`. The repro shows that reading the last 4 bytes
of a 64 MB file raises the peak RSS from 3 MB to 67 MB.

**Root cause (guess):** the capability API was designed around whole-file convenience
calls; there is no file-handle type that can live within a capability.

**Workaround:** `native/fileio.c` (80 lines: fopen/fread/fwrite/fseek/mkstemp) is linked
through `pg.toml`'s `link`, behind `unsafe extern` declarations in `src/fileio.pg`, whose
functions still take `Fs` so that callers need the capability. A handle is a `CPtr`, so
closing is manual. One of colq's own bugs, a double close, came from that and was caught
by ASan.

## 2. No `Float.to_bits` / `Float.from_bits` (missing API, low)

SPEC §8 lists no way to reinterpret a `Float` as its 64 bits or back, and there is no
bit cast. A binary column format (or any hashing of floats) needs it.

**Workaround:** `colq_f64_bits` / `colq_f64_from_bits` in `native/fileio.c` (a
`memcpy`), called through `unsafe extern`.

Fixed upstream: `x.to_bits()` and `Float.from_bits(n)`; colq's C helpers are gone.

## 3. No wrapping or logical shifts (missing API, low)

As documented, `<<` panics when bits are lost and `>>` is arithmetic. That makes
little-endian decoding (`v << 8 | byte` overflows on the eighth byte), varint decoding
(the tenth byte holds bit 63) and zigzag decoding awkward. std itself defines private
helpers `lsr` and `shl` in `std/random.pg`.

**Workaround:** in `src/bytes.pg`, `v.wrapping_mul(256) | b` replaces `v << 8 | b`; the
63rd bit of a varint is set with `| Int.MIN`; zigzag uses `x.wrapping_add(x) ^ (x >> 63)`,
and its inverse `((z >> 1) & Int.MAX) ^ (0 - (z & 1))` masks off the sign extension that
an arithmetic `>>` brings in.

Fixed upstream: `wrapping_shl`, `logical_shr` (and `count_ones`, `leading_zeros`,
`trailing_zeros`); colq's `u64` decoding and zigzag use them. `tests/run/bit_ops.pg`.

## 4. bindgen does not bind writable byte buffers (tooling bug, low)

The extern table (SPEC, "inout [UInt8] … `uint8_t *` and `int64_t` length; C may change
elements") supports exactly what `fread` into a buffer needs, and a hand-written
declaration works (colq uses one). `pg bindgen` maps only `const T *` + length to `[T]`
and rejects `uint8_t *` + length with "C may write to it; only [Int] and [Float] can be
inout". The message contradicts the SPEC's own table.

**Workaround:** the declarations in `src/fileio.pg` are written by hand.

Fixed upstream: bindgen binds `T *` + length as `inout [T]` for every fixed-width
element type (`uint8_t *buf, size_t len` is `inout buf: [UInt8]`); the e2e `bindgen`
test binds and calls a C function that fills a byte buffer and one that changes an
`int32_t` array. colq keeps its hand-written externs: `colq_read` takes the count
separately from the buffer, which bindgen does not pair.

## 5. `Heap` has no comparator variant (missing API, low)

A k-way merge orders run heads by an ORDER BY that is known only at run time (several
keys, ASC/DESC, NULLS FIRST/LAST, types). `Heap[T: Ord]` would need every element to
carry the key specification for its `cmp`. Arrays have `sort_by`, but no `heap_by`
exists.

**Workaround:** a small binary heap of run indices with an explicit comparator in
`src/sort.pg` (`Merger.heap_push` / `sift_down`). The Rust baseline uses the same heap,
so the comparison stays like for like.

Fixed upstream: `collections.heap_by(cmp)` (`HeapBy`, with `replace_top`). colq keeps
its own merger heap, which the Rust baseline mirrors.

## 6. Valgrind reports "possibly lost" memory for every PG program (runtime bug, low)

`pg build --release` of a hello-world program, then
`valgrind --leak-check=full --error-exitcode=9`, exits with 9: "288 bytes in 1 blocks are
possibly lost", allocated by `pthread_create` from the runtime's `main`. The program runs
on a second thread, which calls `exit`, while the first waits in `pthread_join`. So the
thread's TLS block is never reclaimed, and valgrind counts "possibly lost" as an error by
default.

Real programs also show every 64 KB node slab as "possibly lost" (1.8 MB for a colq
join query), because slabs are never freed by design and only interior pointers to them
remain. `PG_NO_SLAB=1` turns the slabs off; it is mentioned only in a comment in
`tests/memcheck_pools.sh`, not in SPEC or PERFORMANCE.

**Workaround:** colq's valgrind runs use `PG_NO_SLAB=1` and check that "definitely lost",
"indirectly lost", invalid reads/writes and uninitialised-value errors are all zero.
With that setting, the only remaining record is the 288-byte one, which is ignored.

## 7. Unhelpful error for selective imports (diagnostics, low)

`import std.collections.{Heap}` gives `error[E0100]: expected module name, found {`.
PG deliberately has no selective imports (SPEC: `import a.b` binds `b`), but the message
does not say that, nor suggest `collections.Heap` or `import ... as`.

**Workaround:** every cross-module name in colq is qualified (`types.TInt`, `ast.EBin`,
and so on).

Fixed upstream: the error now says that PG imports modules only and shows
`collections.Heap`; `tests/errors/selective_import.pg`.

## 8. `Float.to_str` is slow for 16-17 digit values (performance, medium)

`pg_show_Float` (runtime/pg_runtime.h) has fast paths for integral values and for values
with at most six decimals. Otherwise it searches for the shortest round-trip form with
`snprintf("%.15g")` plus `strtod`, then `"%.16g"` plus `strtod`, then a final `snprintf`.
That is about 975 ns per value on this machine, against about 100 ns for Rust's
`format!("{:?}")` and 265 ns for a single `snprintf("%.17g")`.

In colq, the averages of a 2M-row GROUP BY with 100,000 groups spend 22% of the query
in float formatting (`pg run --profile`). That is about 74 ms of the 139 ms by which colq
trails the Rust version of the same query, which prints the same digits.

**Root cause:** formatting a typical computed double costs three printf calls and two
strtod calls. A shortest-digits algorithm (Ryu, Schubfach, Grisu with fallback) would do
it in one pass.

**Workaround:** none in colq. The exact shortest text is part of the output contract
and of the SQLite differential test.
