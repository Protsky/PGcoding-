//! End-to-end tests.
//!
//! - `tests/run/NAME.pg` is compiled and run; stdout must equal `tests/run/NAME.out`.
//!   With `PG_ASAN=1` programs are also built with AddressSanitizer and
//!   UndefinedBehaviorSanitizer (leaks, use-after-free and overflows fail the test).
//! - `tests/errors/NAME.pg` must fail to compile; its first line is `// error: CODE`.
//!   An optional second line `// help: TEXT` requires the diagnostic to contain TEXT.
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

/// A program that starts with `// not on windows: REASON` (or `macos`, `linux`) is skipped
/// there: for what that platform does not have yet, with the reason in the file.
fn runs_on_this_platform(f: &Path) -> bool {
    let here = if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    };
    let src = std::fs::read_to_string(f).unwrap_or_default();
    !src.lines()
        .take_while(|l| l.starts_with("//"))
        .any(|l| l.starts_with(&format!("// not on {}:", here)))
}

/// How long one program of `tests/run` may take (building included) before it counts as hung.
const PROGRAM_SECONDS: u64 = 180;

/// Runs `cmd` like `output()`, but kills it after `secs` seconds: a hung program then fails with
/// its name instead of stopping the whole suite. Output goes through files, not pipes, so a
/// grandchild that keeps a pipe open cannot block the reader.
fn output_within(cmd: &mut Command, secs: u64) -> Result<std::process::Output, String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "pg-out-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let (o, e) = (dir.join("stdout"), dir.join("stderr"));
    cmd.stdout(std::fs::File::create(&o).unwrap())
        .stderr(std::fs::File::create(&e).unwrap());
    let start = std::time::Instant::now();
    let mut child = cmd.spawn().map_err(|x| format!("cannot start: {}", x))?;
    let status = loop {
        if let Some(st) = child.try_wait().unwrap() {
            break Some(st);
        }
        if start.elapsed().as_secs() >= secs {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let stdout = std::fs::read(&o).unwrap_or_default();
    let stderr = std::fs::read(&e).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    match status {
        Some(status) => Ok(std::process::Output {
            status,
            stdout,
            stderr,
        }),
        None => Err(format!(
            "did not finish in {} s (killed)\n--- stdout so far\n{}\n--- stderr so far\n{}",
            secs,
            String::from_utf8_lossy(&stdout),
            String::from_utf8_lossy(&stderr)
        )),
    }
}

#[test]
fn run_programs() {
    let asan = std::env::var("PG_ASAN").is_ok();
    let mut failures = Vec::new();
    for f in files("tests/run") {
        if !runs_on_this_platform(&f) {
            continue;
        }
        let expected = std::fs::read_to_string(f.with_extension("out")).unwrap_or_default();
        let stdin_path = f.with_extension("in");
        // a C file next to the program is native code it calls through `extern`
        let native = f.with_extension("c");
        let out = if asan {
            let dir = std::env::temp_dir().join(format!("pg-asan-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let c = dir.join("prog.c");
            let exe = dir.join("prog");
            let generated = pg().arg("emit-c").arg(&f).output().unwrap();
            assert!(
                generated.status.success(),
                "emit-c failed for {}",
                f.display()
            );
            std::fs::write(&c, generated.stdout).unwrap();
            let st = Command::new("cc")
                .args([
                    "-std=gnu11",
                    "-w",
                    "-g",
                    "-fsanitize=address,undefined",
                    "-fno-sanitize-recover=undefined",
                ])
                .arg(&c)
                .args(native.exists().then_some(&native))
                .arg("-o")
                .arg(&exe)
                .arg("-lm")
                .arg("-pthread")
                .status()
                .unwrap();
            assert!(st.success());
            let mut cmd = Command::new(&exe);
            // a panic stops the program (or jumps out of `__catch_panic`) on purpose; what it
            // leaves allocated is not a leak
            let caught = std::fs::read_to_string(&f)
                .unwrap_or_default()
                .contains("__catch_panic(");
            let leaks = if expected.contains("#panic") || caught {
                "0"
            } else {
                "1"
            };
            cmd.env("ASAN_OPTIONS", format!("detect_leaks={}", leaks));
            // like `output()`: no stdin unless the test gives one
            cmd.stdin(std::process::Stdio::null());
            if stdin_path.exists() {
                cmd.stdin(std::fs::File::open(&stdin_path).unwrap());
            }
            output_within(&mut cmd, PROGRAM_SECONDS)
        } else {
            let mut cmd = pg();
            cmd.arg("run");
            if native.exists() {
                cmd.arg("--link").arg(&native);
            }
            cmd.arg(&f);
            // like `output()`: no stdin unless the test gives one
            cmd.stdin(std::process::Stdio::null());
            if stdin_path.exists() {
                cmd.stdin(std::fs::File::open(&stdin_path).unwrap());
            }
            output_within(&mut cmd, PROGRAM_SECONDS)
        };
        let out = match out {
            Ok(o) => o,
            Err(why) => {
                failures.push(format!("{}: {}", f.display(), why));
                continue;
            }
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
        // an optional second line `// help: TEXT`: the diagnostic must say TEXT
        let help = src.lines().nth(1).and_then(|l| l.strip_prefix("// help: "));
        if out.status.success()
            || !stdout.contains(&format!("\"code\":\"{}\"", code))
            || help.is_some_and(|h| !stdout.contains(h.trim()))
        {
            failures.push(format!(
                "{}: expected {}, got:\n{}",
                f.display(),
                code,
                stdout
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

#[test]
fn test_blocks() {
    let std_modules = files("std")
        .into_iter()
        .filter(|f| !f.ends_with("prelude.pg"));
    for f in files("tests/test").into_iter().chain(std_modules) {
        let out = output_within(
            pg().arg("test").arg(&f).stdin(std::process::Stdio::null()),
            PROGRAM_SECONDS,
        )
        .unwrap_or_else(|why| panic!("{}: {}", f.display(), why));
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
    for d in ["tests/run", "tests/test", "tests/props", "examples", "std"] {
        all.extend(files(d));
    }
    all.push(root.join("tests/run/lib/geom.pg"));
    for f in all {
        let out = pg().arg("fmt").arg("--check").arg(&f).output().unwrap();
        assert!(
            out.status.success(),
            "{} is not formatted (run `pg fmt`)",
            f.display()
        );
    }
}

/// `pg fmt` reports a file that does not parse instead of formatting (or passing) it.
#[test]
fn fmt_rejects_unparsable() {
    let d = std::env::temp_dir().join(format!("pg-fmtbad-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    let f = d.join("bad.pg");
    let src = "fn main() {\n  let x =\n}\n";
    std::fs::write(&f, src).unwrap();
    for args in [&["fmt", "--check"][..], &["fmt"][..]] {
        let out = pg().args(args).arg(&f).output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr).to_string();
        assert!(!out.status.success() && err.contains("E0100"), "{}", err);
    }
    let after = std::fs::read_to_string(&f).unwrap();
    let _ = std::fs::remove_dir_all(&d);
    assert_eq!(after, src, "a file that does not parse is left as it is");
}

/// The benchmark programs stay formatted and type-correct (bench/run.py times them).
#[test]
fn benchmarks_check() {
    let progs = files("bench/pg");
    assert!(progs.len() >= 10);
    for f in progs {
        for args in [&["fmt", "--check"][..], &["check"][..]] {
            let out = pg().args(args).arg(&f).output().unwrap();
            assert!(
                out.status.success(),
                "pg {} {}: {}",
                args.join(" "),
                f.display(),
                String::from_utf8_lossy(&out.stderr)
            );
        }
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
    for f in files("tests/run").into_iter().filter(|f| {
        ["parallel", "tasks", "dyn"]
            .iter()
            .any(|k| f.to_string_lossy().contains(k))
    }) {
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
        assert!(
            out.status.success() && !stderr.contains("ThreadSanitizer"),
            "{}:\n{}",
            f.display(),
            stderr
        );
    }
}

/// Projects: `pg new`, path and git dependencies, capability grants, the lockfile.
#[test]
fn packages() {
    let dir = std::env::temp_dir().join(format!("pg-pkg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = |cwd: &Path, args: &[&str]| {
        let out = pg().current_dir(cwd).args(args).output().unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).to_string()
                + &String::from_utf8_lossy(&out.stderr),
        )
    };
    assert!(run(&dir, &["new", "app"]).0);
    assert!(run(&dir, &["new", "mathx", "--lib"]).0);
    assert!(run(&dir, &["new", "talker", "--lib"]).0);
    std::fs::write(
        dir.join("mathx/src/lib.pg"),
        "import util\npub fn twice(x: Int) -> Int { util.add(x, x) }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("mathx/src/util.pg"),
        "pub fn add(a: Int, b: Int) -> Int { a + b }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("talker/src/lib.pg"),
        "pub fn hello(io: Io) { io.println(\"hello from talker\") }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("app/src/main.pg"),
        "import mathx\nimport talker\nfn main(io: Io) {\n    io.println(\"{mathx.twice(21)}\")\n    talker.hello(io)\n}\n",
    )
    .unwrap();
    let app = dir.join("app");
    assert!(run(&app, &["add", "mathx", "--path", "../mathx"]).0);
    // a git dependency, when git is available
    let git_ok = Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if git_ok {
        let t = dir.join("talker");
        for args in [
            &["init", "-q"][..],
            &["add", "-A"],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-qm",
                "init",
            ],
            &["tag", "v1"],
        ] {
            assert!(
                Command::new("git")
                    .current_dir(&t)
                    .args(args)
                    .status()
                    .unwrap()
                    .success()
            );
        }
        let url = format!("file://{}", t.display());
        assert!(run(&app, &["add", "talker", "--git", &url, "--rev", "v1"]).0);
    } else {
        assert!(run(&app, &["add", "talker", "--path", "../talker"]).0);
    }
    // talker uses Io without a grant
    let (ok, out) = run(&app, &["run"]);
    assert!(!ok && out.contains("E0600"), "{}", out);
    let manifest = std::fs::read_to_string(app.join("pg.toml")).unwrap();
    let granted = manifest
        .replace("rev = \"v1\" }", "rev = \"v1\", allow = [\"io\"] }")
        .replace(
            "path = \"../talker\" }",
            "path = \"../talker\", allow = [\"io\"] }",
        );
    std::fs::write(app.join("pg.toml"), granted).unwrap();
    let (ok, out) = run(&app, &["run"]);
    assert!(
        ok && out.contains("42") && out.contains("hello from talker"),
        "{}",
        out
    );
    // fine-grained grants: `clock` allows `Clock` but not `Io`
    assert!(run(&dir, &["new", "timer", "--lib"]).0);
    std::fs::write(
        dir.join("timer/src/lib.pg"),
        "pub fn ok(c: Clock) -> Bool { c.now_ms() >= 0 }\n",
    )
    .unwrap();
    assert!(
        run(
            &app,
            &["add", "timer", "--path", "../timer", "--allow", "clock"]
        )
        .0
    );
    std::fs::write(
        app.join("src/main.pg"),
        "import mathx\nimport talker\nimport timer\nfn main(io: Io) {\n    io.println(\"{mathx.twice(21)} {timer.ok(io.clock())}\")\n    talker.hello(io)\n}\n",
    )
    .unwrap();
    let (ok, out) = run(&app, &["run"]);
    assert!(ok && out.contains("42 true"), "{}", out);
    std::fs::write(
        dir.join("timer/src/lib.pg"),
        "pub fn ok(io: Io) -> Bool { true }\n",
    )
    .unwrap();
    let (ok, out) = run(&app, &["check"]);
    assert!(
        !ok && out.contains("E0600") && out.contains("`io`"),
        "{}",
        out
    );
    std::fs::write(
        dir.join("timer/src/lib.pg"),
        "pub fn ok(c: Clock) -> Bool { c.now_ms() >= 0 }\n",
    )
    .unwrap();
    // native code in a package needs the `unsafe` grant
    assert!(run(&dir, &["new", "fastmath", "--lib"]).0);
    let fm = dir.join("fastmath");
    let toml = std::fs::read_to_string(fm.join("pg.toml")).unwrap();
    std::fs::write(
        fm.join("pg.toml"),
        toml.replace(
            "entry = \"src/lib.pg\"",
            "entry = \"src/lib.pg\"\nlink = [\"native/fm.c\"]",
        ),
    )
    .unwrap();
    std::fs::create_dir_all(fm.join("native")).unwrap();
    std::fs::write(
        fm.join("native/fm.c"),
        "#include <stdint.h>\nint64_t fm_cube(int64_t x) { return x * x * x; }\n",
    )
    .unwrap();
    std::fs::write(
        fm.join("src/lib.pg"),
        "unsafe extern fn c_cube(x: Int) -> Int = \"fm_cube\"\npub fn cube(x: Int) -> Int { c_cube(x) }\n",
    )
    .unwrap();
    assert!(run(&app, &["add", "fastmath", "--path", "../fastmath"]).0);
    std::fs::write(
        app.join("src/main.pg"),
        "import fastmath\nfn main(io: Io) { io.println(\"cube {fastmath.cube(3)}\") }\n",
    )
    .unwrap();
    let (ok, out) = run(&app, &["run"]);
    assert!(!ok && out.contains("E0601"), "{}", out);
    let toml = std::fs::read_to_string(app.join("pg.toml")).unwrap();
    std::fs::write(
        app.join("pg.toml"),
        toml.replace(
            "fastmath = { path = \"../fastmath\" }",
            "fastmath = { path = \"../fastmath\", allow = [\"unsafe\"] }",
        ),
    )
    .unwrap();
    let (ok, out) = run(&app, &["run"]);
    assert!(ok && out.contains("cube 27"), "{}", out);
    let lock = std::fs::read_to_string(app.join("pg.lock")).unwrap();
    assert!(
        lock.contains("name = \"mathx\"") && lock.contains("checksum = "),
        "{}",
        lock
    );
    if git_ok {
        assert!(lock.contains("commit = "), "{}", lock);
        // a modified checkout no longer matches the lockfile
        let f = app.join(".pg/deps/talker/src/lib.pg");
        let src = std::fs::read_to_string(&f).unwrap();
        std::fs::write(&f, src + "// changed\n").unwrap();
        let (ok, out) = run(&app, &["run"]);
        assert!(!ok && out.contains("does not match pg.lock"), "{}", out);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The language server: diagnostics, hover, definition over JSON-RPC.
#[test]
fn language_server() {
    use std::io::{BufRead, BufReader, Read, Write};
    let dir = std::env::temp_dir().join(format!("pg-lsp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("a.pg");
    let good = "/// Add one.\nfn inc(n: Int) -> Int {\n    n + 1\n}\n\nfn main(io: Io) {\n    let total = inc(41)\n    io.println(\"{total}\")\n}\n";
    std::fs::write(&file, good).unwrap();
    // `file:///C:/...` on Windows (a raw `C:\...` would also not be valid JSON below)
    let slashed = file.display().to_string().replace('\\', "/");
    let uri = if slashed.starts_with('/') {
        format!("file://{}", slashed)
    } else {
        format!("file:///{}", slashed)
    };
    let mut child = pg()
        .arg("lsp")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut send = |body: String| {
        write!(stdin, "Content-Length: {}\r\n\r\n{}", body.len(), body).unwrap();
        stdin.flush().unwrap();
    };
    let mut recv = || -> String {
        let mut len = 0;
        loop {
            let mut l = String::new();
            out.read_line(&mut l).unwrap();
            let l = l.trim();
            if l.is_empty() {
                break;
            }
            if let Some(v) = l.strip_prefix("Content-Length:") {
                len = v.trim().parse().unwrap();
            }
        }
        let mut b = vec![0; len];
        out.read_exact(&mut b).unwrap();
        String::from_utf8(b).unwrap()
    };
    send(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#.into());
    assert!(recv().contains("hoverProvider"));
    // a message that is not JSON is answered with a parse error
    send("{not json".into());
    assert!(recv().contains("-32700"));
    let bad = "fn main() {\\n    let x: Int = \\\"s\\\"\\n}\\n";
    send(format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didOpen","params":{{"textDocument":{{"uri":"{}","text":"{}"}}}}}}"#,
        uri, bad
    ));
    let d = recv();
    assert!(
        d.contains("publishDiagnostics") && d.contains("E0300"),
        "{}",
        d
    );
    let good_json = good
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n");
    send(format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didChange","params":{{"textDocument":{{"uri":"{}"}},"contentChanges":[{{"text":"{}"}}]}}}}"#,
        uri, good_json
    ));
    let d = recv();
    assert!(d.contains("\"diagnostics\":[]"), "{}", d);
    send(format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"textDocument/hover","params":{{"textDocument":{{"uri":"{}"}},"position":{{"line":6,"character":17}}}}}}"#,
        uri
    ));
    let h = recv();
    assert!(
        h.contains("fn inc(n: Int) -> Int") && h.contains("Add one."),
        "{}",
        h
    );
    send(format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"textDocument/definition","params":{{"textDocument":{{"uri":"{}"}},"position":{{"line":6,"character":17}}}}}}"#,
        uri
    ));
    let d = recv();
    assert!(d.contains("\"line\":1"), "{}", d);
    // references to `inc`: its declaration and the call
    send(format!(
        r#"{{"jsonrpc":"2.0","id":10,"method":"textDocument/references","params":{{"textDocument":{{"uri":"{}"}},"position":{{"line":6,"character":17}}}}}}"#,
        uri
    ));
    let r = recv();
    assert_eq!(r.matches("\"uri\"").count(), 2, "{}", r);
    // rename `total`, also inside string interpolation
    send(format!(
        r#"{{"jsonrpc":"2.0","id":11,"method":"textDocument/rename","params":{{"textDocument":{{"uri":"{}"}},"position":{{"line":6,"character":9}},"newName":"sum"}}}}"#,
        uri
    ));
    let r = recv();
    assert_eq!(r.matches("\"newText\":\"sum\"").count(), 2, "{}", r);
    // the inferred type of `total`
    send(format!(
        r#"{{"jsonrpc":"2.0","id":12,"method":"textDocument/inlayHint","params":{{"textDocument":{{"uri":"{}"}},"range":{{"start":{{"line":0,"character":0}},"end":{{"line":9,"character":0}}}}}}}}"#,
        uri
    ));
    let r = recv();
    assert!(r.contains(": Int"), "{}", r);
    // call hierarchy: `inc` is called by `main`, and `main` calls `inc`
    send(format!(
        r#"{{"jsonrpc":"2.0","id":14,"method":"textDocument/prepareCallHierarchy","params":{{"textDocument":{{"uri":"{}"}},"position":{{"line":6,"character":17}}}}}}"#,
        uri
    ));
    let r = recv();
    assert!(
        r.contains(r#""name":"inc""#) && r.contains(r#""func":"main.inc""#),
        "{}",
        r
    );
    let item = |func: &str, line: u32| {
        format!(
            r#"{{"name":"x","kind":12,"uri":"{}","range":{{"start":{{"line":{line},"character":0}},"end":{{"line":{line},"character":1}}}},"selectionRange":{{"start":{{"line":{line},"character":0}},"end":{{"line":{line},"character":1}}}},"data":{{"func":"{}"}}}}"#,
            uri, func
        )
    };
    send(format!(
        r#"{{"jsonrpc":"2.0","id":15,"method":"callHierarchy/incomingCalls","params":{{"item":{}}}}}"#,
        item("main.inc", 1)
    ));
    let r = recv();
    assert!(
        r.contains(r#""from":{"#)
            && r.contains(r#""func":"main.main""#)
            && r.contains(r#""fromRanges":[{"end":{"character":19,"line":6},"start":{"character":16,"line":6}}]"#),
        "{}",
        r
    );
    send(format!(
        r#"{{"jsonrpc":"2.0","id":16,"method":"callHierarchy/outgoingCalls","params":{{"item":{}}}}}"#,
        item("main.main", 5)
    ));
    let r = recv();
    assert!(
        r.contains(r#""to":{"#) && r.contains(r#""func":"main.inc""#),
        "{}",
        r
    );
    // a misspelled name gets a quick fix
    let typo = good_json.replace("{total}", "{totl}");
    send(format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/didChange","params":{{"textDocument":{{"uri":"{}"}},"contentChanges":[{{"text":"{}"}}]}}}}"#,
        uri, typo
    ));
    assert!(recv().contains("did you mean"));
    send(format!(
        r#"{{"jsonrpc":"2.0","id":13,"method":"textDocument/codeAction","params":{{"textDocument":{{"uri":"{}"}},"range":{{"start":{{"line":7,"character":0}},"end":{{"line":7,"character":20}}}},"context":{{"diagnostics":[]}}}}}}"#,
        uri
    ));
    let r = recv();
    assert!(
        r.contains("Change to `total`") && r.contains("\"newText\":\"total\""),
        "{}",
        r
    );
    send(r#"{"jsonrpc":"2.0","id":4,"method":"shutdown"}"#.into());
    recv();
    send(r#"{"jsonrpc":"2.0","method":"exit"}"#.into());
    assert!(child.wait().unwrap().success());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Machine-applicable fixes: `pg check --json` gives exact edits, `pg fix` applies them until
/// the file checks, and a fix is not offered when the source does not say what it expects.
#[test]
fn fixes() {
    let dir = std::env::temp_dir().join(format!("pg-fixes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let check = |src: &str| -> String {
        let f = dir.join("a.pg");
        std::fs::write(&f, src).unwrap();
        let o = pg().arg("check").arg("--json").arg(&f).output().unwrap();
        String::from_utf8(o.stdout).unwrap()
    };
    // every independent error of a function, and none that only follows from another
    let r = check(
        "fn area(r: Float) -> Float {\n    r * r\n}\n\nfn main(io: Io) {\n    let a = area(2)\n    let b = lenght(\"abc\")\n    io.println(a.show())\n    let c = b + 1\n    let n = 1\n    n = 2\n    io.println(\"{c} {n}\")\n    let s: Str = 5\n}\n",
    );
    let codes: Vec<&str> = r
        .lines()
        .map(|l| {
            l.split("\"code\":\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
        })
        .collect();
    assert_eq!(codes, ["E0300", "E0309", "E0310", "E0300"], "{}", r);
    // errors in impls do not hide the errors in the bodies
    let r = check(
        "trait Shape {\n    fn area(self) -> Float\n    fn name(self) -> Str\n}\n\nstruct Sq {\n    s: Float,\n}\n\nimpl Shape for Sq {\n    fn area(self) -> Int {\n        1\n    }\n\n    fn perimeter(self) -> Float {\n        4.0 * self.s\n    }\n}\n\nfn main(io: Io) {\n    let q = Sq { s: 1.0 }\n    let a: Float = q.area()\n    io.println(\"{a} {q.name()} {undefined_name}\")\n}\n",
    );
    let codes: Vec<&str> = r
        .lines()
        .map(|l| {
            l.split("\"code\":\"")
                .nth(1)
                .unwrap()
                .split('"')
                .next()
                .unwrap()
        })
        .collect();
    assert_eq!(codes, ["E0216", "E0219", "E0217", "E0309"], "{}", r);
    // both branches of an `if` statement drop a copy: two errors
    let r = check(
        "fn main(io: Io) {\n    var xs = [3, 1, 2]\n    if xs.len() > 1 { xs.sorted() } else { xs.reversed() }\n    io.println(\"{xs}\")\n}\n",
    );
    assert_eq!(r.matches("E0326").count(), 2, "{}", r);
    // a failed binding used in the block's last expression: no follow-on error
    let r = check(
        "struct CI {\n    s: Str,\n}\n\nimpl Eq for CI {\n    fn eq(self, other: CI) -> Bool {\n        self.s.to_lower() == other.s.to_lower()\n    }\n}\n\nfn main(io: Io) {\n    var m: HashMap[CI, Int] = HashMap.new()\n    io.println(\"{m.get(CI { s: \"a\" })}\")\n}\n",
    );
    assert_eq!(r.lines().count(), 1, "{}", r);
    assert!(r.contains("E0301"), "{}", r);
    // pg fix applies the fixes of several errors at once
    let f = dir.join("several.pg");
    std::fs::write(
        &f,
        "fn area(r: Float) -> Float {\n    r * r\n}\n\nfn main(io: Io) {\n    let a = area(2)\n    let n = 1\n    n = 2\n    io.println(\"{a} {n}\")\n}\n",
    )
    .unwrap();
    assert!(pg().arg("fix").arg(&f).output().unwrap().status.success());
    let fixed = std::fs::read_to_string(&f).unwrap();
    assert!(
        fixed.contains("area(2.0)") && fixed.contains("var n = 1"),
        "{}",
        fixed
    );
    // let -> var: the edit is on the declaration, not at the assignment
    let r = check("fn main(io: Io) {\n    let n = 1\n    n = 2\n    io.println(n.show())\n}\n");
    assert!(
        r.contains(r#""fixes":[{"title":"use `var` instead of `let`","edits":[{"line":2,"col":5,"end_line":2,"end_col":8,"text":"var"}]}]"#),
        "{}",
        r
    );
    // `inout` in the wrong place: after the parameter's colon, and at the call site
    let r = check("fn f(xs: inout [Int]) {\n    xs.push(1)\n}\n");
    assert!(
        r.contains(r#"{"title":"write `inout xs:`","edits":[{"line":1,"col":6,"end_line":1,"end_col":16,"text":"inout xs: "}]}"#),
        "{}",
        r
    );
    let r = check(
        "fn f(inout xs: [Int]) {\n    xs.push(1)\n}\n\nfn main(io: Io) {\n    var a = [1]\n    f(inout a)\n}\n",
    );
    assert!(
        r.contains(r#"{"title":"write `&` for an `inout` argument","edits":[{"line":7,"col":7,"end_line":7,"end_col":13,"text":"&"}]}"#),
        "{}",
        r
    );
    // a misspelled name
    let r = check("fn main(io: Io) {\n    let total = 1\n    io.println(totl.show())\n}\n");
    assert!(
        r.contains(r#"{"title":"change to `total`","edits":[{"line":3,"col":16,"end_line":3,"end_col":20,"text":"total"}]}"#),
        "{}",
        r
    );
    // a missing `&` for an inout argument
    let r = check(
        "fn bump(inout n: Int) {\n    n = n + 1\n}\n\nfn main() {\n    var c = 0\n    bump(c)\n}\n",
    );
    assert!(
        r.contains(r#"{"title":"insert `&`","edits":[{"line":7,"col":10,"end_line":7,"end_col":10,"text":"&"}]}"#),
        "{}",
        r
    );
    // an integer literal where a Float is expected; not for a larger expression
    let r = check(
        "fn area(r: Float) -> Float {\n    r * r\n}\n\nfn main(io: Io) {\n    io.println(area(2).show())\n}\n",
    );
    assert!(
        r.contains(r#"{"title":"write `2.0`","edits":[{"line":6,"col":22,"end_line":6,"end_col":22,"text":".0"}]}"#),
        "{}",
        r
    );
    let r = check("fn main(io: Io) {\n    let x: Float = 2 + 3\n    io.println(x.show())\n}\n");
    assert!(r.contains("E0300") && r.contains(r#""fixes":[]"#), "{}", r);
    // a call written without parentheses gets a hint
    let r = check("fn main(io: Io) {\n    let x = 1\n    assert x == 1\n}\n");
    assert!(
        r.contains("E0100") && r.contains("a call needs parentheses: `assert(...)`"),
        "{}",
        r
    );
    // no `&` is offered for an argument that is not a variable
    let r = check("fn bump(inout n: Int) {\n    n = n + 1\n}\n\nfn main() {\n    bump(1 + 2)\n}\n");
    assert!(r.contains("E0324") && r.contains(r#""fixes":[]"#), "{}", r);
    // pg fix applies the fixes one error at a time until the file checks
    let f = dir.join("b.pg");
    std::fs::write(
        &f,
        "fn bump(inout n: Int) {\n    n = n + 1\n}\n\nfn main(io: Io) {\n    let x = 1\n    x = 2\n    var count = 0\n    bump(count)\n    io.println((x + cuont).show())\n}\n",
    )
    .unwrap();
    let o = pg().arg("fix").arg(&f).output().unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(
        o.status.success(),
        "{}{}",
        out,
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(out.contains("3 fix(es) applied, no errors"), "{}", out);
    let fixed = std::fs::read_to_string(&f).unwrap();
    assert!(
        fixed.contains("var x = 1")
            && fixed.contains("bump(&count)")
            && fixed.contains("(x + count)"),
        "{}",
        fixed
    );
    let o = pg().arg("run").arg(&f).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), "3\n");
    // `{{x}}` in a string becomes `\{x\}`
    let h = dir.join("braces.pg");
    std::fs::write(
        &h,
        "fn main(io: Io) {\n    io.println(\"{{x}} é {{y}}\")\n}\n",
    )
    .unwrap();
    assert!(pg().arg("fix").arg(&h).output().unwrap().status.success());
    let o = pg().arg("run").arg(&h).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), "{x} é {y}\n");
    // names of other languages: no look-alike suggestion (`null` is not `all`)
    let f = dir.join("foreign.pg");
    std::fs::write(
        &f,
        "fn main(io: Io) {\n    let o: Option[Int] = null\n    let ok = True\n    let n = [1, 2].length\n    io.println(\"{o} {ok} {n} {[3].lne()}\")\n}\n",
    )
    .unwrap();
    let o = pg().arg("fix").arg(&f).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
    let o = pg().arg("run").arg(&f).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), "None true 2 1\n");
    let r =
        check("fn main(io: Io) {\n    let m = Math.max(1, 2)\n    let s = \"a\".to_string()\n}\n");
    assert!(
        r.contains("PG has no `Math` object")
            && r.contains("already a `Str`")
            && !r.contains("did you mean"),
        "{}",
        r
    );
    // helps for Options and type arguments
    let r = check("fn main(io: Io) {\n    let n = \"5\".parse_int() + 1\n}\n");
    assert!(
        r.contains("the other operand is an `Option`") && !r.contains("Some(...)"),
        "{}",
        r
    );
    let r = check("fn main(io: Io) {\n    let n: Int = 1 + \"5\".parse_int()\n}\n");
    assert!(r.contains("this is an `Option`"), "{}", r);
    let r = check(
        "enum Lookup {\n    Found(Int),\n    None,\n}\n\nfn f() -> Option[Int] {\n    None\n}\n",
    );
    assert!(r.contains("write `Option.None`"), "{}", r);
    let r = check("fn main(io: Io) {\n    let e = empty_iter[Int]()\n}\n");
    assert!(r.contains("let x: Iter[Int] = empty_iter(...)"), "{}", r);
    // an error without a fix: the file is left as it is and pg fix fails
    let g = dir.join("c.pg");
    let bad = "fn main() {\n    let x: Int = \"a\"\n}\n";
    std::fs::write(&g, bad).unwrap();
    let o = pg().arg("fix").arg(&g).output().unwrap();
    assert!(!o.status.success());
    assert_eq!(std::fs::read_to_string(&g).unwrap(), bad);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `pg query calls`: callers, callees and the tests that reach a function, through trait
/// objects, function values and lambdas.
#[test]
fn call_graph() {
    let dir = std::env::temp_dir().join(format!("pg-calls-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let main = dir.join("main.pg");
    std::fs::write(&main, "trait Shape {\n    fn area(self) -> Int\n}\n\nstruct Sq {\n    s: Int,\n}\n\nimpl Shape for Sq {\n    fn area(self) -> Int {\n        square(self.s)\n    }\n}\n\nfn square(x: Int) -> Int {\n    x * x\n}\n\nfn total(xs: [dyn Shape]) -> Int {\n    var t = 0\n    for x in xs {\n        t += x.area()\n    }\n    t\n}\n\nfn twice(f: fn(Int) -> Int, x: Int) -> Int {\n    f(f(x))\n}\n\nfn main(io: Io) {\n    let shapes: [dyn Shape] = [Sq { s: 2 }]\n    io.println(\"{total(shapes)} {twice(square, 3)}\")\n    let g = fn(y) { square(y) + 1 }\n    io.println(\"{g(2)}\")\n}\n\ntest \"area of a square\" {\n    assert(total([Sq { s: 3 }]) == 9)\n}\n\ntest \"twice\" {\n    assert(twice(fn(v) { v + 1 }, 0) == 2)\n}\n").unwrap();
    let q = |line: &str, col: &str| -> (bool, String) {
        let o = pg()
            .arg("query")
            .args(["calls", main.to_str().unwrap(), line, col])
            .output()
            .unwrap();
        (o.status.success(), String::from_utf8(o.stdout).unwrap())
    };
    // `square` is called by the impl method, passed as a value and called in a lambda in
    // `main`; the test reaches it through `total` and a `dyn Shape` call of `area`
    let (ok, r) = q("15", "5");
    assert!(ok, "{}", r);
    assert!(
        r.contains(r#""callers":[{"col":9,"file":"#)
            && r.contains(r#""function":"main.Sq.area","line":11}"#)
            && r.contains(r#""function":"main.main","line":33}"#)
            && r.contains(r#""col":21,"#)
            && r.contains(r#""function":"main.main","line":34}"#)
            && r.contains(r#""tests":["test \"area of a square\""]"#),
        "{}",
        r
    );
    // the method is called through the trait object in `total`
    let (_, r) = q("10", "8");
    assert!(
        r.contains(r#""function":"main.total","line":22}"#)
            && r.contains(r#""callees":[{"col":9,"#),
        "{}",
        r
    );
    // inside a body: the enclosing function; `twice` is reached only by its own test
    let (_, r) = q("28", "5");
    assert!(
        r.contains(r#""function":"main.twice","line":27"#)
            && r.contains(r#""tests":["test \"twice\""]"#),
        "{}",
        r
    );
    let (_, r) = q("33", "10");
    assert!(
        r.contains(r#""callers":[]"#) && r.contains(r#""function":"main.main","line":31"#),
        "{}",
        r
    );
    // between declarations there is no function
    let (ok, r) = q("4", "1");
    assert!(!ok && r.contains("no function here"), "{}", r);
    // `==` calls a user `eq`, and generic code calls it through a bound
    let ops = dir.join("ops.pg");
    std::fs::write(&ops, "struct B {\n    v: Int,\n}\n\nimpl Eq for B {\n    fn eq(self, other: B) -> Bool {\n        self.v == other.v\n    }\n}\n\nimpl Hash for B {\n    fn hash(self) -> Int {\n        self.v\n    }\n}\n\nfn same(a: B, b: B) -> Bool {\n    a == b\n}\n\nfn main(io: Io) {\n    var m: HashMap[B, Int] = HashMap.new()\n    m.set(B { v: 1 }, 2)\n    io.println(\"{same(B { v: 1 }, B { v: 1 })} {m.len()}\")\n}\n\nfn h[T: Hash](x: T) -> Int {\n    x.hash()\n}\n\nfn s2[T: Shw](x: T) -> Int {\n    x.go()\n}\n\ntrait Shw {\n    fn go(self) -> Int\n}\n\nimpl Shw for B {\n    fn go(self) -> Int {\n        1\n    }\n}\n").unwrap();
    let o = pg()
        .arg("query")
        .args(["calls", ops.to_str().unwrap(), "6", "8"])
        .output()
        .unwrap();
    let r = String::from_utf8(o.stdout).unwrap();
    assert!(
        r.contains(r#""function":"main.same","line":18}"#)
            && r.contains(r#""function":"std.HashMap.find_h""#),
        "{}",
        r
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `pg query`: symbols, hover, definition and references as JSON, and renames that are
/// refused when they would not check or would change what a name refers to.
#[test]
fn semantic_queries() {
    let dir = std::env::temp_dir().join(format!("pg-query-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("util.pg"),
        "/// Twice `v`.\npub fn double(v: Int) -> Int {\n    v * 2\n}\n",
    )
    .unwrap();
    let main = dir.join("main.pg");
    std::fs::write(
        &main,
        "import util\n\nstruct Point {\n    x: Int,\n    y: Int,\n}\n\nfn main(io: Io) {\n    let p = Point { x: 1, y: 2 }\n    let y = 1\n    let x = 2\n    io.println((x + y + util.double(p.x)).show())\n    let y = 5\n    io.println(y.show())\n}\n",
    )
    .unwrap();
    let q = |args: &[&str]| -> (bool, String) {
        let o = pg().arg("query").args(args).output().unwrap();
        (o.status.success(), String::from_utf8(o.stdout).unwrap())
    };
    let m = main.to_str().unwrap();
    let (ok, r) = q(&["symbols", m]);
    assert!(ok, "{}", r);
    assert!(
        r.contains(r#""kind":"struct","line":3,"name":"Point""#)
            && r.contains(r#""col":5,"end_col":6,"end_line":4,"kind":"field","line":4,"name":"x""#)
            && r.contains(
                r#""col":4,"end_col":8,"end_line":8,"kind":"function","line":8,"name":"main""#
            ),
        "{}",
        r
    );
    // hover and definition of a function in another module, at its name
    let (_, r) = q(&["hover", m, "12", "30"]);
    assert!(
        r.contains("fn util.double(v: Int) -> Int") && r.contains("Twice"),
        "{}",
        r
    );
    let (_, r) = q(&["definition", m, "12", "30"]);
    assert!(
        r.contains(r#""col":8,"end_col":14,"end_line":2"#) && r.contains("util.pg"),
        "{}",
        r
    );
    // the members of a variable's type
    let (ok, r) = q(&["members", m, "9", "9"]);
    assert!(
        ok && r.contains(r#""type":"Point""#)
            && r.contains(r#"{"detail":"Int","kind":"field","label":"x"}"#)
            && !r.contains("__"),
        "{}",
        r
    );
    let (ok, r) = q(&["members", m, "8", "1"]);
    assert!(!ok && r.contains("no variable or field here"), "{}", r);
    // a local's definition is its name, and references are exact
    let (_, r) = q(&["definition", m, "14", "16"]);
    assert!(r.contains(r#""col":9,"end_col":10,"end_line":13"#), "{}", r);
    let (_, r) = q(&["references", m, "10", "9"]);
    assert_eq!(r.matches("\"line\"").count(), 2, "{}", r);
    assert!(
        r.contains(r#""line":10"#) && r.contains(r#""col":21,"end_col":22,"end_line":12"#),
        "{}",
        r
    );
    // renaming `x` to `y` compiles (shadowing) but would make `x + y` mean `y + y`
    let (ok, r) = q(&["rename", m, "11", "9", "y"]);
    assert!(
        !ok && r.contains("would change what a name refers to"),
        "{}",
        r
    );
    // renaming the first `y` to `x` would capture it the other way
    let (ok, r) = q(&["rename", m, "10", "9", "x"]);
    assert!(
        !ok && r.contains("would change what a name refers to"),
        "{}",
        r
    );
    // renaming `p` to `io` would not check
    let (ok, r) = q(&["rename", m, "9", "9", "io"]);
    assert!(!ok && r.contains("would break the program"), "{}", r);
    let (ok, r) = q(&["rename", m, "9", "9", "match"]);
    assert!(!ok && r.contains("not a valid name"), "{}", r);
    let before = std::fs::read_to_string(&main).unwrap();
    let (ok, r) = q(&["rename", m, "11", "9", "z"]);
    assert!(ok && r.contains(r#""written":false"#), "{}", r);
    assert_eq!(std::fs::read_to_string(&main).unwrap(), before);
    // a checked rename across modules, written, keeps the program's behaviour
    let (ok, r) = q(&["rename", m, "12", "30", "twice", "--write"]);
    assert!(ok && r.contains(r#""written":true"#), "{}", r);
    let (ok, r) = q(&["rename", m, "4", "5", "px", "--write"]);
    assert!(ok, "{}", r);
    let main_text = std::fs::read_to_string(&main).unwrap();
    assert!(
        main_text.contains("util.twice(p.px)") && main_text.contains("Point { px: 1, y: 2 }"),
        "{}",
        main_text
    );
    assert!(
        std::fs::read_to_string(dir.join("util.pg"))
            .unwrap()
            .contains("pub fn twice(")
    );
    let o = pg().arg("run").arg(&main).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), "5\n5\n");
    // fields are told apart by struct: renaming `Point.x` leaves `Other.x` alone, and
    // covers the declaration, the literal, accesses and assignments
    let f = dir.join("fields.pg");
    std::fs::write(
        &f,
        "struct Point {\n    x: Int,\n}\n\nstruct Other {\n    x: Int,\n}\n\nfn bump(inout p: Point) {\n    p.x = p.x + 1\n}\n\nfn main(io: Io) {\n    var p = Point { x: 1 }\n    let o = Other { x: 3 }\n    bump(&p)\n    io.println((p.x + o.x).show())\n}\n",
    )
    .unwrap();
    let fp = f.to_str().unwrap();
    let (_, r) = q(&["references", fp, "17", "25"]);
    assert_eq!(r.matches("\"line\"").count(), 3, "{}", r);
    let (ok, r) = q(&["rename", fp, "2", "5", "px", "--write"]);
    assert!(ok && r.matches("\"text\":\"px\"").count() == 5, "{}", r);
    let t = std::fs::read_to_string(&f).unwrap();
    assert!(
        t.contains("    px: Int,\n}\n\nstruct Other {\n    x: Int,")
            && t.contains("p.px = p.px + 1")
            && t.contains("Point { px: 1 }")
            && t.contains("(p.px + o.x)"),
        "{}",
        t
    );
    let o = pg().arg("run").arg(&f).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout), "5\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `pg facts`: a snapshot of what the program promises, and a comparison that flags changes
/// weakening it (the kind of change that makes checks pass without fixing anything).
#[test]
fn facts_compare() {
    let dir = std::env::temp_dir().join(format!("pg-facts-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.pg");
    let before = "/// Absolute value.\npub fn abs(x: Int) -> Int\n    requires x > -1000000\n    ensures result >= 0\n{\n    if x < 0 { 0 - x } else { x }\n}\n\nfn scale(a: Int, b: Int) -> Int\n    requires 0 <= a && a < 1000 && 0 <= b && b < 1000\n{\n    a * b + 1\n}\n\nfn main(io: Io) {\n    io.println((abs(-3) + scale(2, 3)).show())\n}\n\ntest \"abs\" {\n    assert(abs(-2) == 2)\n}\n";
    std::fs::write(&f, before).unwrap();
    let o = pg().arg("facts").arg(&f).output().unwrap();
    assert!(o.status.success());
    let snap = String::from_utf8(o.stdout).unwrap();
    assert!(
        snap.contains(r#""capabilities":[],"checks":{"proved":2,"runtime":0,"violated":0},"ensures":["result >= 0"],"overflow_checks_removed":1,"public":true,"requires":["x > -1000000"],"signature":"fn abs(x: Int) -> Int","tests":["main: abs"]}"#)
            && snap.contains(r#""signature":"fn scale(a: Int, b: Int) -> Int","tests":[]}"#)
            && snap.contains(r#""main.abs":{"body":""#)
            && !snap.contains("default"),
        "{}",
        snap
    );
    let old = dir.join("before.json");
    std::fs::write(&old, &snap).unwrap();
    // the same program: no changes
    let o = pg()
        .arg("facts")
        .arg(&f)
        .arg("--compare")
        .arg(&old)
        .output()
        .unwrap();
    assert!(o.status.success());
    assert_eq!(
        String::from_utf8_lossy(&o.stdout).trim(),
        r#"{"changes":[],"ok":true,"tests_to_run":[],"warnings":0}"#
    );
    let compare = || {
        let o = pg()
            .arg("facts")
            .arg(&f)
            .arg("--compare")
            .arg(&old)
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap()
    };
    // layout and comments are not changes; a changed body is, and selects its tests
    std::fs::write(
        &f,
        format!(
            "// moved\n\n{}",
            before.replace("    a * b + 1", "    a*b+1")
        ),
    )
    .unwrap();
    assert_eq!(
        compare().trim(),
        r#"{"changes":[],"ok":true,"tests_to_run":[],"warnings":0}"#
    );
    std::fs::write(&f, before.replace("{ 0 - x }", "{ -1 * x }")).unwrap();
    let r = compare();
    assert!(
        r.contains(r#""item":"main.abs","kind":"body_changed","severity":"info""#)
            && r.contains(r#""ok":true,"tests_to_run":["main: abs"]"#),
        "{}",
        r
    );
    std::fs::write(&f, before.replace("a * b + 1", "a * b + 2")).unwrap();
    let r = compare();
    assert!(
        r.contains(r#""item":"main.scale","kind":"body_changed""#)
            && r.contains(r#""tests_to_run":[]"#),
        "{}",
        r
    );
    // drop an ensures, a requires and a test, and take a capability
    std::fs::write(
        &f,
        "/// Absolute value.\npub fn abs(x: Int, n: Net) -> Int\n    requires x > -1000000\n{\n    if x < 0 { 0 - x } else { x }\n}\n\nfn scale(a: Int, b: Int) -> Int {\n    a * b + 1\n}\n\nfn main(io: Io) {\n    let k = io.args().len()\n    io.println((abs(-3, io.net()) + scale(k, 3)).show())\n}\n",
    )
    .unwrap();
    let o = pg()
        .arg("facts")
        .arg(&f)
        .arg("--compare")
        .arg(&old)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    let r = String::from_utf8(o.stdout).unwrap();
    for (sev, kind, item) in [
        ("warning", "signature_changed", "main.abs"),
        ("warning", "capability_added", "main.abs"),
        ("warning", "ensures_removed", "main.abs"),
        ("info", "requires_removed", "main.scale"),
        ("warning", "overflow_proofs_lost", "main.scale"),
        ("warning", "test_removed", "main: abs"),
    ] {
        let want = format!(
            r#""item":"{}","kind":"{}","severity":"{}""#,
            item, kind, sev
        );
        assert!(r.contains(&want), "{} missing in {}", want, r);
    }
    assert!(r.contains(r#""ok":false"#));
    // a call whose precondition was proved and now is checked at run time
    std::fs::write(
        &f,
        "fn scale(a: Int, b: Int) -> Int\n    requires 0 <= a && a < 1000 && 0 <= b && b < 1000\n{\n    a * b + 1\n}\n\nfn main(io: Io) {\n    let n = io.args().len()\n    io.println(scale(2, 3).show())\n}\n",
    )
    .unwrap();
    let o = pg().arg("facts").arg(&f).output().unwrap();
    std::fs::write(&old, &o.stdout).unwrap();
    let t = std::fs::read_to_string(&f)
        .unwrap()
        .replace("scale(2, 3)", "scale(n, 3)");
    std::fs::write(&f, t).unwrap();
    let o = pg()
        .arg("facts")
        .arg(&f)
        .arg("--compare")
        .arg(&old)
        .output()
        .unwrap();
    let r = String::from_utf8(o.stdout).unwrap();
    assert!(
        r.contains("proved 1 -> 0, left to run time 0 -> 1") && r.contains("checks_weakened"),
        "{}",
        r
    );
    // not a snapshot
    let o = pg()
        .arg("facts")
        .arg(&f)
        .arg("--compare")
        .arg(&f)
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The compiler does not depend on the main thread's stack size (1 MiB on Windows): a
/// debug build used to overflow it while checking derive-heavy code.
#[cfg(unix)]
#[test]
fn small_main_stack() {
    let exe = env!("CARGO_BIN_EXE_pg");
    let o = Command::new("sh")
        .arg("-c")
        .arg(format!(
            "ulimit -s 1024 && '{}' check tests/run/derive.pg && '{}' check std/json.pg",
            exe, exe
        ))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
}

/// A repeat count whose result cannot be allocated panics instead of wrapping around
/// (the length used to overflow and the copies ran past a too-small buffer).
#[test]
fn repeat_too_large() {
    let dir = std::env::temp_dir().join(format!("pg-repeat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("r.pg");
    std::fs::write(
        &f,
        "fn main(io: Io) {\n    let k = io.args().len()\n    io.println([1, 2, 3, 4].repeat(4611686018427387904 + k).len())\n}\n",
    )
    .unwrap();
    let o = pg().arg("run").arg(&f).output().unwrap();
    assert_eq!(o.status.code(), Some(101));
    assert!(String::from_utf8_lossy(&o.stderr).contains("repeated array is too large"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `pg test --filter`: only tests whose name contains the text run; a filter that matches
/// nothing fails, so a mistyped name is not taken for a pass.
#[test]
fn test_filter() {
    let o = pg()
        .args([
            "test",
            "tests/run/verify_loops.pg",
            "--filter",
            "invariants",
        ])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(o.status.success(), "{}", out);
    assert!(
        out.contains("1 passed, 0 failed") && out.contains("test invariants"),
        "{}",
        out
    );
    let o = pg()
        .args([
            "test",
            "tests/run/verify_loops.pg",
            "--filter",
            "no such test",
        ])
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stdout).contains("no test name contains"));
    // several filters, and a test named as `pg facts` lists it (`module: name`)
    let o = pg()
        .args([
            "test",
            "tests/run/verify_loops.pg",
            "--filter",
            "main: invariants are checked at run time when not proved",
            "--filter",
            "no such test",
        ])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(
        o.status.success() && out.contains("1 passed, 0 failed"),
        "{}",
        out
    );
}

/// The same programs compiled to wasm32-wasi must print the same output. Skipped when no
/// WASI toolchain is installed, unless PG_WASM=1 demands it (CI).
#[test]
fn wasm_target() {
    wasm_suite("wasm32-wasi", "PG_WASM");
}

/// The same programs as WASI preview 2 components.
#[test]
fn wasm_component_target() {
    wasm_suite("wasm32-wasip2", "PG_WASM_P2");
}

/// The same programs with threads (parallel functions run on real threads).
#[test]
fn wasm_threads_target() {
    wasm_suite("wasm32-wasi-threads", "PG_WASM_THREADS");
}

/// Run every program of tests/run on a WebAssembly target. Skipped when the toolchain is
/// missing, unless `required_env` is set.
fn wasm_suite(target: &str, required_env: &str) {
    let probe = pg()
        .args(["run", "--target", target, "examples/hello.pg"])
        .output()
        .unwrap();
    if !probe.status.success() {
        assert!(
            std::env::var(required_env).is_err(),
            "{} toolchain missing: {}",
            target,
            String::from_utf8_lossy(&probe.stderr)
        );
        eprintln!("skipping {}: no toolchain", target);
        return;
    }
    // networking, stack switching and catching panics do not exist on WASI
    let native_only = [
        "capabilities",
        "tasks",
        "event_loop",
        "stdlib",
        "refinements",
        // networking
        "http_handle_within",
        "http_robust",
        "net_accept_now",
        "net_listen_on",
        "net_poll",
        "resource_copies",
        "resource_inheritance",
        "tcp_options",
        "text_boundaries",
        // processes other than `Proc.run`
        "proc_exec",
        "proc_spawn",
        "proc_spawn_threads",
        // catching a panic
        "arr_truncate",
        "loop_versioning",
        "panic_order",
        "catch_long_message",
        // file modes and `/tmp`, which WASI has not (only the current directory is mapped)
        "fs_ops",
    ];
    // threads for blocking I/O: on wasm32-wasi-threads only
    let needs_threads = ["threads_io", "threads_io_tasks", "proc_pipes_threads"];
    let work = std::env::temp_dir().join(format!("pg-wasm-{}-{}", target, std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let mut failures = Vec::new();
    for f in files("tests/run") {
        let stem = f.file_stem().unwrap().to_string_lossy().to_string();
        if native_only.contains(&stem.as_str())
            || (target != "wasm32-wasi-threads" && needs_threads.contains(&stem.as_str()))
        {
            continue;
        }
        let expected = std::fs::read_to_string(f.with_extension("out")).unwrap_or_default();
        let mut cmd = pg();
        cmd.args(["run", "--target", target]);
        // each target in its own directory: WASI maps `/tmp` to `./tmp`, and the three
        // targets' suites run at the same time
        cmd.current_dir(&work);
        let native = f.with_extension("c");
        if native.exists() {
            cmd.arg("--link").arg(&native);
        }
        cmd.arg(&f);
        let stdin_path = f.with_extension("in");
        cmd.stdin(std::process::Stdio::null());
        if stdin_path.exists() {
            cmd.stdin(std::fs::File::open(&stdin_path).unwrap());
        }
        let out = match output_within(&mut cmd, PROGRAM_SECONDS) {
            Ok(o) => o,
            Err(why) => {
                failures.push(format!("{} ({}): {}", f.display(), target, why));
                continue;
            }
        };
        let stdout = String::from_utf8_lossy(&out.stdout);
        if stdout != expected.replace("#panic\n", "") {
            failures.push(format!(
                "{} ({})\n--- expected\n{}\n--- got\n{}\n--- stderr\n{}",
                f.display(),
                target,
                expected,
                stdout,
                String::from_utf8_lossy(&out.stderr)
            ));
        }
    }
    let _ = std::fs::remove_dir_all(&work);
    // test blocks: one process per test, same report as natively
    for f in files("tests/test") {
        // a WASI program cannot catch a panic, so `expect_panic` works natively only (SPEC §10)
        if std::fs::read_to_string(&f)
            .unwrap()
            .contains("expect_panic(")
        {
            continue;
        }
        // property tests derived from contracts run natively only
        let native = pg()
            .arg("test")
            .arg(&f)
            .env("PG_NO_PROPERTIES", "1")
            .output()
            .unwrap();
        let out = pg()
            .args(["test", "--target", target])
            .arg(&f)
            .output()
            .unwrap();
        if !out.status.success() || out.stdout != native.stdout {
            failures.push(format!(
                "pg test {} ({})\n--- expected\n{}\n--- got\n{}{}",
                f.display(),
                target,
                String::from_utf8_lossy(&native.stdout),
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// Registry: signed publishing, version resolution, tamper and key checks.
#[test]
fn registry() {
    let dir = std::env::temp_dir().join(format!("pg-reg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = |cwd: &Path, home: &str, args: &[&str]| {
        let out = pg()
            .current_dir(cwd)
            .env("PG_HOME", dir.join(home))
            .args(args)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).to_string()
                + &String::from_utf8_lossy(&out.stderr),
        )
    };
    let write = |p: std::path::PathBuf, s: &str| std::fs::write(p, s).unwrap();
    let set_version = |p: &Path, from: &str, to: &str| {
        let t = std::fs::read_to_string(p.join("pg.toml")).unwrap();
        write(
            p.join("pg.toml"),
            &t.replace(
                &format!("version = \"{}\"", from),
                &format!("version = \"{}\"", to),
            ),
        );
    };
    assert!(run(&dir, "alice", &["keygen"]).0);
    assert!(run(&dir, "bob", &["keygen"]).0);
    assert!(run(&dir, "mallory", &["keygen"]).0);
    let (_, bob) = run(&dir, "bob", &["key"]);
    let bob = bob.trim().to_string();

    // alice publishes greet 1.0.0; releases are immutable
    assert!(run(&dir, "alice", &["new", "greet", "--lib"]).0);
    let greet = dir.join("greet");
    set_version(&greet, "0.1.0", "1.0.0");
    write(
        greet.join("src/lib.pg"),
        "pub fn hi(n: Str) -> Str { \"hi {n}\" }\n",
    );
    let (ok, out) = run(&greet, "alice", &["publish", "--registry", "../reg"]);
    assert!(ok, "{}", out);
    let (ok, out) = run(&greet, "alice", &["publish", "--registry", "../reg"]);
    assert!(!ok && out.contains("immutable"), "{}", out);

    // an application depends on it by version
    assert!(run(&dir, "alice", &["new", "app"]).0);
    let app = dir.join("app");
    let (ok, out) = run(
        &app,
        "alice",
        &["add", "greet", "--version", "1", "--registry", "../reg"],
    );
    assert!(ok, "{}", out);
    write(
        app.join("src/main.pg"),
        "import greet\nfn main(io: Io) { io.println(greet.hi(\"pg\")) }\n",
    );
    let (ok, out) = run(&app, "alice", &["run"]);
    assert!(ok && out.contains("hi pg"), "{}", out);
    let lock = std::fs::read_to_string(app.join("pg.lock")).unwrap();
    assert!(
        lock.contains("version = \"1.0.0\"") && lock.contains("key = "),
        "{}",
        lock
    );

    // bob is not an owner until alice grants him
    set_version(&greet, "1.0.0", "1.1.0");
    write(
        greet.join("src/lib.pg"),
        "pub fn hi(n: Str) -> Str { \"hello {n}\" }\n",
    );
    let (ok, out) = run(&greet, "bob", &["publish", "--registry", "../reg"]);
    assert!(!ok && out.contains("not an owner"), "{}", out);
    assert!(
        run(
            &greet,
            "alice",
            &["owner", "add", &bob, "--registry", "../reg"]
        )
        .0
    );
    assert!(run(&greet, "bob", &["publish", "--registry", "../reg"]).0);

    // the lockfile keeps 1.0.0 until `pg update`, which accepts bob's release
    let (_, out) = run(&app, "alice", &["run"]);
    assert!(out.contains("hi pg"), "{}", out);
    let (ok, out) = run(&app, "alice", &["update"]);
    assert!(ok, "{}", out);
    let (ok, out) = run(&app, "alice", &["run"]);
    assert!(ok && out.contains("hello pg"), "{}", out);

    // a modified archive is rejected
    let archive = dir.join("reg/pkg/greet/greet-1.1.0.pgpkg");
    let good = std::fs::read(&archive).unwrap();
    let bad = String::from_utf8_lossy(&good).replace("hello", "HACKD");
    std::fs::write(&archive, bad).unwrap();
    let _ = std::fs::remove_dir_all(app.join(".pg/deps"));
    let (ok, out) = run(&app, "alice", &["run"]);
    assert!(!ok && out.contains("does not match the signed"), "{}", out);
    std::fs::write(&archive, good).unwrap();

    // mallory rewrites the index with herself as owner: updates refuse her release
    let evil = dir.join("evil");
    std::fs::create_dir_all(&evil).unwrap();
    assert!(run(&evil, "mallory", &["new", "greet", "--lib"]).0);
    set_version(&evil.join("greet"), "0.1.0", "1.2.0");
    assert!(
        run(
            &evil.join("greet"),
            "mallory",
            &["publish", "--registry", "../reg"]
        )
        .0
    );
    std::fs::copy(
        evil.join("reg/index/greet.toml"),
        dir.join("reg/index/greet.toml"),
    )
    .unwrap();
    std::fs::copy(
        evil.join("reg/pkg/greet/greet-1.2.0.pgpkg"),
        dir.join("reg/pkg/greet/greet-1.2.0.pgpkg"),
    )
    .unwrap();
    let (ok, out) = run(&app, "alice", &["update"]);
    assert!(!ok && out.contains("not trusted"), "{}", out);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A git registry: publish, owner grants and yanks are committed and pushed; only
/// signed yanks by a trusted owner hide a release.
#[test]
fn registry_git() {
    if Command::new("git").arg("--version").output().is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("pg-greg-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(&dir)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "--quiet", "--bare", "reg.git"]);
    let url = format!("file://{}", dir.join("reg.git").display());
    let run = |cwd: &Path, home: &str, args: &[&str]| {
        let out = pg()
            .current_dir(cwd)
            .env("PG_HOME", dir.join(home))
            .args(args)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).to_string()
                + &String::from_utf8_lossy(&out.stderr),
        )
    };
    let write = |p: std::path::PathBuf, s: &str| std::fs::write(p, s).unwrap();
    let set_version = |p: &Path, from: &str, to: &str| {
        let t = std::fs::read_to_string(p.join("pg.toml")).unwrap();
        write(
            p.join("pg.toml"),
            &t.replace(
                &format!("version = \"{}\"", from),
                &format!("version = \"{}\"", to),
            ),
        );
    };
    assert!(run(&dir, "alice", &["keygen"]).0);
    assert!(run(&dir, "bob", &["keygen"]).0);
    assert!(run(&dir, "alice", &["new", "greet", "--lib"]).0);
    let greet = dir.join("greet");
    let reg = ["--registry", url.as_str()];
    for (v, word) in [("1.0.0", "hi"), ("1.1.0", "hello")] {
        set_version(&greet, if v == "1.0.0" { "0.1.0" } else { "1.0.0" }, v);
        write(
            greet.join("src/lib.pg"),
            &format!("pub fn hi(n: Str) -> Str {{ \"{word} {{n}}\" }}\n"),
        );
        let (ok, out) = run(&greet, "alice", &[&["publish"][..], &reg].concat());
        assert!(ok && out.contains("pushed"), "{}", out);
    }
    // the bare repository received both releases
    let log = Command::new("git")
        .current_dir(dir.join("reg.git"))
        .args(["log", "--format=%s"])
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&log.stdout).to_string();
    assert!(
        log.contains("publish greet 1.1.0") && log.contains("publish greet 1.0.0"),
        "{}",
        log
    );

    assert!(run(&dir, "alice", &["new", "app"]).0);
    let app = dir.join("app");
    let (ok, out) = run(
        &app,
        "alice",
        &[&["add", "greet", "--version", "1"][..], &reg].concat(),
    );
    assert!(ok, "{}", out);
    write(
        app.join("src/main.pg"),
        "import greet\nfn main(io: Io) { io.println(greet.hi(\"pg\")) }\n",
    );
    let (ok, out) = run(&app, "alice", &["run"]);
    assert!(ok && out.contains("hello pg"), "{}", out);

    // bob may not yank; alice's signed yank makes updates fall back to 1.0.0
    let (ok, out) = run(&greet, "bob", &[&["yank", "1.1.0"][..], &reg].concat());
    assert!(!ok && out.contains("not an owner"), "{}", out);
    let (ok, out) = run(&greet, "alice", &[&["yank", "1.1.0"][..], &reg].concat());
    assert!(ok && out.contains("yanked greet 1.1.0"), "{}", out);
    let (ok, out) = run(&app, "alice", &["update"]);
    assert!(ok, "{}", out);
    let (ok, out) = run(&app, "alice", &["run"]);
    assert!(ok && out.contains("hi pg"), "{}", out);

    // restoring is signed too
    assert!(
        run(
            &greet,
            "alice",
            &[&["yank", "1.1.0", "--undo"][..], &reg].concat()
        )
        .0
    );
    assert!(run(&app, "alice", &["update"]).0);
    let (_, out) = run(&app, "alice", &["run"]);
    assert!(out.contains("hello pg"), "{}", out);

    // a yank flag the registry host adds without a signature is ignored
    git(&["clone", "--quiet", &url, "host"]);
    let idx = dir.join("host/index/greet.toml");
    let t = std::fs::read_to_string(&idx).unwrap();
    let t = t.replace("yanked = false", "yanked = true");
    write(
        idx,
        &t.replace("yank_signature = \"", "yank_signature = \"00"),
    );
    let hgit = |args: &[&str]| {
        let out = Command::new("git")
            .current_dir(dir.join("host"))
            .args(["-c", "user.name=h", "-c", "user.email=h@h"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    hgit(&["commit", "--quiet", "-am", "forged yank"]);
    hgit(&["push", "--quiet", "origin", "HEAD"]);
    let (ok, out) = run(&app, "alice", &["update"]);
    assert!(ok, "{}", out);
    let (_, out) = run(&app, "alice", &["run"]);
    assert!(out.contains("hello pg"), "{}", out);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Debug builds print the PG call stack on a panic; release builds do not keep it.
#[test]
fn stack_trace() {
    let out = pg().args(["run", "tests/trace/panic.pg"]).output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(101), "{}", err);
    let want = [
        "panic at tests/trace/panic.pg:2:15: index 7 out of bounds",
        "  at main.inner (tests/trace/panic.pg:2)",
        "  at main.outer (tests/trace/panic.pg:8)",
        "  at main.main (tests/trace/panic.pg:13)",
    ];
    for w in want {
        assert!(err.contains(w), "missing `{}` in:\n{}", w, err);
    }
    let out = pg()
        .args(["run", "--release", "tests/trace/panic.pg"])
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&out.stderr).contains("stack trace"));
    // a panic in a task (here a par_map inside a concurrently task) keeps the task's frames
    for threads in ["1", "4"] {
        let out = pg()
            .args(["run", "tests/trace/task_panic.pg"])
            .env("PG_THREADS", threads)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(101), "{}", err);
        let want =
            "panic at tests/trace/task_panic.pg:5:7: index 7 out of bounds for array of length 3
stack trace (most recent call first):
  at main.work (tests/trace/task_panic.pg:5)
  at <closure main.sum_all:9> (tests/trace/task_panic.pg:9)
  at std.par_map (<prelude>:";
        assert!(err.contains(want), "PG_THREADS={}:\n{}", threads, err);
        let tail = "  at main.sum_all (tests/trace/task_panic.pg:9)
  at <closure main.main:13> (tests/trace/task_panic.pg:13)
  at std.concurrently (<prelude>:";
        assert!(err.contains(tail), "PG_THREADS={}:\n{}", threads, err);
        assert!(
            err.ends_with("  at main.main (tests/trace/task_panic.pg:14)\n"),
            "{}",
            err
        );
    }
    // a failed precondition is placed at the call, naming the clause; a call through a
    // function value (`g(1)`, which passes) cannot pass its location
    for mode in [None, Some("--release")] {
        let mut cmd = pg();
        cmd.arg("run");
        if let Some(m) = mode {
            cmd.arg(m);
        }
        let out = cmd.arg("tests/trace/precondition.pg").output().unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(101), "{}", err);
        assert_eq!(String::from_utf8_lossy(&out.stdout), "1\n");
        assert!(
            err.starts_with("panic at tests/trace/precondition.pg:11:18: precondition violated: requires n > 0 (required by `main.f` at tests/trace/precondition.pg:2:16)\n"),
            "{:?}: {}",
            mode,
            err
        );
    }
    // a failed postcondition is reported with the function's frame
    let out = pg()
        .args(["run", "tests/trace/ensures.pg"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("ensures result >= 0\nstack trace (most recent call first):\n  at main.half (tests/trace/ensures.pg:2)\n  at main.compute (tests/trace/ensures.pg:8)\n"),
        "{}",
        err
    );
    // a panic in the prelude is placed in the caller's code; `unwrap` shows the error
    let out = pg()
        .args(["run", "tests/trace/unwrap_none.pg"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.starts_with("panic at tests/trace/unwrap_none.pg:2: called `unwrap` on `None`\nstack trace (most recent call first):\n  at std.Option.unwrap (<prelude>:"),
        "{}",
        err
    );
    let out = pg()
        .args(["run", "tests/trace/unwrap_err.pg"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.starts_with(
            "panic at tests/trace/unwrap_err.pg:9: called `unwrap` on `Err`: not a number: '80x'\n"
        ),
        "{}",
        err
    );
    // deep recursion: identical frames are counted, long traces keep both ends
    let out = pg()
        .args(["run", "tests/trace/recursion.pg"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(err.lines().count(), 68, "{}", err);
    assert!(
        err.contains("  ... 139 more frames ...\n")
            && err.ends_with("  at main.down (tests/trace/recursion.pg:4)\n  ... repeated 1000 more times\n  at main.main (tests/trace/recursion.pg:16)\n"),
        "{}",
        err
    );
    // a string slice must not cut a UTF-8 character
    let out = pg().args(["run", "tests/trace/slice.pg"]).output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(101), "{}", err);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "citt\ncittà\n");
    assert!(
        err.contains("panic at tests/trace/slice.pg:5:18: string slice [0, 5) does not fall on character boundaries"),
        "{}",
        err
    );
}

/// A struct field of refinement type is checked again whenever it changes: assigned,
/// changed through an element, or passed `inout`.
#[test]
fn refined_fields_checked_on_change() {
    let out = pg()
        .args(["run", "tests/trace/refined_field.pg"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(101), "{}", err);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "3 [7, 2]\n");
    assert!(
        err.contains("panic at tests/trace/refined_field.pg:22:13: refinement violated: field `items` must be NonEmpty"),
        "{}",
        err
    );
    let out = pg()
        .args(["run", "tests/trace/refined_inout.pg"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(out.status.code(), Some(101), "{}", err);
    assert!(
        err.contains(
            "panic at tests/trace/refined_inout.pg:10:5: refinement violated: field `n` must be Pos"
        ),
        "{}",
        err
    );
}

#[test]
fn property_tests() {
    let out = pg()
        .args(["test", "tests/props/buggy.pg"])
        .output()
        .unwrap();
    let all = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(1), "{}", all);
    let want = [
        "contract of `abs_val` fails for abs_val(x = -1)",
        "postcondition violated: ensures result >= 0 (at tests/props/buggy.pg:5:20)",
        "test contract of `half` (100 generated cases) ... ok",
        "contract of `third` fails for third(xs = [0, 0, 0])",
        "contract of `ident` fails for ident(x = NaN)",
        "test contract of `scaled` (100 generated cases) ... ok",
        "contract of `end` fails for end(s = Interval { start: 0, len: -1 })",
        "2 passed, 4 failed",
    ];
    for w in want {
        assert!(all.contains(w), "missing `{}` in:\n{}", w, all);
    }
    let off = pg()
        .args(["test", "tests/props/buggy.pg"])
        .env("PG_NO_PROPERTIES", "1")
        .output()
        .unwrap();
    assert!(off.status.success());
}

/// Fields of struct and tuple literals are known to the verifier, and so are fields assigned
/// later (`s.used = k + 1`); a field changed by a call without an `ensures` is not.
#[test]
fn struct_field_contracts() {
    let out = pg()
        .args(["verify", "tests/verify/structs.pg"])
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    for (line, status) in [
        ("13:5", "proved"),
        ("19:5", "proved"),
        ("28:7", "proved"),
        ("40:7", "proved"),
        ("48:7", "runtime"),
    ] {
        assert!(
            s.lines()
                .any(|l| l.contains(&format!("structs.pg:{} ", line))
                    && l.trim_start().starts_with(status)),
            "{} should be {} in:\n{}",
            line,
            status,
            s
        );
    }
    let run = pg()
        .args(["run", "tests/verify/structs.pg"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout), "3 (2, 3) 4 2 2\n");
}

/// Array indexes the verifier proves in bounds lose their check in release builds (debug
/// builds keep it, as a check of the proof). Every program in `tests/bounds` behaves the
/// same in both builds: the out-of-bounds ones stop with the same panic, and no proof is
/// ever contradicted at run time.
#[test]
fn proved_bounds_match_checked_builds() {
    let mut files: Vec<_> = std::fs::read_dir("tests/bounds")
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "pg"))
        .collect();
    files.sort();
    assert!(files.len() >= 10);
    for f in &files {
        let run = |release: bool, contracts: bool| {
            let mut c = pg();
            c.arg("run");
            if release {
                c.arg("--release");
            }
            if !contracts {
                // checks proved from unchecked contracts must come back
                c.arg("--no-contracts");
            }
            let o = c.arg(f).output().unwrap();
            let err = String::from_utf8_lossy(&o.stderr).to_string();
            assert!(
                !err.contains("internal error"),
                "{}: a proof failed at run time:\n{}",
                f.display(),
                err
            );
            (
                String::from_utf8_lossy(&o.stdout).to_string(),
                err.lines().next().unwrap_or("").to_string(),
                o.status.code(),
            )
        };
        assert_eq!(run(false, true), run(true, true), "{}", f.display());
        assert_eq!(run(false, false), run(true, false), "{}", f.display());
    }
    // the sieve and the binary search in `within.pg` have all their indexes proved
    let c = pg()
        .args(["emit-c", "--release", "tests/bounds/within.pg"])
        .output()
        .unwrap();
    let c = String::from_utf8_lossy(&c.stdout);
    let at = |l: u32| format!("within.pg:{}:", l);
    for l in [5, 6, 9, 12, 27] {
        let line = c
            .lines()
            .find(|x| x.contains(&at(l)) && x.contains("pg_arr_"))
            .unwrap_or_else(|| panic!("no index at line {}", l));
        assert!(
            line.contains("pg_arr_ixu") || line.contains("pg_arr_mut_ixu"),
            "{}",
            line
        );
    }
    // index arithmetic stays below 2^57 (no length is larger): no overflow check on
    // `i + 7`, `i += 8`, `i += 1`; `big + 1` keeps its check
    let c = pg()
        .args(["emit-c", "--release", "tests/bounds/index_steps.pg"])
        .output()
        .unwrap();
    let c = String::from_utf8_lossy(&c.stdout);
    for l in ["9:", "10:", "14:", "24:"] {
        assert!(
            !c.lines()
                .any(|x| x.contains("pg_add_i") && x.contains(&format!("index_steps.pg:{}", l))),
            "an overflow check left at line {}",
            l
        );
    }
    assert!(c.contains("pg_add_i(p0_big, INT64_C(1), \"tests/bounds/index_steps.pg:30:9\")"));
    // a counter bumped at most once per iteration is bounded by the trip count: no check
    // on lines 9, 17, 26 (`+=`), 76, 90; checks kept where it can overflow
    let c = pg()
        .args(["emit-c", "--release", "tests/bounds/counter_rate.pg"])
        .output()
        .unwrap();
    let c = String::from_utf8_lossy(&c.stdout);
    let checked = |op: &str, l: u32| {
        c.lines().any(|x| {
            x.contains(&format!("pg_{}_i(", op)) && x.contains(&format!("counter_rate.pg:{}:", l))
        })
    };
    for (op, l) in [
        ("add", 9),
        ("add", 17),
        ("add", 26),
        ("mul", 76),
        ("add", 90),
    ] {
        assert!(!checked(op, l), "an overflow check left at line {}", l);
    }
    for (op, l) in [
        ("sub", 26),
        ("add", 35),
        ("add", 36),
        ("add", 45),
        ("add", 53),
        ("add", 63),
    ] {
        assert!(checked(op, l), "no overflow check at line {}", l);
    }
    // a probe index stays below the table's length: no bounds check on lines 14, 33, 48
    // and no overflow check on 17, 36; checks kept where the index can leave (62, 65, 74, 77)
    let c = pg()
        .args(["emit-c", "--release", "tests/bounds/probe_below.pg"])
        .output()
        .unwrap();
    let c = String::from_utf8_lossy(&c.stdout);
    let has = |f: &str, l: u32| {
        c.lines().any(|x| {
            x.contains(&format!("{}(", f)) && x.contains(&format!("probe_below.pg:{}:", l))
        })
    };
    for (f, l) in [
        ("pg_arr_ix", 14),
        ("pg_arr_ix", 33),
        ("pg_arr_ix", 48),
        ("pg_add_i", 17),
        ("pg_add_i", 36),
    ] {
        assert!(!has(f, l), "a check left at line {}", l);
    }
    for (f, l) in [
        ("pg_arr_ix", 62),
        ("pg_add_i", 65),
        ("pg_arr_ix", 74),
        ("pg_add_i", 77),
    ] {
        assert!(has(f, l), "no check at line {}", l);
    }
}

/// Inference rounds stay few when a field climbs one rung of candidate bounds per round
/// (widening): 11 rounds before, each verifying every function that reads the field
/// again (28 on kite's VM, 12 s of a 12 s compile).
#[test]
fn houdini_widening_few_rounds() {
    let out = pg()
        .env("PG_HOUDINI_DEBUG", "1")
        .args(["check", "tests/verify/counter_field.pg"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    let rounds = err.lines().filter(|l| l.starts_with("round ")).count();
    assert!(out.status.success(), "{}", err);
    assert!((1..=4).contains(&rounds), "{} rounds", rounds);
    let run = pg()
        .args(["run", "--release", "tests/verify/counter_field.pg"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout), "30 30 10\n");
}

/// Loop invariants inferred by the verifier: a variable that only grows (or shrinks) stays
/// on its side of its entry value; one that moves both ways is left to run time.
#[test]
fn inferred_loop_invariants() {
    let out = pg()
        .args(["verify", "tests/verify/loops.pg"])
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    for (line, status) in [
        ("21:14", "proved"),
        ("33:12", "proved"),
        ("47:14", "runtime"),
    ] {
        assert!(
            s.lines().any(|l| l.contains(&format!("loops.pg:{} ", line))
                && l.trim_start().starts_with(status)),
            "{} should be {} in:\n{}",
            line,
            status,
            s
        );
    }
    let run = pg()
        .args(["run", "tests/verify/loops.pg"])
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout), "10 2 0\n");
}

/// Float contracts: proved from interval bounds, never when NaN or infinities break them.
#[test]
fn float_contracts() {
    let out = pg()
        .args(["verify", "tests/verify/floats.pg"])
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&out.stdout);
    for (line, status) in [
        ("7:7", "proved"),
        ("14:21", "proved"),
        ("22:9", "proved"),
        ("26:9", "proved"),
        ("34:7", "proved"),
        ("41:7", "runtime"),
        ("49:19", "runtime"),
        ("57:9", "runtime"),
    ] {
        assert!(
            s.lines()
                .any(|l| l.contains(&format!("floats.pg:{} ", line))
                    && l.trim_start().starts_with(status)),
            "{} should be {} in:\n{}",
            line,
            status,
            s
        );
    }
    let run = pg()
        .args(["run", "tests/verify/floats.pg"])
        .output()
        .unwrap();
    assert!(run.status.success());
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "9.0 0.5 2.5 1.0 0.55\n"
    );
}

/// Refinement types: static errors, run-time checks, and the optional SMT backend.
#[test]
fn refinements_and_smt() {
    let out = pg()
        .args(["check", "tests/errors/refinement_literal.pg"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&out.stderr).contains("E0364"));
    let probe = std::process::Command::new("z3").arg("--version").output();
    if probe.is_err() {
        eprintln!("skipping SMT backend: no z3");
        return;
    }
    let plain = pg()
        .args(["verify", "tests/verify/smt.pg"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&plain.stdout).contains("1 left to run-time checks"));
    let smt = pg()
        .args(["verify", "tests/verify/smt.pg"])
        .env("PG_Z3", "1")
        .output()
        .unwrap();
    let s = String::from_utf8_lossy(&smt.stdout);
    assert!(s.contains("6 proved, 0 left"), "{}", s);
}

/// docs/ERRORS.md has an entry for every code the compiler emits, and each `pg`
/// example in it fails with the code of its section.
#[test]
fn error_index() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let index = std::fs::read_to_string(root.join("docs/ERRORS.md")).unwrap();
    let mut documented = std::collections::BTreeSet::new();
    let dir = std::env::temp_dir().join(format!("pg-errors-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut failures = Vec::new();
    const ITEMS: [&str; 15] = [
        "fn ", "struct ", "enum ", "trait ", "impl ", "type ", "const ", "import ", "@", "extern ",
        "unsafe ", "pub ", "test ", "/*", "lemma ",
    ];
    for entry in index.split("\n## ").skip(1) {
        let code = &entry[..5];
        documented.insert(code.to_string());
        let Some(start) = entry.find("```pg\n") else {
            continue;
        };
        let rest = &entry[start + 6..];
        let mut src = rest[..rest.find("```").unwrap()].to_string();
        if !src.lines().any(|l| l.starts_with("fn main")) {
            if src.lines().any(|l| ITEMS.iter().any(|k| l.starts_with(k))) {
                src.push_str("\nfn main(io: Io) {\n}\n");
            } else {
                let body: String = src.lines().map(|l| format!("    {}\n", l)).collect();
                src = format!("fn main(io: Io) {{\n{}}}\n", body);
            }
        }
        let f = dir.join(format!("{}.pg", code));
        std::fs::write(&f, &src).unwrap();
        let out = pg().arg("check").arg("--json").arg(&f).output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        if out.status.success() || !stdout.contains(&format!("\"code\":\"{}\"", code)) {
            failures.push(format!("{}: example gives:\n{}", code, stdout));
        }
    }
    let mut used = std::collections::BTreeSet::new();
    let mut stack = vec![root.join("src")];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs") {
                let text = std::fs::read_to_string(&p).unwrap();
                for (i, _) in text.match_indices("\"E0") {
                    let c = &text[i + 1..(i + 6).min(text.len())];
                    if c.len() == 5 && c[1..].bytes().all(|b| b.is_ascii_digit()) {
                        used.insert(c.to_string());
                    }
                }
            }
        }
    }
    for c in used.difference(&documented) {
        failures.push(format!("{} is not documented in docs/ERRORS.md", c));
    }
    let explained = pg().args(["explain", "E0342"]).output().unwrap();
    assert!(String::from_utf8_lossy(&explained.stdout).starts_with("E0342: non-exhaustive"));
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// docs/QUICKREF.md (`pg guide`): every program prints the output shown after it, and
/// every snippet of the habits table gives the error code the table names.
#[test]
fn quick_reference() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join("docs/QUICKREF.md")).unwrap();
    let guide = pg().arg("guide").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&guide.stdout), text);
    let dir = std::env::temp_dir().join(format!("pg-quickref-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut failures = Vec::new();
    let mut programs = 0;
    for (i, part) in text.split("```pg\n").skip(1).enumerate() {
        let src = &part[..part.find("```").unwrap()];
        let after = &part[part.find("```").unwrap() + 3..];
        let Some(out_start) = after.strip_prefix("\n\n```text\n") else {
            failures.push(format!("example {} has no output block", i));
            continue;
        };
        let expected = &out_start[..out_start.find("```").unwrap()];
        let f = dir.join(format!("q{}.pg", i));
        std::fs::write(&f, src).unwrap();
        let out = pg().arg("run").arg(&f).output().unwrap();
        if String::from_utf8_lossy(&out.stdout) != expected || !out.status.success() {
            failures.push(format!(
                "example {}:\n{}{}",
                i,
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        if src.contains("\ntest ") {
            let t = pg().arg("test").arg(&f).output().unwrap();
            if !t.status.success() {
                failures.push(format!("example {}: pg test failed", i));
            }
        }
        programs += 1;
    }
    assert!(programs >= 7);
    let table = &text[text.find("## Habits").unwrap()..];
    let mut rows = 0;
    for line in table.lines().filter(|l| l.starts_with("| `")) {
        let cells: Vec<&str> = line.split(" | ").collect();
        let snippet = cells[0].trim_start_matches("| `").trim_end_matches('`');
        let code = &cells[2][..5];
        let src = format!(
            "fn main(io: Io) {{\n    let xs = [1]\n    let x = 1.5\n    let c = true\n    {}\n}}\n",
            snippet.replace("\\\\", "\\")
        );
        let f = dir.join(format!("h{}.pg", rows));
        std::fs::write(&f, &src).unwrap();
        let out = pg().args(["check", "--json"]).arg(&f).output().unwrap();
        let first = String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .to_string();
        let fix = cells[2].contains("with a fix");
        if !first.contains(&format!("\"code\":\"{}\"", code))
            || fix == first.contains("\"fixes\":[]")
        {
            failures.push(format!("habit `{}`: {}", snippet, first));
        }
        rows += 1;
    }
    assert!(rows >= 13);
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

/// `pg site`, `pg doc --html`, the playground's examples and the `pg playground` server.
#[test]
fn website_and_playground() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("pg-site-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let out = pg().arg("site").arg(&dir).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for page in [
        "index.html",
        "reference.html",
        "errors.html",
        "prelude.html",
        "design.html",
        "std/json.html",
        "playground/index.html",
        "playground/playground.js",
        "style.css",
    ] {
        assert!(dir.join(page).is_file(), "missing {}", page);
    }
    let index = std::fs::read_to_string(dir.join("index.html")).unwrap();
    assert!(
        index.contains("href=\"reference.html\"") && index.contains("<span class=\"k\">fn</span>")
    );
    let errors = std::fs::read_to_string(dir.join("errors.html")).unwrap();
    assert!(errors.contains("id=\"e0342-non-exhaustive-match\""));
    let regex = std::fs::read_to_string(dir.join("std/regex.html")).unwrap();
    assert!(regex.contains("href=\"../style.css\"") && regex.contains("compile"));

    // `pg doc --html` for a program and its modules
    let docs = dir.join("api");
    let out = pg()
        .args(["doc", "tests/run/modules.pg", "--html"])
        .arg(&docs)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        std::fs::read_to_string(docs.join("index.html"))
            .unwrap()
            .contains("<li><a href=")
    );

    // every playground example compiles and runs
    let html = std::fs::read_to_string(root.join("playground/index.html")).unwrap();
    let mut examples = 0;
    for part in html.split("<script type=\"text/x-pg\"").skip(1) {
        let start = part.find('>').unwrap() + 1;
        let src = &part[start..part.find("</script>").unwrap()];
        let f = dir.join(format!("example{}.pg", examples));
        std::fs::write(&f, src.trim_start()).unwrap();
        let out = pg().arg("run").arg(&f).output().unwrap();
        assert!(
            out.status.success(),
            "playground example {} failed:\n{}{}",
            examples,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        examples += 1;
    }
    assert!(examples >= 5);

    // the server: static files, /api/run with a time limit
    let port = 20000 + (std::process::id() % 20000) as u16;
    let mut server = pg()
        .args([
            "playground",
            "--native",
            "--timeout",
            "3",
            "--port",
            &port.to_string(),
            "--site",
        ])
        .arg(&dir)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let request = |method: &str, path: &str, body: &str| -> String {
        use std::io::{Read, Write};
        for _ in 0..50 {
            if let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", port)) {
                write!(
                    s,
                    "{} {} HTTP/1.1\r\nhost: x\r\ncontent-length: {}\r\n\r\n{}",
                    method,
                    path,
                    body.len(),
                    body
                )
                .unwrap();
                let mut r = String::new();
                s.read_to_string(&mut r).unwrap();
                return r;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("the playground server did not start");
    };
    let page = request("GET", "/playground/", "");
    assert!(
        page.starts_with("HTTP/1.1 200") && page.contains("PG playground"),
        "{}",
        page
    );
    assert!(request("GET", "/../Cargo.toml", "").starts_with("HTTP/1.1 404"));
    let ran = request(
        "POST",
        "/api/run",
        "fn main(io: Io) {\n    io.println(\"hi {1 + 1}\")\n}\n",
    );
    assert!(
        ran.contains("\"stdout\":\"hi 2\\n\"") && ran.contains("\"code\":0"),
        "{}",
        ran
    );
    let looped = request(
        "POST",
        "/api/run",
        "fn main(io: Io) {\n    while true {\n    }\n}\n",
    );
    assert!(looped.contains("\"timed_out\":true"), "{}", looped);
    let bad = request(
        "POST",
        "/api/run",
        "fn main(io: Io) {\n    let x: Int = \"a\"\n}\n",
    );
    assert!(
        bad.contains("E0300") && !bad.contains(&dir.display().to_string()),
        "{}",
        bad
    );
    server.kill().unwrap();
    let _ = server.wait();

    // sandboxed: compiled to wasm32-wasi, with no access to the host's files
    if std::env::var_os("PG_WASM").is_some() {
        let port = port + 1;
        let mut server = pg()
            .args([
                "playground",
                "--timeout",
                "20",
                "--port",
                &port.to_string(),
                "--site",
            ])
            .arg(&dir)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let request = |body: &str| -> String {
            use std::io::{Read, Write};
            for _ in 0..50 {
                if let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", port)) {
                    write!(
                        s,
                        "POST /api/run HTTP/1.1\r\ncontent-length: {}\r\n\r\n{}",
                        body.len(),
                        body
                    )
                    .unwrap();
                    let mut r = String::new();
                    s.read_to_string(&mut r).unwrap();
                    return r;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            panic!("the playground server did not start");
        };
        let manifest = root.join("Cargo.toml").display().to_string();
        let ran = request(&format!(
            "fn main(io: Io) {{\n    io.println(\"read: {{io.fs().read_file(\"{}\").is_ok()}}\")\n}}\n",
            manifest
        ));
        assert!(ran.contains("\"stdout\":\"read: false\\n\""), "{}", ran);
        server.kill().unwrap();
        let _ = server.wait();
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `pg mcp` answers the Model Context Protocol handshake and runs its tools.
#[test]
fn mcp_server() {
    use std::io::Write;
    let lines = [
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"pg_check","arguments":{"source":"fn main(io: Io) {\n    let x: Int = \"a\"\n}\n"}}}"#,
        r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"pg_run","arguments":{"source":"fn main(io: Io) {\n    io.println(\"hi {io.args()}\")\n}\n","args":["a"]}}}"#,
        r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"pg_fmt","arguments":{"source":"fn main() {\nlet x=1\n}\n"}}}"#,
        r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"pg_explain","arguments":{"code":"e0342"}}}"#,
        r#"{"jsonrpc":"2.0","id":7,"method":"nope"}"#,
        r#"{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"pg_run","arguments":{"source":"fn main(io: Io) {\n    for i in 0..100000 {\n        io.println(\"line {i}\")\n    }\n}\n","release":true,"max_output_bytes":2048}}}"#,
        r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"pg_run","arguments":{"source":"fn main(io: Io) {\n    io.println(\"got {io.read_line()}\")\n}\n","stdin":"hello\n"}}}"#,
        r#"{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"pg_check","arguments":{"source":"fn main(io: Io) {\n    let n = 1\n    n = 2\n    io.println(n.show())\n}\n"}}}"#,
        r#"{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"pg_rename","arguments":{"source":"fn main(io: Io) {\n    let a = 1\n    io.println(a.show())\n}\n","line":2,"col":9,"new_name":"count"}}}"#,
        r#"{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"pg_query","arguments":{"source":"fn main(io: Io) {\n    let a = 1\n    io.println(a.show())\n}\n","query":"references","line":3,"col":16}}}"#,
        r#"{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"pg_fix","arguments":{"source":"fn main(io: Io) {\n    let n = 1\n    n = 2\n    io.println(n.show())\n}\n"}}}"#,
        r#"{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"pg_doc","arguments":{"module":"language"}}}"#,
        r#"{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"pg_audit","arguments":{"source":"fn main(io: Io) {\n    let x: Int = \"a\"\n}\n"}}}"#,
    ];
    let mut child = pg()
        .arg("mcp")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all((lines.join("\n") + "\n").as_bytes())
        .unwrap();
    let out = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
    let replies: Vec<&str> = out.lines().collect();
    assert_eq!(replies.len(), 15, "{}", out);
    assert!(replies[0].contains("\"serverInfo\"") && replies[0].contains("\"tools\""));
    for tool in [
        "pg_check",
        "pg_run",
        "pg_test",
        "pg_fmt",
        "pg_verify",
        "pg_explain",
        "pg_guide",
        "pg_doc",
        "pg_audit",
        "pg_fix",
        "pg_query",
        "pg_rename",
        "pg_facts",
        "pg_packages",
    ] {
        assert!(
            replies[1].contains(&format!("\"name\":\"{}\"", tool)),
            "{} missing",
            tool
        );
    }
    assert!(
        replies[2].contains("E0300")
            && replies[2].contains("\"isError\":true")
            && replies[2].contains("main.pg")
    );
    assert!(
        replies[3].contains("hi [\\\"a\\\"]") && replies[3].contains("\"isError\":false"),
        "{}",
        replies[3]
    );
    assert!(
        replies[4].contains("fn main() {\\n    let x = 1\\n}\\n"),
        "{}",
        replies[4]
    );
    assert!(replies[5].contains("non-exhaustive"));
    assert!(replies[6].contains("-32601"));
    // long output keeps its start and its end, cut at line boundaries
    assert!(
        replies[7].contains("line 0\\nline 1\\n")
            && replies[7].contains("bytes of output left out ...]\\nline ")
            && replies[7].contains("line 99999\\n")
            && replies[7].len() < 4000,
        "{}",
        replies[7]
    );
    assert!(
        replies[8].contains("got Some(\\\"hello\\\")"),
        "{}",
        replies[8]
    );
    // diagnostics carry exact edits, and pg_fix applies them
    assert!(
        replies[9].contains("use `var` instead of `let`") && replies[9].contains("end_col"),
        "{}",
        replies[9]
    );
    assert!(
        replies[10].contains("--- renamed source ---")
            && replies[10].contains("    let count = 1\\n    io.println(count.show())"),
        "{}",
        replies[10]
    );
    assert!(
        replies[11].contains(r#"\"file\":\"main.pg\",\"line\":2"#),
        "{}",
        replies[11]
    );
    assert!(
        replies[12].contains("--- fixed source ---")
            && replies[12].contains("    var n = 1\\n")
            && replies[12].contains("\"isError\":false"),
        "{}",
        replies[12]
    ); // the language reference, and no audit of a program that does not type-check
    assert!(
        replies[13].contains("test")
            && replies[13].contains("requires")
            && replies[13].len() > 20000
    );
    assert!(
        replies[14].contains("E0300") && replies[14].contains("\"isError\":true"),
        "{}",
        replies[14]
    );
}

/// A registry served over HTTP by `pg registry serve`: publishing, owners, yanks, and a
/// server that refuses changes no owner signed.
#[test]
fn registry_http() {
    let dir = std::env::temp_dir().join(format!("pg-reg-http-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let port = 40000 + (std::process::id() % 20000) as u16;
    let reg = format!("sparse+http://127.0.0.1:{}", port);
    let mut server = pg()
        .args(["registry", "serve"])
        .arg(dir.join("served"))
        .args(["--port", &port.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..50 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let run = |cwd: &Path, home: &str, args: &[&str]| {
        let out = pg()
            .current_dir(cwd)
            .env("PG_HOME", dir.join(home))
            .args(args)
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).to_string()
                + &String::from_utf8_lossy(&out.stderr),
        )
    };
    let write = |p: std::path::PathBuf, s: &str| std::fs::write(p, s).unwrap();
    let set_version = |p: &Path, from: &str, to: &str| {
        let t = std::fs::read_to_string(p.join("pg.toml")).unwrap();
        write(
            p.join("pg.toml"),
            &t.replace(
                &format!("version = \"{}\"", from),
                &format!("version = \"{}\"", to),
            ),
        );
    };
    assert!(run(&dir, "alice", &["keygen"]).0);
    assert!(run(&dir, "mallory", &["keygen"]).0);

    assert!(run(&dir, "alice", &["new", "greet", "--lib"]).0);
    let greet = dir.join("greet");
    set_version(&greet, "0.1.0", "1.0.0");
    write(
        greet.join("src/lib.pg"),
        "pub fn hi(n: Str) -> Str { \"hi {n}\" }\n",
    );
    let (ok, out) = run(&greet, "alice", &["publish", "--registry", &reg]);
    assert!(ok && out.contains("accepted greet 1.0.0"), "{}", out);
    let (ok, out) = run(&greet, "alice", &["publish", "--registry", &reg]);
    assert!(!ok && out.contains("immutable"), "{}", out);

    assert!(run(&dir, "alice", &["new", "app"]).0);
    let app = dir.join("app");
    let (ok, out) = run(
        &app,
        "alice",
        &["add", "greet", "--version", "1", "--registry", &reg],
    );
    assert!(ok, "{}", out);
    write(
        app.join("src/main.pg"),
        "import greet\nfn main(io: Io) { io.println(greet.hi(\"pg\")) }\n",
    );
    let (ok, out) = run(&app, "alice", &["run"]);
    assert!(ok && out.contains("hi pg"), "{}", out);

    // mallory cannot publish a package she does not own
    let evil = dir.join("evil");
    std::fs::create_dir_all(&evil).unwrap();
    assert!(run(&evil, "mallory", &["new", "greet", "--lib"]).0);
    set_version(&evil.join("greet"), "0.1.0", "1.5.0");
    let (ok, out) = run(
        &evil.join("greet"),
        "mallory",
        &["publish", "--registry", &reg],
    );
    assert!(!ok && out.contains("not an owner"), "{}", out);
    // nor can she send the server an index that makes her the owner
    let (ok, out) = run(
        &evil.join("greet"),
        "mallory",
        &["publish", "--registry", "../local"],
    );
    assert!(ok, "{}", out);
    let mut forged = b"PGREG 1\n".to_vec();
    for (name, file) in [
        ("index/greet.toml", evil.join("local/index/greet.toml")),
        (
            "pkg/greet/greet-1.5.0.pgpkg",
            evil.join("local/pkg/greet/greet-1.5.0.pgpkg"),
        ),
    ] {
        let data = std::fs::read(file).unwrap();
        forged.extend_from_slice(format!("{} {}\n", data.len(), name).as_bytes());
        forged.extend_from_slice(&data);
        forged.push(b'\n');
    }
    let body = dir.join("forged.pgreg");
    std::fs::write(&body, forged).unwrap();
    let refused = std::process::Command::new("curl")
        .args(["-s", "-w", " %{http_code}", "--data-binary"])
        .arg(format!("@{}", body.display()))
        .arg(format!("http://127.0.0.1:{}/api/v1/update/greet", port))
        .output()
        .unwrap();
    let refused = String::from_utf8_lossy(&refused.stdout);
    assert!(
        refused.ends_with(" 400") && refused.contains("owners cannot be removed or changed"),
        "{}",
        refused
    );

    // a new release, then a signed yank: `pg update` skips it
    set_version(&greet, "1.0.0", "1.1.0");
    write(
        greet.join("src/lib.pg"),
        "pub fn hi(n: Str) -> Str { \"bad {n}\" }\n",
    );
    assert!(run(&greet, "alice", &["publish", "--registry", &reg]).0);
    let (ok, out) = run(&greet, "alice", &["yank", "1.1.0", "--registry", &reg]);
    assert!(ok, "{}", out);
    let (ok, out) = run(&app, "alice", &["update"]);
    assert!(ok, "{}", out);
    let (ok, out) = run(&app, "alice", &["run"]);
    assert!(ok && out.contains("hi pg"), "{}", out);

    let page = std::process::Command::new("curl")
        .arg("-s")
        .arg(format!("http://127.0.0.1:{}/", port))
        .output()
        .unwrap();
    assert!(
        String::from_utf8_lossy(&page.stdout).contains(">greet</a></td><td>1.0.0</td><td>2</td>")
    );
    server.kill().unwrap();
    let _ = server.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn profiler() {
    if cfg!(windows) {
        return;
    }
    let folded = std::env::temp_dir().join(format!("pg-prof-{}.folded", std::process::id()));
    let out = pg()
        .args(["run", "--profile", "tests/trace/hot.pg"])
        .env("PG_PROFILE_OUT", &folded)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{}", err);
    assert_eq!(String::from_utf8_lossy(&out.stdout), "832040 25997\n");
    let row = err
        .lines()
        .find(|l| l.ends_with(" main.count_primes"))
        .unwrap_or_else(|| panic!("no row for count_primes in:\n{}", err));
    // nearly all of the time is in count_primes
    let total: f64 = row.split('%').next().unwrap().trim().parse().unwrap();
    assert!(total > 50.0, "{}", err);
    let stacks = std::fs::read_to_string(&folded).unwrap();
    assert!(
        stacks
            .lines()
            .any(|l| l.starts_with("main.main;main.count_primes ")),
        "{}",
        stacks
    );
    // time in the C runtime is reported under its own name, below its caller
    let out = pg()
        .args(["run", "--profile", "tests/trace/hot_runtime.pg"])
        .env("PG_PROFILE_OUT", &folded)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{}", err);
    assert!(err.contains("runtime: float formatting"), "{}", err);
    let stacks = std::fs::read_to_string(&folded).unwrap();
    assert!(
        stacks
            .lines()
            .any(|l| l.starts_with("main.main;main.format_many;runtime: float formatting ")),
        "{}",
        stacks
    );
    // deep recursion with runtime calls in between: the sampler crashed on half-made frames
    for _ in 0..2 {
        let out = pg()
            .args(["run", "--profile", "tests/trace/hot_recursive.pg"])
            .env("PG_PROFILE_OUT", &folded)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success() && err.contains("std.MapTree.del"),
            "{}",
            err
        );
    }
    let _ = std::fs::remove_file(&folded);
}

#[test]
fn debugger() {
    if Command::new("gdb").arg("--version").output().is_err() {
        return;
    }
    let dir = std::env::temp_dir().join(format!("pg-gdb-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cmds = dir.join("cmds.gdb");
    std::fs::write(
        &cmds,
        "break tests/trace/debug.pg:5\ncontinue\nprint total_3\ndelete\nbreak tests/trace/debug.pg:7\ncontinue\nprint total_3\nbt\n",
    )
    .unwrap();
    let out = pg()
        .args(["debug", "tests/trace/debug.pg"])
        .env("PG_DEBUGGER", "gdb")
        .env("PG_DEBUG_BATCH", &cmds)
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    for want in [
        // stopped at main, then in the loop and after it, with PG names and values
        "pg_main__main (",
        "debug.pg:10",
        "pg_main__greet (p0_name=\"world\", p1_xs=[3 element(s)])",
        "5\t        total += x",
        "$1 = 0",
        "$2 = 6",
        "debug.pg:11",
    ] {
        assert!(text.contains(want), "missing `{}` in:\n{}", want, text);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bindgen() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/bindgen");
    let out = pg()
        .arg("bindgen")
        .arg(root.join("geo.h"))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let generated = String::from_utf8_lossy(&out.stdout).to_string();
    // the committed geo.pg is what bindgen makes (C `long` is 32 bits on Windows)
    if !cfg!(windows) {
        let want = std::fs::read_to_string(root.join("geo.pg")).unwrap();
        assert_eq!(
            generated, want,
            "regenerate with `pg bindgen geo.h -o geo.pg`"
        );
    }
    for skipped in [
        "geo_twice: it is defined",
        "geo_printf: variadic",
        "geo_ratio: result: `float`",
    ] {
        assert!(
            generated.contains(skipped),
            "missing `{}` in:\n{}",
            skipped,
            generated
        );
    }
    let run = pg()
        .current_dir(&root)
        .args(["run", "--link", "geo.c", "main.pg"])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "1.5 2.5\narea 6.0\nsides 4 version 3\nchecksum 96 sum 6\n[3.0, 6.0] 42\n3 [250, 251, 252] [-1, 2]\ngeo!\n21 42\n4 0 2 false -1\n"
    );
}

/// `std.cli` and `std.csv` together: the `csvstat` example on a real file.
#[test]
fn cli_and_csv() {
    let dir = std::env::temp_dir().join(format!("pg-csvstat-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let data = dir.join("d.csv");
    std::fs::write(
        &data,
        "item;price;qty\n\"pen; blue\";1.5;10\nbook;12;2\nbad;x;1\n",
    )
    .unwrap();
    let out = pg()
        .args(["run", "examples/csvstat.pg"])
        .arg(&data)
        .args(["-s", ";", "--column=price"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).replace('\r', ""),
        "price: n=2 min=1.5 max=12.0 mean=6.75\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = pg()
        .args(["run", "examples/csvstat.pg", "--", "--bogus"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).starts_with("error: unknown option `--bogus`"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The expected output of each stress program comes from an independent Python model in
/// tests/models; the model and the recorded output must agree (skipped without python3).
#[test]
fn stress_models_match() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut models: Vec<_> = std::fs::read_dir(root.join("tests/models"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "py"))
        .collect();
    models.sort();
    assert!(models.len() >= 2, "no models found");
    for model in models {
        let name = model.file_stem().unwrap().to_str().unwrap().to_string();
        let out = match Command::new("python3").arg(&model).output() {
            Ok(o) => o,
            Err(_) => return,
        };
        assert!(out.status.success(), "{name}: model failed");
        let want = std::fs::read_to_string(root.join(format!("tests/run/{name}.out"))).unwrap();
        assert_eq!(
            // Python writes \r\n on Windows
            String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"),
            want,
            "{name}: model and .out disagree"
        );
    }
}

/// Programs that start threads keep a pool of freed nodes per thread; a worker thread frees
/// its pool when it ends, so repeated `par_map` calls do not grow memory (Linux: run under
/// an address-space limit that the leaked pools would exceed, about 1.2 GB).
#[test]
fn worker_pools_are_freed() {
    if !cfg!(target_os = "linux") {
        return;
    }
    let dir = std::env::temp_dir().join(format!("pg-pools-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let c = dir.join("prog.c");
    let exe = dir.join("prog");
    let generated = pg()
        .arg("emit-c")
        .arg("tests/run/parallel_trees.pg")
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(generated.status.success());
    std::fs::write(&c, generated.stdout).unwrap();
    let st = Command::new("cc")
        .args(["-std=gnu11", "-w", "-O2"])
        .arg(&c)
        .arg("-o")
        .arg(&exe)
        .args(["-lm", "-pthread"])
        .status()
        .unwrap();
    assert!(st.success());
    let out = Command::new("sh")
        .arg("-c")
        .arg(format!("ulimit -v 400000 && exec {}", exe.display()))
        .env("PG_THREADS", "4")
        .env("MALLOC_ARENA_MAX", "2")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A trait's default body is checked once, generically: an error in it is reported once
/// however many impls there are, and also when there is none.
#[test]
fn trait_defaults_checked_once() {
    let dir = std::env::temp_dir().join(format!("pg-defaults-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("t.pg");
    let impls = ["Int", "Str", "Bool"]
        .iter()
        .map(|t| format!("impl T for {t} {{\n    fn a(self) -> Int {{\n        1\n    }}\n}}\n"))
        .collect::<Vec<_>>()
        .join("\n");
    let src = format!(
        "trait T {{\n    fn a(self) -> Int\n    fn b(self) -> Int {{\n        self.a() + zzz\n    }}\n}}\n\n{impls}\nfn main(io: Io) {{\n    io.println(5.b())\n}}\n"
    );
    std::fs::write(&f, src).unwrap();
    let out = pg().args(["check", "--json"]).arg(&f).output().unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    assert_eq!(text.matches("E0309").count(), 1, "{}", text);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Code written as in another language gets a hint with the PG way.
#[test]
fn habit_hints() {
    let dir = std::env::temp_dir().join(format!("pg-habits-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let cases = [
        ("let x = let y = 3", "`let` is a statement, not a value"),
        ("loop {\n        break\n    }", "PG has no `loop`"),
        ("let f = 3 as Float", "PG has no `as` casts"),
        ("let a = [0; 5]", "write `[x].repeat(n)`"),
        (
            "let x = 1.5\n    io.println(\"{x:.2}\")",
            "`{x.to_fixed(2)}`",
        ),
        (
            "io.println(\"{\\\"a\\\": 1}\")",
            "write a literal brace as `\\\\{`",
        ),
        ("io.println(\"a { b\")", "opened a nested string"),
        (
            "for (i, x) in [1, 2] {\n        io.println(\"{i} {x}\")\n    }",
            "`.enumerate()` pairs each element with its index",
        ),
        ("let c = 'a'", "strings use double quotes"),
        (
            "let x = true\n    let s = x ? 1 : 2",
            "there is no `c ? a : b`",
        ),
        ("let n: String = \"a\"", "PG calls this type `Str`"),
        ("let v: Vec[Int] = []", "PG writes an array type `[T]`"),
        ("let k = [1].size()", "PG calls this `len`"),
        (
            "let ys = [2, 1].iter().collect()",
            "PG calls this `to_array`",
        ),
        (
            "let ws = \"a b\".split_whitespace()",
            "PG calls this `words`",
        ),
        (
            "var s: Set[Int] = Set.new()\n    s.add(3)",
            "PG calls this `insert`",
        ),
        (
            "var m: HashMap[Str, Int] = HashMap.new()\n    m.insert(\"a\", 1)",
            "PG calls this `set`",
        ),
        (
            "let m: HashMap[Str, Int] = HashMap.new()\n    let v = m[\"a\"]",
            "a map is read with `m.get(key)`",
        ),
        (
            "var m: Map[Str, Int] = Map.new()\n    m[\"a\"] = 1",
            "a map is changed with `m.set(key, value)`",
        ),
        ("let e = Option::None", "PG writes paths with `.`"),
        (
            "'outer: while true {\n        break\n    }",
            "PG has no loop labels",
        ),
        (
            "fn inner() -> Int {\n        1\n    }",
            "functions cannot be declared inside a block",
        ),
        ("let v: [Int] = Vec.new()", "an empty array is `[]`"),
        ("let s = \"\\u{zz}\"", "`z` is not a hex digit"),
        ("let x = 2 ** 3", "PG has no `**` operator"),
        ("let x = ~3", "bitwise NOT is `x ^ -1`"),
        (
            "let n = Int.LARGEST",
            "integer types have `Int.MIN` and `Int.MAX`",
        ),
        (
            "var m: HashMap[Str, Int] = HashMap.new()\n    m.entry(\"a\")",
            "PG calls this `update`",
        ),
        ("let b = 300.to_u8()", "PG calls this `to_uint8`"),
        ("let b = 3.as_i32()", "PG calls this `to_int32`"),
        ("let f = 3.to_f64()", "PG calls this `to_float`"),
        ("let n = 2.5.to_i64()", "PG calls this `to_int`"),
        ("let n = 3.to_uint8().to_usize()", "PG calls this `to_int`"),
    ];
    for (code, want) in cases {
        let f = dir.join("h.pg");
        std::fs::write(&f, format!("fn main(io: Io) {{\n    {}\n}}\n", code)).unwrap();
        let o = pg().arg("check").arg("--json").arg(&f).output().unwrap();
        let out = String::from_utf8_lossy(&o.stdout);
        assert!(out.contains(want), "{}\n=> {}", code, out);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_coverage() {
    let has = |t: &str| {
        Command::new(t)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !cfg!(unix) || !has("gcov") || !has("gcc") {
        return;
    }
    let d = std::env::temp_dir().join(format!("pg-cov-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    std::fs::write(
        d.join("t.pg"),
        "fn sign(n: Int) -> Int {\n    if n < 0 {\n        -1\n    } else {\n        1\n    }\n}\n\nfn unused(x: Int) -> Int {\n    x * 2\n}\n\nfn main() {}\n\ntest \"sign\" {\n    assert(sign(5) == 1)\n}\n",
    )
    .unwrap();
    let out = pg()
        .args(["test", "--coverage", "t.pg"])
        .env("CC", "gcc")
        .current_dir(&d)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let lcov = std::fs::read_to_string(d.join("pg-coverage.lcov")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&d);
    assert!(
        out.status.success(),
        "{}{}",
        text,
        String::from_utf8_lossy(&out.stderr)
    );
    // line 3 (`-1`) and the uncalled `unused` (9-10) never ran
    assert!(
        text.contains("t.pg") && text.contains("not run: 3, 9-10"),
        "{}",
        text
    );
    assert!(
        lcov.contains("DA:3,0") && lcov.contains("DA:5,1"),
        "{}",
        lcov
    );
}

/// `pg build --coverage`: every run of the built program adds to the counts, and
/// `pg coverage DIR` reports them. The `else` branch that did not run is reported as not
/// run (the function's return used to carry its line, so it counted as run).
#[test]
fn build_output_is_a_directory() {
    // `-o DIR` is the user's mistake, reported as such (it was "a bug in the PG compiler")
    let d = std::env::temp_dir().join(format!("pg-odir-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("out")).unwrap();
    std::fs::write(
        d.join("m.pg"),
        "fn main(io: Io) {\n    io.println(\"hi\")\n}\n",
    )
    .unwrap();
    let o = pg()
        .args(["build", "m.pg", "-o", "out"])
        .current_dir(&d)
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&o.stderr).to_string();
    assert_eq!(o.status.code(), Some(1), "{err}");
    assert!(
        err.contains("the output `out` is a directory: give `-o` a file name, such as `out/m`"),
        "{err}"
    );
    assert!(!err.contains("bug in the PG compiler"), "{err}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn par_map_loop_memory_flat() {
    // BUGS #91: every par_map call leaked a 64 KB slab per worker and the time was
    // quadratic in the number of calls (194 MB over 3000 calls before the fix)
    let o = pg()
        .args(["run", "--release", "tests/perf/par_map_loop_memory.pg"])
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert_eq!(out, "total 28800\nmemory stays flat\n");
}

#[test]
fn build_coverage() {
    let has = |t: &str| {
        Command::new(t)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !cfg!(unix) || !has("gcov") || !has("gcc") {
        return;
    }
    let d = std::env::temp_dir().join(format!("pg-bcov-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("c.pg"),
        "fn main(io: Io) {\n    let a = io.args()\n    if a.len() > 0 && a[0] == \"one\" {\n        io.println(\"one\")\n    } else if a.len() > 0 && a[0] == \"two\" {\n        io.println(\"two\")\n    } else {\n        io.println(\"none\")\n    }\n}\n\ntest \"not counted in a build\" {\n    assert(1 + 1 == 2)\n}\n",
    )
    .unwrap();
    let pgc = |args: &[&str]| {
        let o = pg()
            .args(args)
            .env("CC", "gcc")
            .current_dir(&d)
            .output()
            .unwrap();
        (
            o.status.success(),
            String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr),
        )
    };
    let (ok, text) = pgc(&["build", "--coverage", "c.pg", "-o", "bin/c"]);
    assert!(ok, "{}", text);
    let exe = d.join("bin/c");
    let run = |arg: &str| {
        let mut c = Command::new(&exe);
        if !arg.is_empty() {
            c.arg(arg);
        }
        String::from_utf8_lossy(&c.output().unwrap().stdout).to_string()
    };
    assert_eq!(run("one"), "one\n");
    let (ok, text) = pgc(&["coverage", "bin/c.coverage"]);
    assert!(
        ok && text.contains("4/7 lines") && text.contains("not run: 5-6, 8"),
        "{}",
        text
    );
    assert_eq!(run("two"), "two\n");
    assert_eq!(run(""), "none\n");
    let (ok, text) = pgc(&["coverage", "bin/c.coverage"]);
    let lcov = std::fs::read_to_string(d.join("pg-coverage.lcov")).unwrap_or_default();
    assert!(ok && text.contains("7/7 lines"), "{}", text);
    // counts add up over the three runs
    assert!(
        lcov.contains("DA:2,3") && lcov.contains("DA:4,1") && lcov.contains("DA:8,1"),
        "{}",
        lcov
    );
    // a new build starts from zero
    let (ok, _) = pgc(&["build", "--coverage", "c.pg", "-o", "bin/c"]);
    assert!(ok);
    assert_eq!(run("two"), "two\n");
    let (_, text) = pgc(&["coverage", "bin/c.coverage"]);
    assert!(text.contains("not run: 4, 8"), "{}", text);
    let (ok, text) = pgc(&["coverage", "c.pg"]);
    assert!(
        !ok && text.contains("not a directory made by `pg build --coverage`"),
        "{}",
        text
    );
    let (ok, text) = pgc(&["build", "--coverage", "--release", "c.pg"]);
    assert!(!ok && text.contains("native debug builds"), "{}", text);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn bench_blocks() {
    let d = std::env::temp_dir().join(format!("pg-bench-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    std::fs::write(
        d.join("b.pg"),
        "fn fib(n: Int) -> Int {\n    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }\n}\n\nfn main() {}\n\ntest \"fib\" {\n    assert(fib(10) == 55)\n}\n\nbench \"fib 15\" {\n    black_box(fib(black_box(15)))\n}\n\nbench \"text\" {\n    let s = black_box(\"ab\".repeat(10))\n    black_box(s.len())\n}\n",
    )
    .unwrap();
    let bench = pg()
        .args(["bench", "b.pg"])
        .env("PG_BENCH_MS", "20")
        .current_dir(&d)
        .output()
        .unwrap();
    let filtered = pg()
        .args(["bench", "b.pg", "--filter", "text"])
        .env("PG_BENCH_MS", "20")
        .current_dir(&d)
        .output()
        .unwrap();
    let test = pg()
        .args(["test", "b.pg"])
        .current_dir(&d)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&d);
    let out = String::from_utf8_lossy(&bench.stdout).to_string();
    assert!(
        bench.status.success(),
        "{}{}",
        out,
        String::from_utf8_lossy(&bench.stderr)
    );
    assert!(
        out.contains("bench fib 15") && out.contains("bench text") && out.contains("/iter"),
        "{}",
        out
    );
    let f = String::from_utf8_lossy(&filtered.stdout).to_string();
    assert!(f.contains("bench text") && !f.contains("fib 15"), "{}", f);
    // `pg test` checks the benches but runs only the tests
    let t = String::from_utf8_lossy(&test.stdout).to_string();
    assert!(
        test.status.success() && t.contains("1 passed") && !t.contains("bench"),
        "{}",
        t
    );
}

#[test]
fn sanitize_flag() {
    let ok = Command::new("cc")
        .args([
            "-fsanitize=address,undefined",
            "-x",
            "c",
            "-",
            "-o",
            "/dev/null",
        ])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut c| {
            use std::io::Write;
            c.stdin
                .take()
                .unwrap()
                .write_all(b"int main(void){return 0;}")?;
            c.wait()
        })
        .is_ok_and(|s| s.success());
    if !cfg!(target_os = "linux") || !ok {
        return;
    }
    let d = std::env::temp_dir().join(format!("pg-san-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    // a clean program runs; C code with a heap overflow, linked through `unsafe extern`,
    // is stopped by AddressSanitizer
    std::fs::write(d.join("bad.c"), "#include <stdlib.h>\nlong long poke(long long i) { char *p = malloc(4); p[i] = 1; long long r = p[0]; free(p); return r; }\n").unwrap();
    std::fs::write(
        d.join("t.pg"),
        "unsafe extern fn poke(i: Int) -> Int = \"poke\"\n\nfn main(io: Io) {\n    let xs = [3, 1, 2].sorted()\n    io.println(\"{xs} {poke(io.args().len() + 2)}\")\n}\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        pg().args(["run", "--sanitize", "--link", "bad.c", "t.pg"])
            .args(args)
            .current_dir(&d)
            .output()
            .unwrap()
    };
    let good = run(&[]);
    let bad = run(&["a", "b"]);
    // `io.exit` releases what the exiting function owns, so LeakSanitizer finds no leak
    // (it used to report a string held only in a register as a direct leak)
    std::fs::write(
        d.join("exit.pg"),
        r#"fn fail(io: Io, code: Int) -> Int {
    let msg = "failing with code {code} and a long message".repeat(3)
    io.eprintln(msg.slice(0, 4))
    io.exit(code)
}

fn main(io: Io) {
    let mode = io.args()[0]
    let keep = "caller value ".repeat(20)
    let xs = [keep, keep + "!"]
    if let Err(e) = (if mode == "err" { Err("bad thing, and some more text {mode}") } else { Ok(()) }) {
        io.eprintln(e)
        io.exit(2)
    }
    if mode == "caller" {
        let _ = fail(io, 3)
    }
    for x in xs {
        let y = x + mode
        if mode == "loop" && y.len() > 10 {
            io.exit(4)
        }
    }
    let n = xs.len() + (if mode == "expr" { fail(io, 5) } else { 0 })
    io.println("{n}")
}
"#,
    )
    .unwrap();
    for (mode, code) in [
        ("err", 2),
        ("caller", 3),
        ("loop", 4),
        ("expr", 5),
        ("none", 0),
    ] {
        let o = pg()
            .args(["run", "--sanitize", "exit.pg", mode])
            .current_dir(&d)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(code), "{}: {}", mode, err);
        assert!(!err.contains("Sanitizer"), "{}: {}", mode, err);
    }
    let _ = std::fs::remove_dir_all(&d);
    let text = String::from_utf8_lossy(&good.stdout).to_string();
    assert!(
        good.status.success() && text.starts_with("[1, 2, 3]"),
        "{}{}",
        text,
        String::from_utf8_lossy(&good.stderr)
    );
    let err = String::from_utf8_lossy(&bad.stderr).to_string();
    assert!(
        !bad.status.success()
            && (err.contains("heap-buffer-overflow") || err.contains("runtime error")),
        "{}",
        err
    );
}

/// A segmentation fault that is not a stack overflow is not reported as one.
#[test]
fn segv_message() {
    if !cfg!(all(target_os = "linux", target_env = "gnu")) {
        return;
    }
    let d = std::env::temp_dir().join(format!("pg-segv-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    std::fs::write(
        d.join("boom.c"),
        "long long boom(long long x) { int *p = (int *)(x * 8); return *p; }\n",
    )
    .unwrap();
    std::fs::write(
        d.join("t.pg"),
        "unsafe extern fn boom(x: Int) -> Int = \"boom\"\n\nfn r(n: Int) -> Int {\n    if n == 0 { 0 } else { 1 + r(n - 1) }\n}\n\nfn main(io: Io) {\n    if io.args().len() > 0 {\n        io.println(\"{r(1000000000)}\")\n    }\n    io.println(\"{boom(16)}\")\n}\n",
    )
    .unwrap();
    let run = |args: &[&str]| {
        let o = pg()
            .args(["run", "--link", "boom.c", "t.pg"])
            .args(args)
            .current_dir(&d)
            .output()
            .unwrap();
        String::from_utf8_lossy(&o.stderr).to_string()
    };
    let wild = run(&[]);
    let deep = run(&["deep"]);
    let _ = std::fs::remove_dir_all(&d);
    assert!(wild.contains("not a stack overflow"), "{}", wild);
    assert!(deep.contains("fatal: stack overflow"), "{}", deep);
}

/// Writes that fail (a full disk) return `Err`, not `Ok` (found by apps/snap).
#[test]
fn write_errors_reported() {
    if !Path::new("/dev/full").exists() {
        return;
    }
    let d = std::env::temp_dir().join(format!("pg-full-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    let f = d.join("t.pg");
    std::fs::write(
        &f,
        "fn main(io: Io) {\n    let fs = io.fs()\n    io.println(\"{fs.write_bytes(\"/dev/full\", [1.to_uint8()].repeat(100000))}\")\n    io.println(\"{fs.write_file(\"/dev/full\", \"x\")}\")\n    io.println(\"{fs.append_file(\"/dev/full\", \"x\")}\")\n}\n",
    )
    .unwrap();
    let out = pg().arg("run").arg(&f).output().unwrap();
    let _ = std::fs::remove_dir_all(&d);
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert_eq!(
        text.matches("Err(\"cannot write '/dev/full'").count(),
        3,
        "{}",
        text
    );
}

/// A constant table used at many places is built by one function, from static data: the
/// generated C stays small (it was 2.9 MB, and gcc -O3 ran for minutes; found by apps/kvd).
#[test]
fn const_table_emitted_once() {
    let d = std::env::temp_dir().join(format!("pg-ktab-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    let elems: Vec<String> = (0..2048)
        .map(|i| (i * 2654435761u64 % 4294967291).to_string())
        .collect();
    let uses: Vec<String> = (0..8)
        .map(|k| format!("T[{} + i % 256]", k * 256))
        .collect();
    let src = format!(
        "const T: [Int] = [{}]\n\nfn main(io: Io) {{\n    var c = 0\n    for i in 0..1000 {{\n        c = c ^ {}\n    }}\n    io.println(\"{{c}}\")\n}}\n",
        elems.join(", "),
        uses.join(" ^ ")
    );
    std::fs::write(d.join("t.pg"), src).unwrap();
    let c = pg().arg("emit-c").arg(d.join("t.pg")).output().unwrap();
    let run = pg().arg("run").arg(d.join("t.pg")).output().unwrap();
    let _ = std::fs::remove_dir_all(&d);
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let n = c.stdout.len();
    let base = pg()
        .arg("emit-c")
        .arg("examples/hello.pg")
        .output()
        .unwrap()
        .stdout
        .len();
    assert!(n < base + 60_000, "generated C grew by {} bytes", n - base);
}

/// a crash in one `test` block (a stack overflow, a segfault in C code) fails that
/// test only: the tests after it run and the summary is printed
#[test]
fn test_crash_isolated() {
    if cfg!(windows) {
        return;
    }
    let d = std::env::temp_dir().join(format!("pg-testcrash-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    std::fs::write(
        d.join("t.pg"),
        "fn deep(n: Int) -> Int { if n == 0 { 0 } else { 1 + deep(n - 1) } }\ntest \"first\" { assert(1 + 1 == 2) }\ntest \"overflow\" { assert(deep(100000000) > 0) }\ntest \"panics\" { let xs = [1]; assert(xs[3] == 1) }\ntest \"last\" { assert(true) }\n",
    )
    .unwrap();
    let o = pg()
        .args(["test", "t.pg"])
        .current_dir(&d)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&d);
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(!o.status.success());
    assert!(out.contains("test overflow ... FAILED"), "{}", out);
    assert!(out.contains("test last ... ok"), "{}", out);
    assert!(out.contains("2 passed, 2 failed"), "{}", out);
}

/// under valgrind a program reports no "possibly lost" blocks (it keeps `main` on the
/// process stack and uses plain malloc blocks there), so `--error-exitcode` can gate CI
#[test]
fn valgrind_clean() {
    if std::process::Command::new("valgrind")
        .arg("--version")
        .output()
        .is_err()
    {
        return;
    }
    let d = std::env::temp_dir().join(format!("pg-valgrind-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    std::fs::write(
        d.join("t.pg"),
        "fn main(io: Io) {\n    var m: Map[Str, Int] = Map.new()\n    for i in 0..2000 {\n        m.set(\"k{i}\", i)\n    }\n    let xs = par_map(range(0, 64), fn(x: Int) -> Str { \"v{x * 2}\" })\n    io.println(\"{m.len()} {xs.len()} {xs[63]} {1.5}\")\n}\n",
    )
    .unwrap();
    for opt in ["--release", "--debug"] {
        let mut b = pg();
        b.args(["build", "t.pg", "-o", "t"]).current_dir(&d);
        if opt == "--release" {
            b.arg("--release");
        }
        assert!(b.status().unwrap().success());
        let o = std::process::Command::new("valgrind")
            .args(["--leak-check=full", "--error-exitcode=9", "./t"])
            .current_dir(&d)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&o.stderr).to_string();
        if !o.status.success() {
            let _ = std::fs::remove_dir_all(&d);
            panic!("{opt}: {err}");
        }
        assert_eq!(String::from_utf8_lossy(&o.stdout), "2000 64 v126 1.5\n");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// `pg test --coverage` with two linked C files of the same name (two packages'
/// `native/shim.c`): each gets its own coverage data file
#[test]
fn coverage_two_shims() {
    let has = |t: &str| {
        Command::new(t)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if !cfg!(unix) || !has("gcov") || !has("gcc") {
        return;
    }
    let d = std::env::temp_dir().join(format!("pg-cov2-{}", std::process::id()));
    for sub in ["a", "b"] {
        let _ = std::fs::create_dir_all(d.join(sub));
    }
    std::fs::write(
        d.join("a/shim.c"),
        "long long fa(long long x) { return x + 1; }\n",
    )
    .unwrap();
    std::fs::write(
        d.join("b/shim.c"),
        "long long fb(long long x) { return x * 2; }\n",
    )
    .unwrap();
    std::fs::write(
        d.join("t.pg"),
        "unsafe extern fn fa(x: Int) -> Int = \"fa\"\nunsafe extern fn fb(x: Int) -> Int = \"fb\"\n\nfn main() {}\n\ntest \"both\" {\n    assert(fa(1) + fb(2) == 6)\n}\n",
    )
    .unwrap();
    let o = pg()
        .args([
            "test",
            "--coverage",
            "--link",
            "a/shim.c",
            "--link",
            "b/shim.c",
            "t.pg",
        ])
        .env("CC", "gcc")
        .current_dir(&d)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&d);
    let out = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{}", out);
    assert!(
        out.contains("1 passed") && out.contains("t.pg") && !out.contains("error"),
        "{}",
        out
    );
}

/// the generated C (runtime included) compiles where implicit declarations and pointer
/// mismatches are errors, as GCC 14 makes them by default: the build passes `-w`, which
/// would hide such a warning on older compilers
#[test]
fn c_strict_gcc14() {
    if !cfg!(target_os = "linux")
        || !Command::new("gcc")
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    {
        return;
    }
    let d = std::env::temp_dir().join(format!("pg-strictc-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    for f in [
        "tests/run/stdlib.pg",
        "tests/run/fs_ops.pg",
        "tests/run/text_boundaries.pg",
    ] {
        let o = pg().args(["emit-c", f]).output().unwrap();
        assert!(o.status.success(), "{f}");
        let c = d.join("t.c");
        std::fs::write(&c, &o.stdout).unwrap();
        let o = Command::new("gcc")
            .args([
                "-std=gnu11",
                "-fsyntax-only",
                "-pthread",
                "-Werror=implicit-function-declaration",
                "-Werror=incompatible-pointer-types",
                "-Werror=int-conversion",
            ])
            .arg(&c)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&o.stderr).to_string();
        assert!(o.status.success(), "{f}: {err}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

/// `pg test --sanitize` on tests that run tasks: no false leak reports (sanitizer
/// builds run the tests in one process)
#[test]
fn test_sanitize_tasks() {
    if !cfg!(target_os = "linux") {
        return;
    }
    let d = std::env::temp_dir().join(format!("pg-santasks-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    std::fs::write(
        d.join("t.pg"),
        "fn slow(io: Io, ms: Int, v: Str) -> Str {\n    io.clock().sleep_ms(ms)\n    v\n}\n\nfn main() {}\n\ntest \"tasks\" (io: Io) {\n    let rs = concurrently(io, [fn(io) { slow(io, 5, \"a\") }, fn(io) { slow(io, 1, \"b\") }])\n    assert(rs == [\"a\", \"b\"])\n}\n\ntest \"again\" (io: Io) {\n    assert(race(io, [fn(io) { slow(io, 50, \"a\") }, fn(io) { slow(io, 1, \"b\") }]) == \"b\")\n}\n",
    )
    .unwrap();
    let o = pg()
        .args(["test", "--sanitize", "t.pg"])
        .current_dir(&d)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&d);
    let out = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success() && out.contains("2 passed"), "{}", out);
}

/// `pg test --sanitize` where a test panics on purpose (`expect_panic`): what the panic
/// held is not freed, so the leak check is skipped with a note instead of failing
#[test]
fn test_sanitize_expect_panic() {
    if !cfg!(target_os = "linux") {
        return;
    }
    let d = std::env::temp_dir().join(format!("pg-sanpanic-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&d);
    std::fs::write(
        d.join("t.pg"),
        "fn at(xs: [Str], i: Int) -> Str {\n    xs[i]\n}\n\nfn main() {}\n\ntest \"panics\" {\n    expect_panic(fn() { let _ = at([\"a\", \"b\"].map(fn(s: Str) -> Str { s + \"!\" }), 5) })\n}\n",
    )
    .unwrap();
    let o = pg()
        .args(["test", "--sanitize", "t.pg"])
        .current_dir(&d)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&d);
    let out = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success() && out.contains("1 passed"), "{}", out);
    assert!(
        !out.contains("LeakSanitizer") && out.contains("leak check skipped"),
        "{}",
        out
    );
}

/// `pg fmt` and `pg check` take several files and directories (each `.pg` file inside).
#[test]
fn fmt_check_several_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = std::env::temp_dir().join(format!("pg_e2e_several_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(
        dir.join("a.pg"),
        "fn main(io: Io) {\n    io.println(\"a\")\n}\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("sub/b.pg"),
        "fn main(io: Io) {\n  io.println(\"b\")\n}\n",
    )
    .unwrap();
    let ok = root.join("tests/run/clock_ns.pg");
    // two formatted files
    let st = pg()
        .args(["fmt", "--check"])
        .arg(&ok)
        .arg(dir.join("a.pg"))
        .status()
        .unwrap();
    assert!(st.success());
    // a directory with one unformatted file: reported, exit 1
    let out = pg().args(["fmt", "--check"]).arg(&dir).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("b.pg is not formatted"));
    // formatting the directory fixes it
    assert!(pg().arg("fmt").arg(&dir).status().unwrap().success());
    assert!(
        pg().args(["fmt", "--check"])
            .arg(&dir)
            .status()
            .unwrap()
            .success()
    );
    // check: every file, failing if one does
    assert!(
        pg().arg("check")
            .arg(&dir)
            .arg(&ok)
            .status()
            .unwrap()
            .success()
    );
    std::fs::write(
        dir.join("sub/c.pg"),
        "fn main(io: Io) {\n    let x: Int = \"s\"\n}\n",
    )
    .unwrap();
    let out = pg().arg("check").arg(&ok).arg(&dir).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("E0300"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// `pg emit-c f.pg | head -1`: when the reader goes away pg stops quietly, without a
/// "Broken pipe" panic.
#[cfg(unix)]
#[test]
fn closed_stdout_no_panic() {
    use std::io::Read;
    use std::process::Stdio;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut child = pg()
        .arg("emit-c")
        .arg(root.join("tests/run/map_range.pg"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut first = [0u8; 16];
    child
        .stdout
        .as_mut()
        .unwrap()
        .read_exact(&mut first)
        .unwrap();
    drop(child.stdout.take());
    let out = child.wait_with_output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("panicked"), "{}", err);
}

/// `io.watch_stop()`: SIGTERM and SIGINT make `net.poll` return and `io.stop_requested()`
/// true, in the main task and in concurrent tasks, and a second signal still ends the
/// program. Output printed before the program blocks reaches the pipe at once.
#[cfg(unix)]
#[test]
fn stop_signal() {
    use std::io::{BufRead, BufReader, Read};
    use std::process::Stdio;
    let dir = std::env::temp_dir().join(format!("pg-stop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("stop.pg");
    std::fs::write(
        &src,
        r#"fn serve(io: Io, k: Int) -> Int {
    let net = io.net()
    let l = net.tcp_listen(0).unwrap()
    while !io.stop_requested() {
        let r = net.poll([], [l], [], -1).unwrap()
    }
    k
}

fn main(io: Io) {
    io.watch_stop()
    let mode = io.args()[0]
    io.println("ready")
    if mode == "tasks" {
        let rs = concurrently(io, [fn(io: Io) -> Int { serve(io, 1) }, fn(io: Io) -> Int { serve(io, 2) }])
        io.println("stopped {rs[0]} {rs[1]}")
    } else if mode == "ignore" {
        let net = io.net()
        let l = net.tcp_listen(0).unwrap()
        while true {
            let r = net.poll([], [l], [], -1).unwrap()
        }
    } else {
        let k = serve(io, 0)
        io.println("stopped {k}")
    }
}
"#,
    )
    .unwrap();
    // one C unit, and several (the flag is runtime state shared between units)
    for units in ["1", "3"] {
        let exe = dir.join(format!("stop{}", units));
        let o = pg()
            .arg("build")
            .arg(&src)
            .arg("-o")
            .arg(&exe)
            .env("PG_UNITS", units)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        let run = |mode: &str, signals: &[&str]| {
            let mut child = Command::new(&exe)
                .arg(mode)
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            // a program that misses the signal fails the test instead of hanging it
            // (only while it runs: `done` is set before it is reaped, so its pid is not reused)
            let pid = child.id().to_string();
            let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let seen = done.clone();
            let dog = std::thread::spawn(move || {
                for _ in 0..200 {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    if seen.load(std::sync::atomic::Ordering::SeqCst) {
                        return;
                    }
                }
                let _ = Command::new("kill").arg("-KILL").arg(&pid).status();
            });
            let mut out = BufReader::new(child.stdout.take().unwrap());
            let mut line = String::new();
            out.read_line(&mut line).unwrap();
            assert_eq!(line, "ready\n");
            std::thread::sleep(std::time::Duration::from_millis(100));
            for s in signals {
                let k = Command::new("kill")
                    .arg(format!("-{}", s))
                    .arg(child.id().to_string())
                    .status()
                    .unwrap();
                assert!(k.success());
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            let mut rest = String::new();
            out.read_to_string(&mut rest).unwrap();
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            dog.join().unwrap();
            (child.wait().unwrap(), rest)
        };
        let (st, rest) = run("one", &["TERM"]);
        assert!(st.success(), "{:?}", st);
        assert_eq!(rest, "stopped 0\n");
        let (st, rest) = run("tasks", &["INT"]);
        assert!(st.success(), "{:?}", st);
        assert_eq!(rest, "stopped 1 2\n");
        use std::os::unix::process::ExitStatusExt;
        let (st, rest) = run("ignore", &["TERM", "TERM"]);
        assert_eq!(st.signal(), Some(15), "{:?}", st);
        assert_eq!(rest, "");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// File names, arguments and link targets that are not UTF-8: each bad byte b is the
/// character U+10FE00 + b in the `Str`, and becomes b again when the name goes back to
/// the OS, so a listed name opens its file, renames and directories keep their bytes, and
/// two names that differ only in bad bytes stay apart.
#[cfg(unix)]
#[test]
fn os_names_not_utf8() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;
    let d = std::env::temp_dir().join(format!("pg-osnames-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let files = d.join("files");
    std::fs::create_dir_all(&files).unwrap();
    let name = |b: &[u8]| files.join(OsStr::from_bytes(b));
    std::fs::write(name(b"bad\xffname"), "A").unwrap();
    std::fs::write(name(b"bad\xfename"), "B").unwrap();
    // a valid name holding one of the escape characters still round-trips
    std::fs::write(name(b"esc\xf4\x8f\xba\x80"), "C").unwrap();
    std::os::unix::fs::symlink(OsStr::from_bytes(b"to\xff"), name(b"link")).unwrap();
    // other characters of that plane are names like any other (U+10FFFF)
    std::fs::write(name(b"max\xf4\x8f\xbf\xbf"), "E").unwrap();
    std::fs::write(
        d.join("t.pg"),
        r#"fn main(io: Io) {
    let fs = io.fs()
    let dir = io.env().args()[0]
    for n in fs.list_dir(dir).unwrap() {
        let p = dir + "/" + n
        if n == "link" {
            io.println("link -> {fs.read_link(p).unwrap().bytes()}")
        } else {
            io.println("{n.bytes()} {fs.read_bytes(p).unwrap()}")
        }
    }
    let _ = fs.rename(dir + "/bad\u{10FEFF}name", dir + "/moved\u{10FE80}").unwrap()
    let _ = fs.create_dir(dir + "/sub\u{10FEC3}").unwrap()
    let _ = fs.write_file(dir + "/sub\u{10FEC3}/in\u{10FEFE}", "D").unwrap()
    io.println("{fs.exists(dir + "/bad\u{10FEFE}name")} {fs.exists(dir + "/bad\u{FFFD}name")}")
}
"#,
    )
    .unwrap();
    let out = pg()
        .arg("run")
        .arg(d.join("t.pg"))
        .arg("--")
        .arg(&files)
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "[98, 97, 100, 244, 143, 187, 190, 110, 97, 109, 101] [66]\n\
         [98, 97, 100, 244, 143, 187, 191, 110, 97, 109, 101] [65]\n\
         [101, 115, 99, 244, 143, 187, 180, 244, 143, 186, 143, 244, 143, 186, 186, 244, 143, 186, 128] [67]\n\
         link -> [116, 111, 244, 143, 187, 191]\n\
         [109, 97, 120, 244, 143, 191, 191] [69]\n\
         true false\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let mut names: Vec<Vec<u8>> = std::fs::read_dir(&files)
        .unwrap()
        .map(|e| e.unwrap().file_name().as_bytes().to_vec())
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            b"bad\xfename".to_vec(),
            b"esc\xf4\x8f\xba\x80".to_vec(),
            b"link".to_vec(),
            b"max\xf4\x8f\xbf\xbf".to_vec(),
            b"moved\x80".to_vec(),
            b"sub\xc3".to_vec(),
        ]
    );
    assert_eq!(std::fs::read(name(b"sub\xc3/in\xfe")).unwrap(), b"D");
    // an argument that is not UTF-8 reaches the program and names its file
    std::fs::write(
        d.join("a.pg"),
        "fn main(io: Io) {\n    let a = io.env().args()[0]\n    io.println(\"{a.bytes().len()} {io.fs().read_file(a).unwrap()}\")\n}\n",
    )
    .unwrap();
    let out = pg()
        .arg("run")
        .arg(d.join("a.pg"))
        .arg(name(b"bad\xfename"))
        .output()
        .unwrap();
    let want = format!("{} B\n", files.as_os_str().len() + 1 + 11);
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        want,
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&d);
}
