#!/usr/bin/env python3
"""The same import in Python (csv + sqlite3 modules), for the speed comparison."""
import csv, sqlite3, sys

def cents(s):
    s = s.strip().replace(",", "")
    neg = s.startswith("-")
    s = s.lstrip("+-")
    w, _, f = s.partition(".")
    v = int(w or 0) * 100 + (int(f.ljust(2, "0")) if f else 0)
    return -v if neg else v

db = sqlite3.connect(sys.argv[1])
db.execute("create table if not exists txns (id integer primary key, date text not null, memo text not null)")
db.execute("create table if not exists postings (txn integer not null references txns(id), account text not null, amount integer not null)")
db.execute("create index if not exists postings_account on postings(account)")
n = 0
with db:
    for row in csv.reader(l for l in open(sys.argv[2]) if l.strip() and not l.startswith("#")):
        date, memo, specs = row
        ps, open_i = [], None
        for s in specs.split(";"):
            if "=" in s:
                a, v = s.split("=")
                ps.append([a, cents(v)])
            else:
                open_i = len(ps); ps.append([s, 0])
        if open_i is not None:
            ps[open_i][1] = -sum(v for _, v in ps)
        tid = db.execute("insert into txns (date, memo) values (?, ?)", (date, memo)).lastrowid
        for a, v in ps:
            db.execute("insert into postings (txn, account, amount) values (?, ?, ?)", (tid, a, v))
        n += 1
print(f"imported {n} transactions")
