#!/usr/bin/env python3
"""Soundness oracle for the PG verifier.

PG removes the run-time checks that its verifier proves can never fail:
postconditions, array bounds checks and integer overflow checks. A wrong proof
therefore turns into a silent wrong answer or a memory error. This tool
generates programs whose truth is known in advance and checks every "proved"
claim against it.

Each program has three kinds of functions:

- `f*`: integer functions with a range `requires`, loops and branches, and an
  `ensures` that is true or false (false ones miss the true bound by a small
  amount). The reference interpreter here evaluates the function on every
  allowed input, so it knows whether the `ensures` holds. A postcondition that
  `pg verify` reports as proved must hold on every input.
- `h*`: array functions with a `requires` on the length and an index that may
  or may not stay in bounds. `pg run` (checks removed where proved) and
  `pg run --no-contracts` (every bounds and overflow check kept) must behave
  the same; the release build is also run under AddressSanitizer.
- `s*`: like `f*`, over a struct whose fields are assigned, joined across
  branches, copied and written through `inout` calls (a field and the whole
  struct) that have their own `ensures`.
- `o*`: arithmetic near `Int.MAX` with a range `requires`, where overflow is
  possible or not; again the two builds must agree.

Every program's output is also predicted by the interpreter, so a
miscompilation shows up as well.

    python3 tools/soundness/soundness.py [-n 200] [--seed 1] [-j 4] [--keep DIR]
"""
import argparse, concurrent.futures as cf, os, pathlib, random, re, shutil, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
I64 = (-(1 << 63), (1 << 63) - 1)


class Overflow(Exception):
    pass


class OOB(Exception):
    pass


def chk(v):
    if not I64[0] <= v <= I64[1]:
        raise Overflow()
    return v


# ---------------------------------------------------------------- f: ensures
def gen_f(r, idx):
    lx, hx = sorted(r.sample(range(-8, 9), 2))
    ly, hy = 0, r.randint(0, 5)
    a, b = r.randint(-3, 3), r.randint(-6, 6)
    d = r.randint(-4, 4)
    e, f = r.randint(-5, 10), r.randint(0, 6)
    g = r.randint(-3, 3)
    shape = r.choice(["loop", "branch", "both", "nested", "bits"])
    bop = r.choice(["&", "|", "^", ">>", "<<", "&-"])
    bk = r.randint(0, 3) if bop in (">>", "<<") else r.randint(0, 15)
    mop = r.choice(["min", "max", "clamp"])
    mlo, mhi = sorted([r.randint(-6, 6), r.randint(-6, 6)])
    lines = [f"    var r = x * {a} + {b}"]
    if shape in ("loop", "both"):
        lines += ["    var i = 0", "    while i < y {", f"        r = r + {d}", "        i += 1", "    }"]
    if shape in ("branch", "both"):
        lines += [f"    if r > {e} {{ r = r - {f} }} else {{ r = r + y * {g} }}"]
    if shape == "nested":
        lines += ["    for i in 0..y {", f"        if i % 2 == 0 {{ r = r + {d} }} else {{ r = r - x }}", "    }"]
    if shape == "bits":
        operand = f"-{bk + 1}" if bop == "&-" else str(bk)
        lines += [f"    r = (r {bop[0] if bop == '&-' else bop} {operand}) + y"]
        lines += [f"    r = clamp(r, {mlo}, {mhi})" if mop == "clamp" else f"    r = {mop}(r, y * {g})"]
    lines.append("    r")

    def run(x, y):
        rv = x * a + b
        if shape in ("loop", "both"):
            for _ in range(y):
                rv += d
        if shape in ("branch", "both"):
            rv = rv - f if rv > e else rv + y * g
        if shape == "nested":
            for i in range(y):
                rv = rv + d if i % 2 == 0 else rv - x
        if shape == "bits":
            k = bk
            rv = {"&": rv & k, "|": rv | k, "^": rv ^ k, ">>": rv >> k, "<<": rv << k,
                  "&-": rv & -(k + 1)}[bop] + y
            if mop == "clamp":
                rv = min(max(rv, mlo), mhi)
            else:
                rv = (min if mop == "min" else max)(rv, y * g)
        return rv

    inputs = [(x, y) for x in range(lx, hx + 1) for y in range(ly, hy + 1)]
    vals = [run(x, y) for x, y in inputs]
    lo, hi = min(vals), max(vals)
    kind = r.choice(["ge", "le", "range", "gex"])
    slack = r.choice([0, 0, 1, -1, 2])  # >0: a false claim; <=0: true
    if kind == "ge":
        claim, holds = f"result >= {lo + slack}", lambda x, y, v: v >= lo + slack
    elif kind == "le":
        claim, holds = f"result <= {hi - slack}", lambda x, y, v: v <= hi - slack
    elif kind == "range":
        claim, holds = (f"{lo + slack} <= result && result <= {hi}",
                        lambda x, y, v: lo + slack <= v <= hi)
    else:
        m = min(v - x for (x, _), v in zip(inputs, vals))
        claim, holds = f"result >= x + {m + slack}", lambda x, y, v: v >= x + m + slack
    truth = all(holds(x, y, v) for (x, y), v in zip(inputs, vals))
    never = not any(holds(x, y, v) for (x, y), v in zip(inputs, vals))
    name = f"f{idx}"
    src = [f"fn {name}(x: Int, y: Int) -> Int",
           f"    requires {lx} <= x && x <= {hx} && {ly} <= y && y <= {hy}",
           f"    ensures {claim}", "{"] + lines + ["}", ""]
    # main: call on every input, print the sum, and check the claim explicitly
    cond = claim.replace("result", "v")
    call = [f"    for x in {lx}..{hx + 1} {{",
            f"        for y in {ly}..{hy + 1} {{",
            f"            let v = {name}(x, y)",
            f"            acc = (acc * 31 + v) % 1000003",
            f"            if !({cond}) {{ bad{idx} += 1 }}",
            "        }", "    }",
            f'    io.println("{name} {{acc}} {{bad{idx}}}")']
    acc = 0
    bad = 0
    for (x, y), v in zip(inputs, vals):
        acc = (acc * 31 + v) % 1000003
        acc = acc if acc >= 0 or True else acc
        if not holds(x, y, v):
            bad += 1
    # C's % on a negative dividend
    acc = 0
    for v in vals:
        t = acc * 31 + v
        acc = t - 1000003 * int(t / 1000003) if t < 0 else t % 1000003
    return dict(name=name, kind="f", src=src, main=call, decl=[f"    var bad{idx} = 0"],
                expect=[f"{name} {acc} {bad}"], truth=truth, never=never, claim=claim)


