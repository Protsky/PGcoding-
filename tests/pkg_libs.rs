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
    pkg(
        &mono.join("packages/greet"),
        "greet",
        "entry = \"src/lib.pg\"\n",
        "",
    );
    std::fs::write(
        mono.join("packages/greet/src/lib.pg"),
        "pub fn hi() -> Str { \"hi from a subdirectory\" }\n",
    )
    .unwrap();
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
    ] {
        assert!(
            Command::new("git")
                .current_dir(&mono)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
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
            String::from_utf8_lossy(&out.stdout).to_string()
                + &String::from_utf8_lossy(&out.stderr),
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
    let out = Command::new(env!("CARGO_BIN_EXE_pg"))
        .arg("search")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && text.contains("sqlite") && text.contains("zlib"),
        "{}",
        text
    );
    let git_ok = Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success());
    if !git_ok {
        return;
    }
    let d = tmp("index");
    let mono = d.join("mono");
    pkg(
        &mono.join("packages/shout"),
        "shout",
        "entry = \"src/lib.pg\"\n",
        "",
    );
    std::fs::write(
        mono.join("packages/shout/src/lib.pg"),
        "pub fn shout(c: Console, s: Str) { c.println(s.to_upper()) }\n",
    )
    .unwrap();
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
    ] {
        assert!(
            Command::new("git")
                .current_dir(&mono)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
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
            String::from_utf8_lossy(&out.stdout).to_string()
                + &String::from_utf8_lossy(&out.stderr),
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
    assert!(
        manifest.contains("dir = \"packages/shout\""),
        "{}",
        manifest
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// Runs a package's own tests and a small program that uses it, when its system
/// libraries can be linked.
fn check_package(name: &str, libs: &[&str], allow: &str, main: &str, expect: &str) {
    if !cfg!(unix) || !libs.iter().all(|l| can_link(l)) {
        return;
    }
    let (ok, out) = package_tests(name);
    assert!(ok, "{}", out);
    let (ok, out) = use_package(name, allow, main);
    assert!(ok && out.contains(expect), "{}", out);
}

#[test]
fn crypto_package() {
    check_package(
        "crypto",
        &["ssl", "crypto"],
        "\"unsafe\", \"rand\"",
        r#"import crypto

fn main(io: Io) {
    let key = crypto.random_bytes(io.rand(), 32).unwrap()
    let nonce = crypto.random_bytes(io.rand(), 12).unwrap()
    let sealed = crypto.aes_gcm_encrypt(key, nonce, "secret".bytes()).unwrap()
    let opened = crypto.aes_gcm_decrypt(key, nonce, sealed).unwrap()
    io.println("{crypto.sha256_hex("abc".bytes()).slice(0, 8)} {opened.utf8()}")
}
"#,
        "ba7816bf Some(\"secret\")",
    );
}

#[test]
fn tls_package() {
    check_package(
        "tls",
        &["ssl", "crypto"],
        "\"unsafe\", \"net\"",
        r#"import tls

fn main(io: Io) {
    let u = tls.parse_url("https://example.org:8443/a?b=1").unwrap()
    io.println("{u.host} {u.port}")
}
"#,
        "example.org 8443",
    );
}

#[test]
fn png_package() {
    check_package(
        "png",
        &["png"],
        "\"unsafe\"",
        r#"import png

fn main(io: Io) {
    var img = png.new_image(3, 2, png.rgba(255, 0, 0, 255)).unwrap()
    img.set(1, 1, png.rgba(0, 0, 255, 128))
    let back = png.decode(png.encode(img).unwrap()).unwrap()
    io.println("{back.get(1, 1) == img.get(1, 1)} {back.get(0, 0) == Some(png.rgba(255, 0, 0, 255))}")
}
"#,
        "true true",
    );
}

#[test]
fn uuid_package() {
    check_package(
        "uuid",
        &[],
        "\"rand\", \"clock\"",
        r#"import uuid

fn main(io: Io) {
    let a = uuid.v4(io.rand())
    let b = uuid.v7(io.clock(), io.rand())
    let p = uuid.parse("6F1C2B9E-0D3A-4C55-9E2B-1A0F3C4D5E6F").unwrap()
    io.println("{a.version()} {b.version()} {p.to_str()}")
}
"#,
        "4 7 6f1c2b9e-0d3a-4c55-9e2b-1a0f3c4d5e6f",
    );
}

#[test]
fn compress_package() {
    check_package(
        "compress",
        &["lzma", "bz2"],
        "\"unsafe\"",
        r#"import compress

fn main(io: Io) {
    let text = "pg ".repeat(5000)
    let x = compress.xz_compress(text.bytes()).unwrap()
    let b = compress.bz2_compress(text.bytes()).unwrap()
    let x2 = compress.xz_decompress(x).unwrap().utf8() == Some(text)
    let b2 = compress.bz2_decompress(b).unwrap().utf8() == Some(text)
    io.println("{x.len() < 500} {b.len() < 500} {x2} {b2}")
}
"#,
        "true true true true",
    );
}

#[test]
fn xml_package() {
    check_package(
        "xml",
        &["expat"],
        "\"unsafe\"",
        r#"import xml

fn main(io: Io) {
    let doc = xml.parse("<feed><entry id=\"1\">a &amp; b</entry></feed>").unwrap()
    let e = doc.find("entry").unwrap()
    io.println("{e.attr("id")} {e.text()}")
}
"#,
        "Some(\"1\") a & b",
    );
}

#[test]
fn yaml_package() {
    check_package(
        "yaml",
        &["yaml"],
        "\"unsafe\"",
        r#"import yaml

fn main(io: Io) {
    let cfg = yaml.parse("server:\n  host: example.org\n  port: 8080\n").unwrap()
    io.println("{cfg.get_path(["server", "port"]).unwrap().as_int()}")
}
"#,
        "Some(8080)",
    );
}

/// The example program in a package's header comment, from `import` to the closing `}`
/// of `main`.
fn header_example(name: &str) -> String {
    let src =
        std::fs::read_to_string(repo().join("packages").join(name).join("src/lib.pg")).unwrap();
    let mut out = String::new();
    let mut on = false;
    for line in src.lines() {
        let Some(code) =
            line.strip_prefix("//     ")
                .or(if line == "//" { Some("") } else { None })
        else {
            if on {
                break;
            }
            continue;
        };
        if code.starts_with("import ") {
            on = true;
        }
        if on {
            out.push_str(code);
            out.push('\n');
            if code == "}" {
                break;
            }
        }
    }
    assert!(
        out.contains("fn main"),
        "no example in the header of {}",
        name
    );
    out
}

/// A pure-PG package: its own tests pass and its header example prints what it says.
fn check_pure_package(name: &str, allow: &str, expect: &[&str]) {
    let (ok, out) = package_tests(name);
    assert!(ok, "{}", out);
    let (ok, out) = use_package(name, allow, &header_example(name));
    assert!(ok, "{}", out);
    for e in expect {
        assert!(
            out.contains(e),
            "`{}` not in the output of the {} example:\n{}",
            e,
            name,
            out
        );
    }
}

#[test]
fn stats_package() {
    check_pure_package("stats", "", &["5.0 2.0 4.5", "[4.0, 5.5]"]);
}

#[test]
fn matrix_package() {
    check_pure_package("matrix", "", &["x = [0.8", "det = 5.0", "true"]);
}

#[test]
fn graph_package() {
    check_pure_package(
        "graph",
        "",
        &["Some([\"a\", \"b\", \"c\"])", "Some(3.0)", "Ok([0, 1, 2])"],
    );
}

#[test]
fn diff_package() {
    check_pure_package(
        "diff",
        "",
        &[
            "@@ -1,3 +1,4 @@",
            "+four",
            "true",
            "[Keep(0, 0), Delete(1), Keep(2, 1), Insert(2)]",
        ],
    );
}

#[test]
fn datetime_package() {
    check_pure_package(
        "datetime",
        "",
        &[
            "2026-12-15T08:30:00Z",
            "2026-12-16T21:30:00+01:00",
            "2024-02-29 Wednesday 2024-W05-3",
            "90",
        ],
    );
}

#[test]
fn web_package() {
    let (ok, out) = package_tests("web");
    assert!(ok, "{}", out);
    let (ok, out) = use_package(
        "web",
        "\"net\"",
        r#"import web

fn app() -> web.App {
    web.app()
        .get("/users/:id", fn(c) { web.text(200, "user {c.param("id").unwrap_or("")}") })
        .get("/files/*path", fn(c) { web.text(200, "file {c.param("path").unwrap_or("")}") })
}

fn main(io: Io) {
    let a = app()
    let r1 = web.handle(a, web.request("GET", "/users/7"))
    let r2 = web.handle(a, web.request("GET", "/files/x/y.txt"))
    let r3 = web.handle(a, web.request("DELETE", "/users/7"))
    let r4 = web.handle(a, web.request("GET", "/nope"))
    io.println("{r1.body} | {r2.body} | {r3.status} {r4.status}")
}
"#,
    );
    assert!(
        ok && out.contains("user 7 | file x/y.txt | 405 404"),
        "{}",
        out
    );
}

#[test]
fn every_package_is_in_the_index() {
    let idx = std::fs::read_to_string(repo().join("packages/index.toml")).unwrap();
    let readme = std::fs::read_to_string(repo().join("packages/README.md")).unwrap();
    for e in std::fs::read_dir(repo().join("packages")).unwrap() {
        let e = e.unwrap();
        if !e.path().join("pg.toml").exists() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        assert!(
            idx.contains(&format!("\n[{}]\n", name)),
            "packages/{} is not in packages/index.toml",
            name
        );
        assert!(
            readme.contains(&format!("[`{}`]", name)),
            "packages/{} is not in packages/README.md",
            name
        );
        let tests = std::fs::read_to_string(repo().join("tests/pkg_libs.rs")).unwrap();
        assert!(
            tests.contains(&format!("fn {}_package()", name)),
            "packages/{} has no test here",
            name
        );
    }
}

/// A pure-PG package: its own tests pass and `main` prints what is expected.
fn check_pg_package(name: &str, allow: &str, main: &str, expect: &[&str]) {
    let (ok, out) = package_tests(name);
    assert!(ok, "{}", out);
    let (ok, out) = use_package(name, allow, main);
    assert!(ok, "{}", out);
    for e in expect {
        assert!(
            out.contains(e),
            "`{}` not in the output of the {} program:\n{}",
            e,
            name,
            out
        );
    }
}

#[test]
fn markdown_package() {
    check_pg_package(
        "markdown",
        "",
        "import markdown\n\nfn main(io: Io) {\n    io.print(markdown.to_html(\"# Hi\\n\\nSome *text* and `code`.\"))\n}\n",
        &["<h1>Hi</h1>\n<p>Some <em>text</em> and <code>code</code>.</p>"],
    );
}

#[test]
fn template_package() {
    check_pg_package(
        "template",
        "",
        r#"import template
import std.json

fn main(io: Io) {
    let t = template.compile("Hello \{\{name}}!\{\{#admin}} (admin)\{\{/admin}}").unwrap()
    io.println(t.render(json.parse("\{\"name\": \"Ada\", \"admin\": true}").unwrap()))
}
"#,
        &["Hello Ada! (admin)"],
    );
}

#[test]
fn semver_package() {
    check_pg_package(
        "semver",
        "",
        r#"import semver

fn main(io: Io) {
    let req = semver.parse_req("^1.2").unwrap()
    let a = req.matches(semver.parse("1.9.0").unwrap())
    let b = req.matches(semver.parse("2.0.0").unwrap())
    io.println("{a} {b}")
}
"#,
        &["true false"],
    );
}

#[test]
fn log_package() {
    check_pg_package(
        "log",
        "\"console\"",
        r#"import log

fn main(io: Io) {
    let lg = log.logger(log.Info).with([log.str("svc", "api")])
    lg.info(io.console(), "listening", [log.int("port", 8080)])
    lg.debug(io.console(), "hidden", [])
}
"#,
        &["level=info msg=listening svc=api port=8080"],
    );
}

#[test]
fn term_package() {
    check_pg_package(
        "term",
        "",
        r#"import term

fn main(io: Io) {
    io.println(term.strip_ansi(term.red("error:")) + " " + term.table(["Name", "Qty"]).row(["apples", "3"]).render())
}
"#,
        &["error:", "apples"],
    );
}

#[test]
fn glob_package() {
    check_pg_package(
        "glob",
        "",
        r#"import glob

fn main(io: Io) {
    let p = glob.compile("src/**/*.\{pg,toml}").unwrap()
    io.println("{p.matches("src/a/b/lib.pg")} {p.matches("src/x.rs")}")
}
"#,
        &["true false"],
    );
}

#[test]
fn config_package() {
    check_pg_package(
        "config",
        "",
        r#"import config

fn main(io: Io) {
    let env = config.parse_env("HOST=db\nURL=\"postgres://$\{HOST}/app\"\n").unwrap()
    let ini = config.parse_ini("[server]\nport = 9000\n").unwrap()
    io.println("{env.get_or("URL", "")} {ini.get_int_or("server", "port", 8080).unwrap()}")
}
"#,
        &["postgres://db/app 9000"],
    );
}
