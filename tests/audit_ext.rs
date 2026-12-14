//! `pg audit` must not call a module pure when it declares `unsafe extern` functions:
//! C code can open files, sockets and processes without any `Io` parameter.

use std::process::Command;

#[test]
fn extern_module_is_not_called_pure() {
    let d = std::env::temp_dir().join(format!("pg_audit_ext_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("fsx.pg"),
        "pub unsafe extern fn c_remove(path: Str) -> Int32 = \"remove\"\n",
    )
    .unwrap();
    std::fs::write(d.join("plain.pg"), "pub fn f() -> Int { 1 }\n").unwrap();
    std::fs::write(
        d.join("main.pg"),
        "import fsx\nimport plain\nfn main(io: Io) {\n    io.println(\"{plain.f()}\")\n}\n",
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_pg"))
        .arg("audit")
        .arg(d.join("main.pg"))
        .output()
        .unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let fsx = text
        .split("module `fsx`")
        .nth(1)
        .unwrap()
        .split("\n\n")
        .next()
        .unwrap();
    assert!(!fsx.contains("pure"), "{}", text);
    assert!(
        fsx.contains("unsafe extern functions run C code"),
        "{}",
        text
    );
    let plain = text
        .split("module `plain`")
        .nth(1)
        .unwrap()
        .split("\n\n")
        .next()
        .unwrap();
    assert!(plain.contains("pure"), "{}", text);
    let _ = std::fs::remove_dir_all(&d);
}
