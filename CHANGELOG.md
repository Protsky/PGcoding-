# Changelog

Entries before 0.5.0 are not described.

The format follows [Keep a Changelog](https://keepachangelog.com/); versions follow
[STABILITY.md](STABILITY.md).

## Unreleased (after 0.5.0)

### Breaking

- A call whose string-literal argument can never meet the callee's `requires` is a
  compile-time error (E0360), e.g. `pad_left_with(3, "00")`.
- An ignored `Result` is an error (E0325); `let _ = e` ignores one on purpose.
- `{{` and an empty `{}` in strings are rejected; `pg fix` rewrites them to `\{` and `\}`.
- `parse_int` and `parse_float` accept only decimal syntax (no leading whitespace, hex
  or `nan(...)`).
- `chr(n)` is the character with code point `n`.
- `Str.slice` panics when an index falls inside a UTF-8 character.
- Passing a variable `inout` and reading it in the same call is rejected (E0323).
- Refinements inside other types are refused; refined struct fields are checked on every
  change.
- Two local modules whose paths join to the same internal name are rejected instead of
  miscompiling.
- Import errors (missing module, unknown `std` module, alias imported twice, reserved
  name, internal-name clash) have their own code, E0006; E0002 is only the lexer's
  unexpected character.

### Added

- `checked_add`, `checked_sub`, `checked_mul`, `checked_pow` return `Option[Int]`.
- `main` runs on a 256 MiB stack (`PG_STACK_MB`): deep recursion no longer overflows
  debug builds first.
- `libs = ["sqlite3"]` in `pg.toml` links system libraries (dependencies need `unsafe`).
- `if let`, `while let`, the unit pattern `()`, `\u{...}` escapes, `Self` in impl
  expressions, explicit type arguments on static calls (`Page[User].from_json(j)`).
- Prelude: `xs.get(i) -> Option`, `HashMap.update`, `Int.MIN`/`MAX` for every integer type,
  `Int.pow`, `char_count`, `pad_left`/`pad_right` and their `_with` forms, `words`,
  `sort_by`, `take`/`skip`, `expect_panic`, `Float.to_fixed`, `[UInt8].utf8_lossy`.
- `std.json` keeps integers exact (`Integer` variant); `derive(Json)` round-trips `Int`.
- Verifier: the ranges of integer types are known (`UInt8` is `0..=255`, `Int` is 64
  bits, `x.to_uint8()` is in range once checked), so `x.to_int() * 1000` on a `UInt8`
  needs no overflow check.
- Verifier: constants up to 2^66 (so `Int.MIN`/`Int.MAX` in contracts can be proved);
  `char_count` and `len` of string literals are evaluated.
- Verifier: array bounds are proved and release builds drop proved checks; monotonic loop
  invariants are inferred; integer fields of literals are known.
- Tools: `pg facts` (program facts as JSON, `--compare` for change review), `pg guide`,
  `pg test --filter`, `pg query calls`/`members`, LSP call hierarchy, MCP resources (the
  language card and docs), `pg mcp` tools `pg_facts`, `pg_guide`, `pg_doc`.
- Property tests generate struct parameters field by field and shrink them.
- `pg run --profile` measures CPU time instead of inferring it from the sample count
  (the kernel delivers samples every ~4 ms, not every 1 ms); closures show as
  `<closure main.main:12>` in profiles and stack traces.

### Changed (performance)

- `[Float]` sorts with a typed merge sort, like `[Int]`.
- `split` and `lines` about 25% faster (no push overhead, shared one-character pieces).
- An array literal of literals (every `const` array) is built once and shared;
  copy-on-write copies it for whoever changes it (a table read in a loop: 2 s -> 9 ms).
- Iterator chains over arrays fuse into one loop (17x on the pipeline benchmark).
- Enum nodes, small strings and small arrays come from per-size free lists; enums with
  plain payloads are values (binarytrees 1.27 s -> 0.77 s).
- `xs = xs + ys` appends in place when `xs` is unique; closures take consumed parameters
  owned, so folds with an array accumulator are linear.
- `Map` is a balanced AA tree; `HashMap` keeps a hash tag per slot; `[Int]` has a typed
  sort; array element access uses a constant element size.
- One-byte ASCII strings are immortal; `for line in s.lines()` streams.

### Fixed

- `sort` followed by `push` could overflow the heap (scratch buffer capacity).
- Every runtime allocation is checked.
- `==` follows IEEE for NaN inside `Option`, `Result` and boxed enums.
- Struct literal fields are evaluated in the order written; the index of a compound
  assignment is evaluated once.
- `--link` flags go after a package's `link` files, so `--link -lsqlite3` links.
- The compiler runs on a 256 MiB thread stack (debug builds overflowed Windows' 1 MiB
  stack); the Windows language server no longer hangs.
- Diagnostics: every independent error is reported; failed `requires` points at the
  call; prelude panics point at the caller's line; many hints for habits from other
  languages.
