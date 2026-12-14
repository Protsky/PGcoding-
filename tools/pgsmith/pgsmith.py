#!/usr/bin/env python3
"""pgsmith: random PG programs with a known expected output.

Each program is generated as a small AST that is both printed as PG and run by
a reference interpreter written here, so the expected output is known without
trusting the compiler. The programs hammer what the optimiser rewrites most:
value semantics of arrays, nested arrays, struct fields and strings under
aliasing (`b = a` then mutate), by-value and `inout` calls, last-use moves,
in-place appends, slice patterns (`while let [..rest, top] = xs`),
copy-on-write inside loops, closures, and the ordered `Map`.

All programs terminate and never panic: integers are kept small with `% 1000`,
indices are taken modulo the length behind a length check, and arrays and
strings are cut back when they grow.

    python3 tools/pgsmith/pgsmith.py --seed 1 --out DIR -n 200
    python3 tools/pgsmith/run.py -n 200          # generate, build, compare

Each DIR/case_N.pg gets a DIR/case_N.out with the expected output.
"""
import argparse, copy, pathlib, random

MOD = 1000
CAP = 24  # arrays longer than this are cut back to 8 elements
SCAP = 40  # strings longer than this are cut back to 8 bytes


def cmod(a, m):
    """C's % (sign of the dividend)."""
    q = abs(a) // abs(m)
    if (a < 0) != (m < 0):
        q = -q
    return a - m * q


def show(v):
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, int):
        return str(v)
    if isinstance(v, str):
        return v
    if isinstance(v, list):
        return "[" + ", ".join(show(x) for x in v) + "]"
    raise TypeError(v)


