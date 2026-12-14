//! Verifier: 64-bit constants (`Int.MIN`, `Int.MAX`) take part in proofs, string literals
//! are known values, and false claims at the edges are still never proved.

use std::process::Command;

fn verify(name: &str, src: &str) -> (bool, String) {
    let d = std::env::temp_dir().join(format!("pg_verify_ext_{}_{}", name, std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("main.pg");
    std::fs::write(&f, src).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_pg"))
        .arg("verify")
        .arg(&f)
        .output()
        .unwrap();
    let text =
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), text)
}

fn status(report: &str, needle: &str) -> &'static str {
    let line = report
        .lines()
        .find(|l| l.contains(needle))
        .unwrap_or_else(|| panic!("no `{}` in\n{}", needle, report));
    if line.trim_start().starts_with("proved") {
        "proved"
    } else {
        "runtime"
    }
}

#[test]
fn int_min_and_max_take_part_in_proofs() {
    let (ok, r) = verify(
        "big",
        "fn abs1(c: Int) -> Int requires c > Int.MIN { c.abs() }\n\
         fn up(x: Int) -> Int requires x < Int.MAX ensures result > x { x + 1 }\n\
         fn bad1(x: Int) -> Int ensures result > Int.MIN { x }\n\
         fn bad2(x: Int) -> Int requires x >= Int.MAX - 1 ensures result == Int.MAX { x }\n\
         fn main(io: Io) {\n    io.println(\"{abs1(-5)} {up(1)} {bad1(1)} {bad2(Int.MAX)}\")\n}\n",
    );
    assert!(ok, "{}", r);
    assert_eq!(status(&r, "requires c > Int.MIN"), "proved", "{}", r);
    assert_eq!(status(&r, "ensures result > x"), "proved", "{}", r);
    assert_eq!(status(&r, "ensures result > Int.MIN"), "runtime", "{}", r);
    assert_eq!(status(&r, "ensures result == Int.MAX"), "runtime", "{}", r);
}

#[test]
fn string_literals_are_known() {
    let (ok, r) = verify(
        "str",
        "fn two(s: Str) -> Int requires s.len() == 2 { 1 }\n\
         fn main(io: Io) {\n    io.println(\"7\".pad_left_with(3, \"0\"))\n    io.println(two(\"é\"))\n}\n",
    );
    assert!(ok, "{}", r);
    assert_eq!(status(&r, "char_count(fill) == 1"), "proved", "{}", r);
    assert_eq!(status(&r, "s.len() == 2"), "proved", "{}", r);
    let (ok, r) = verify(
        "str_bad",
        "fn main(io: Io) {\n    io.println(\"7\".pad_left_with(3, \"00\"))\n}\n",
    );
    assert!(!ok && r.contains("E0360"), "{}", r);
}
