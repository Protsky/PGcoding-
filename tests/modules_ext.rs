//! Two different files must never become one module. `a/b.pg` and `a_b.pg` share the
//! internal prefix `a_b`; importing both used to bind the second name to the first file
//! silently (wrong output, no diagnostic). Now it is E0002.

use std::process::Command;

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pg_modules_ext_{}_{}", name, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("a")).unwrap();
    d
}

#[test]
fn colliding_prefixes_are_rejected() {
    let d = dir("collide");
    std::fs::write(d.join("a/b.pg"), "pub fn f() -> Int { 1 }\n").unwrap();
    std::fs::write(d.join("a_b.pg"), "pub fn f() -> Int { 2 }\n").unwrap();
    std::fs::write(
        d.join("main.pg"),
        "import a.b as x\nimport a_b\nfn main(io: Io) {\n    io.println(\"{x.f()} {a_b.f()}\")\n}\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_pg"))
        .arg("check")
        .arg(d.join("main.pg"))
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{}", err);
    assert!(err.contains("E0002") && err.contains("a_b"), "{}", err);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_same_module_imported_twice_is_still_fine() {
    let d = dir("same");
    std::fs::write(d.join("a/b.pg"), "pub fn f() -> Int { 1 }\n").unwrap();
    std::fs::write(
        d.join("c.pg"),
        "import a.b\npub fn g() -> Int { b.f() + 1 }\n",
    )
    .unwrap();
    std::fs::write(
        d.join("main.pg"),
        "import a.b\nimport c\nfn main(io: Io) {\n    io.println(\"{b.f()} {c.g()}\")\n}\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_pg"))
        .arg("run")
        .arg(d.join("main.pg"))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "1 2",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&d);
}
