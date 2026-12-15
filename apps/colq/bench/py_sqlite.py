#!/usr/bin/env python3
"""The sqlite3 baseline of the benchmark.

    py_sqlite.py load DATA.csv USERS.csv DB     load both CSV files into a new database
    py_sqlite.py query DB SQL                   run a query, print CSV rows

The columns get the types colq infers (empty fields are NULL), so the queries see the
same values. No indexes: like colq, every query scans the table."""
import csv
import sqlite3
import sys

T = [("id", "INTEGER", int), ("user_id", "INTEGER", int), ("category", "TEXT", str),
     ("city", "TEXT", str), ("price", "REAL", float), ("qty", "INTEGER", int),
     ("score", "REAL", float), ("flag", "INTEGER", lambda s: 1 if s == "true" else 0),
     ("note", "TEXT", str), ("ts", "INTEGER", int)]
U = [("user_id", "INTEGER", int), ("region", "TEXT", str), ("tier", "INTEGER", int)]


def load(db, name, path, cols):
    db.execute("CREATE TABLE %s (%s)" % (name, ", ".join("%s %s" % (c, t) for c, t, _ in cols)))
    conv = [f for _, _, f in cols]

    def rows():
        with open(path, newline="") as f:
            r = csv.reader(f)
            next(r)
            for rec in r:
                if rec:
                    yield [None if v == "" else conv[i](v) for i, v in enumerate(rec)]
    db.executemany("INSERT INTO %s VALUES (%s)" % (name, ",".join("?" * len(cols))), rows())


def main():
    if sys.argv[1] == "load":
        db = sqlite3.connect(sys.argv[4])
        load(db, "t", sys.argv[2], T)
        load(db, "users", sys.argv[3], U)
        db.commit()
        db.close()
        return
    db = sqlite3.connect(sys.argv[2])
    w = csv.writer(sys.stdout, lineterminator="\n")
    for row in db.execute(sys.argv[3]):
        w.writerow(["" if v is None else v for v in row])


main()
