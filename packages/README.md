# First-party packages

Libraries that are not part of the standard library. Each is an ordinary PG package (a
`pg.toml` and a `src/lib.pg`), and each is tested by `tests/pkg_libs.rs`: its own `test`
blocks and a program that uses it.

**Bindings to C libraries.** A small C shim in `native/` wraps the library; the library
must be installed on the system.

| Package | What it does | System library | Grants it needs |
|---|---|---|---|
| [`sqlite`](sqlite/src/lib.pg) | SQL databases: `open`, `open_memory`, `exec`, `execute` and `query` with `?` parameters | SQLite 3 (`libsqlite3-dev`) | `unsafe`, `fs` |
| [`zlib`](zlib/src/lib.pg) | `compress`, `decompress`, `crc32`, `adler32` on byte arrays | zlib (`zlib1g-dev`) | `unsafe` |
| [`compress`](compress/src/lib.pg) | xz (LZMA2) and bzip2, with a decompression size limit | liblzma, libbz2 (`liblzma-dev`, `libbz2-dev`) | `unsafe` |
| [`crypto`](crypto/src/lib.pg) | SHA-2, SHA-1, MD5, HMAC, AES-256-GCM, PBKDF2, random bytes, constant-time compare | OpenSSL 3 (`libssl-dev`) | `unsafe`, `rand` |
| [`tls`](tls/src/lib.pg) | HTTPS client (TLS 1.2+, certificates checked against the system store and the host name) | OpenSSL 3 (`libssl-dev`) | `unsafe`, `net` |
| [`png`](png/src/lib.pg) | decode and encode PNG images as 8-bit RGBA | libpng (`libpng-dev`) | `unsafe` |
| [`xml`](xml/src/lib.pg) | XML into a tree (entity-expansion attacks refused, no external entities), queries, writing | expat (`libexpat1-dev`) | `unsafe` |
| [`yaml`](yaml/src/lib.pg) | YAML 1.2 reading (anchors, merge keys, several documents) and writing | libyaml (`libyaml-dev`) | `unsafe` |

**Written in PG.** No C code and nothing to install.

| Package | What it does | Grants it needs |
|---|---|---|
| [`web`](web/src/lib.pg) | web framework on `std.http`: router with `:params` and `*wildcards`, 404/405/HEAD/OPTIONS, middleware, JSON, forms, cookies, CORS; `handle` serves a request without sockets, for tests | `net` |
| [`uuid`](uuid/src/lib.pg) | UUIDs (RFC 9562): parse, format, random v4, time-ordered v7 | `rand`, `clock` |
| [`datetime`](datetime/src/lib.pg) | dates, ISO weeks, durations (`P1DT2H`), fixed UTC offsets, RFC 3339 times that keep their offset | none |
| [`stats`](stats/src/lib.pg) | mean, median, quantiles, variance, skewness, correlation, regression, a mergeable running accumulator | none |
| [`matrix`](matrix/src/lib.pg) | dense `Float` matrices: products, LU solve, determinant, inverse, QR least squares, Cholesky | none |
| [`graph`](graph/src/lib.pg) | BFS, DFS, topological sort, Dijkstra, components, Tarjan SCC, Kruskal, union-find | none |
| [`diff`](diff/src/lib.pg) | Myers diff on any hashable arrays, unified diffs, applying and reversing patches | none |
| [`markdown`](markdown/src/lib.pg) | Markdown to HTML: CommonMark (651 of the 652 spec examples) plus GitHub tables, strikethrough and autolinks; unsafe URLs dropped | none |
| [`template`](template/src/lib.pg) | Mustache templates over `std.json` values (passes the official spec): sections, partials, delimiters | none |
| [`semver`](semver/src/lib.pg) | semantic versions and requirements (`^`, `~`, ranges, `\|\|`), checked against node-semver | none |
| [`log`](log/src/lib.pg) | structured logging: levels, fields, logfmt or JSON lines | `console` |
| [`term`](term/src/lib.pg) | colors and styles with a no-color switch, tables, progress bars, spinners | none |
| [`glob`](glob/src/lib.pg) | glob patterns (`*`, `**`, `?`, `[a-z]`, `{a,b}`); `glob.walk` matches files in a directory tree | `fs` (only for `glob.walk`) |
| [`config`](config/src/lib.pg) | `.env` files (quotes, `${VAR}` expansion) and INI files with typed getters; errors name the line | none |

They are listed in [`index.toml`](index.toml), which the compiler carries: `pg search`
lists them, and

```
pg add sqlite
```

adds one, as a git dependency on this repository with `dir`, the package's directory
inside it (only that directory is fetched), and the grants the index lists. It is the
same as

```
pg add sqlite --git https://github.com/Protsky/PGcoding- --dir packages/sqlite --allow unsafe,fs
```

and adds to `pg.toml`

```toml
[dependencies]
sqlite = { git = "https://github.com/Protsky/PGcoding-", dir = "packages/sqlite", allow = ["unsafe", "fs"] }
```

and `pg.lock` pins the commit. Then:

```pg
import sqlite

fn main(io: Io) {
    let db = sqlite.open_memory().unwrap()
    db.exec("create table t (x integer)").unwrap()
    let _ = db.execute("insert into t values (?)", [sqlite.Int(41)]).unwrap()
    io.println(db.query("select x + 1 from t", []).unwrap().rows())
    db.close()
}
```

`pg bindgen header.h` writes the `unsafe extern` declarations for any other C library;
a package around them follows the same layout.
