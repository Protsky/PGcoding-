//! Robustness tests of the compiler itself.
//!
//! - `mutated_sources_never_crash_the_compiler`: programs from the test suite and the
//!   standard library, mutated at random (lines deleted, duplicated or swapped, tokens
//!   inserted, text cut), must give diagnostics, never a crash or a hang of `pg check`.
//! - `arithmetic_matches_reference`: random integer expressions are compiled and run in
//!   debug and release builds; every printed value must match the value computed here.
//!   This checks the code generator and that the verifier never removes a check that
//!   could fail.
//!
//! `PG_FUZZ_N` sets the number of cases, `PG_FUZZ_SEED` the seed.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn pg() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_pg"));
    c.env("PG_HOME", std::env::temp_dir().join("pg-fuzz-home"));
    c
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn seed() -> u64 {
    std::env::var("PG_FUZZ_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x9E37_79B9_7F4A_7C15)
}

fn cases(default: usize) -> usize {
    std::env::var("PG_FUZZ_N")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(default)
}

fn corpus() -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut out = Vec::new();
    for d in ["tests/run", "tests/errors", "tests/test", "std", "examples"] {
        let Ok(rd) = std::fs::read_dir(root.join(d)) else {
            continue;
        };
        for e in rd {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "pg") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

const TOKENS: [&str; 32] = [
    "{",
    "}",
    "(",
    ")",
    "[",
    "]",
    ",",
    ".",
    "?",
    "=>",
    "->",
    "=",
    "+",
    "-",
    "*",
    "/",
    "\"",
    "fn",
    "let",
    "var",
    "match",
    "if",
    "else",
    "inout",
    "&",
    "lemma",
    "decreases",
    "where",
    "dyn",
    "@derive(Ord)",
    "0",
    "x",
];

fn mutate(src: &str, rng: &mut Rng) -> String {
    let mut lines: Vec<String> = src.lines().map(|l| l.to_string()).collect();
    if lines.is_empty() {
        lines.push(String::new());
    }
    for _ in 0..1 + rng.below(3) {
        let n = lines.len();
        match rng.below(6) {
            0 if n > 1 => {
                lines.remove(rng.below(n));
            }
            1 => {
                let l = lines[rng.below(n)].clone();
                lines.insert(rng.below(n + 1), l);
            }
            2 if n > 1 => {
                let (a, b) = (rng.below(n), rng.below(n));
                lines.swap(a, b);
            }
            3 => {
                let i = rng.below(n);
                let l = &lines[i];
                let cut = (0..=l.len())
                    .filter(|k| l.is_char_boundary(*k))
                    .collect::<Vec<_>>();
                let at = cut[rng.below(cut.len())];
                let tok = TOKENS[rng.below(TOKENS.len())];
                lines[i] = format!("{} {} {}", &l[..at], tok, &l[at..]);
            }
            4 => {
                let i = rng.below(n);
                let l = &lines[i];
                let cut = (0..=l.len())
                    .filter(|k| l.is_char_boundary(*k))
                    .collect::<Vec<_>>();
                let a = cut[rng.below(cut.len())];
                let b = cut[rng.below(cut.len())];
                let (a, b) = (a.min(b), a.max(b));
                lines[i] = format!("{}{}", &l[..a], &l[b..]);
            }
            _ => {
                let keep = rng.below(n + 1);
                lines.truncate(keep.max(1));
            }
        }
    }
    lines.join("\n") + "\n"
}

/// Run `cmd` for at most `limit`; `None` if it had to be killed.
fn run_limited(mut cmd: Command, limit: Duration) -> Option<std::process::Output> {
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if child.try_wait().unwrap().is_some() {
            return Some(child.wait_with_output().unwrap());
        }
        if start.elapsed() > limit {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn mutated_sources_never_crash_the_compiler() {
    let files = corpus();
    assert!(!files.is_empty());
    let dir = std::env::temp_dir().join(format!("pg-fuzz-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut rng = Rng(seed());
    let mut failures = Vec::new();
    for case in 0..cases(300) {
        let f = &files[rng.below(files.len())];
        let src = std::fs::read_to_string(f).unwrap();
        let m = mutate(&src, &mut rng);
        let path = dir.join(format!("case{}.pg", case));
        std::fs::write(&path, &m).unwrap();
        let mut cmd = pg();
        cmd.arg("check").arg(&path);
        match run_limited(cmd, Duration::from_secs(20)) {
            None => failures.push(format!("{} (from {}): hangs", path.display(), f.display())),
            Some(out) => {
                let err = String::from_utf8_lossy(&out.stderr);
                if err.contains("panicked at") || out.status.code().is_none_or(|c| c > 1) {
                    failures.push(format!(
                        "{} (from {}): crashes\n{}",
                        path.display(),
                        f.display(),
                        err.lines().take(6).collect::<Vec<_>>().join("\n")
                    ));
                    continue;
                }
            }
        }
        let _ = std::fs::remove_file(&path);
    }
    assert!(
        failures.is_empty(),
        "{} of the mutated programs broke the compiler (kept in {}):\n\n{}",
        failures.len(),
        dir.display(),
        failures.join("\n\n")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A random expression over `vars` and its value, or `None` if evaluating it would
/// overflow or divide by zero (such expressions are not used).
fn expr(rng: &mut Rng, depth: usize, vars: &[(String, i64)]) -> (String, Option<i64>) {
    if depth == 0 || rng.below(4) == 0 {
        if !vars.is_empty() && rng.below(2) == 0 {
            let (n, v) = &vars[rng.below(vars.len())];
            return (n.clone(), Some(*v));
        }
        let k = match rng.below(4) {
            0 => rng.below(10) as i64,
            1 => rng.below(1000) as i64 - 500,
            2 => rng.next() as i64 >> rng.below(64),
            _ => [i64::MAX, i64::MIN + 1, 1 << 32, -(1 << 31)][rng.below(4)],
        };
        let k = k.max(i64::MIN + 1);
        let text = if k < 0 {
            format!("({})", k)
        } else {
            k.to_string()
        };
        return (text, Some(k));
    }
    let (a, va) = expr(rng, depth - 1, vars);
    let (b, vb) = expr(rng, depth - 1, vars);
    let (Some(x), Some(y)) = (va, vb) else {
        return (format!("({} + {})", a, b), None);
    };
    match rng.below(9) {
        0 => (format!("({} + {})", a, b), x.checked_add(y)),
        1 => (format!("({} - {})", a, b), x.checked_sub(y)),
        2 => (format!("({} * {})", a, b), x.checked_mul(y)),
        3 => (format!("({} / {})", a, b), x.checked_div(y)),
        4 => (format!("({} % {})", a, b), x.checked_rem(y)),
        5 => (
            format!("(if {} < {} {{ {} }} else {{ {} }})", a, b, a, b),
            Some(x.min(y)),
        ),
        6 => (format!("max({}, {})", a, b), Some(x.max(y))),
        7 => (format!("(({} & {}) ^ {})", a, b, a), Some((x & y) ^ x)),
        _ => (
            format!("(if {} == {} {{ 1 }} else {{ 0 }})", a, b),
            Some((x == y) as i64),
        ),
    }
}

#[test]
fn arithmetic_matches_reference() {
    let mut rng = Rng(seed() ^ 0xA5A5_A5A5);
    let dir = std::env::temp_dir().join(format!("pg-diff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rounds = cases(300).div_ceil(60);
    for round in 0..rounds {
        let mut src = String::new();
        let mut expected = String::new();
        let mut calls = String::new();
        let mut made = 0;
        while made < 60 {
            // a few `let`s, then an expression over them
            let mut vars: Vec<(String, i64)> = Vec::new();
            let mut body = String::new();
            let mut ok = true;
            for k in 0..rng.below(3) {
                let (e, v) = expr(&mut rng, 2, &vars);
                let Some(v) = v else {
                    ok = false;
                    break;
                };
                let name = format!("v{}", k);
                body.push_str(&format!("    let {} = {}\n", name, e));
                vars.push((name, v));
            }
            let (e, v) = expr(&mut rng, 3, &vars);
            let (true, Some(v)) = (ok, v) else {
                continue;
            };
            // the parameter makes the value unknown to the verifier; the contract is a
            // claim it must either prove or leave to run time
            src.push_str(&format!(
                "fn f{made}(z: Int) -> Int\n    requires z == 0\n    ensures result == {v}\n{{\n{body}    {e} + z\n}}\n\n",
                v = match v {
                    i64::MIN => "(-9223372036854775807 - 1)".to_string(),
                    v if v < 0 => format!("({})", v),
                    v => v.to_string(),
                }
            ));
            calls.push_str(&format!("    io.println(\"{{f{made}(z)}}\")\n"));
            expected.push_str(&format!("{}\n", v));
            made += 1;
        }
        src.push_str(&format!(
            "fn main(io: Io) {{\n    let z = io.args().len()\n{}}}\n",
            calls
        ));
        let file = dir.join(format!("round{}.pg", round));
        std::fs::write(&file, &src).unwrap();
        for mode in [&[][..], &["--release"][..]] {
            let out = pg().arg("run").args(mode).arg(&file).output().unwrap();
            let got = String::from_utf8_lossy(&out.stdout).replace('\r', "");
            if got != expected {
                let first = got
                    .lines()
                    .zip(expected.lines())
                    .position(|(a, b)| a != b)
                    .unwrap_or(got.lines().count());
                panic!(
                    "{} {:?}: function f{} prints {:?}, expected {:?}\n{}",
                    file.display(),
                    mode,
                    first,
                    got.lines().nth(first),
                    expected.lines().nth(first),
                    String::from_utf8_lossy(&out.stderr)
                );
            }
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
