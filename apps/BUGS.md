# Bugs found by the validation programme

Each entry: where it was found, severity, root cause, fix (commit), regression test.
Findings of phase 0 are in [FINDINGS.md](FINDINGS.md); each app keeps its own
`FINDINGS.md` with reproducers under `<app>/repro/`.

Severity: **critical** = wrong code, crash, memory error or hang; **high** = valid
program rejected or an unusable slowdown; **medium** = missing API or misleading
diagnostic with a workaround; **low** = friction.

| # | Found by | Severity | Kind | Finding | Status |
|---|---|---|---|---|---|
| 1 | package agents | high | verifier | Verification takes minutes on programs with many bitwise operations | fixed: per-component unsat check, lemma filter (`src/verify.rs`), 11 min -> 2.7 s |
| 2 | package agents | high | checker | `[0x0b].repeat(3)` does not take the expected element type | fixed b225bf7, `tests/run/array_literal_expected.pg` |
| 3 | package agents | medium | tooling | `pg fmt --check` said "not formatted" for a file that does not parse, and `pg fmt` reindented it | fixed: the parse error is reported and the file left as it is (`fmt_rejects_unparsable` in `tests/e2e.rs`); type errors stay `pg check`'s job, as with rustfmt and gofmt |
| 4 | png package | medium | checker | a `const` cannot hold a struct literal (E0370) | fixed c6de7cd, `tests/run/const_struct.pg` |
| 5 | packages | medium | checker | struct literal through a type alias rejected | fixed 82afba9, `tests/run/alias_struct_literal.pg` |
| 6 | packages | medium | checker | closure whose body ends in a statement rejected | fixed 82afba9, `tests/run/closure_unit_body.pg` |
| 7 | packages | medium | parser | nested tuple patterns not supported | fixed 9bfd4ea, `tests/run/nested_tuple_patterns.pg` |
| 8 | packages | low | parser | a condition cannot continue on the next line with `&&`/`||`/`.` | fixed 2b71b47, `tests/run/multiline_conditions.pg` |
| 9 | packages | low | tooling | tests cannot use files or the clock | fixed 82afba9: `test "x" (io: Io)` |
| 10 | (fuzz) | high | verifier | a random 60-function program took 11 min to verify | fixed with #1 |
| 11 | web package | medium | std | `std.http` answered HEAD with the body and the client expected one | fixed: head only, client reads no body for HEAD/1xx/204/304; `tests/run/stdlib.pg`, `std/http.pg` test "bodiless responses" |
| 12 | coordinator (while fixing #13) | high | codegen | `unsafe extern fn c_abs(x: Int) -> Int = "llabs"` (the SPEC §11 example) is a C compile error with GCC: the prototype conflicts with `<stdlib.h>` | fixed: externs declared as `pgx_NAME` with `__asm__` label (`PG_SYMBOL`), `tests/run/extern_values.pg` |
| 13 | packages | medium | checker | `unsafe extern` functions cannot be function values (E0318) | fixed: eta-expanded to a closure, `tests/run/extern_values.pg` |
| 14 | coordinator (profiling Map) | critical | runtime/codegen | `pg run --profile` segfaults at exit on a recursive workload with runtime calls: the SIGPROF handler walks shadow-stack frames that GCC -O3 published before initializing, or whose slot was reused after inlining | fixed: `PG_FRAME_FENCE` (compiler signal fences) around frame push/pop in profile builds; confirmed by building the same C with and without fences (3/3 crashes without, 0/3 with); `tests/trace/hot_recursive.pg` in e2e `profiler` |
| 15 | coordinator | high | std performance | `Map.remove` rebalanced every node on the path | improved: AA deletion rebalances only on a level drop, `del_min`; `tests/run/map_remove_model.pg` (model check). Remaining gap vs Rust BTreeMap: find 3.7x, remove 6-8x (KNOWN_LIMITATIONS) |
| 16 | snap #5, tracker #4 | critical | codegen (last-use moves) | a local read in `"{x}"` on an early-return path, then captured by two closures (or by one closure in a loop): the first capture *moved* the string, the second got NULL, segfault | fixed: the interpolation's read left a pending move in `move_cands` that the capture consumed; pending moves are cleared at each statement and captures never consume one (`src/codegen.rs`); no other program's moves changed (emit-c of bench, awfy, tests/run, apps compared); `tests/run/capture_after_interp_return.pg` |
| 17 | tracker #4 | medium | runtime diagnostics | every segfault was reported as "most likely a stack overflow" | fixed: the handler checks the fault address against the thread's stack (glibc) and says "stack overflow" or "not a stack overflow ... run with --sanitize"; e2e `segv_message` |
| 18 | kvd #1 | critical | runtime (language guarantee) | `read_file` and `TcpConn.read` returned `Str`s holding non-UTF-8 bytes, contrary to SPEC ("every Str stays valid UTF-8"): `slice` panicked, `chars()` miscounted | fixed: `read_file` errs on invalid UTF-8; `TcpConn.read` peeks so a split character stays whole and replaces invalid bytes; args/env/file names/stdin/proc output/C strings made valid with U+FFFD; new `TcpConn.read_bytes`/`write_bytes`; `tests/run/text_boundaries.pg` |
| 19 | kvd #2 | critical | std | any request whose body starts with a byte 0x80-0xBF crashed a `std.http` server (panic in `slice`) | fixed: the server reads bytes, answers 415/413/400; client errs on non-UTF-8; `tests/run/http_robust.pg` |
| 20 | snap #3 | high | performance | `buf = buf.concat(part)` in a loop was quadratic (copied every time), `buf = buf + part` linear | fixed: `concat` lowers to `+` in the checker, in-place append; 1750 ms -> 12 ms on the repro |
| 21 | snap #1 | critical | runtime | `write_file`/`write_bytes`/`append_file` returned `Ok` on a full disk (fwrite/fclose results ignored): silent data loss | fixed: `pg_write_all` checks fwrite, fflush, fclose; e2e `write_errors_reported` (/dev/full) |
| 22 | snap #2 | high | runtime | `read_file`/`read_bytes` of a directory returned `Ok` empty; an I/O error mid-file gave a truncated `Ok` | fixed: `ferror` checked; `tests/run/fs_read_errors.pg` |
| 23 | snap #8 | low | performance | `read_bytes` copied the file twice | fixed: reads into the array |
| 24 | tracker #1 | high | package | `sqlite` truncated text at U+0000 on bind and read | fixed: length-carrying bind (`sqlite3_bind_text64`) and column copy; package test "text keeps every character" |
| 25 | kvd #7 | high | codegen (compile time) | a constant array used at several places was expanded inline at each (one push per element): 2.9 MB of C, `gcc -O3` ran for minutes | fixed: one builder function per distinct literal, scalars from static data (`const_array` in `src/codegen.rs`); release build 0.25 s; e2e `const_table_emitted_once` |
| 26 | tracker #10 | medium | tooling | a segfault in one `test` block ended the whole `pg test` run with no summary | fixed: one child process per test (`pg_test_spawn`), crash reported as that test's failure; e2e `test_crash_isolated` |
| 27 | tracker #6 | low | missing API | no clock finer than a millisecond | added `Clock.now_ns()`; `tests/run/clock_ns.pg` |
| 28 | tracker #8 | low | std | `DateTime.iso()` drops zero milliseconds, so its texts do not sort in time order | added `iso_ms()` (fixed width), documented on `iso()`; std/time.pg tests |
| 29 | tracker #3 | low | diagnostics | `exists`/`forall` used as names gave "expected bound variable, found `(`" without saying they are reserved | help names the reserved word; `tests/errors/keyword_*.pg` with the new `// help:` check |
| 30 | tracker #2, #9 | medium | package | `sqlite` errors were text only (busy/constraint told apart by matching strings), no busy timeout; every call prepared its statement again (2.5 us per key lookup vs 1.3 us in Python) | `Db.error_code()`, `busy_timeout(ms)`, `BUSY`/`CONSTRAINT`/... constants; per-connection cache of 32 prepared statements in the shim: 0.61 us per lookup; package tests "error codes", "a repeated statement is reused" |
| 31 | snap #1, #2 | - | - | re-run on the current compiler: both repros now give `Err` (fixed by #21, #22) | - |
| 32 | snap #11, colq #1 | high | missing API | `Fs` had no mkdir/rename/stat/symlink/chmod/fsync/partial reads: apps needed C | added `create_dir`, `create_dir_all`, `remove_dir`, `rename`, `stat`/`lstat` (`FileInfo`), `symlink`, `read_link`, `set_mode`, `sync`, `truncate`, `read_range`; `tests/run/fs_ops.pg` (also under ASan) |
| 33 | snap #12 | low | diagnostics | no "did you mean" for prelude functions called as methods (`sorted_by_key`) | prelude functions whose first parameter takes the receiver are candidates; `tests/errors/method_suggest_prelude_fn.pg` |
| 34 | colq #8 | medium | performance (+ latent correctness) | `Float.to_str` ~975 ns (3 snprintf + 2 strtod); validating the replacement found it was not the shortest text for 46 powers of two | Ryu (`pg_ryu_d2d`), 46 ns; 6M values equal to Python `repr`, the no-`__int128` path (tcc) identical; `tests/run/float_shortest.pg` |
| 35 | snap #6, tracker #7, colq #6 | low | runtime/tooling | valgrind reported "possibly lost" blocks for every PG program (the entry thread's TLS, alive at exit; slab interiors), failing `--error-exitcode` | under valgrind (`LD_PRELOAD` has vgpreload) `main` runs on the process stack and slabs are off; e2e `valgrind_clean` (debug and release, with `par_map`) |
| 36 | snap #10 | high | tooling | `pg test --coverage` failed when two linked C files share a name (two packages' `native/shim.c`): their `.gcda` files collided | under `--coverage` each C file is compiled to its own object first; e2e `coverage_two_shims` (fails on the old compiler) |
