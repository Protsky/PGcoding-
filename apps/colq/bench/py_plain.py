#!/usr/bin/env python3
"""The plain-Python baseline of the benchmark: each operation reads the CSV with the
csv module (there is no other storage) and then works on Python lists and dicts.

    py_plain.py parse DATA.csv              read and type every field (the parse cost alone)
    py_plain.py filter DATA.csv             id, price WHERE price > 450 AND qty < 10
    py_plain.py groupby DATA.csv            user_id, count(*), sum(qty), avg(price) GROUP BY user_id
    py_plain.py join DATA.csv USERS.csv     region, count(*), sum(qty) of t JOIN users GROUP BY region
    py_plain.py sort DATA.csv               id, score, category ORDER BY category, score DESC

Only the columns an operation needs are converted."""
import csv
import math
import sys


def rows(path):
    with open(path, newline="") as f:
        r = csv.reader(f)
        next(r)
        for rec in r:
            if rec:
                yield rec


def num(s, f):
    return None if s == "" else f(s)


def main():
    op, path = sys.argv[1], sys.argv[2]
    out = sys.stdout
    if op == "parse":
        n = 0
        for r in rows(path):
            (int(r[0]), int(r[1]), r[2], r[3], float(r[4]), num(r[5], int), float(r[6]), r[7] == "true", r[8], int(r[9]))
            n += 1
        print(n)
    elif op == "filter":
        for r in rows(path):
            q = num(r[5], int)
            p = float(r[4])
            if p > 450 and q is not None and q < 10:
                out.write("%s,%r\n" % (r[0], p))
    elif op == "groupby":
        g = {}
        for r in rows(path):
            u = int(r[1])
            a = g.get(u)
            if a is None:
                a = g[u] = [0, 0, []]
            a[0] += 1
            q = num(r[5], int)
            if q is not None:
                a[1] += q
            a[2].append(float(r[4]))
        for u, a in g.items():
            out.write("%d,%d,%d,%r\n" % (u, a[0], a[1], math.fsum(a[2]) / len(a[2])))
    elif op == "join":
        region = {}
        for r in rows(sys.argv[3]):
            region[int(r[0])] = r[1]
        g = {}
        for r in rows(path):
            reg = region.get(int(r[1]))
            if reg is None:
                continue
            a = g.setdefault(reg, [0, 0])
            a[0] += 1
            q = num(r[5], int)
            if q is not None:
                a[1] += q
        for k in sorted(g):
            out.write("%s,%d,%d\n" % (k, g[k][0], g[k][1]))
    elif op == "sort":
        data = [(r[2], -float(r[6]), int(r[0])) for r in rows(path)]
        data.sort(key=lambda x: (x[0], x[1]))
        for c, s, i in data:
            out.write("%d,%r,%s\n" % (i, -s, c))
    else:
        sys.exit("unknown operation " + op)


main()
