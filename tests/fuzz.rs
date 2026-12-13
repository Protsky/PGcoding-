//! Robustness tests of the compiler itself.
//!
//! - `mutated_sources_never_crash_the_compiler`: programs from the test suite and the
//!   standard library, mutated at random (lines deleted, duplicated or swapped, tokens
//!   inserted, text cut), must give diagnostics, never a crash or a hang of `pg check`.
//! - `arithmetic_matches_reference`: random integer expressions are compiled and run in
//!   debug and release builds; every printed value must match the value computed here.
//!   This checks the code generator and that the verifier never removes a check that
//!   could fail.
//! - `float_proofs_hold`: random `Float` functions with range preconditions and
//!   postconditions; every postcondition the verifier proves is then evaluated on many
//!   inputs that meet the precondition (endpoints, neighbours, NaN and infinities where
//!   allowed), in debug and release builds, and must hold on all of them.
//! - `array_value_semantics`: random programs write array elements in loops while the
//!   arrays are shared (assignment, snapshots, by-value and `inout` calls, `for x in a`);
//!   their output must match plain copied vectors, in debug and release builds.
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

fn lit(x: f64) -> String {
    if x.is_nan() {
        "(0.0 / 0.0)".into()
    } else if x == f64::INFINITY {
        "(1.0 / 0.0)".into()
    } else if x == f64::NEG_INFINITY {
        "(-1.0 / 0.0)".into()
    } else if x.is_sign_negative() {
        format!("({:?})", x)
    } else {
        format!("{:?}", x)
    }
}

fn fexpr(rng: &mut Rng, depth: usize) -> String {
    const LITS: [f64; 9] = [0.0, 1.0, 0.5, 2.0, -3.0, 0.1, 1e300, 1e-300, 100.0];
    if depth == 0 || rng.below(4) == 0 {
        return match rng.below(5) {
            0 | 1 => "x".into(),
            2 => "y".into(),
            _ => lit(LITS[rng.below(LITS.len())]),
        };
    }
    match rng.below(9) {
        0 => format!("({}).sqrt()", fexpr(rng, depth - 1)),
        1 => format!("({}).abs()", fexpr(rng, depth - 1)),
        2 => format!("({}).floor()", fexpr(rng, depth - 1)),
        3 => "(x * x)".into(),
        _ => {
            let op = ["+", "-", "*", "/"][rng.below(4)];
            format!(
                "({} {} {})",
                fexpr(rng, depth - 1),
                op,
                fexpr(rng, depth - 1)
            )
        }
    }
}

