#!/usr/bin/env python3
"""Loads a CSV written by gen_data.py into SQLite (with colq's typing: Int, Float,
Bool as 0/1, Str, unquoted empty = NULL) and checks a set of colq queries against it.

    stress_check.py COLQ CSV COLQ_FILE"""
import csv
import math
import sqlite3
import subprocess
import sys

QUERIES = [
    "SELECT count(*), count(qty), sum(qty), min(price), max(price), count(DISTINCT city) FROM t",
    "SELECT category, count(*), sum(qty), avg(price), min(score), max(note) FROM t GROUP BY category ORDER BY category",
    "SELECT city, flag, count(*), total(score) FROM t WHERE price > 250 AND qty IS NOT NULL GROUP BY city, flag ORDER BY 1, 2",
    "SELECT id, price, qty FROM t WHERE ts BETWEEN 1700010000 AND 1700010300 ORDER BY id",
    "SELECT user_id, count(*) AS c FROM t GROUP BY user_id HAVING count(*) >= 3 ORDER BY c DESC, user_id LIMIT 20",
    "SELECT id, note FROM t WHERE note LIKE '%quoted%' OR note LIKE 'multi%' ORDER BY id LIMIT 50",
    "SELECT a.category, count(*) FROM t a JOIN t b ON a.id = b.id WHERE a.qty < 3 GROUP BY a.category ORDER BY 1",
    "SELECT id, score FROM t ORDER BY score DESC, id LIMIT 25 OFFSET 5",
]

def main():
    colq, csv_path, colq_path = sys.argv[1:4]
    db = sqlite3.connect(":memory:")
    with open(csv_path, newline="") as f:
        # csv cannot tell "" from an empty field; gen_data.py quotes no empty strings
        r = csv.reader(f)
        header = next(r)
        db.execute("CREATE TABLE t (%s)" % ", ".join(header))
        types = ["int", "int", "str", "str", "float", "int", "float", "bool", "str", "int"]
        def conv(v, ty):
            if v == "":
                return None
            if ty == "int":
                return int(v)
            if ty == "float":
                return float(v)
            if ty == "bool":
                return 1 if v == "true" else 0
            return v
        rows = ([conv(v, ty) for v, ty in zip(row, types)] for row in r)
        db.executemany("INSERT INTO t VALUES (%s)" % ",".join("?" * len(header)), rows)
    for q in QUERIES:
        expect = db.execute(q).fetchall()
        p = subprocess.run([colq, "query", colq_path, q, "--no-header", "--null", "\\N", "--mem-budget", "1M"], capture_output=True, text=True)
        if p.returncode != 0:
            print("colq failed: %s\n%s" % (q, p.stderr))
            sys.exit(1)
        got = list(csv.reader(p.stdout.splitlines(True)))
        if len(got) != len(expect):
            print("row count differs for %s: colq %d, sqlite %d" % (q, len(got), len(expect)))
            sys.exit(1)
        for g, e in zip(got, expect):
            for a, b in zip(g, e):
                if b is None:
                    ok = a == "\\N"
                elif isinstance(b, (int, float)) and not isinstance(b, bool):
                    av = 1.0 if a == "true" else 0.0 if a == "false" else float(a)
                    ok = math.isclose(av, b, rel_tol=1e-9, abs_tol=1e-9)
                else:
                    ok = a == b
                if not ok:
                    print("value differs for %s:\n  colq %r\n  sqlite %r" % (q, g, e))
                    sys.exit(1)
        print("  %5d rows  %s" % (len(got), q[:90]))
    print("stress: %d queries agree with SQLite" % len(QUERIES))

main()