# ---------------------------------------------------- s: struct fields and inout
def gen_s(r, idx):
    """Like `f`, over a struct: field assignments, a branch that writes different
    fields, a copy changed apart from the original, and calls that write through
    `inout` (a field place, and the whole struct) with a true `ensures`."""
    lx, hx = sorted(r.sample(range(-8, 9), 2))
    hy = r.randint(0, 5)
    A, B, C = r.randint(-3, 3), r.randint(-6, 6), r.randint(-4, 4)
    S, cl, fx = f"P{idx}", f"clampup{idx}", f"fixc{idx}"
    helpers = [f"struct {S} {{ a: Int, b: Int, c: Int }}", "",
               f"fn {cl}(inout v: Int, lo: Int)", "    ensures v >= lo", "{", "    if v < lo { v = lo }", "}", "",
               f"fn {fx}(inout p: {S}, k: Int)", "    ensures p.c >= k", "{", "    if p.c < k { p.c = k }", "}", ""]
    ops = []
    body = [f"    var p = {S} {{ a: x * {A} + {B}, b: y, c: {C} }}"]
    for j in range(r.randint(2, 4)):
        kind = r.choice(["add", "branch", "clamp", "copy", "fix"])
        if kind == "add":
            g = r.randint(-3, 3)
            body.append(f"    p.a = p.a + p.b * {g}")
            ops.append(("add", g))
        elif kind == "branch":
            e, f = r.randint(-5, 10), r.randint(0, 6)
            body.append(f"    if p.a > {e} {{ p.a = p.a - {f} }} else {{ p.c = p.c + y }}")
            ops.append(("branch", e, f))
        elif kind == "clamp":
            k = r.randint(-6, 6)
            body.append(f"    {cl}(&p.a, {k})")
            ops.append(("clamp", k))
        elif kind == "copy":
            d = r.randint(-4, 4)
            body += [f"    var q{j} = p", f"    q{j}.b = q{j}.b + {d}", f"    p.c = q{j}.b - p.a"]
            ops.append(("copy", d))
        else:
            k = r.randint(-6, 6)
            body.append(f"    {fx}(&p, {k})")
            ops.append(("fix", k))
    m1, m2 = r.choice([1, -1, 2]), r.choice([1, -1, 0])
    body.append(f"    p.a + p.b * {m1} + p.c * {m2}")

    def run(x, y):
        a, b, c = x * A + B, y, C
        for op in ops:
            if op[0] == "add":
                a = a + b * op[1]
            elif op[0] == "branch":
                if a > op[1]:
                    a = a - op[2]
                else:
                    c = c + y
            elif op[0] == "clamp":
                a = max(a, op[1])
            elif op[0] == "copy":
                c = (b + op[1]) - a
            else:
                c = max(c, op[1])
        return a + b * m1 + c * m2

    inputs = [(x, y) for x in range(lx, hx + 1) for y in range(0, hy + 1)]
    vals = [run(x, y) for x, y in inputs]
    lo, hi = min(vals), max(vals)
    kind = r.choice(["ge", "le", "range", "eq"])
    slack = r.choice([0, 0, 1, -1, 2])
    if kind == "ge":
        claim, holds = f"result >= {lo + slack}", lambda v: v >= lo + slack
    elif kind == "le":
        claim, holds = f"result <= {hi - slack}", lambda v: v <= hi - slack
    elif kind == "range":
        claim, holds = f"{lo + slack} <= result && result <= {hi}", lambda v: lo + slack <= v <= hi
    else:
        t = vals[0] + (slack if slack > 0 else 0)
        claim, holds = f"result == {t}", lambda v: v == t
    truth = all(holds(v) for v in vals)
    never = not any(holds(v) for v in vals)
    name = f"s{idx}"
    src = helpers + [f"fn {name}(x: Int, y: Int) -> Int",
                     f"    requires {lx} <= x && x <= {hx} && 0 <= y && y <= {hy}",
                     f"    ensures {claim}", "{"] + body + ["}", ""]
    cond = claim.replace("result", "v")
    call = [f"    for x in {lx}..{hx + 1} {{",
            f"        for y in 0..{hy + 1} {{",
            f"            let v = {name}(x, y)",
            f"            acc = (acc * 31 + v) % 1000003",
            f"            if !({cond}) {{ bads{idx} += 1 }}",
            "        }", "    }",
            f'    io.println("{name} {{acc}} {{bads{idx}}}")']
    acc = 0
    for v in vals:
        t_ = acc * 31 + v
        acc = t_ - 1000003 * int(t_ / 1000003) if t_ < 0 else t_ % 1000003
    bad = sum(1 for v in vals if not holds(v))
    return dict(name=name, kind="f", src=src, main=call, decl=[f"    var bads{idx} = 0"],
                expect=[f"{name} {acc} {bad}"], truth=truth, never=never, claim=claim)


