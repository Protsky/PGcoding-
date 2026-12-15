//! `libs = ["z"]` in a manifest links a system library, so a package that wraps one
//! builds with plain `pg run`; a malformed entry or a dependency without `unsafe` is
//! refused.

use std::process::Command;

fn pkg(dir: &std::path::Path, name: &str, extra: &str, main: &str) {
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("pg.toml"),
        format!(
            "[package]\nname = \"{}\"\nversion = \"0.1.0\"\n{}",
            name, extra
        ),
    )
    .unwrap();
    std::fs::write(dir.join("src/main.pg"), main).unwrap();
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pg_libs_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

// zlib is not linked by default, so this only builds if `libs` reaches the linker
const USES_COS: &str = "unsafe extern fn zlib_version() -> Str = \"zlibVersion\"\n\nfn main(io: Io) {\n    io.println(zlib_version())\n}\n";

#[test]
fn a_manifest_links_a_system_library() {
    let d = tmp("ok");
    pkg(&d, "app", "libs = [\"z\"]\n", USES_COS);
    let out = Command::new(env!("CARGO_BIN_EXE_pg"))
        .arg("run")
        .arg(d.join("src/main.pg"))
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{}", err);
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("1."));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn flags_are_not_library_names() {
    let d = tmp("flag");
    pkg(&d, "app", "libs = [\"-lz\"]\n", USES_COS);
    let out = Command::new(env!("CARGO_BIN_EXE_pg"))
        .arg("check")
        .arg(d.join("src/main.pg"))
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(err.contains("`libs` entries"), "{}", err);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_dependency_needs_unsafe_for_libs() {
    let d = tmp("dep");
    pkg(
        &d.join("wrap"),
        "wrap",
        "libs = [\"z\"]\n",
        "fn main(io: Io) { }\n",
    );
    std::fs::write(d.join("wrap/src/wrap.pg"), "pub fn one() -> Int { 1 }\n").unwrap();
    pkg(
        &d.join("app"),
        "app",
        "\n[dependencies]\nwrap = { path = \"../wrap\" }\n",
        "import wrap.wrap\n\nfn main(io: Io) {\n    io.println(\"{wrap.one()}\")\n}\n",
    );
    let out = Command::new(env!("CARGO_BIN_EXE_pg"))
        .arg("run")
        .arg(d.join("app/src/main.pg"))
        .current_dir(d.join("app"))
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{}", err);
    assert!(err.contains("E0601"), "{}", err);
    let _ = std::fs::remove_dir_all(&d);
}

fn repo() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Whether the C compiler can link `-lNAME` (the library's development files are there).
fn can_link(name: &str) -> bool {
    let d = tmp(&format!("link_{}", name));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("t.c"), "int main(void) { return 0; }\n").unwrap();
    let ok = Command::new("cc")
        .arg(d.join("t.c"))
        .arg("-o")
        .arg(d.join("t"))
        .arg(format!("-l{}", name))
        .output()
        .is_ok_and(|o| o.status.success());
    let _ = std::fs::remove_dir_all(&d);
    ok
}

/// An application that depends on one of the packages in `packages/` by path.
fn use_package(name: &str, allow: &str, main: &str) -> (bool, String) {
    let d = tmp(&format!("use_{}", name));
    let p = repo().join("packages").join(name);
    pkg(
        &d,
        "app",
        &format!(
            "\n[dependencies]\n{} = {{ path = \"{}\", allow = [{}] }}\n",
            name,
            p.display().to_string().replace('\\', "/"),
            allow
        ),
        main,
    );
    let out = Command::new(env!("CARGO_BIN_EXE_pg"))
        .arg("run")
        .current_dir(&d)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&d);
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr),
    )
}

fn package_tests(name: &str) -> (bool, String) {
    let dir = repo().join("packages").join(name);
    let out = Command::new(env!("CARGO_BIN_EXE_pg"))
        .args(["test", "src/lib.pg"])
        .current_dir(&dir)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(dir.join(".pg"));
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr),
    )
}

#[test]
fn zlib_package() {
    if !cfg!(unix) || !can_link("z") {
        return;
    }
    let (ok, out) = package_tests("zlib");
    assert!(ok, "{}", out);
    let (ok, out) = use_package(
        "zlib",
        "\"unsafe\"",
        "import zlib\n\nfn main(io: Io) {\n    let text = \"abc\".repeat(1000)\n    let z = zlib.compress(text.bytes())\n    io.println(\"{z.len() < 100} {zlib.decompress(z).unwrap().utf8() == Some(text)}\")\n}\n",
    );
    assert!(ok && out.starts_with("true true"), "{}", out);
}

