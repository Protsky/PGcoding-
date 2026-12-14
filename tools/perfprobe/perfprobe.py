#!/usr/bin/env python3
"""perfprobe: find idiomatic PG code that is accidentally super-linear.

Each probe is a small program, written the way a person or an agent would write it,
whose work should grow linearly (or as n log n) with N. It is built once with
`--release` and run with N and 4N (N read from the command line, so the C compiler
cannot fold it away). A probe whose time grows by more than LIMIT (default 6x for a
4x larger input) is reported: that is the signature of a hidden copy or a quadratic
container operation, the kind of problem fixed by hand in the commit history
(`xs = xs + ys` 6.2 s -> 0.004 s, fold with an array accumulator 3.8 s -> 0.004 s).

    python3 tools/perfprobe/perfprobe.py [--only NAME] [--limit 6]
"""
import argparse, pathlib, subprocess, sys, tempfile, time

ROOT = pathlib.Path(__file__).resolve().parents[2]

HEAD = """fn arg(io: Io) -> Int {
    let a = io.args()
    if a.len() > 0 { a[0].parse_int().unwrap_or(1000) } else { 1000 }
}
"""

# name: (N, body using n; must print something that depends on the work)
PROBES = {
    "str_concat": (200000, """
    var s = ""
    for i in 0..n { s = s + "x" }
    io.println("{s.len()}")"""),
    "str_interp_append": (100000, """
    var s = ""
    for i in 0..n { s = s + "{i % 10}" }
    io.println("{s.len()}")"""),
    "push": (1000000, """
    var xs: [Int] = []
    for i in 0..n { xs.push(i) }
    io.println("{xs.len()}")"""),
    "concat_assign": (100000, """
    var xs: [Int] = []
    for i in 0..n { xs = xs + [i] }
    io.println("{xs.len()}")"""),
    "nested_elem_push": (200000, """
    var g: [[Int]] = [[], [], [], []]
    for i in 0..n { g[i % 4].push(i) }
    io.println("{g[0].len()}")"""),
    "struct_field_push": (300000, """
    var b = Bag { items: [], n: 0 }
    for i in 0..n { b.items.push(i)
        b.n += 1 }
    io.println("{b.items.len()} {b.n}")"""),
    "inout_push": (300000, """
    var xs: [Int] = []
    for i in 0..n { add(&xs, i) }
    io.println("{xs.len()}")"""),
    "byvalue_return": (100000, """
    var xs: [Int] = []
    for i in 0..n { xs = with(xs, i) }
    io.println("{xs.len()}")"""),
    "fold_array_acc": (100000, """
    let xs = range(0, n)
    let ys = xs.fold([], fn(acc, x) { var a = acc
        a.push(x * 2)
        a })
    io.println("{ys.len()}")"""),
    "map_filter": (1000000, """
    let xs = range(0, n)
    let ys = xs.map(fn(x) { x * 3 }).filter(fn(x) { x % 2 == 0 })
    io.println("{ys.len()}")"""),
    "hashmap_count": (300000, """
    var m: HashMap[Int, Int] = HashMap.new()
    for i in 0..n { m.update(i % 1000, 0, fn(c) { c + 1 }) }
    io.println("{m.len()} {m.get_or(7, 0)}")"""),
    "hashmap_get_set": (300000, """
    var m: HashMap[Int, Int] = HashMap.new()
    for i in 0..n { m.set(i % 5000, m.get_or(i % 5000, 0) + 1) }
    io.println("{m.len()}")"""),
    "hashmap_group_arrays": (100000, """
    var m: HashMap[Int, [Int]] = HashMap.new()
    for i in 0..n { m.update(i % 10, [], fn(g) { var a = g
        a.push(i)
        a }) }
    io.println("{m.get_or(3, []).len()}")"""),
    "map_set_remove": (200000, """
    var m: Map[Int, Int] = Map.new()
    for i in 0..n { m.set((i * 7919) % n, i) }
    for i in 0..n / 2 { let _ = m.remove((i * 7919) % n) }
    io.println("{m.len()}")"""),
    "map_get_or_set": (200000, """
    var m: Map[Str, Int] = Map.new()
    for i in 0..n {
        let k = "k{i % 3000}"
        m.set(k, m.get_or(k, 0) + 1)
    }
    io.println("{m.len()}")"""),
    "set_insert": (300000, """
    var s: Set[Int] = Set.new()
    for i in 0..n { let _ = s.insert(i % 10000) }
    io.println("{s.len()}")"""),
    "strbuilder": (500000, """
    var sb = StrBuilder.new()
    for i in 0..n { sb.push("ab") }
    io.println("{sb.len()}")"""),
    "chars_loop": (300000, """
    let s = "abcdefghij".repeat(n / 10)
    var c = 0
    for ch in s.chars() { if ch == "e" { c += 1 } }
    io.println("{c}")"""),
    "split_join": (300000, """
    let s = "ab,".repeat(n)
    let parts = s.split(",")
    io.println("{parts.join(";").len()}")"""),
    "lines_parse": (200000, """
    var sb = StrBuilder.new()
    for i in 0..n { sb.push_line(i.to_str()) }
    let text = sb.to_str()
    var t = 0
    for l in text.lines() { t += l.parse_int().unwrap_or(0) }
    io.println("{t}")"""),
    "sort": (500000, """
    var xs = range(0, n).map(fn(i) { (i * 7919) % 1000003 })
    xs.sort()
    io.println("{xs[0]} {xs[n - 1]}")"""),
    "sorted_strings": (100000, """
    let xs = range(0, n).map(fn(i) { "s{(i * 7919) % 100003}" })
    let ys = xs.sorted()
    io.println("{ys[0]}")"""),
    "stack_slice_pattern": (300000, """
    var st = range(0, n)
    var t = 0
    while let [..rest, top] = st {
        st = rest
        t += top
    }
    io.println("{t}")"""),
    "queue_front_slice": (20000, """
    var q = range(0, n)
    var t = 0
    while let [x, ..rest] = q {
        t += x
        q = rest
    }
    io.println("{t}")"""),
    "str_plus_assign": (200000, """
    var s = ""
    for i in 0..n { s += "x" }
    io.println("{s.len()}")"""),
    "hashmap_get_push_set": (20000, """
    var m: HashMap[Int, [Int]] = HashMap.new()
    for i in 0..n {
        var g = m.get_or(i % 4, [])
        g.push(i)
        m.set(i % 4, g)
    }
    io.println("{m.get_or(1, []).len()}")"""),
    "map_get_push_set": (20000, """
    var m: Map[Int, [Int]] = Map.new()
    for i in 0..n {
        var g = m.get_or(i % 4, [])
        g.push(i)
        m.set(i % 4, g)
    }
    io.println("{m.get_or(1, []).len()}")"""),
    "array_of_struct_field_push": (100000, """
    var bs: [Bag] = [Bag { items: [], n: 0 }, Bag { items: [], n: 0 }]
    for i in 0..n { bs[i % 2].items.push(i) }
    io.println("{bs[0].items.len()}")"""),
    "copy_then_push_struct": (20000, """
    var b = Bag { items: [], n: 0 }
    for i in 0..n {
        var c = b
        c.items.push(i)
        b = c
    }
    io.println("{b.items.len()}")"""),
    "hashmap_remove_push_set": (20000, """
    var m: HashMap[Int, [Int]] = HashMap.new()
    for i in 0..n {
        var g = m.remove(i % 4).unwrap_or([])
        g.push(i)
        m.set(i % 4, g)
    }
    io.println("{m.get_or(1, []).len()}")"""),
    "array_elem_copy_modify_store": (20000, """
    var bs: [Bag] = [Bag { items: [], n: 0 }, Bag { items: [], n: 0 }]
    for i in 0..n {
        var b = bs[i % 2]
        b.items.push(i)
        bs[i % 2] = b
    }
    io.println("{bs[0].items.len()}")"""),
    "option_field_modify": (20000, """
    var h = Holder { opt: Some([]) }
    for i in 0..n {
        match h.opt {
            Some(a) => {
                var b = a
                b.push(i)
                h.opt = Some(b)
            },
            None => {},
        }
    }
    io.println("{h.opt.unwrap_or([]).len()}")"""),
    "enum_payload_modify": (20000, """
    var t = Leafy([])
    for i in 0..n {
        t = match t {
            Leafy(a) => {
                var b = a
                b.push(i)
                Leafy(b)
            },
            Empty2 => Empty2,
        }
    }
    io.println("{match t { Leafy(a) => a.len(), Empty2 => 0 }}")"""),
    "option_field_take": (20000, """
    var h = Holder { opt: Some([]) }
    for i in 0..n {
        let cur = h.opt
        h.opt = None
        match cur {
            Some(a) => {
                var b = a
                b.push(i)
                h.opt = Some(b)
            },
            None => {},
        }
    }
    io.println("{h.opt.unwrap_or([]).len()}")"""),
    "array_elem_take": (20000, """
    var bs: [Bag] = [Bag { items: [], n: 0 }, Bag { items: [], n: 0 }]
    for i in 0..n {
        var b = bs[i % 2]
        bs[i % 2] = Bag { items: [], n: 0 }
        b.items.push(i)
        bs[i % 2] = b
    }
    io.println("{bs[0].items.len()}")"""),
    "pop_loop": (300000, """
    var st = range(0, n)
    var t = 0
    while let Some(x) = st.pop() { t += x }
    io.println("{t}")"""),
    "list_build_sum": (200000, """
    var l = Nil
    for i in 0..n { l = Cons(i, l) }
    var t = 0
    var cur = l
    while let Cons(x, rest) = cur {
        t += x
        cur = rest
    }
    io.println("{t}")"""),
    "float_to_str": (200000, """
    var t = 0
    for i in 0..n { t += (i.to_float() * 0.37).to_str().len() }
    io.println("{t}")"""),
    "parse_float": (200000, """
    var t = 0.0
    for i in 0..n { t += "{i}.25".parse_float().unwrap_or(0.0) }
    io.println("{t}")"""),
    "json_roundtrip": (20000, """
    var sb = StrBuilder.new()
    sb.push("[")
    for i in 0..n {
        if i > 0 { sb.push(",") }
        sb.push("\\{\\"id\\": {i}, \\"name\\": \\"n{i}\\"\\}")
    }
    sb.push("]")
    let j = json.parse(sb.to_str()).unwrap()
    io.println("{j.stringify().len()}")"""),
    "matrix_rows_update": (300, """
    var m: [[Int]] = []
    for i in 0..n { m.push([0].repeat(n)) }
    for i in 0..n { for j in 0..n { m[i][j] = m[i][j] + i + j } }
    io.println("{m[n - 1][n - 1]}")"""),
    "enum_vec_match": (300000, """
    var xs: [Shape] = []
    for i in 0..n { if i % 2 == 0 { xs.push(Sq(i)) } else { xs.push(Re(i, 2)) } }
    var t = 0
    for s in xs { t += match s { Sq(a) => a, Re(a, b) => a * b } }
    io.println("{t}")"""),
    "string_keys_hashmap": (200000, """
    var m: HashMap[Str, Int] = HashMap.new()
    for i in 0..n { m.update("key{i % 5000}", 0, fn(c) { c + 1 }) }
    io.println("{m.len()}")"""),
    "iter_chain_fused": (1000000, """
    let t = range_iter(0, n).map(fn(i) { i * 2 }).filter(fn(i) { i % 3 == 0 }).fold(0, fn(a, i) { a + i })
    io.println("{t}")"""),
}