# ---------------------------------------------------------------- h: bounds
def gen_h(r, idx):
    n = r.randint(2, 6)
    m = r.randint(0, 3)
    a = r.randint(0, 2)
    b = r.randint(0, 2)
    c = r.randint(-1, 3)
    name = f"h{idx}"
    loop_ix = f"i + k + {a}"
    tail_ix = f"k * {b} + {c}"
    src = [f"fn {name}(xs: [Int], k: Int) -> Int",
           f"    requires xs.len() >= {n} && 0 <= k && k <= {m}", "{",
           "    var s = 0", "    var i = 0",
           f"    while {loop_ix} < xs.len() {{",
           f"        s = s + xs[{loop_ix}]", "        i += 1", "    }",
           f"    s + xs[{tail_ix}]", "}", ""]

    def run(xs, k):
        s, i = 0, 0
        while i + k + a < len(xs):
            s += xs[i + k + a]
            i += 1
        j = k * b + c
        if not 0 <= j < len(xs):
            raise OOB()
        return s + xs[j]

    # every call is guarded so the program goes on after an expected panic: the
    # array lengths are chosen so that the tail index is in bounds unless the
    # function itself is wrong for that length
    calls, expect = [], []
    for ln in range(n, n + 3):
        xs = [((7 * t) % 11) - 3 for t in range(ln)]
        for k in range(0, m + 1):
            try:
                v = run(xs, k)
                calls.append(f'    io.println("{name} {ln} {k} {{{name}({xs}, {k})}}")')
                expect.append(f"{name} {ln} {k} {v}")
            except OOB:
                # out of bounds on this input: the call would panic; record it as a
                # separate program so the panic can be compared
                pass
    oob_inputs = []
    for ln in range(n, n + 3):
        xs = [((7 * t) % 11) - 3 for t in range(ln)]
        for k in range(0, m + 1):
            try:
                run(xs, k)
            except OOB:
                oob_inputs.append((xs, k))
    return dict(name=name, kind="h", src=src, main=calls, decl=[], expect=expect, oob=oob_inputs)


