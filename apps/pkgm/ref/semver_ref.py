#!/usr/bin/env python3
"""Reference semantics for pkgm's versions and ranges, written apart from the PG code.

    semver_ref.py gen SEED N > cases.txt     # random "range<TAB>version" lines
    semver_ref.py eval cases.txt             # one answer per line: 1, 0, or ERR

The PG side (`pkgm match-file cases.txt`) must print the same answers.
"""
import random
import re
import sys

NUM = re.compile(r"^(0|[1-9][0-9]*)$")
IDENT = re.compile(r"^[0-9A-Za-z-]+$")
I64 = (1 << 63) - 1


class Bad(Exception):
    pass


def num(s):
    if not NUM.match(s):
        raise Bad(s)
    n = int(s)
    if n > I64:
        raise Bad(s)
    return n


def idents(s, numeric_rule):
    out = s.split(".")
    for i in out:
        if not i or not IDENT.match(i):
            raise Bad(s)
        if numeric_rule and i.isdigit() and len(i) > 1 and i[0] == "0":
            raise Bad(s)
    return out


def split_tags(text):
    core, pre = text, []
    if "+" in core:
        i = core.index("+")
        idents(core[i + 1:], False)
        core = core[:i]
    if "-" in core:
        i = core.index("-")
        pre = idents(core[i + 1:], True)
        core = core[:i]
    return core, pre


def parse(text):
    core, pre = split_tags(text)
    parts = core.split(".")
    if len(parts) != 3:
        raise Bad(text)
    return (num(parts[0]), num(parts[1]), num(parts[2]), tuple(pre))


def pre_key(pre):
    # a release sorts after all of its pre-releases
    if not pre:
        return (1,)
    key = []
    for p in pre:
        key.append((0, int(p), "") if p.isdigit() else (1, 0, p))
    return (0, tuple(key))


def cmp(a, b):
    ka, kb = a[:3], b[:3]
    if ka != kb:
        return -1 if ka < kb else 1
    pa, pb = pre_key(a[3]), pre_key(b[3])
    if pa == pb:
        return 0
    if pa[0] != pb[0]:
        return -1 if pa[0] < pb[0] else 1
    # tuples of (kind, number, text): a shorter prefix is smaller, as Python compares
    return -1 if pa[1] < pb[1] else 1


def partial(text):
    core, pre = split_tags(text)
    if core in ("", "*", "x", "X"):
        if pre:
            raise Bad(text)
        return [], []
    parts = core.split(".")
    if len(parts) > 3:
        raise Bad(text)
    nums, wild = [], False
    for p in parts:
        if p in ("x", "X", "*"):
            wild = True
        elif wild:
            raise Bad(text)
        else:
            nums.append(num(p))
    if pre and len(nums) < 3:
        raise Bad(text)
    return nums, pre


def V(a, b, c, pre=()):
    return (a, b, c, tuple(pre))


def lo_of(nums, pre):
    n = nums + [0] * (3 - len(nums))
    return V(n[0], n[1], n[2], pre if len(nums) == 3 else ())


def above(nums):
    # the first version above everything a partial (1 or 2 numbers) covers
    return V(nums[0] + 1, 0, 0) if len(nums) == 1 else V(nums[0], nums[1] + 1, 0)


def comparators(op, nums, pre):
    k = len(nums)
    if op == "^":
        if k == 0:
            return []
        if nums[0] > 0 or k == 1:
            hi = V(nums[0] + 1, 0, 0)
        elif nums[1] > 0 or k == 2:
            hi = V(0, nums[1] + 1, 0)
        else:
            hi = V(0, 0, nums[2] + 1)
        return [(">=", lo_of(nums, pre)), ("<", hi)]
    if op == "~":
        if k == 0:
            return []
        hi = V(nums[0] + 1, 0, 0) if k == 1 else V(nums[0], nums[1] + 1, 0)
        return [(">=", lo_of(nums, pre)), ("<", hi)]
    if k == 0:
        return [("<", V(0, 0, 0))] if op in ("<", ">") else []
    if k == 3:
        return [(op or "=", lo_of(nums, pre))]
    if op == ">":
        return [(">=", above(nums))]
    if op == ">=":
        return [(">=", lo_of(nums, pre))]
    if op == "<":
        return [("<", lo_of(nums, pre))]
    if op == "<=":
        return [("<", above(nums))]
    return [(">=", lo_of(nums, pre)), ("<", above(nums))]


