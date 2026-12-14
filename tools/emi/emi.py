#!/usr/bin/env python3
"""Equivalence-modulo-inputs mutants of pgsmith programs.

Each pgsmith program comes with its expected output from the reference interpreter.
This tool weaves into it statements that cannot change that output but change what
the compiler's ownership analysis sees:

- keep-alive aliases: `let kN = a0` early and a read of `kN` several statements later,
  so every mutation of `a0` in between must copy instead of writing in place, and a
  last use of `a0` there is no longer the last;
- local copies that are mutated and dropped (`var tN = a0; tN.push(7)`);
- branches that never run but assign (`if a0.len() > 100000 { a0 = a0 + a0 }`);
- round trips through functions: by value (`a0 = emi_id(a0)`) and by `inout`
  (push then truncate);
- self-assignment (`a0 = a0`).

The mutants are written next to the expected output and checked with `difftest`
under every configuration, like pgsmith's own cases.

    python3 tools/emi/emi.py [--seed S] [-n N] [--size K] [--rate R] [--dir DIR] [-j J]
"""
import argparse, pathlib, random, subprocess, sys, tempfile

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "tools/pgsmith"))
import pgsmith  # noqa: E402

HELPERS = [
    "fn emi_id(xs: [Int]) -> [Int] { xs }",
    "",
    "fn emi_touch(inout xs: [Int]) {",
    "    xs.push(0)",
    "    xs = xs.slice(0, xs.len() - 1)",
    "}",
    "",
    "fn emi_sid(s: S) -> S { s }",
    "",
]

NEVER = 'io.println("emi: never")'


class Mutator:
    """Wraps Gen.stmt: before a top-level statement, maybe emit no-op lines."""

    def __init__(self, gen, rng, rate):
        self.g = gen
        self.r = rng
        self.rate = rate
        self.n = 0
        self.open = []  # (name, read expression) of live keep-alive aliases
        self.counts = {}
        self.orig = gen.stmt
        gen.stmt = self.stmt

    def fresh(self, p):
        self.n += 1
        return f"{p}{self.n}"

    def read(self, name, kind):
        e = {"arr": f"{name}.len()", "str": f"{name}.len()", "nest": f"{name}.len()",
             "p": f"{name}.xs.len()", "m": f"{name}.len()"}[kind]
        return f"if {e} < 0 {{ {NEVER} }}"

    def noop(self):
        r = self.r
        g = self.g
        k = r.choice(["alias", "alias", "close", "close", "copy", "dead", "id", "touch",
                      "self", "sid", "strcopy"])
        a = r.choice(g.arrs)
        self.counts[k] = self.counts.get(k, 0) + 1
        if k == "alias":
            kind, v = r.choice([("arr", r.choice(g.arrs)), ("str", r.choice(g.strs)),
                                ("nest", "n0"), ("p", "p0"), ("m", "m0")])
            name = self.fresh("k")
            self.open.append((name, kind))
            return [f"let {name} = {v}"]
        if k == "close":
            if not self.open:
                return []
            name, kind = self.open.pop(r.randrange(len(self.open)))
            return [self.read(name, kind)]
        if k == "copy":
            t = self.fresh("t")
            return [f"var {t} = {a}", f"{t}.push(7)", f"if {t}.len() < 0 {{ {NEVER} }}"]
        if k == "dead":
            return [f"if {a}.len() > 100000 {{ {a} = {a} + {a} }}"]
        if k == "id":
            return [f"{a} = emi_id({a})"]
        if k == "touch":
            return [f"emi_touch(&{a})"]
        if k == "self":
            return [f"{a} = {a}"]
        if k == "sid":
            return ["p0 = emi_sid(p0)"]
        if k == "strcopy":
            s = r.choice(g.strs)
            t = self.fresh("t")
            return [f'var {t} = {s}', f'{t} = {t} + "z"', f"if {t}.len() < 0 {{ {NEVER} }}"]
        raise AssertionError(k)

    def stmt(self, depth, env_names):
        lines, ex = self.orig(depth, env_names)
        if depth == 2 and not env_names and self.r.random() < self.rate:
            lines = self.noop() + lines
        return lines, ex

    def finish(self, src):
        """Insert the reads of still-open aliases before the final prints, and the helpers."""
        tail = '    io.println("i0 {i0}")\n'
        i = src.rindex(tail)
        closes = "".join("    " + self.read(n, k) + "\n" for n, k in self.open)
        src = src[:i] + closes + src[i:]
        j = src.index("fn f0(")
        return src[:j] + "\n".join(HELPERS) + "\n" + src[j:]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("-n", type=int, default=50)
    ap.add_argument("--size", type=int, default=30)
    ap.add_argument("--rate", type=float, default=0.6, help="chance of a no-op before each top-level statement")
    ap.add_argument("--dir")
    ap.add_argument("-j", type=int, default=4)
    ap.add_argument("--no-sanitize", action="store_true")
    ap.add_argument("--gen-only", action="store_true")
    a = ap.parse_args()
    d = pathlib.Path(a.dir or tempfile.mkdtemp(prefix="pgemi-"))
    d.mkdir(parents=True, exist_ok=True)
    print("cases in", d, flush=True)
    totals = {}
    for i in range(a.n):
        # same generator stream as pgsmith for the program; a separate one for the mutations
        g = pgsmith.Gen(random.Random(a.seed * 1_000_003 + i), a.size)
        m = Mutator(g, random.Random(a.seed * 7_919 + i), a.rate)
        src, out = g.program()
        src = m.finish(src)
        for k, v in m.counts.items():
            totals[k] = totals.get(k, 0) + v
        (d / f"emi_{a.seed}_{i}.pg").write_text(src)
        (d / f"emi_{a.seed}_{i}.out").write_text(out)
    print("mutations:", ", ".join(f"{k} {v}" for k, v in sorted(totals.items())), flush=True)
    if a.gen_only:
        return 0
    cmd = [sys.executable, str(ROOT / "tools/difftest/difftest.py"), "--dir", str(d), "-j", str(a.j)]
    if a.no_sanitize:
        cmd.append("--no-sanitize")
    return subprocess.run(cmd).returncode


if __name__ == "__main__":
    sys.exit(main())
