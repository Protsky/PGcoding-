//! End-to-end tests.
//!
//! - `tests/run/NAME.pg` is compiled and run; stdout must equal `tests/run/NAME.out`.
//!   With `PG_ASAN=1` programs are also built with AddressSanitizer and
//!   UndefinedBehaviorSanitizer (leaks, use-after-free and overflows fail the test).
//! - `tests/errors/NAME.pg` must fail to compile; its first line is `// error: CODE`.
//! - `tests/test/NAME.pg` is run with `pg test` and must pass.

use std::path::Path;
use std::process::Command;

fn pg() -> Command {
    Command::new(env!("CARGO_BIN_EXE_pg"))
}

fn files(dir: &str) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join(dir))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "pg"))
        .collect();
    v.sort();
    v
}

#[test]
fn run_programs() {
    let asan = std::env::var("PG_ASAN").is_ok();
    let mut failures = Vec::new();
    for f in files("tests/run") {
        let expected = std::fs::read_to_string(f.with_extension("out")).unwrap_or_default();
        let stdin_path = f.with_extension("in");
        let out = if asan {
            let dir = std::env::temp_dir().join(format!("pg-asan-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let c = dir.join("prog.c");
            let exe = dir.join("prog");
            let generated = pg().arg("emit-c").arg(&f).output().unwrap();
            assert!(generated.status.success(), "emit-c failed for {}", f.display());
            std::fs::write(&c, generated.stdout).unwrap();
            let st = Command::new("cc")
                .args(["-std=gnu11", "-w", "-g", "-fsanitize=address,undefined", "-fno-sanitize-recover=undefined"])
                .arg(&c)
                .arg("-o")
                .arg(&exe)
                .arg("-lm")
                .arg("-pthread")
                .status()
                .unwrap();
            assert!(st.success());
            let mut cmd = Command::new(&exe);
            // a panic stops the program on purpose; what it leaves allocated is not a leak
            let leaks = if expected.contains("#panic") { "0" } else { "1" };
            cmd.env("ASAN_OPTIONS", format!("detect_leaks={}", leaks));
            if stdin_path.exists() {
                cmd.stdin(std::fs::File::open(&stdin_path).unwrap());
            }
            cmd.output().unwrap()
        } else {
            let mut cmd = pg();
            cmd.arg("run").arg(&f);
            if stdin_path.exists() {
                cmd.stdin(std::fs::File::open(&stdin_path).unwrap());
            }
            cmd.output().unwrap()
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let expect_panic = expected.contains("#panic");
        if stdout.replace("#panic\n", "") != expected.replace("#panic\n", "")
            || (asan && (stderr.contains("Sanitizer") || stderr.contains("runtime error")))
            || (!expect_panic && !out.status.success())
        {
            failures.push(format!(
                "{}\n--- expected\n{}\n--- got\n{}\n--- stderr\n{}",
                f.display(),
                expected,
                stdout,
                stderr
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn compile_errors() {
    let mut failures = Vec::new();
    for f in files("tests/errors") {
        let src = std::fs::read_to_string(&f).unwrap();
        let code = src
            .lines()
            .next()
            .and_then(|l| l.strip_prefix("// error: "))
            .unwrap_or_else(|| panic!("{} must start with `// error: CODE`", f.display()))
            .trim()
            .to_string();
        let out = pg().arg("check").arg("--json").arg(&f).output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        if out.status.success() || !stdout.contains(&format!("\"code\":\"{}\"", code)) {
            failures.push(format!("{}: expected {}, got:\n{}", f.display(), code, stdout));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn test_blocks() {
    for f in files("tests/test") {
        let out = pg().arg("test").arg(&f).output().unwrap();
        assert!(
            out.status.success(),
            "{} failed:\n{}{}",
            f.display(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn sources_are_formatted() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut all = Vec::new();
    for d in ["tests/run", "tests/test", "examples", "std"] {
        all.extend(files(d));
    }
    all.push(root.join("tests/run/lib/geom.pg"));
    for f in all {
        let out = pg().arg("fmt").arg("--check").arg(&f).output().unwrap();
        assert!(out.status.success(), "{} is not formatted (run `pg fmt`)", f.display());
    }
}

/// With `PG_ASAN=1`, also run the parallel programs under ThreadSanitizer.
#[test]
fn parallel_programs_are_race_free() {
    if std::env::var("PG_ASAN").is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("pg-tsan-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for f in files("tests/run").into_iter().filter(|f| f.to_string_lossy().contains("parallel")) {
        let c = dir.join("prog.c");
        let exe = dir.join("prog");
        let generated = pg().arg("emit-c").arg(&f).output().unwrap();
        std::fs::write(&c, generated.stdout).unwrap();
        let st = Command::new("cc")
            .args(["-std=gnu11", "-w", "-g", "-O1", "-fsanitize=thread"])
            .arg(&c)
            .arg("-o")
            .arg(&exe)
            .args(["-lm", "-pthread"])
            .status()
            .unwrap();
        assert!(st.success());
        let out = Command::new(&exe).output().unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success() && !stderr.contains("ThreadSanitizer"), "{}:\n{}", f.display(), stderr);
    }
}