OPS = [">=", "<=", ">", "<", "=", "^", "~"]


def alternative(text):
    toks = [t for t in text.split(" ") if t]
    if len(toks) == 3 and toks[1] == "-":
        lo = partial(toks[0])
        hi = partial(toks[2])
        out = [(">=", lo_of(*lo))]
        if len(hi[0]) == 3:
            out.append(("<=", lo_of(*hi)))
        elif hi[0]:
            out.append(("<", above(hi[0])))
        return out
    out, i = [], 0
    while i < len(toks):
        tok = toks[i]
        if tok in OPS and i + 1 < len(toks):
            tok += toks[i + 1]
            i += 1
        if tok == "-":
            raise Bad(text)
        op = next((o for o in OPS if tok.startswith(o)), "")
        out += comparators(op, *partial(tok[len(op):]))
        i += 1
    return out


def parse_range(text):
    return [alternative(a) for a in text.split("||")]


def holds(op, c, v):
    k = cmp(v, c)
    return {"<": k < 0, "<=": k <= 0, ">": k > 0, ">=": k >= 0, "=": k == 0}[op]


def matches(rng, v):
    for alt in rng:
        if all(holds(op, c, v) for op, c in alt):
            if not v[3] or any(c[3] and c[:3] == v[:3] for _, c in alt):
                return True
    return False


def rand_ver(r, partial_ok):
    def n():
        return str(r.choice([0, 0, 1, 1, 2, 3, 10, r.randint(0, 20)]))
    k = r.choice([3, 3, 3, 2, 1]) if partial_ok else 3
    parts = [n() for _ in range(k)]
    if partial_ok and r.random() < 0.15:
        # a wildcard makes the numbers after it wild too
        w = r.randrange(k)
        parts = parts[:w] + [r.choice(["x", "X", "*"])] * (k - w)
    s = ".".join(parts)
    if r.random() < 0.25 and (not partial_ok or k == 3) and "x" not in s.lower() and "*" not in s:
        s += "-" + ".".join((r.choice(["01", ""]) if r.random() < 0.02 else r.choice(["alpha", "beta", "rc", "0", "1", "2", "11", "a-b"])) for _ in range(r.randint(1, 2)))
    if r.random() < 0.08:
        s += "+" + r.choice(["build", "b.7", "007", "x-y"])
    if r.random() < 0.03:
        s = r.choice(["", "1..2", "v1.2.3", "1.2.3.4", "01.2.3", "99999999999999999999.0.0"])
    return s


def rand_range(r):
    alts = []
    for _ in range(r.choice([1, 1, 1, 2, 3])):
        if r.random() < 0.15:
            alts.append(rand_ver(r, True) + " - " + rand_ver(r, True))
            continue
        cs = []
        for _ in range(r.choice([1, 1, 2, 3])):
            op = r.choice(["", "^", "~", ">", ">=", "<", "<=", "=", "", "^"])
            sp = " " if op and r.random() < 0.1 else ""
            cs.append(op + sp + rand_ver(r, True))
        alts.append(" ".join(cs))
    if r.random() < 0.03:
        return r.choice(["*", "", "1.2.3 -", "- 1.2.3", ">=", "^1.x.3", "|| 1.2.3"])
    return " || ".join(alts)


def main():
    if sys.argv[1] == "gen":
        r = random.Random(int(sys.argv[2]))
        for _ in range(int(sys.argv[3])):
            print(rand_range(r) + "\t" + rand_ver(r, False))
    else:
        for line in open(sys.argv[2], encoding="utf-8"):
            rng, ver = line.rstrip("\n").split("\t")
            try:
                print("1" if matches(parse_range(rng), parse(ver)) else "0")
            except Bad:
                print("ERR")


main()
