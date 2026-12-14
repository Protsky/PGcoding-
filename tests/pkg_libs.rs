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