#[test]
fn float_proofs_hold() {
    const ENDS: [f64; 11] = [
        -1e300,
        -100.0,
        -1.0,
        -0.5,
        0.0,
        0.25,
        1.0,
        3.0,
        100.0,
        1e300,
        f64::MAX,
    ];
    const LOWS: [f64; 6] = [-1e300, -100.0, -1.0, 0.0, 1.0, -f64::MAX];
    const HIGHS: [f64; 5] = [0.0, 1.0, 100.0, 1e300, f64::MAX];
    let mut rng = Rng(seed() ^ 0x5EED_F10A7);
    let dir = std::env::temp_dir().join(format!("pg-fprove-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut proved_total = 0;
    for round in 0..cases(240).div_ceil(40) {
        // (requires per variable: None = unconstrained, else [a, b]), body, ensures bounds
        let mut fns = Vec::new();
        let mut src = String::new();
        for k in 0..40 {
            let mut range = || -> Option<(f64, f64)> {
                if rng.below(5) == 0 {
                    return None;
                }
                let (a, b) = (ENDS[rng.below(ENDS.len())], ENDS[rng.below(ENDS.len())]);
                Some((a.min(b), a.max(b)))
            };
            let (rx, ry) = (range(), range());
            let body = fexpr(&mut rng, 3);
            let (lo, hi) = (LOWS[rng.below(LOWS.len())], HIGHS[rng.below(HIGHS.len())]);
            let hi = if hi < lo { lo } else { hi };
            let mut req: Vec<String> = Vec::new();
            for (v, r) in [("x", rx), ("y", ry)] {
                if let Some((a, b)) = r {
                    req.push(format!("{v} >= {} && {v} <= {}", lit(a), lit(b)));
                }
            }
            let requires = if req.is_empty() {
                String::new()
            } else {
                format!("    requires {}\n", req.join(" && "))
            };
            fns.push((rx, ry, body, lo, hi, requires));
        }
        // a postcondition the verifier finds false on every path is an error (E0361):
        // note those, take them out and verify the rest again
        let mut violated: Vec<usize> = Vec::new();
        let file = dir.join(format!("contracts{}.pg", round));
        let report = loop {
            let mut src = String::new();
            for (k, (_, _, body, lo, hi, requires)) in fns.iter().enumerate() {
                if violated.contains(&k) {
                    continue;
                }
                src.push_str(&format!(
                    "fn f{k}(x: Float, y: Float) -> Float\n{requires}    ensures result >= {} && result <= {}\n{{\n    {body}\n}}\n\n",
                    lit(*lo),
                    lit(*hi)
                ));
            }
            src.push_str("fn main(io: Io) {}\n");
            std::fs::write(&file, &src).unwrap();
            let out = pg().arg("verify").arg(&file).output().unwrap();
            if out.status.success() {
                break String::from_utf8_lossy(&out.stdout).to_string();
            }
            let err = String::from_utf8_lossy(&out.stderr).to_string();
            let before = violated.len();
            for part in err.split("error[E0361]: `f").skip(1) {
                let k: usize = part[..part.find('`').unwrap()].parse().unwrap();
                violated.push(k);
            }
            assert!(violated.len() > before, "{}: {}", file.display(), err);
        };
        let proved: Vec<usize> = (0..fns.len())
            .filter(|k| {
                report.lines().any(|l| {
                    l.trim_start().starts_with("proved")
                        && l.ends_with(&format!("(return from f{})", k))
                })
            })
            .collect();
        proved_total += proved.len() + violated.len();
        // evaluate the proved claims on inputs that meet the preconditions
        let mut chk = String::new();
        let mut calls = String::new();
        for (k, holds) in proved
            .iter()
            .map(|k| (*k, true))
            .chain(violated.iter().map(|k| (*k, false)))
        {
            let (rx, ry, body, lo, hi, _) = &fns[k];
            chk.push_str(&format!(
                "fn g{k}(x: Float, y: Float) -> Float {{\n    {body}\n}}\n\n"
            ));
            let mut samples = |r: &Option<(f64, f64)>| -> Vec<f64> {
                let mut v = match r {
                    None => vec![
                        f64::NAN,
                        f64::INFINITY,
                        f64::NEG_INFINITY,
                        0.0,
                        -0.0,
                        1.0,
                        -1.0,
                        f64::MAX,
                        1e-300,
                    ],
                    Some((a, b)) => {
                        let mut v = vec![
                            *a,
                            *b,
                            a.next_up(),
                            b.next_down(),
                            a / 2.0 + b / 2.0,
                            0.0,
                            -0.0,
                            1.0,
                            0.5,
                        ];
                        for _ in 0..3 {
                            let t = (rng.next() >> 11) as f64 / (1u64 << 53) as f64;
                            v.push(a + (b - a) * t);
                        }
                        v.retain(|x| *x >= *a && *x <= *b);
                        v
                    }
                };
                v.truncate(9);
                v
            };
            let (xs, ys) = (samples(rx), samples(ry));
            for x in &xs {
                for y in &ys {
                    calls.push_str(&format!(
                        "    check(g{k}({}, {}), {}, {}, {holds}, \"f{k}({x:?}, {y:?})\", io)\n",
                        lit(*x),
                        lit(*y),
                        lit(*lo),
                        lit(*hi)
                    ));
                }
            }
        }
        chk.push_str("fn check(r: Float, lo: Float, hi: Float, claim: Bool, what: Str, io: Io) {\n    if (r >= lo && r <= hi) != claim {\n        io.println(\"UNSOUND {what} = {r}, claimed to be always {claim}\")\n    }\n}\n\n");
        chk.push_str(&format!(
            "fn main(io: Io) {{\n{}    io.println(\"done\")\n}}\n",
            calls
        ));
        let cfile = dir.join(format!("check{}.pg", round));
        std::fs::write(&cfile, &chk).unwrap();
        for mode in [&[][..], &["--release"][..]] {
            let out = pg().arg("run").args(mode).arg(&cfile).output().unwrap();
            let got = String::from_utf8_lossy(&out.stdout);
            assert!(
                got.ends_with("done\n") && !got.contains("UNSOUND"),
                "{} {:?} (claims in {}):\n{}{}",
                cfile.display(),
                mode,
                file.display(),
                got,
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
    // the generator must exercise the prover, not only its refusals
    assert!(proved_total > 0, "no postcondition was proved");
    eprintln!(
        "float_proofs_hold: {} proved postconditions checked",
        proved_total
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// ------------------------------------------------------------ value semantics of arrays

/// A statement of a random array program: element writes, whole-array assignments,
/// pushes, snapshots, calls and loops, over arrays `a0`..`a2`.
enum AStmt {
    Set(usize, AIx, AVal),
    Add(usize, AIx, AVal),
    Alias(usize, usize),
    Push(usize, AVal),
    Snap(usize),
    /// `snaps.push([g(aX)])`: `g` changes its own copy of the array
    ByValue(usize),
    /// `w(&aX, k, v)`: adds `v` to the first `k` elements (cyclically) through `inout`
    Inout(usize, i64, i64),
    For(String, i64, Vec<AStmt>),
    While(String, i64, Vec<AStmt>),
    ForIn(String, usize, Vec<AStmt>),
}

/// An index into `aX`: a constant or a loop variable plus an offset, modulo the length.
enum AIx {
    Const(i64),
    Var(String, i64),
}

enum AVal {
    Lit(i64),
    Var(String),
    Elem(usize, AIx),
}

struct AGen {
    fresh: usize,
}

impl AGen {
    fn ix(&mut self, rng: &mut Rng, vars: &[String]) -> AIx {
        if !vars.is_empty() && rng.below(3) > 0 {
            AIx::Var(vars[rng.below(vars.len())].clone(), rng.below(3) as i64)
        } else {
            AIx::Const(rng.below(5) as i64)
        }
    }
    fn val(&mut self, rng: &mut Rng, vars: &[String]) -> AVal {
        match rng.below(4) {
            0 if !vars.is_empty() => AVal::Var(vars[rng.below(vars.len())].clone()),
            1 => AVal::Elem(rng.below(3), self.ix(rng, vars)),
            _ => AVal::Lit(rng.below(10) as i64),
        }
    }
    fn block(&mut self, rng: &mut Rng, depth: usize, vars: &mut Vec<String>) -> Vec<AStmt> {
        (0..1 + rng.below(4))
            .map(|_| self.stmt(rng, depth, vars))
            .collect()
    }
    fn stmt(&mut self, rng: &mut Rng, depth: usize, vars: &mut Vec<String>) -> AStmt {
        let x = rng.below(3);
        match rng.below(if depth > 0 { 12 } else { 9 }) {
            0 | 1 => AStmt::Set(x, self.ix(rng, vars), self.val(rng, vars)),
            2 | 3 => AStmt::Add(x, self.ix(rng, vars), self.val(rng, vars)),
            4 => AStmt::Alias(x, (x + 1 + rng.below(2)) % 3),
            5 => AStmt::Push(x, self.val(rng, vars)),
            6 => AStmt::Snap(x),
            7 => AStmt::ByValue(x),
            8 => AStmt::Inout(x, rng.below(6) as i64, 1 + rng.below(3) as i64),
            k => {
                self.fresh += 1;
                let v = format!("i{}", self.fresh);
                vars.push(v.clone());
                let body = self.block(rng, depth - 1, vars);
                vars.pop();
                match k {
                    9 => AStmt::For(v, rng.below(5) as i64, body),
                    10 => AStmt::While(v, rng.below(4) as i64, body),
                    _ => AStmt::ForIn(v, x, body),
                }
            }
        }
    }
}

fn a_ix(ix: &AIx, x: usize) -> String {
    match ix {
        AIx::Const(c) => format!("a{x}[{c} % a{x}.len()]"),
        AIx::Var(v, o) => format!("a{x}[({v} + {o}) % a{x}.len()]"),
    }
}

fn a_val(v: &AVal) -> String {
    match v {
        AVal::Lit(c) => c.to_string(),
        AVal::Var(n) => n.clone(),
        AVal::Elem(y, ix) => a_ix(ix, *y),
    }
}

fn a_render(s: &AStmt, ind: usize, out: &mut String) {
    let p = "    ".repeat(ind);
    match s {
        AStmt::Set(x, ix, v) => out.push_str(&format!("{p}{} = {}\n", a_ix(ix, *x), a_val(v))),
        AStmt::Add(x, ix, v) => out.push_str(&format!("{p}{} += {}\n", a_ix(ix, *x), a_val(v))),
        AStmt::Alias(x, y) => out.push_str(&format!("{p}a{x} = a{y}\n")),
        AStmt::Push(x, v) => out.push_str(&format!("{p}a{x}.push({})\n", a_val(v))),
        AStmt::Snap(x) => out.push_str(&format!("{p}snaps.push(a{x})\n")),
        AStmt::ByValue(x) => out.push_str(&format!("{p}snaps.push([g(a{x})])\n")),
        AStmt::Inout(x, k, v) => out.push_str(&format!("{p}w(&a{x}, {k}, {v})\n")),
        AStmt::For(v, n, b) => {
            out.push_str(&format!("{p}for {v} in 0..{n} {{\n"));
            b.iter().for_each(|s| a_render(s, ind + 1, out));
            out.push_str(&format!("{p}}}\n"));
        }
        AStmt::While(v, n, b) => {
            out.push_str(&format!("{p}var {v} = 0\n{p}while {v} < {n} {{\n"));
            b.iter().for_each(|s| a_render(s, ind + 1, out));
            out.push_str(&format!("{p}    {v} += 1\n{p}}}\n"));
        }
        AStmt::ForIn(v, x, b) => {
            out.push_str(&format!("{p}for {v} in a{x} {{\n"));
            b.iter().for_each(|s| a_render(s, ind + 1, out));
            out.push_str(&format!("{p}}}\n"));
        }
    }
}

/// The reference: plain vectors, copied on assignment.
struct AState {
    a: [Vec<i64>; 3],
    snaps: Vec<Vec<i64>>,
    vars: Vec<(String, i64)>,
}

impl AState {
    fn var(&self, n: &str) -> i64 {
        self.vars.iter().rev().find(|v| v.0 == n).unwrap().1
    }
    fn index(&self, ix: &AIx, x: usize) -> usize {
        let len = self.a[x].len() as i64;
        (match ix {
            AIx::Const(c) => c % len,
            AIx::Var(v, o) => (self.var(v) + o) % len,
        }) as usize
    }
    fn val(&self, v: &AVal) -> i64 {
        match v {
            AVal::Lit(c) => *c,
            AVal::Var(n) => self.var(n),
            AVal::Elem(y, ix) => self.a[*y][self.index(ix, *y)],
        }
    }
    fn run(&mut self, s: &AStmt) {
        match s {
            AStmt::Set(x, ix, v) => {
                let (i, v) = (self.index(ix, *x), self.val(v));
                self.a[*x][i] = v;
            }
            AStmt::Add(x, ix, v) => {
                let (i, v) = (self.index(ix, *x), self.val(v));
                self.a[*x][i] += v;
            }
            AStmt::Alias(x, y) => self.a[*x] = self.a[*y].clone(),
            AStmt::Push(x, v) => {
                let v = self.val(v);
                self.a[*x].push(v);
            }
            AStmt::Snap(x) => self.snaps.push(self.a[*x].clone()),
            AStmt::ByValue(x) => self.snaps.push(vec![self.a[*x][0] + 1]),
            AStmt::Inout(x, k, v) => {
                for j in 0..*k as usize {
                    let len = self.a[*x].len();
                    self.a[*x][j % len] += v;
                }
            }
            AStmt::For(v, n, b) => {
                for i in 0..*n {
                    self.vars.push((v.clone(), i));
                    b.iter().for_each(|s| self.run(s));
                    self.vars.pop();
                }
            }
            AStmt::While(v, n, b) => {
                for i in 0..*n {
                    self.vars.push((v.clone(), i));
                    b.iter().for_each(|s| self.run(s));
                    self.vars.pop();
                }
            }
            AStmt::ForIn(v, x, b) => {
                for e in self.a[*x].clone() {
                    self.vars.push((v.clone(), e));
                    b.iter().for_each(|s| self.run(s));
                    self.vars.pop();
                }
            }
        }
    }
}

fn a_show(v: &[i64]) -> String {
    let items: Vec<String> = v.iter().map(|x| x.to_string()).collect();
    format!("[{}]", items.join(", "))
}

/// Random programs that write array elements in loops while the arrays are shared in
/// every way the language allows (assignment, snapshots, by-value and `inout` calls,
/// `for x in a` over the array being written) must print what plain copied vectors
/// give, in debug and release builds. This guards copy-on-write and the uniqueness
/// checks that release builds move out of loops.
#[test]
fn array_value_semantics() {
    let mut rng = Rng(seed() ^ 0xC0_FFEE);
    let dir = std::env::temp_dir().join(format!("pg-cow-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    const PER: usize = 20;
    let mut agen = AGen { fresh: 0 };
    for round in 0..cases(60).div_ceil(PER) {
        let mut src = String::from(
            "fn w(inout a: [Int], k: Int, v: Int) {\n    for j in 0..k {\n        a[j % a.len()] += v\n    }\n}\n\n\
             fn g(a: [Int]) -> Int {\n    var b = a\n    for j in 0..b.len() {\n        b[j] += 1\n    }\n    b[0]\n}\n\n",
        );
        let mut expected = String::new();
        let mut calls = String::new();
        for k in 0..PER {
            let mut st = AState {
                a: [vec![1, 2, 3], vec![4, 5, 6, 7], vec![8, 9]],
                snaps: vec![],
                vars: vec![],
            };
            let mut vars = Vec::new();
            let prog: Vec<AStmt> = (0..3 + rng.below(4))
                .map(|_| agen.stmt(&mut rng, 2, &mut vars))
                .collect();
            src.push_str(&format!(
                "fn t{k}(io: Io) {{\n    var a0 = [1, 2, 3]\n    var a1 = [4, 5, 6, 7]\n    var a2 = [8, 9]\n    var snaps: [[Int]] = []\n"
            ));
            for s in &prog {
                a_render(s, 1, &mut src);
                st.run(s);
            }
            src.push_str("    io.println(\"{a0} {a1} {a2} {snaps}\")\n}\n\n");
            calls.push_str(&format!("    t{k}(io)\n"));
            let snaps: Vec<String> = st.snaps.iter().map(|s| a_show(s)).collect();
            expected.push_str(&format!(
                "{} {} {} [{}]\n",
                a_show(&st.a[0]),
                a_show(&st.a[1]),
                a_show(&st.a[2]),
                snaps.join(", ")
            ));
        }
        src.push_str(&format!("fn main(io: Io) {{\n{}}}\n", calls));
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
                    "{} {:?}: t{} prints {:?}, expected {:?}\n{}",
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

// ------------------------------------------------------------ integer overflow proofs

const OCONSTS: [i64; 12] = [
    0,
    1,
    2,
    3,
    7,
    100,
    65_536,
    3_037_000_499,
    1 << 31,
    1 << 40,
    1 << 62,
    i64::MAX - 5,
];

const OMAGS: [i64; 9] = [
    0,
    10,
    1000,
    1 << 20,
    1 << 31,
    3_037_000_499,
    1 << 40,
    1 << 62,
    i64::MAX,
];

/// An integer expression over `x`, `y` and earlier `let`s, and its value (None: overflow).
fn oexpr(rng: &mut Rng, depth: usize, vars: &[&str]) -> String {
    if depth == 0 || rng.below(4) == 0 {
        return if rng.below(3) > 0 {
            vars[rng.below(vars.len())].to_string()
        } else {
            let c = OCONSTS[rng.below(OCONSTS.len())];
            if rng.below(3) == 0 && c != 0 {
                format!("(0 - {})", c)
            } else {
                c.to_string()
            }
        };
    }
    let l = oexpr(rng, depth - 1, vars);
    match rng.below(6) {
        5 => format!("h({})", l),
        0 => format!("({} + {})", l, oexpr(rng, depth - 1, vars)),
        1 => format!("({} - {})", l, oexpr(rng, depth - 1, vars)),
        2 => format!("({} * {})", l, oexpr(rng, depth - 1, vars)),
        k => {
            let mut c = OCONSTS[1 + rng.below(OCONSTS.len() - 1)];
            if rng.below(3) == 0 {
                c = -c;
            }
            let op = if k == 3 { "/" } else { "%" };
            format!(
                "({} {} {})",
                l,
                op,
                if c < 0 {
                    format!("(0 - {})", -c)
                } else {
                    c.to_string()
                }
            )
        }
    }
}

/// Evaluate what `oexpr` produced, with PG's semantics (checked `+ - *`, truncating
/// `/` and `%`, `x % -1 == 0`); None when the program must stop with an overflow.
fn oeval(src: &str, env: &[(&str, i64)]) -> Option<i64> {
    fn atom(s: &[u8], i: &mut usize, env: &[(&str, i64)]) -> Option<i64> {
        if s[*i..].starts_with(b"h(") {
            // fn h(v: Int) -> Int { v - v % 5 }: rounds toward zero, never overflows
            *i += 2;
            let v = atom(s, i, env)?;
            *i += 1;
            return Some(v - v % 5);
        }
        if s[*i] == b'(' {
            *i += 1;
            let l = atom(s, i, env)?;
            *i += 1; // space
            let op = s[*i];
            *i += 2;
            let r = atom(s, i, env)?;
            *i += 1; // ')'
            return match op {
                b'+' => l.checked_add(r),
                b'-' => l.checked_sub(r),
                b'*' => l.checked_mul(r),
                b'/' => l.checked_div(r),
                _ => {
                    if r == -1 {
                        Some(0)
                    } else {
                        l.checked_rem(r)
                    }
                }
            };
        }
        let start = *i;
        while *i < s.len() && (s[*i].is_ascii_alphanumeric() || s[*i] == b'_') {
            *i += 1;
        }
        let w = std::str::from_utf8(&s[start..*i]).unwrap();
        match w.parse::<i64>() {
            Ok(v) => Some(v),
            Err(_) => Some(env.iter().rev().find(|e| e.0 == w).unwrap().1),
        }
    }
    // a failed sub-expression stops the evaluation (the program panics there)
    let s = src.as_bytes();
    let mut i = 0;
    atom(s, &mut i, env)
}

/// Random integer functions with range preconditions on their parameters. The verifier
/// removes the overflow check of each `+ - *` it proves cannot overflow; every function
/// is then run on the ends of its ranges and points inside, in debug and release builds,
/// and must print exactly the value computed here, or stop with an overflow error
/// exactly when the computation here overflows.
#[test]
fn overflow_proofs_hold() {
    let mut rng = Rng(seed() ^ 0x0F10_0F10);
    let dir = std::env::temp_dir().join(format!("pg-oproof-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    const PER: usize = 40;
    let mut removed_total = 0;
    for round in 0..cases(160).div_ceil(PER) {
        let mut src = String::from("fn h(v: Int) -> Int {\n    v - v % 5\n}\n\n");
        let mut fns = Vec::new();
        let mut arms = String::new();
        for k in 0..PER {
            let mut range = || {
                let a = OMAGS[rng.below(OMAGS.len())];
                let b = OMAGS[rng.below(OMAGS.len())];
                let a = if rng.below(2) == 0 { -a } else { a };
                (a.min(b), a.max(b))
            };
            let (rx, ry) = (range(), range());
            let lit = |v: i64| {
                if v == i64::MIN {
                    "(0 - 9223372036854775807 - 1)".to_string()
                } else if v < 0 {
                    format!("(0 - {})", -v)
                } else {
                    v.to_string()
                }
            };
            let la = oexpr(&mut rng, 2, &["x", "y"]);
            let lb = oexpr(&mut rng, 2, &["x", "y", "a"]);
            let body = oexpr(&mut rng, 3, &["x", "y", "a", "b"]);
            src.push_str(&format!(
                "fn f{k}(x: Int, y: Int) -> Int\n    requires {} <= x && x <= {} && {} <= y && y <= {}\n{{\n    let a = {la}\n    let b = {lb}\n    {body}\n}}\n\n",
                lit(rx.0),
                lit(rx.1),
                lit(ry.0),
                lit(ry.1)
            ));
            arms.push_str(&format!("        {k} => f{k}(x, y),\n"));
            fns.push((rx, ry, la, lb, body));
        }
        src.push_str(&format!(
            "fn main(io: Io) {{\n    let args = io.args()\n    let k = args[0].parse_int().unwrap_or(0)\n    let x = args[1].parse_int().unwrap_or(0)\n    let y = args[2].parse_int().unwrap_or(0)\n    let r = match k {{\n{arms}        _ => 0,\n    }}\n    io.println(r)\n}}\n"
        ));
        let file = dir.join(format!("round{}.pg", round));
        std::fs::write(&file, &src).unwrap();
        let rep = pg().arg("verify").arg(&file).output().unwrap();
        let rep = String::from_utf8_lossy(&rep.stdout);
        // "... removed: ..., 12 integer overflow checks"
        if let Some(before) = rep
            .split(" integer overflow check")
            .next()
            .filter(|b| b.len() < rep.len())
        {
            let n = before.rsplit([' ', ',']).next().unwrap_or("");
            removed_total += n.parse::<usize>().unwrap_or(0);
        }
        for mode in [&[][..], &["--release"][..]] {
            let exe = dir.join(format!("round{}{}", round, mode.len()));
            let out = pg()
                .arg("build")
                .args(mode)
                .arg(&file)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            for (k, (rx, ry, la, lb, body)) in fns.iter().enumerate() {
                let pts = |r: (i64, i64), rng: &mut Rng| {
                    let mut v = vec![
                        r.0,
                        r.1,
                        r.0.saturating_add(1).min(r.1),
                        r.1.saturating_sub(1).max(r.0),
                    ];
                    if r.0 <= 0 && 0 <= r.1 {
                        v.push(0);
                    }
                    let span = (r.1 as i128 - r.0 as i128) as u128;
                    if span > 0 {
                        v.push((r.0 as i128 + (rng.next() as u128 % (span + 1)) as i128) as i64);
                    }
                    v
                };
                let (xs, ys) = (pts(*rx, &mut rng), pts(*ry, &mut rng));
                for (i, &x) in xs.iter().enumerate() {
                    let y = ys[i % ys.len()];
                    let expect = (|| {
                        let a = oeval(la, &[("x", x), ("y", y)])?;
                        let b = oeval(lb, &[("x", x), ("y", y), ("a", a)])?;
                        oeval(body, &[("x", x), ("y", y), ("a", a), ("b", b)])
                    })();
                    let out = Command::new(&exe)
                        .args([k.to_string(), x.to_string(), y.to_string()])
                        .output()
                        .unwrap();
                    let got = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    let err = String::from_utf8_lossy(&out.stderr);
                    match expect {
                        Some(v) => assert!(
                            out.status.success() && got == v.to_string(),
                            "{} {:?}: f{}({}, {}) gave {:?} {}, expected {}",
                            file.display(),
                            mode,
                            k,
                            x,
                            y,
                            got,
                            err,
                            v
                        ),
                        None => assert!(
                            !out.status.success() && err.contains("overflow"),
                            "{} {:?}: f{}({}, {}) gave {:?}, expected an overflow error",
                            file.display(),
                            mode,
                            k,
                            x,
                            y,
                            got
                        ),
                    }
                }
            }
        }
    }
    eprintln!(
        "overflow_proofs_hold: {} overflow checks removed and tested",
        removed_total
    );
    assert!(
        removed_total > 0,
        "the verifier proved no operation safe: the test tests nothing"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
