//! A program's `main` runs on a thread with a 256 MiB stack, so deep recursion has the
//! same generous room in debug (tcc) and release builds; a runaway recursion still ends
//! with the stack-overflow message.

use std::process::Command;

const DEEP: &str = "fn depth(n: Int, acc: [Int]) -> Int {\n    if n == 0 { acc.len() } else { depth(n - 1, acc) + 1 }\n}\n\nfn main(io: Io) {\n    let n = io.args()[0].parse_int().unwrap()\n    io.println(depth(n, [1, 2, 3]))\n}\n";

fn file() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pg_deep_stack_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("deep.pg");
    std::fs::write(&f, DEEP).unwrap();
    f
}

#[test]
fn debug_builds_recurse_deeply() {
    // 200k levels: about 50x what an 8 MiB main stack held in a tcc build
    let out = Command::new(env!("CARGO_BIN_EXE_pg"))
        .arg("run")
        .arg(file())
        .arg("200000")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "200003");
}

#[test]
fn runaway_recursion_still_reports_the_overflow() {
    let out = Command::new(env!("CARGO_BIN_EXE_pg"))
        .arg("run")
        .arg(file())
        .arg("1000000000")
        .env("PG_STACK_MB", "16")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(101), "{}", err);
    assert!(err.contains("stack overflow"), "{}", err);
}
