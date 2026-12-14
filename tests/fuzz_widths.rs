//! Random `Int` expressions over fixed-width parameters (`UInt8`, `Int16`, `UInt32`, ...).
//!
//! The verifier knows the range of each type, so it removes overflow checks that cannot
//! fail. Each program is built in debug and release mode and run on the ends of each range
//! and on random values; every run must print the value computed here with 128-bit
//! integers, or stop with an overflow error exactly when some intermediate result leaves
//! 64 bits. A check removed wrongly shows up as a wrong value instead of the error.
//!
//! `PG_FUZZ_N` sets the number of programs, `PG_FUZZ_SEED` the seed.

use std::process::Command;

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

const TYPES: [(&str, &str, i128, i128); 6] = [
    ("UInt8", "to_uint8", 0, 255),
    ("Int8", "to_int8", -128, 127),
    ("UInt16", "to_uint16", 0, 65535),
    ("Int16", "to_int16", -32768, 32767),
    ("UInt32", "to_uint32", 0, 4294967295),
    ("Int32", "to_int32", -2147483648, 2147483647),
];

enum E {
    Var(usize),
    K(i128),
    Bin(char, Box<E>, Box<E>),
}

fn gen_expr(r: &mut Rng, depth: u32) -> E {
    if depth == 0 || r.below(4) == 0 {
        return if r.below(4) == 0 {
            let ks = [1i128, 2, 7, 1000, 65536, 1 << 31, 3_037_000_499];
            let k = ks[r.below(ks.len())];
            E::K(if r.below(3) == 0 { -k } else { k })
        } else {
            E::Var(r.below(3))
        };
    }
    let op = ['+', '-', '*'][r.below(3)];
    E::Bin(
        op,
        Box::new(gen_expr(r, depth - 1)),
        Box::new(gen_expr(r, depth - 1)),
    )
}

fn show(e: &E) -> String {
    match e {
        E::Var(i) => format!("v{}", i),
        E::K(k) if *k < 0 => format!("(0 - {})", -k),
        E::K(k) => k.to_string(),
        E::Bin(op, a, b) => format!("({} {} {})", show(a), op, show(b)),
    }
}

/// The value, or `None` when an intermediate result leaves 64 bits.
fn eval(e: &E, v: &[i128; 3]) -> Option<i128> {
    let fits = |x: i128| (i64::MIN as i128..=i64::MAX as i128).contains(&x);
    let r = match e {
        E::Var(i) => v[*i],
        E::K(k) => {
            // `(0 - k)` is itself a subtraction
            *k
        }
        E::Bin(op, a, b) => {
            let (x, y) = (eval(a, v)?, eval(b, v)?);
            match op {
                '+' => x + y,
                '-' => x - y,
                _ => x * y,
            }
        }
    };
    fits(r).then_some(r)
}

#[test]
fn fixed_width_ranges_never_drop_a_needed_check() {
    let n: usize = std::env::var("PG_FUZZ_N")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(6);
    let seed: u64 = std::env::var("PG_FUZZ_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x5DEE_CE66_D1CE_4E5B);
    let mut r = Rng(seed | 1);
    let dir = std::env::temp_dir().join(format!("pg_fuzz_widths_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut failures = vec![];
    let mut checked = 0;
    for case in 0..n {
        const K: usize = 12;
        let mut fns = vec![];
        let mut src = String::new();
        for k in 0..K {
            let tys: Vec<usize> = (0..3).map(|_| r.below(TYPES.len())).collect();
            let e = gen_expr(&mut r, 3);
            src += &format!(
                "fn f{}(a: {}, b: {}, c: {}) -> Int {{\n    let v0 = a.to_int()\n    let v1 = b.to_int()\n    let v2 = c.to_int()\n    {}\n}}\n",
                k,
                TYPES[tys[0]].0,
                TYPES[tys[1]].0,
                TYPES[tys[2]].0,
                show(&e)
            );
            fns.push((tys, e));
        }
        src += "fn main(io: Io) {\n    let a = io.args()\n    let k = a[0].parse_int().unwrap()\n    let x = a[1].parse_int().unwrap()\n    let y = a[2].parse_int().unwrap()\n    let z = a[3].parse_int().unwrap()\n    let r = match k {\n";
        for (k, (tys, _)) in fns.iter().enumerate() {
            src += &format!(
                "        {} => f{}(x.{}(), y.{}(), z.{}()),\n",
                k, k, TYPES[tys[0]].1, TYPES[tys[1]].1, TYPES[tys[2]].1
            );
        }
        src += "        _ => 0,\n    }\n    io.println(r)\n}\n";
        let file = dir.join(format!("w{}.pg", case));
        std::fs::write(&file, &src).unwrap();
        for (mode, flag) in [("debug", None), ("release", Some("--release"))] {
            let exe = dir.join(format!("w{}_{}", case, mode));
            let mut c = Command::new(env!("CARGO_BIN_EXE_pg"));
            c.arg("build");
            if let Some(f) = flag {
                c.arg(f);
            }
            let out = c.arg(&file).arg("-o").arg(&exe).output().unwrap();
            assert!(
                out.status.success(),
                "build failed:\n{}\n{}",
                String::from_utf8_lossy(&out.stderr),
                src
            );
            for (k, (tys, e)) in fns.iter().enumerate() {
                let ends = |t: usize, r: &mut Rng| -> i128 {
                    let (_, _, lo, hi) = TYPES[t];
                    match r.below(6) {
                        0 => lo,
                        1 => hi,
                        2 => lo + 1,
                        3 => hi - 1,
                        4 => 0.max(lo),
                        _ => lo + (r.next() as i128).rem_euclid(hi - lo + 1),
                    }
                };
                for _ in 0..12 {
                    let v = [
                        ends(tys[0], &mut r),
                        ends(tys[1], &mut r),
                        ends(tys[2], &mut r),
                    ];
                    let want = eval(e, &v);
                    let out = Command::new(&exe)
                        .arg(k.to_string())
                        .args(v.iter().map(|x| x.to_string()))
                        .output()
                        .unwrap();
                    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
                    let ok = match want {
                        Some(w) => out.status.success() && stdout == w.to_string(),
                        None => out.status.code() == Some(101) && stderr.contains("overflow"),
                    };
                    checked += 1;
                    if !ok {
                        failures.push(format!(
                            "{} f{}{:?} = {}: want {:?}, got `{}` {}",
                            mode,
                            k,
                            v,
                            show(e),
                            want,
                            stdout,
                            stderr.lines().next().unwrap_or("")
                        ));
                    }
                }
            }
        }
    }
    if failures.is_empty() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(
        failures.is_empty(),
        "{} of {} runs wrong:\n{}",
        failures.len(),
        checked,
        failures.join("\n")
    );
}
