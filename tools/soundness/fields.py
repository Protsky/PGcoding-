#!/usr/bin/env python3
"""Differential fuzzing of the inferred field bounds (object invariants).

Random programs change the fields of `inout` struct parameters: in and out of their
ranges between writes, clamped back, used whole, in loops and branches, with `abs`, `&`
and products that may overflow. Each program is run as a debug build (every check) and
as a release build (checks the verifier proved unnecessary removed); stdout and the
panic message must be the same. A check removed wrongly shows up as a wrapped value or a
missing panic.

    python3 tools/soundness/fields.py [--pg target/release/pg] [-n 200] [--seed 1] [-j 2]
"""
import argparse, concurrent.futures as cf, os, pathlib, random, subprocess, tempfile

FIELDS = ["a", "b", "c"]
BIG = [3, 7, 26, 100, 500, 1000, 65535, 1 << 20, 1 << 31, 3037000499, 1 << 40, (1 << 62)]


def lit(r):
    k = r.choice(BIG + [0, 1, 2, 5, 13])
    return k if r.random() < 0.7 else -k


def fexpr(r, v, depth=0):
    f = f"{v}.{r.choice(FIELDS)}"
    c = r.random()
    if depth > 1 or c < 0.3:
        return f
    if c < 0.4:
        return str(lit(r))
    if c < 0.5:
        return f"{f}.abs()"
    if c < 0.6:
        return f"({f} & {abs(lit(r))})"
    if c < 0.7:
        return f"(0 - {fexpr(r, v, depth + 1)})"
    op = r.choice(["+", "-", "*", "+", "-"])
    return f"({fexpr(r, v, depth + 1)} {op} {fexpr(r, v, depth + 1)})"


def stmt(r, v, fns, depth=0):
    c = r.random()
    f = r.choice(FIELDS)
    if c < 0.35:
        return f"{v}.{f} = {fexpr(r, v)}"
    if c < 0.45:
        return f"{v}.{f} += {fexpr(r, v)}"
    if c < 0.6:
        k = abs(lit(r))
        return f"if {v}.{f} > {k} {{ {v}.{f} = {k} }}"
    if c < 0.68:
        return f"if {v}.{f} < 0 {{ {v}.{f} = 0 - {v}.{f} }}"
    if c < 0.75 and fns:
        return f"{r.choice(fns)}(&{v})"
    if c < 0.8:
        return f"acc += peek({v})"
    if c < 0.88 and depth < 2:
        body = "\n".join("        " + stmt(r, v, fns, depth + 1) for _ in range(r.randint(1, 3)))
        return f"if {v}.{r.choice(FIELDS)} > {lit(r)} {{\n{body}\n    }} else {{\n        {stmt(r, v, fns, depth + 1)}\n    }}"
    if c < 0.94 and depth < 2:
        g = r.choice(FIELDS)
        body = "\n".join("        " + stmt(r, v, fns, depth + 1) for _ in range(r.randint(1, 2)))
        return f"var n{depth} = 0\n    while n{depth} < {r.randint(1, 4)} {{\n        n{depth} += 1\n{body}\n    }}"
    return f"if {v}.{f} == {lit(r)} {{ return acc }}"


def program(seed):
    r = random.Random(seed)
    out = ["struct S { a: Int, b: Int, c: Int }", "",
           "fn peek(s: S) -> Int { (s.a & 1023) + (s.b & 1023) + (s.c & 1023) }", ""]
    names = []
    for i in range(r.randint(1, 4)):
        name = f"f{i}"
        body = "\n    ".join(stmt(r, "s", names) for _ in range(r.randint(2, 6)))
        out.append(f"fn {name}(inout s: S) -> Int {{\n    var acc = 0\n    {body}\n    acc\n}}\n")
        names.append(name)
    calls = "\n        ".join(f"t += {r.choice(names)}(&x)" for _ in range(r.randint(1, 4)))
    out.append(f"""fn main(io: Io) {{
    var x = S {{ a: {lit(r)}, b: {lit(r)}, c: {lit(r)} }}
    var t = 0
    for i in 0..{r.randint(1, 30)} {{
        {calls}
        io.println("{{x.a}} {{x.b}} {{x.c}} {{t & 65535}}")
    }}
}}""")
    return "\n".join(out) + "\n"


def run(pg, path, release):
    cmd = [pg, "run"] + (["--release"] if release else []) + [path]
    try:
        p = subprocess.run(cmd, capture_output=True, timeout=120)
    except subprocess.TimeoutExpired:
        return ("timeout", "", "")
    err = p.stderr.decode("utf-8", "replace")
    # the panic message line, without the stack trace debug builds add
    panic = next((l for l in err.splitlines() if l.startswith("panic at")), "")
    return (p.returncode, p.stdout.decode("utf-8", "replace"), panic, err)


def check(pg, seed):
    src = program(seed)
    with tempfile.TemporaryDirectory() as d:
        path = os.path.join(d, f"f{seed}.pg")
        pathlib.Path(path).write_text(src)
        dbg = run(pg, path, False)
        rel = run(pg, path, True)
    if dbg[0] == "timeout" or rel[0] == "timeout":
        return seed, "timeout", src
    if dbg[2] == "" and dbg[0] != 0:
        return seed, "debug build failed: " + dbg[3][:300], src
    if dbg[:3] != rel[:3]:
        return seed, f"differs: debug {dbg[0]} {dbg[2]!r} / release {rel[0]} {rel[2]!r}", src
    return seed, None, src


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pg", default="target/release/pg")
    ap.add_argument("-n", type=int, default=200)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("-j", type=int, default=2)
    ap.add_argument("--keep", default=None)
    a = ap.parse_args()
    bad = 0
    with cf.ThreadPoolExecutor(a.j) as ex:
        futs = [ex.submit(check, a.pg, a.seed * 100000 + i) for i in range(a.n)]
        for f in cf.as_completed(futs):
            seed, why, src = f.result()
            if why:
                bad += 1
                print(f"seed {seed}: {why}")
                if a.keep:
                    os.makedirs(a.keep, exist_ok=True)
                    pathlib.Path(a.keep, f"f{seed}.pg").write_text(src)
    print(f"{a.n} programs: {bad} issues")
    raise SystemExit(1 if bad else 0)


if __name__ == "__main__":
    main()
