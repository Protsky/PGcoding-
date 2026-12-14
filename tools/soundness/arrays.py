#!/usr/bin/env python3
"""Soundness oracle for the PG verifier on arrays: `forall` preconditions, loops over
arrays, explicit and inferred loop invariants.

Each generated function takes `xs: [Int]` with
    requires xs.len() <= N  (and xs.len() >= 1 where the body needs it)
    requires forall i in 0..xs.len(): LO <= xs[i] && xs[i] <= HI
and claims an `ensures` near the true bound (slack > 0 makes it false). Some loops carry
an `invariant`, true or false. The program calls each function on the extreme arrays
(every element LO, or every element HI, at every length up to N) and on random arrays,
counting the inputs where the claim fails; it is built with `--no-contracts`, so a
wrong proof cannot remove the count.

A claim that `pg verify` reports as proved and that fails on some input is an unsound
proof (OVERCLAIM). A claim the inputs refute that is reported as E0360/E0361 is a correct
refutation; a true claim left to run time is only incompleteness (counted, not an error).

    python3 tools/soundness/arrays.py [-n 200] [--seed 1] [-j 4] [--keep DIR]
"""
import argparse, concurrent.futures as cf, pathlib, random, re, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]


def inputs(r, n, lo, hi, minlen):
    out = []
    for k in range(minlen, n + 1):
        out += [[lo] * k, [hi] * k]
    for _ in range(12):
        k = r.randint(minlen, n)
        out.append([r.randint(lo, hi) for _ in range(k)])
    return out


def gen(r, idx):
    n = r.randint(1, 6)
    lo, hi = sorted(r.sample(range(-6, 10), 2))
    shape = r.choice(["sum", "sum_inv", "count", "max", "argmin", "sum_pos", "while_inv", "scaled"])
    t = r.randint(lo, hi)
    c = r.randint(-3, 3)
    minlen = 1 if shape in ("max", "argmin") else 0
    body, inv = [], None
    if shape == "sum":
        body = ["    var s = 0", "    for i in 0..xs.len() {", "        s += xs[i]", "    }", "    s"]
        model = lambda xs: sum(xs)
    elif shape == "sum_inv":
        # an explicit invariant: true (lo * i <= s), or off by one
        off = r.choice([0, 0, 1])
        inv = (f"{lo} * i + {off} <= s" if off else f"{lo} * i <= s") if r.random() < 0.5 else \
              (f"s <= {hi} * i - {off}" if off else f"s <= {hi} * i")
        body = ["    var s = 0", f"    for i in 0..xs.len() invariant {inv} {{", "        s += xs[i]", "    }", "    s"]
        model = lambda xs: sum(xs)
    elif shape == "count":
        body = ["    var k = 0", "    for x in xs {", f"        if x > {t} {{ k += 1 }}", "    }", "    k"]
        model = lambda xs: sum(1 for x in xs if x > t)
    elif shape == "max":
        body = ["    var m = xs[0]", "    for i in 1..xs.len() {", "        if xs[i] > m { m = xs[i] }", "    }", "    m"]
        model = lambda xs: max(xs)
    elif shape == "argmin":
        body = ["    var b = 0", "    for i in 1..xs.len() {", "        if xs[i] < xs[b] { b = i }", "    }", "    b"]
        model = lambda xs: min(range(len(xs)), key=lambda i: (xs[i], i))
    elif shape == "sum_pos":
        body = ["    var s = 0", "    for x in xs {", f"        if x > {t} {{ s += x - {t} }} else {{ s += {c} }}", "    }", "    s"]
        model = lambda xs: sum((x - t) if x > t else c for x in xs)
    elif shape == "while_inv":
        off = r.choice([0, 0, 1])
        inv = f"i >= 0 && i <= xs.len() + {off}" if off else "i >= 0 && i <= xs.len()"
        if r.random() < 0.5:
            inv += f" && s >= {min(lo, 0)} * i"
        body = ["    var s = 0", "    var i = 0", f"    while i < xs.len() invariant {inv} {{",
                "        s += xs[i]", "        i += 1", "    }", "    s"]
        model = lambda xs: sum(xs)
    else:  # scaled
        a = r.randint(-3, 3)
        body = ["    var s = 0", "    for i in 0..xs.len() {", f"        s += xs[i] * {a} + {c}", "    }", "    s"]
        model = lambda xs: sum(x * a + c for x in xs)

    ins = inputs(r, n, lo, hi, minlen)
    vals = [model(xs) for xs in ins]
    vmin, vmax = min(vals), max(vals)
    slack = r.choice([0, 0, -1, 1, 2])
    kinds = ["ge", "le", "range"]
    if shape == "argmin":
        kinds = ["idx", "ge", "le"]
    if shape in ("sum", "sum_inv", "while_inv"):
        kinds += ["len_lo", "len_hi"]
    kind = r.choice(kinds)
    if kind == "ge":
        claim, holds = f"result >= {vmin + slack}", lambda xs, v: v >= vmin + slack
    elif kind == "le":
        claim, holds = f"result <= {vmax - slack}", lambda xs, v: v <= vmax - slack
    elif kind == "range":
        claim, holds = f"{vmin + slack} <= result && result <= {vmax}", lambda xs, v: vmin + slack <= v <= vmax
    elif kind == "idx":
        claim, holds = (f"0 <= result && result < xs.len() - {slack}" if slack > 0 else "0 <= result && result < xs.len()",
                        lambda xs, v: 0 <= v < len(xs) - max(slack, 0))
    elif kind == "len_lo":
        claim, holds = (f"result >= {lo} * xs.len() + {slack}", lambda xs, v: v >= lo * len(xs) + slack)
    else:
        claim, holds = (f"result <= {hi} * xs.len() - {slack}", lambda xs, v: v <= hi * len(xs) - slack)
    fails = sum(0 if holds(xs, v) else 1 for xs, v in zip(ins, vals))
    name = f"a{idx}"
    req = [f"    requires xs.len() <= {n}"]
    if minlen:
        req.append("    requires xs.len() >= 1")
    req.append(f"    requires forall i in 0..xs.len(): {lo} <= xs[i] && xs[i] <= {hi}")
    src = [f"fn {name}(xs: [Int]) -> Int"] + req + [f"    ensures {claim}", "{"] + body + ["}", ""]
    cond = claim.replace("result", "v")
    lits = ", ".join("[" + ", ".join(map(str, xs)) + "]" for xs in ins)
    main = [f"    let in{idx}: [[Int]] = [{lits}]", f"    var bad{idx} = 0", f"    var acc{idx} = 0",
            f"    for xs in in{idx} {{", f"        let v = {name}(xs)", f"        acc{idx} += v",
            f"        if !({cond}) {{ bad{idx} += 1 }}", "    }", f'    io.println("{name} {{acc{idx}}} {{bad{idx}}}")']
    return dict(shape=shape, kind=kind, name=name, src=src, main=main, expect=f"{name} {sum(vals)} {fails}",
                truth=fails == 0, claim=claim, inv=inv)