# ---------------------------------------------------------------- o: overflow
def gen_o(r, idx):
    big = (1 << 62) + r.randint(-1000, 1000)
    hi = big + r.randint(0, 3)
    op = r.choice(["add", "mul", "sub"])
    c = r.randint(1, 3) * ((1 << 61) if op != "mul" else 1)
    name = f"o{idx}"
    if op == "add":
        body, fn = f"x + {c}", lambda x: x + c
    elif op == "sub":
        body, fn = f"(0 - x) - {c}", lambda x: (0 - x) - c
    else:
        body, fn = f"x * {r.randint(1, 2)}", None
        k = int(body.split("*")[1])
        fn = lambda x, k=k: x * k
    src = [f"fn {name}(x: Int) -> Int", f"    requires {big} <= x && x <= {hi}", "{",
           f"    {body}", "}", ""]
    calls, expect, ovf = [], [], []
    for x in range(big, hi + 1):
        try:
            v = chk(fn(x))
            calls.append(f'    io.println("{name} {x} {{{name}({x})}}")')
            expect.append(f"{name} {x} {v}")
        except Overflow:
            ovf.append(x)
    return dict(name=name, kind="o", src=src, main=calls, decl=[], expect=expect, ovf=ovf)


def program(seed, nf=4, nh=3, no=2, ns=2):
    """Two programs: the `f` functions (false postconditions panic when checked, so
    their program runs with --no-contracts) and the `h`/`o` functions (run in every build)."""
    r = random.Random(seed)
    fs = [gen_f(r, i) for i in range(nf)]
    fs += [gen_s(r, i) for i in range(ns)]
    hos = [gen_h(r, i) for i in range(nh)] + [gen_o(r, i) for i in range(no)]
    fsrc, fexp = build(fs)
    hsrc, hexp = build(hos)
    return (fsrc, fexp, fs), (hsrc, hexp, hos)


def build(parts):
    if True:
        src = ["// generated by tools/soundness/soundness.py", ""]
        for p in parts:
            src += p["src"]
        src.append("fn main(io: Io) {")
        src.append("    var acc = 0")
        for p in parts:
            src += p["decl"]
        for p in parts:
            if p["kind"] == "f":
                src.append("    acc = 0")
            src += p["main"]
        src.append("}")
        lines = [l for p in parts for l in p["expect"]]
        # a program that prints nothing (every call would panic) has empty output
        return "\n".join(src) + "\n", "".join(l + "\n" for l in lines)


def panic_programs(parts):
    """One small program per input that must panic (out of bounds or overflow)."""
    hdr = []
    for p in parts:
        if p["kind"] in ("h", "o"):
            hdr += p["src"]
    out = []
    for p in parts:
        for xs, k in p.get("oob", []):
            out.append("\n".join(hdr + ["fn main(io: Io) {", f'    io.println("{{{p["name"]}({xs}, {k})}}")', "}"]) + "\n")
        for x in p.get("ovf", []):
            out.append("\n".join(hdr + ["fn main(io: Io) {", f'    io.println("{{{p["name"]}({x})}}")', "}"]) + "\n")
    return out


def sh(cmd, timeout=120):
    try:
        p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
        return p.returncode, p.stdout, p.stderr
    except subprocess.TimeoutExpired:
        return "timeout", "", ""


def asan_run(pg, f, d, cc):
    code, c, err = sh([pg, "emit-c", "--release", str(f)])
    if code != 0:
        return code, "", err
    cf_ = pathlib.Path(d) / (f.stem + ".c")
    cf_.write_text(c)
    exe = pathlib.Path(d) / (f.stem + ".asan")
    code, _, err = sh([cc, "-std=gnu11", "-w", "-O1", "-g", "-fsanitize=address,undefined",
                       "-fno-sanitize-recover=undefined", str(cf_), "-o", str(exe), "-lm", "-pthread"])
    if code != 0:
        return "build", "", err
    return sh([str(exe)])


