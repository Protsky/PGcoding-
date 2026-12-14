#!/usr/bin/env python3
"""Writes a random but reproducible CSV journal and, next to it, the balances and a
monthly expense report computed in Python straight from the CSV (no SQLite), in the
format `ledger balance` / `ledger report` print.

    python3 tests/gen.py N OUT_PREFIX
"""
import random, sys

n, out = int(sys.argv[1]), sys.argv[2]
r = random.Random(7)
expenses = ["expenses:food", "expenses:rent", "expenses:travel:train", "expenses:travel:hotel", "expenses:fun"]
income = ["income:salary", "income:interest"]
memos = ["Groceries", 'Dinner, with "friends"', "Rent December", "Train to Milan, return", "Hotel", "Cinema", "Salary"]

def fmt(c):
    s = "-" if c < 0 else ""
    c = abs(c)
    return f"{s}{c // 100}.{c % 100:02d}"

def csvq(s):
    return '"' + s.replace('"', '""') + '"' if ("," in s or '"' in s) else s

bal, rep = {}, {}
lines = ["# date,memo,postings"]
for i in range(n):
    y, m, d = 2026, r.randint(1, 12), r.randint(1, 28)
    date = f"{y}-{m:02d}-{d:02d}"
    if r.random() < 0.15:
        amt = r.randint(150000, 500000)
        posts = [(r.choice(income), -amt), ("assets:bank", amt)]
    else:
        k = r.randint(1, 3)
        posts = [(r.choice(expenses), r.randint(1, 30000)) for _ in range(k)]
        posts.append(("assets:bank" if r.random() < 0.7 else "liabilities:card", -sum(a for _, a in posts)))
    specs = []
    for j, (a, v) in enumerate(posts):
        if j == len(posts) - 1 and r.random() < 0.5:
            specs.append(a)                       # the open posting balances the rest
        elif v >= 100000 and r.random() < 0.5:
            whole, cents = divmod(v, 100)
            specs.append(f"{a}={whole:,}.{cents:02d}")
        else:
            specs.append(f"{a}={fmt(v)}")
        bal[a] = bal.get(a, 0) + v
        if a.startswith("expenses") and date[:7] == "2026-03":
            rep[a] = rep.get(a, 0) + v
    lines.append(",".join([date, csvq(r.choice(memos)), csvq(";".join(specs))]))
open(out + ".csv", "w").write("\n".join(lines) + "\n")

def table(rows):
    w = max(len(a) for a in rows) if rows else 0
    s = "".join(f"{a.ljust(w)}  {fmt(v).rjust(14)}\n" for a, v in sorted(rows.items()))
    s += "-" * (w + 16) + "\n" + f"{'total'.ljust(w)}  {fmt(sum(rows.values())).rjust(14)}\n"
    return s
open(out + ".balance", "w").write(table(bal))
open(out + ".report", "w").write(table(rep))