DECLS = """import std.json

struct Bag { items: [Int], n: Int }

enum List { Nil, Cons(Int, List) }

enum Shape { Sq(Int), Re(Int, Int) }

struct Holder { opt: Option[[Int]] }

enum Tr { Leafy([Int]), Empty2 }

fn add(inout xs: [Int], x: Int) { xs.push(x) }

fn with(xs: [Int], x: Int) -> [Int] {
    var ys = xs
    ys.push(x)
    ys
}
"""


def timed(exe, n, reps=3):
    best = None
    for _ in range(reps):
        t0 = time.perf_counter()
        p = subprocess.run([exe, str(n)], capture_output=True, text=True, timeout=600)
        dt = time.perf_counter() - t0
        if p.returncode != 0:
            raise RuntimeError(p.stderr[-500:])
        best = dt if best is None else min(best, dt)
    return best


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pg", default=str(ROOT / "target/release/pg"))
    ap.add_argument("--only", action="append", default=[])
    ap.add_argument("--limit", type=float, default=6.0)
    a = ap.parse_args()
    bad = 0
    with tempfile.TemporaryDirectory() as d:
        for name, (n, body) in PROBES.items():
            if a.only and not any(o in name for o in a.only):
                continue
            src = DECLS + "\n" + HEAD + "\nfn main(io: Io) {\n    let n = arg(io)\n" + body + "\n}\n"
            f = pathlib.Path(d) / f"{name}.pg"
            f.write_text(src)
            exe = pathlib.Path(d) / name
            b = subprocess.run([a.pg, "build", "--release", str(f), "-o", str(exe)], capture_output=True, text=True)
            if b.returncode != 0:
                print(f"BUILD {name}\n{b.stdout}{b.stderr}")
                bad += 1
                continue
            try:
                t1 = timed(str(exe), n)
                t4 = timed(str(exe), 4 * n)
            except Exception as e:
                print(f"RUN {name}: {e}")
                bad += 1
                continue
            ratio = t4 / max(t1, 1e-4)
            flag = "SUPERLINEAR" if ratio > a.limit and t4 > 0.05 else ""
            if flag:
                bad += 1
            print(f"{name:22} n={n:<8} {t1 * 1000:8.1f} ms  4n: {t4 * 1000:9.1f} ms  x{ratio:5.1f} {flag}", flush=True)
    print(f"{bad} problems")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