def check(pg, seed, keep, cc):
    (fsrc, fexp, fs), (hsrc, hexp, hos) = program(seed)
    issues = []
    stats = dict(proved_true=0, proved_false=0, unproved_true=0, unproved_false=0)
    d = tempfile.mkdtemp(prefix="pgsound-")
    ff = pathlib.Path(d) / f"s{seed}_f.pg"
    ff.write_text(fsrc)
    hf = pathlib.Path(d) / f"s{seed}_h.pg"
    hf.write_text(hsrc)
    # postconditions: every proved claim must be true
    code, vout, verr = sh([pg, "verify", str(ff)])
    # E0361: the verifier says a postcondition fails on every input. That must be
    # true; such functions are then left out and the rest checked again.
    refuted = set(re.findall(r"error\[E0361\]: `(\w+)` breaks its postcondition", vout + verr))
    if refuted:
        for p in fs:
            if p["name"] in refuted:
                stats["refuted"] = stats.get("refuted", 0) + 1
                if not p["never"]:
                    issues.append(f"OVERCLAIM: E0361 says `ensures {p['claim']}` of {p['name']} never holds, "
                                  f"but it holds on some input")
        fs = [p for p in fs if p["name"] not in refuted]
        fsrc, fexp = build(fs)
        ff.write_text(fsrc)
        code, vout, verr = sh([pg, "verify", str(ff)])
    if code not in (0, 1) or "error" in verr or "error[" in vout:
        issues.append(f"verify failed: {(vout + verr)[-800:]}")
    proved = set(re.findall(r"proved\s+\S+\s+ensures .*\(return from (\w+)\)", vout))
    for p in fs:
        pr = p["name"] in proved
        stats[("proved_" if pr else "unproved_") + ("true" if p["truth"] else "false")] += 1
        if pr and not p["truth"]:
            issues.append(f"UNSOUND: verifier proved the false `ensures {p['claim']}` of {p['name']}")
    c, o, e = sh([pg, "run", "--no-contracts", str(ff)])
    if c != 0 or o != fexp:
        issues.append(f"f program [nocontracts]: exit {c}\n{diff(fexp, o)}\n{e[-800:]}")
    # bounds and overflow: every build agrees with the model
    runs = {"default": [pg, "run", str(hf)], "nocontracts": [pg, "run", "--no-contracts", str(hf)],
            "release": [pg, "run", "--release", str(hf)]}
    outs = {k: sh(cmd) for k, cmd in runs.items()}
    outs["release-asan"] = asan_run(pg, hf, d, cc)
    for k, (c, o, e) in outs.items():
        if c != 0 or o != hexp or "Sanitizer" in e or "runtime error" in e:
            issues.append(f"h/o program [{k}]: exit {c}\n{diff(hexp, o)}\n{e[-800:]}")
    # inputs that must panic, in every build
    for i, ps in enumerate(panic_programs(hos)):
        pf = pathlib.Path(d) / f"s{seed}_p{i}.pg"
        pf.write_text(ps)
        res = {k: sh([pg, "run"] + fl + [str(pf)]) for k, fl in
               {"default": [], "nocontracts": ["--no-contracts"], "release": ["--release"]}.items()}
        res["release-asan"] = asan_run(pg, pf, d, cc)
        for k, (c, o, e) in res.items():
            if c == 0 or "Sanitizer" in e or "runtime error" in e:
                issues.append(f"UNSOUND?: {pf.name} [{k}] must panic (bounds/overflow): exit {c}, out {o.strip()!r}\n{e[-600:]}")
    if issues and keep:
        pathlib.Path(keep).mkdir(parents=True, exist_ok=True)
        for x in pathlib.Path(d).glob("*.pg"):
            shutil.copy(x, keep)
    shutil.rmtree(d, ignore_errors=True)
    return seed, issues, stats


def diff(a, b):
    al, bl = a.splitlines(), b.splitlines()
    for i in range(max(len(al), len(bl))):
        x = al[i] if i < len(al) else "<none>"
        y = bl[i] if i < len(bl) else "<none>"
        if x != y:
            return f"  line {i + 1}: expected {x!r}, got {y!r}"
    return "  (same lines)"


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pg", default=str(ROOT / "target/release/pg"))
    ap.add_argument("-n", type=int, default=50)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("-j", type=int, default=os.cpu_count() or 2)
    ap.add_argument("--keep", help="copy failing programs here")
    a = ap.parse_args()
    cc = "gcc" if shutil.which("gcc") else "cc"
    total = dict(proved_true=0, proved_false=0, unproved_true=0, unproved_false=0)
    nbad = 0
    refuted_total = 0
    with cf.ThreadPoolExecutor(a.j) as ex:
        for seed, issues, st in ex.map(lambda s: check(a.pg, s, a.keep, cc), range(a.seed, a.seed + a.n)):
            for k in total:
                total[k] += st[k]
            refuted_total += st.get("refuted", 0)
            for i in issues:
                nbad += 1
                print(f"seed {seed}: {i}", flush=True)
    t = total
    print(f"refuted with E0361 (all correct unless reported): {refuted_total}")
    print(f"{a.n} programs: ensures claims proved {t['proved_true']} true / {t['proved_false']} false, "
          f"not proved {t['unproved_true']} true / {t['unproved_false']} false; {nbad} issues")
    sys.exit(1 if nbad else 0)


if __name__ == "__main__":
    main()