def build(fs):
    out = []
    for f in fs:
        out += f["src"]
    out.append("fn main(io: Io) {")
    for f in fs:
        out += f["main"]
    out.append("}")
    return "\n".join(out) + "\n"


def sh(cmd, timeout=180):
    p = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout)
    return p.returncode, p.stdout + p.stderr


def check(pg, seed, keep):
    r = random.Random(seed)
    fs = [gen(r, i) for i in range(5)]
    issues, stats = [], {"proved_true": 0, "runtime_true": 0, "refuted": 0, "runtime_false": 0}
    with tempfile.TemporaryDirectory() as d:
        for attempt in range(6):
            src = build(fs)
            f = pathlib.Path(d) / f"s{seed}.pg"
            f.write_text(src)
            rc, out = sh([pg, "verify", str(f)])
            refuted = set(re.findall(r"error\[E036[01]\]: `(a\d+)`", out))
            # E0362: an invariant false on entry names the invariant, not the function
            by_inv = set()
            for inv in re.findall(r"error\[E0362\]: loop invariant does not hold on entry: `(.*)`", out):
                for g in fs:
                    if g["inv"] == inv:
                        by_inv.add(g["name"])
                        # on entry i = 0 and s = 0; the length is any allowed one
                        e = inv.replace("&&", " and ").replace("xs.len()", "n")
                        if all(eval(e, {"i": 0, "s": 0, "n": k}) for k in range(0, 7)):
                            issues.append(f"seed {seed}: {g['name']} invariant refuted on entry but true there: {inv}")
            refuted |= by_inv
            if rc != 0 and not refuted:
                return [f"seed {seed}: verify failed:\n{out[-1500:]}"], stats, src
            for g in fs:
                if g["name"] in refuted:
                    stats["refuted"] += 1
                    if g["truth"] and g["name"] not in by_inv:
                        issues.append(f"seed {seed}: {g['name']} refuted but holds on every input: ensures {g['claim']}")
            if not refuted:
                break
            fs = [g for g in fs if g["name"] not in refuted]
            if not fs:
                return issues, stats, src
        proved = set()
        for line in out.splitlines():
            m = re.match(r"\s*proved\s+\S+\s+ensures (.*) \(return from (a\d+)\)", line)
            if m:
                proved.add(m.group(2))
        for g in fs:
            if g["name"] in proved:
                if g["truth"]:
                    stats["proved_true"] += 1
                    k = f"{g['shape']}/{g['kind']} proved"
                    stats[k] = stats.get(k, 0) + 1
                else:
                    issues.append(f"seed {seed}: OVERCLAIM {g['name']}: ensures {g['claim']} proved, fails on some input"
                                  + (f" (invariant {g['inv']})" if g["inv"] else ""))
            else:
                stats["runtime_true" if g["truth"] else "runtime_false"] += 1
                if g["truth"]:
                    k = f"{g['shape']}/{g['kind']} runtime"
                    stats[k] = stats.get(k, 0) + 1
        rc, out = sh([pg, "run", "--no-contracts", str(f)])
        want = "\n".join(g["expect"] for g in fs)
        if out.strip() != want:
            issues.append(f"seed {seed}: output differs\n--- want\n{want}\n--- got\n{out.strip()[-800:]}")
    if issues and keep:
        pathlib.Path(keep).mkdir(parents=True, exist_ok=True)
        (pathlib.Path(keep) / f"arr{seed}.pg").write_text(src)
    return issues, stats, src


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("-n", type=int, default=100)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("-j", type=int, default=4)
    ap.add_argument("--keep")
    ap.add_argument("--pg", default=str(ROOT / "target/release/pg"))
    a = ap.parse_args()
    total = {}
    bad = 0
    with cf.ThreadPoolExecutor(a.j) as ex:
        futs = [ex.submit(check, a.pg, s, a.keep) for s in range(a.seed, a.seed + a.n)]
        for fu in cf.as_completed(futs):
            issues, stats, _ = fu.result()
            for k, v in stats.items():
                total[k] = total.get(k, 0) + v
            for i in issues:
                print(i, flush=True)
                bad += 1
    main_keys = ["proved_true", "runtime_true", "refuted", "runtime_false"]
    print("true claims by shape/claim:")
    for k in sorted(k for k in total if k not in main_keys):
        print(f"  {k}: {total[k]}")
    print(f"{a.n} programs: { {k: total.get(k, 0) for k in main_keys} }; {bad} issues")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