#[test]
fn sqlite_package() {
    if !cfg!(unix) || !can_link("sqlite3") {
        return;
    }
    let (ok, out) = package_tests("sqlite");
    assert!(ok, "{}", out);
    let (ok, out) = use_package(
        "sqlite",
        "\"unsafe\", \"fs\"",
        "import sqlite\n\nfn main(io: Io) {\n    let db = sqlite.open_memory().unwrap()\n    db.exec(\"create table t (x integer)\").unwrap()\n    let _ = db.execute(\"insert into t values (?)\", [sqlite.Int(41)]).unwrap()\n    let r = db.query(\"select x + 1 as y from t\", []).unwrap()\n    let k = \"y\"\n    io.println(\"{r.get(0, k)}\")\n    db.close()\n}\n",
    );
    assert!(ok && out.contains("Some(Int(42))"), "{}", out);
}

/// `dir` takes a package from a subdirectory of a git repository; a `dir` that leaves the
/// repository is refused.
#[test]
fn git_dependency_in_a_subdirectory() {
    let git_ok = Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !git_ok {
        return;
    }
    let d = tmp("gitdir");
    let mono = d.join("mono");
    pkg(&mono.join("packages/greet"), "greet", "entry = \"src/lib.pg\"\n", "");
    std::fs::write(
        mono.join("packages/greet/src/lib.pg"),
        "pub fn hi() -> Str { \"hi from a subdirectory\" }\n",
    )
    .unwrap();
    for args in [
        &["init", "-q"][..],
        &["add", "-A"],
        &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "init"],
    ] {
        assert!(Command::new("git").current_dir(&mono).args(args).status().unwrap().success());
    }
    pkg(
        &d.join("app"),
        "app",
        "",
        "import greet\n\nfn main(io: Io) {\n    io.println(greet.hi())\n}\n",
    );
    let pg = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_pg"))
            .args(args)
            .current_dir(d.join("app"))
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr),
        )
    };
    let url = format!("file://{}", mono.display());
    let (ok, out) = pg(&["add", "greet", "--git", &url, "--dir", "../outside"]);
    assert!(!ok && out.contains("`dir`"), "{}", out);
    let (ok, out) = pg(&["add", "greet", "--git", &url, "--dir", "packages/greet"]);
    assert!(ok, "{}", out);
    let (ok, out) = pg(&["run"]);
    assert!(ok && out.contains("hi from a subdirectory"), "{}", out);
    let lock = std::fs::read_to_string(d.join("app/pg.lock")).unwrap();
    assert!(lock.contains("?dir=packages/greet"), "{}", lock);
    let _ = std::fs::remove_dir_all(&d);
}

/// `pg search` lists the package index and `pg add NAME` takes a package from it, as a
/// git dependency with `dir` and the grants the index lists.
#[test]
fn packages_from_the_index() {
    let out = Command::new(env!("CARGO_BIN_EXE_pg")).arg("search").output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && text.contains("sqlite") && text.contains("zlib"), "{}", text);
    let git_ok = Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !git_ok {
        return;
    }
    let d = tmp("index");
    let mono = d.join("mono");
    pkg(&mono.join("packages/shout"), "shout", "entry = \"src/lib.pg\"\n", "");
    std::fs::write(
        mono.join("packages/shout/src/lib.pg"),
        "pub fn shout(c: Console, s: Str) { c.println(s.to_upper()) }\n",
    )
    .unwrap();
    for args in [
        &["init", "-q"][..],
        &["add", "-A"],
        &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "init"],
    ] {
        assert!(Command::new("git").current_dir(&mono).args(args).status().unwrap().success());
    }
    let index = d.join("index.toml");
    std::fs::write(
        &index,
        format!(
            "repo = \"file://{}\"\n\n[shout]\ndescription = \"loud text\"\nallow = [\"console\"]\n",
            mono.display()
        ),
    )
    .unwrap();
    pkg(
        &d.join("app"),
        "app",
        "",
        "import shout\n\nfn main(io: Io) {\n    shout.shout(io.console(), \"hi\")\n}\n",
    );
    let pg = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_pg"))
            .args(args)
            .env("PG_INDEX", &index)
            .current_dir(d.join("app"))
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr),
        )
    };
    let (ok, out) = pg(&["search", "loud"]);
    assert!(ok && out.contains("shout"), "{}", out);
    let (ok, out) = pg(&["add", "nosuch"]);
    assert!(!ok && out.contains("not in the package index"), "{}", out);
    let (ok, out) = pg(&["add", "shout"]);
    assert!(ok && out.contains("allowed: console"), "{}", out);
    let (ok, out) = pg(&["run"]);
    assert!(ok && out.contains("HI"), "{}", out);
    let manifest = std::fs::read_to_string(d.join("app/pg.toml")).unwrap();
    assert!(manifest.contains("dir = \"packages/shout\""), "{}", manifest);
    let _ = std::fs::remove_dir_all(&d);
}
