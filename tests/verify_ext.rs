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

#[test]
fn integer_types_bound_their_values() {
    let (ok, r) = verify(
        "ranges",
        "fn a(x: UInt8) -> Int ensures result <= 255 { x.to_int() }\n\
         fn b(x: Int32) -> Int ensures result > -3000000000 { x.to_int() }\n\
         fn c(x: Int) -> Bool ensures result { x <= Int.MAX }\n\
         fn d(x: UInt16, y: UInt16) -> Int ensures result <= 65535 { (x + y).to_int() }\n\
         fn e(x: Int, k: Bool) -> Int ensures result <= 255 {\n    if k { return x.to_uint8().to_int() }\n    0\n}\n\
         fn bad1(x: UInt8) -> Int ensures result < 255 { x.to_int() }\n\
         fn bad2(x: Int8) -> Int ensures result >= -127 { x.to_int() }\n\
         fn bad3(x: Int, k: Bool) -> Int ensures result != 1000 {\n    var y = 0\n    if k { y = x.to_uint8().to_int() }\n    x\n}\n\
         fn bad4(x: Int) -> Bool ensures result { x < Int.MAX }\n\
         fn main(io: Io) {\n    io.println(\"{a(1.to_uint8())} {b(1.to_int32())} {c(1)} {d(1.to_uint16(), 2.to_uint16())} {e(3, true)}\")\n    io.println(\"{bad1(1.to_uint8())} {bad2(1.to_int8())} {bad3(1, false)} {bad4(1)}\")\n}\n",
    );
    assert!(ok, "{}", r);
    for t in [
        "ensures result <= 255 (return from a)",
        "ensures result > -3000000000",
        "ensures result (return from c)",
        "ensures result <= 65535",
    ] {
        assert_eq!(status(&r, t), "proved", "{}: {}", t, r);
    }
    for t in [
        "ensures result < 255",
        "ensures result >= -127",
        "ensures result != 1000",
        "ensures result (return from bad4)",
    ] {
        assert_eq!(status(&r, t), "runtime", "{}: {}", t, r);
    }
}