class Gen:
    def __init__(self, rng, size):
        self.r = rng
        self.size = size
        self.ints = ["i0", "i1", "i2"]
        self.arrs = ["a0", "a1", "a2"]
        self.nests = ["n0"]
        self.strs = ["s0", "s1"]
        self.out = []  # lines of PG

    # ---- expressions: (pg_text, python_eval(env) -> value) ----
    def lit(self):
        v = self.r.randint(-5, 20)
        return (str(v) if v >= 0 else f"({v})"), (lambda env, v=v: v)

    def int_atom(self, env_names):
        c = self.r.random()
        if c < 0.35:
            return self.lit()
        if c < 0.7:
            n = self.r.choice(self.ints + env_names)
            return n, (lambda env, n=n: env[n])
        if c < 0.85:
            a = self.r.choice(self.arrs)
            return f"{a}.len()", (lambda env, a=a: len(env[a]))
        if c < 0.92:
            return "p0.a", (lambda env: env["p0"]["a"])
        k = self.r.randint(0, 9)
        return f"m0.get_or({k}, 0)", (lambda env, k=k: env["m0"].get(k, 0))

    def int_expr(self, env_names=(), depth=2):
        env_names = list(env_names)
        if depth == 0 or self.r.random() < 0.4:
            return self.int_atom(env_names)
        l, lf = self.int_expr(env_names, depth - 1)
        rr, rf = self.int_expr(env_names, depth - 1)
        op = self.r.choice("+-*")
        f = {"+": lambda a, b: a + b, "-": lambda a, b: a - b, "*": lambda a, b: a * b}[op]
        return f"({l} {op} {rr})", (lambda env: f(lf(env), rf(env)))

    def small(self, env_names=()):
        """An int expression reduced modulo MOD (safe to store)."""
        t, f = self.int_expr(env_names)
        return f"({t}) % {MOD}", (lambda env: cmod(f(env), MOD))

    # ---- statements: each returns (pg_lines, python_exec(env, out)) ----
    def guard_arr(self, a):
        return (f"if {a}.len() > {CAP} {{ {a} = {a}.slice(0, 8) }}",
                lambda env, o: env.__setitem__(a, env[a][:8]) if len(env[a]) > CAP else None)

    def stmt(self, depth, env_names):
        r = self.r
        kinds = ["int", "push", "set", "pop", "alias", "concat", "byval", "inout", "map", "filter",
                 "fold", "sort", "rev", "nest_push", "nest_elem", "nest_get", "nest_set",
                 "field", "field_push", "field_inout", "update", "str", "str_alias", "map_set",
                 "map_rm", "print", "slicepop", "iflet", "chain", "iterfold", "itercount",
                 "rangeiter", "enum", "takeskip", "chainzip", "copystore", "fieldcopy"]
        if depth > 0:
            kinds += ["for", "if", "for", "if"]
        k = r.choice(kinds)
        a = r.choice(self.arrs)
        b = r.choice(self.arrs)
        x = r.choice(self.ints)
        if k == "int":
            t, f = self.small(env_names)
            return [f"{x} = {t}"], lambda env, o: env.__setitem__(x, f(env))
        if k == "push":
            t, f = self.small(env_names)
            g, gf = self.guard_arr(a)
            def ex(env, o):
                env[a].append(f(env)); gf(env, o)
            return [f"{a}.push({t})", g], ex
        if k == "set":
            it, itf = self.int_expr(env_names)
            t, f = self.small(env_names)
            def ex(env, o):
                if len(env[a]) > 0:
                    i = cmod(abs(itf(env)), len(env[a]))
                    env[a][i] = f(env)
            return [f"if {a}.len() > 0 {{ {a}[({it}).abs() % {a}.len()] = {t} }}"], ex
        if k == "pop":
            def ex(env, o):
                if env[a]:
                    env[x] = env[a].pop()
            return [f"if let Some(v) = {a}.pop() {{ {x} = v }}"], ex
        if k == "alias":
            return [f"{a} = {b}"], lambda env, o: env.__setitem__(a, list(env[b]))
        if k == "concat":
            g, gf = self.guard_arr(a)
            def ex(env, o):
                env[a] = env[a] + env[b]; gf(env, o)
            return [f"{a} = {a} + {b}", g], ex
        if k == "byval":
            t, f = self.small(env_names)
            g, gf = self.guard_arr(a)
            def ex(env, o):
                env[a] = f_model(env[b], f(env)); gf(env, o)
            return [f"{a} = f0({b}, {t})", g], ex
        if k == "inout":
            t, f = self.small(env_names)
            g, gf = self.guard_arr(a)
            def ex(env, o):
                g_model(env[a], f(env)); gf(env, o)
            return [f"g0(&{a}, {t})", g], ex
        if k == "map":
            c = r.randint(1, 7); d = r.choice(self.ints)
            def ex(env, o):
                dv = env[d]
                env[a] = [cmod(v * c + dv, MOD) for v in env[b]]
            return [f"{a} = {b}.map(fn(v) {{ (v * {c} + {d}) % {MOD} }})"], ex
        if k == "filter":
            c = r.randint(2, 4)
            return ([f"{a} = {b}.filter(fn(v) {{ v % {c} != 0 }})"],
                    lambda env, o: env.__setitem__(a, [v for v in env[b] if cmod(v, c) != 0]))
        if k == "fold":
            def ex(env, o):
                acc = env[x]
                for v in env[a]:
                    acc = cmod(acc * 3 + v, MOD)
                env[x] = acc
            return [f"{x} = {a}.fold({x}, fn(acc, v) {{ (acc * 3 + v) % {MOD} }})"], ex
        if k == "sort":
            return [f"{a}.sort()"], lambda env, o: env[a].sort()
        if k == "rev":
            return [f"{a}.reverse()"], lambda env, o: env[a].reverse()
        if k == "nest_push":
            def ex(env, o):
                env["n0"].append(list(env[a]))
                if len(env["n0"]) > 8:
                    env["n0"] = env["n0"][:3]
            return [f"n0.push({a})", "if n0.len() > 8 { n0 = n0.slice(0, 3) }"], ex
        if k == "nest_elem":
            it, itf = self.int_expr(env_names)
            t, f = self.small(env_names)
            def ex(env, o):
                n = env["n0"]
                if len(n) > 0:
                    i = cmod(abs(itf(env)), len(n))
                    n[i].append(f(env))
                    if len(n[i]) > CAP:
                        n[i] = n[i][:8]
            return [f"if n0.len() > 0 {{",
                    f"    let i = ({it}).abs() % n0.len()",
                    f"    n0[i].push({t})",
                    f"    if n0[i].len() > {CAP} {{ n0[i] = n0[i].slice(0, 8) }}",
                    "}"], ex
        if k == "nest_get":
            it, itf = self.int_expr(env_names)
            def ex(env, o):
                n = env["n0"]
                if len(n) > 0:
                    env[a] = list(n[cmod(abs(itf(env)), len(n))])
            return [f"if n0.len() > 0 {{ {a} = n0[({it}).abs() % n0.len()] }}"], ex
        if k == "nest_set":
            it, itf = self.int_expr(env_names)
            def ex(env, o):
                n = env["n0"]
                if len(n) > 0:
                    n[cmod(abs(itf(env)), len(n))] = list(env[a])
            return [f"if n0.len() > 0 {{ n0[({it}).abs() % n0.len()] = {a} }}"], ex
        if k == "copystore":
            # copy out of a place, change the copy, maybe read the place, store back: the
            # read in between must see the old value (a "move out of the place" must not fire)
            it, itf = self.int_expr(env_names)
            t, f = self.small(env_names)
            read = r.random() < 0.5
            def ex(env, o):
                n = env["n0"]
                if len(n) > 0:
                    i = cmod(abs(itf(env)), len(n))
                    c = list(n[i])
                    c.append(f(env))
                    if read:
                        env[a] = list(n[i])
                    if len(c) > CAP:
                        c = c[:8]
                    n[i] = c
            return [f"if n0.len() > 0 {{",
                    f"    let i = ({it}).abs() % n0.len()",
                    "    var cs = n0[i]",
                    f"    cs.push({t})"] + ([f"    {a} = n0[i]"] if read else []) + [
                    f"    if cs.len() > {CAP} {{ cs = cs.slice(0, 8) }}",
                    "    n0[i] = cs",
                    "}"], ex
        if k == "fieldcopy":
            t, f = self.small(env_names)
            read = r.random() < 0.5
            def ex(env, o):
                c = list(env["p0"]["xs"])
                c.append(f(env))
                if read:
                    env[a] = list(env["p0"]["xs"])
                if len(c) > CAP:
                    c = c[:8]
                env["p0"]["xs"] = c
            return ["if true {",
                    "    var fc = p0.xs",
                    f"    fc.push({t})"] + ([f"    {a} = p0.xs"] if read else []) + [
                    f"    if fc.len() > {CAP} {{ fc = fc.slice(0, 8) }}",
                    "    p0.xs = fc",
                    "}"], ex
        if k == "field":
            t, f = self.small(env_names)
            return [f"p0.a = {t}"], lambda env, o: env["p0"].__setitem__("a", f(env))
        if k == "field_push":
            t, f = self.small(env_names)
            def ex(env, o):
                env["p0"]["xs"].append(f(env))
                if len(env["p0"]["xs"]) > CAP:
                    env["p0"]["xs"] = env["p0"]["xs"][:8]
            return [f"p0.xs.push({t})", f"if p0.xs.len() > {CAP} {{ p0.xs = p0.xs.slice(0, 8) }}"], ex
        if k == "field_inout":
            t, f = self.small(env_names)
            def ex(env, o):
                g_model(env["p0"]["xs"], f(env))
                if len(env["p0"]["xs"]) > CAP:
                    env["p0"]["xs"] = env["p0"]["xs"][:8]
            return [f"g0(&p0.xs, {t})", f"if p0.xs.len() > {CAP} {{ p0.xs = p0.xs.slice(0, 8) }}"], ex
        if k == "update":
            if r.random() < 0.5:
                t, f = self.small(env_names)
                return [f"p0 = S {{ a: {t}, ..p0 }}"], lambda env, o: env["p0"].__setitem__("a", f(env))
            def ex(env, o):
                env["p0"]["xs"] = list(env[a])
            return [f"p0 = S {{ xs: {a}, ..p0 }}"], ex
        if k == "str":
            s = r.choice(self.strs)
            t, f = self.small(env_names)
            lit = r.choice(["x", "yz", "", "-"])
            def ex(env, o):
                env[s] = env[s] + lit + str(f(env))
                if len(env[s]) > SCAP:
                    env[s] = env[s][:8]
            return [f'{s} = {s} + "{lit}" + ({t}).to_str()',
                    f"if {s}.len() > {SCAP} {{ {s} = {s}.slice(0, 8) }}"], ex
        if k == "str_alias":
            s, s2 = r.sample(self.strs, 2)
            return [f"{s} = {s2}"], lambda env, o: env.__setitem__(s, env[s2])
        if k == "map_set":
            kk, kf = self.int_expr(env_names, 1)
            t, f = self.small(env_names)
            def ex(env, o):
                env["m0"][cmod(abs(kf(env)), 10)] = f(env)
            return [f"m0.set(({kk}).abs() % 10, {t})"], ex
        if k == "map_rm":
            kk = r.randint(0, 9)
            def ex(env, o):
                if kk in env["m0"]:
                    env[x] = env["m0"].pop(kk)
            return [f"if let Some(v) = m0.remove({kk}) {{ {x} = v }}"], ex
        if k == "print":
            return self.print_stmt()
        if k == "slicepop":
            lim = r.randint(1, 5)
            def ex(env, o):
                cnt = 0
                while env[a] and cnt < lim:
                    top = env[a].pop()
                    env[x] = cmod(env[x] * 7 + top, MOD)
                    cnt += 1
            return [f"var c{depth} = 0",
                    f"while let [..rest, top] = {a} {{",
                    f"    if c{depth} >= {lim} {{ break }}",
                    f"    {a} = rest",
                    f"    {x} = ({x} * 7 + top) % {MOD}",
                    f"    c{depth} += 1",
                    "}"], ex
        if k == "iflet":
            y = r.choice(self.ints)
            def ex(env, o):
                if env[a]:
                    rest, top = env[a][:-1], env[a][-1]
                    env[y] = cmod(top + len(rest), MOD)
                    env[b] = list(rest)
            return [f"if let [..rest, top] = {a} {{",
                    f"    {y} = (top + rest.len()) % {MOD}",
                    f"    {b} = rest",
                    "}"], ex
        if k == "chain":
            c = r.randint(1, 7); d = r.choice(self.ints); q = r.randint(2, 4)
            def ex(env, o):
                dv = env[d]
                env[a] = [w for w in (cmod(v * c + dv, MOD) for v in env[b]) if cmod(w, q) != 0]
            return [f"{a} = {b}.map(fn(v) {{ (v * {c} + {d}) % {MOD} }}).filter(fn(v) {{ v % {q} != 0 }})"], ex
        if k == "iterfold":
            c = r.randint(1, 5); q = r.randint(2, 4)
            def ex(env, o):
                acc = env[x]
                for v in env[a]:
                    w = cmod(v * c, MOD)
                    if cmod(w, q) == 0:
                        acc = cmod(acc * 3 + w, MOD)
                env[x] = acc
            return [f"{x} = {a}.iter().map(fn(v) {{ (v * {c}) % {MOD} }}).filter(fn(v) {{ v % {q} == 0 }})"
                    f".fold({x}, fn(acc, v) {{ (acc * 3 + v) % {MOD} }})"], ex
        if k == "itercount":
            q = r.randint(2, 4)
            return ([f"{x} = {a}.iter().filter(fn(v) {{ v % {q} == 1 }}).count()"],
                    lambda env, o: env.__setitem__(x, sum(1 for v in env[a] if cmod(v, q) == 1)))
        if k == "rangeiter":
            n = r.randint(0, 12); c = r.randint(1, 9); y = r.choice(self.ints)
            def ex(env, o):
                yv = env[y]
                env[a] = [cmod(i * c + yv, MOD) for i in range(n) if i % 2 == 0]
            return [f"{a} = range_iter(0, {n}).filter(fn(i) {{ i % 2 == 0 }}).map(fn(i) {{ (i * {c} + {y}) % {MOD} }}).to_array()"], ex
        if k == "enum":
            def ex(env, o):
                acc = env[x]
                for i, v in enumerate(env[a]):
                    acc = cmod(acc + i * v, MOD)
                env[x] = acc
            return [f"for (i, v) in {a}.enumerate() {{ {x} = ({x} + i * v) % {MOD} }}"], ex
        if k == "takeskip":
            sk, tk = r.randint(0, 3), r.randint(0, 4)
            return ([f"{a} = {b}.iter().skip({sk}).take({tk}).to_array()"],
                    lambda env, o: env.__setitem__(a, list(env[b][sk:sk + tk])))
        if k == "chainzip":
            def ex(env, o):
                env[a] = [cmod(u * 2 + v, MOD) for u, v in zip(env[b] + env[a], env[a])]
            return [f"{a} = {b}.iter().chain({a}.iter()).zip({a}.iter()).map(fn(p) {{",
                    "    let (u, v) = p",
                    f"    (u * 2 + v) % {MOD}",
                    "}).to_array()"], ex
        if k == "for":
            n = r.randint(0, 4)
            var = f"k{depth}"
            body = [self.stmt(depth - 1, env_names + [var]) for _ in range(r.randint(1, 3))]
            lines = [f"for {var} in 0..{n} {{"]
            for bl, _ in body:
                lines += ["    " + l for l in bl]
            lines.append("}")
            def ex(env, o):
                for i in range(n):
                    env[var] = i
                    for _, bf in body:
                        bf(env, o)
                env.pop(var, None)
            return lines, ex
        if k == "if":
            t, f = self.int_expr(env_names)
            c = r.randint(2, 3)
            th = [self.stmt(depth - 1, env_names) for _ in range(r.randint(1, 2))]
            el = [self.stmt(depth - 1, env_names) for _ in range(r.randint(0, 2))]
            lines = [f"if ({t}) % {c} == 0 {{"]
            for bl, _ in th:
                lines += ["    " + l for l in bl]
            if el:
                lines.append("} else {")
                for bl, _ in el:
                    lines += ["    " + l for l in bl]
            lines.append("}")
            def ex(env, o):
                for _, bf in (th if cmod(f(env), c) == 0 else el):
                    bf(env, o)
            return lines, ex
        raise AssertionError(k)

    def print_stmt(self):
        r = self.r
        c = r.random()
        if c < 0.3:
            v = r.choice(self.ints + self.arrs)
        elif c < 0.45:
            v = r.choice(self.strs)
        elif c < 0.6:
            v = "n0"
        elif c < 0.8:
            return (["io.println(\"p {p0.a} {p0.xs}\")"],
                    lambda env, o: o.append(f"p {env['p0']['a']} {show(env['p0']['xs'])}"))
        else:
            return (["io.println(\"m {m0.keys()} {m0.values()} {m0.len()}\")"],
                    lambda env, o: o.append("m " + show(sorted(env["m0"])) + " " +
                                            show([env["m0"][k] for k in sorted(env["m0"])]) +
                                            f" {len(env['m0'])}"))
        return [f'io.println("{v} {{{v}}}")'], lambda env, o, v=v: o.append(f"{v} {show(env[v])}")

    def program(self):
        r = self.r
        env = {"i0": r.randint(0, 9), "i1": r.randint(0, 9), "i2": r.randint(0, 9),
               "a0": [r.randint(0, 9) for _ in range(r.randint(0, 4))],
               "a1": [r.randint(0, 9) for _ in range(r.randint(0, 4))],
               "a2": [], "n0": [[1], []], "s0": "ab", "s1": "",
               "p0": {"a": 1, "xs": [2]}, "m0": {}}
        head = ["// generated by tools/pgsmith/pgsmith.py", "",
                "struct S { a: Int, xs: [Int] }", "",
                "fn f0(xs: [Int], k: Int) -> [Int] {",
                "    var ys = xs",
                "    ys.push(k)",
                "    if ys.len() > 1 { ys[0] = (ys[0] + k) % 1000 }",
                "    ys",
                "}", "",
                "fn g0(inout xs: [Int], k: Int) {",
                "    if xs.len() > 0 { xs[xs.len() - 1] = (xs[xs.len() - 1] * 2 + k) % 1000 }",
                "    xs.push(k)",
                "}", "",
                "fn main(io: Io) {"]
        decl = [f"    var i0 = {env['i0']}", f"    var i1 = {env['i1']}", f"    var i2 = {env['i2']}",
                f"    var a0: [Int] = {show(env['a0'])}", f"    var a1: [Int] = {show(env['a1'])}",
                "    var a2: [Int] = []", "    var n0: [[Int]] = [[1], []]",
                '    var s0 = "ab"', '    var s1 = ""', "    var p0 = S { a: 1, xs: [2] }",
                "    var m0: Map[Int, Int] = Map.new()"]
        stmts = [self.stmt(2, []) for _ in range(self.size)]
        body = []
        for bl, _ in stmts:
            body += ["    " + l for l in bl]
        tail = []
        finals = self.ints + self.arrs + self.strs + ["n0"]
        for v in finals:
            tail.append(f'    io.println("{v} {{{v}}}")')
        tail.append('    io.println("p {p0.a} {p0.xs}")')
        tail.append('    io.println("m {m0.keys()} {m0.values()} {m0.len()}")')
        tail.append("}")
        out = []
        for _, f in stmts:
            f(env, out)
        for v in finals:
            out.append(f"{v} {show(env[v])}")
        out.append(f"p {env['p0']['a']} {show(env['p0']['xs'])}")
        ks = sorted(env["m0"])
        out.append("m " + show(ks) + " " + show([env["m0"][k] for k in ks]) + f" {len(ks)}")
        # the bindings declared but never touched would be warnings at most; keep them used
        src = "\n".join(head + decl + body + tail) + "\n"
        return src, "\n".join(out) + "\n"


def f_model(xs, k):
    ys = list(xs)
    ys.append(k)
    if len(ys) > 1:
        ys[0] = cmod(ys[0] + k, MOD)
    return ys


def g_model(xs, k):
    if xs:
        xs[-1] = cmod(xs[-1] * 2 + k, MOD)
    xs.append(k)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("-n", type=int, default=50)
    ap.add_argument("--size", type=int, default=30, help="top-level statements per program")
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    d = pathlib.Path(a.out)
    d.mkdir(parents=True, exist_ok=True)
    for i in range(a.n):
        g = Gen(random.Random(a.seed * 1_000_003 + i), a.size)
        src, out = g.program()
        (d / f"case_{a.seed}_{i}.pg").write_text(src)
        (d / f"case_{a.seed}_{i}.out").write_text(out)


if __name__ == "__main__":
    main()
