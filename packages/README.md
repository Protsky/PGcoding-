# First-party packages

Libraries that are not part of the standard library, because they wrap a C library that
must be installed on the system. Each is an ordinary PG package (a `pg.toml` and a
`src/lib.pg`) with a small C shim in `native/`, and each is tested by
`tests/pkg_libs.rs`.

| Package | What it does | System library | Grants it needs |
|---|---|---|---|
| [`sqlite`](sqlite/src/lib.pg) | SQL databases: `open`, `open_memory`, `exec`, `execute` and `query` with `?` parameters | SQLite 3 (`libsqlite3-dev`) | `unsafe`, `fs` |
| [`zlib`](zlib/src/lib.pg) | `compress`, `decompress`, `crc32`, `adler32` on byte arrays | zlib (`zlib1g-dev`) | `unsafe` |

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
