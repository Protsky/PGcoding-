#!/usr/bin/env python3
"""Differential test of colq against SQLite.

    diff.py COLQ_BINARY WORKDIR [ROUNDS] [QUERIES_PER_ROUND] [SEED]

Each round generates two random tables (ints, floats, strings with commas, quotes,
line breaks and non-ASCII text, booleans, NULLs), writes them as CSV, ingests them
with colq (small blocks, so block skipping and multi-block scans are exercised) and
loads the same values into an in-memory SQLite database. Then it generates random
queries in the SQL subset both understand (projections, arithmetic, string functions,
CASE, WHERE with AND/OR/NOT/BETWEEN/IN/LIKE/IS NULL, GROUP BY with aggregates, HAVING,
DISTINCT, ORDER BY with directions and NULLS FIRST/LAST, LIMIT/OFFSET, an equi-join),
runs each in both, and compares the results: as sequences when the query orders by
every output column, as multisets otherwise. Numbers compare with a relative
tolerance of 1e-9 (float sums may be added in another order). stddev/variance, which
SQLite lacks, are compared with Python's statistics module.

Exit status 1 on the first mismatch, printing the query and both results."""
import csv
import io
import math
import os
import random
import sqlite3
import statistics
import subprocess
import sys

NULL = "\\N"

def gen_table(rng, name, n, key_range):
    cols = [("id", "int"), ("k", "int"), ("g", "str"), ("x", "float"), ("y", "int"),
            ("s", "str"), ("b", "bool"), ("z", "float")]
    groups = ["red", "green", "blue", "Grün", "a,b", 'q"t', "", "x y"]
    texts = ["apple", "Banana", "cherry pie", "dátum", "e\nf", "  pad  ", "100", "a%b_c", "ünï", "zz", "Apple"]
    rows = []
    for i in range(n):
        def maybe(v, p=0.1):
            return None if rng.random() < p else v
        x = rng.choice([rng.uniform(-1000, 1000), rng.randint(-50, 50) + 0.5, 0.0, 1e-3, 12345.678])
        rows.append([
            i + 1,
            maybe(rng.randint(0, key_range)),
            maybe(rng.choice(groups), 0.05),
            maybe(round(x, 4)),
            maybe(rng.randint(-1000, 1000)),
            maybe(rng.choice(texts) + ("" if rng.random() < 0.5 else str(rng.randint(0, 9))), 0.15),
            maybe(rng.random() < 0.5),
            maybe(rng.gauss(0, 1e6) if rng.random() < 0.5 else rng.uniform(-1, 1)),
        ])
    # the first row fixes every column's type: no NULLs, a fraction in the floats, a
    # string that is not a number
    rows[0] = [1, 5, "red", 0.25, 7, "apple", True, -0.75]
    return cols, rows

def csv_field(v):
    if v is None:
        return ""
    if isinstance(v, bool):
        return "true" if v else "false"
    if isinstance(v, float):
        return repr(v)
    if isinstance(v, int):
        return str(v)
    if v == "" or any(c in v for c in ',"\n\r') or v != v.strip(" ") or rng_quote_all:
        return '"' + v.replace('"', '""') + '"'
    return v

rng_quote_all = False

def write_csv(path, cols, rows, crlf):
    end = "\r\n" if crlf else "\n"
    with open(path, "w", newline="", encoding="utf-8") as f:
        f.write(",".join(c for c, _ in cols) + end)
        for r in rows:
            f.write(",".join(csv_field(v) for v in r) + end)

def sql_value(v):
    if isinstance(v, bool):
        return 1 if v else 0
    return v

class Q:
    """Random query generator over tables t (and o for joins)."""
    def __init__(self, rng):
        self.rng = rng

    def num_col(self, t="t"):
        return self.rng.choice([self.int_col(t), self.float_col(t)])

    def int_col(self, t="t"):
        return self.rng.choice(["%s.y" % t, "%s.k" % t, "%s.id" % t])

    def float_col(self, t="t"):
        return self.rng.choice(["%s.x" % t, "%s.z" % t])

    def str_col(self, t="t"):
        return self.rng.choice(["%s.g" % t, "%s.s" % t])

    def lit_int(self):
        return str(self.rng.choice([self.rng.randint(-100, 100), 0, 1, -1, 1000]))

    def lit_float(self):
        return "%.2f" % self.rng.uniform(-500, 500)

    def lit_num(self):
        return self.lit_int() if self.rng.random() < 0.6 else self.lit_float()

    def lit_str(self):
        return "'" + self.rng.choice(["red", "apple", "Apple", "a,b", "", "dátum", "zz", "cherry pie", "m", "Grün"]).replace("'", "''") + "'"

    # Integer and float expressions are generated apart: colq is statically typed, so
    # CASE and coalesce over an Int and a Float give a Float, where SQLite keeps each
    # value's own type (and then 7 / 2 differs). Mixing happens only in + - * /,
    # where both agree.
    def int_expr(self, d=0, t="t"):
        r = self.rng.random()
        if d > 1 or r < 0.45:
            return self.int_col(t)
        if r < 0.55:
            return self.lit_int()
        if r < 0.72:
            op = self.rng.choice(["+", "-", "*"])
            return "(%s %s %s)" % (self.int_expr(d + 1, t), op, self.int_expr(d + 1, t))
        if r < 0.78:
            return "(%s / %s)" % (self.int_expr(d + 1, t), self.rng.choice(["2", "3", "-4", "0", self.int_col(t)]))
        if r < 0.83:
            return "(%s %% %s)" % (self.int_col(t), self.rng.choice(["3", "7", "-5", self.int_col(t)]))
        if r < 0.87:
            return "abs(%s)" % self.int_expr(d + 1, t)
        if r < 0.92:
            return "length(%s)" % self.str_expr(d + 1, t)
        if r < 0.96:
            return "coalesce(%s, %s)" % (self.int_col(t), self.lit_int())
        return "CASE WHEN %s THEN %s ELSE %s END" % (self.cond(d + 1, t), self.int_expr(d + 1, t), self.int_expr(d + 1, t))

    def float_expr(self, d=0, t="t"):
        r = self.rng.random()
        if d > 1 or r < 0.45:
            return self.float_col(t)
        if r < 0.55:
            return self.lit_float()
        if r < 0.75:
            op = self.rng.choice(["+", "-", "*"])
            a, b = self.float_expr(d + 1, t), self.num_expr(d + 1, t)
            return "(%s %s %s)" % ((a, op, b) if self.rng.random() < 0.5 else (b, op, a))
        if r < 0.82:
            return "(%s / %s)" % (self.float_expr(d + 1, t), self.rng.choice(["2", "0", "2.5", self.num_col(t)]))
        if r < 0.87:
            return "abs(%s)" % self.float_expr(d + 1, t)
        if r < 0.92:
            return "coalesce(%s, %s)" % (self.float_col(t), self.lit_float())
        return "CASE WHEN %s THEN %s ELSE %s END" % (self.cond(d + 1, t), self.float_expr(d + 1, t), self.float_expr(d + 1, t))

    def num_expr(self, d=0, t="t"):
        return self.int_expr(d, t) if self.rng.random() < 0.5 else self.float_expr(d, t)

    def str_expr(self, d=0, t="t"):
        r = self.rng.random()
        if d > 1 or r < 0.5:
            return self.str_col(t)
        if r < 0.6:
            return self.lit_str()
        if r < 0.68:
            return "upper(%s)" % self.str_expr(d + 1, t)
        if r < 0.74:
            return "lower(%s)" % self.str_expr(d + 1, t)
        if r < 0.8:
            return "substr(%s, %d, %d)" % (self.str_expr(d + 1, t), self.rng.randint(-3, 4), self.rng.randint(0, 4))
        if r < 0.85:
            return "trim(%s)" % self.str_expr(d + 1, t)
        if r < 0.9:
            return "replace(%s, %s, %s)" % (self.str_expr(d + 1, t), self.rng.choice(["'a'", "'e'", "' '"]), self.lit_str())
        if r < 0.95:
            return "(%s || %s)" % (self.str_expr(d + 1, t), self.rng.choice([self.str_expr(d + 1, t), self.int_col(t)]))
        return "coalesce(%s, %s)" % (self.str_col(t), self.lit_str())

    def cond(self, d=0, t="t"):
        r = self.rng.random()
        if d < 2 and r < 0.15:
            return "(%s AND %s)" % (self.cond(d + 1, t), self.cond(d + 1, t))
        if d < 2 and r < 0.27:
            return "(%s OR %s)" % (self.cond(d + 1, t), self.cond(d + 1, t))
        if d < 2 and r < 0.32:
            return "NOT %s" % self.cond(d + 1, t)
        op = self.rng.choice(["=", "!=", "<", "<=", ">", ">="])
        r = self.rng.random()
        if r < 0.4:
            return "%s %s %s" % (self.num_expr(d + 1, t), op, self.rng.choice([self.lit_num(), self.num_col(t)]))
        if r < 0.55:
            return "%s %s %s" % (self.str_expr(d + 1, t), op, self.rng.choice([self.lit_str(), self.str_col(t)]))
        if r < 0.65:
            return "%s IS %sNULL" % (self.rng.choice([self.num_col(t), self.str_col(t), t + ".b"]), self.rng.choice(["", "NOT "]))
        if r < 0.72:
            lo = self.rng.randint(-300, 100)
            return "%s %sBETWEEN %d AND %d" % (self.num_col(t), self.rng.choice(["", "NOT "]), lo, lo + self.rng.randint(0, 400))
        if r < 0.8:
            vals = ", ".join(self.lit_num() if self.rng.random() < 0.9 else "NULL" for _ in range(self.rng.randint(1, 4)))
            return "%s %sIN (%s)" % (self.int_col(t), self.rng.choice(["", "NOT "]), vals)
        if r < 0.86:
            vals = ", ".join(self.lit_str() for _ in range(self.rng.randint(1, 3)))
            return "%s %sIN (%s)" % (self.str_col(t), self.rng.choice(["", "NOT "]), vals)
        if r < 0.94:
            pat = self.rng.choice(["'a%'", "'%e%'", "'_a%'", "'%1'", "'APPLE%'", "'%'", "'d_tum%'", "'%,%'"])
            return "%s %sLIKE %s" % (self.str_col(t), self.rng.choice(["", "NOT "]), pat)
        return "%s.b" % t if self.rng.random() < 0.5 else "NOT %s.b" % t

    def agg(self, t="t"):
        f = self.rng.choice(["count", "sum", "min", "max", "avg", "count_distinct", "total", "count_star", "min_s", "max_s"])
        if f == "count_star":
            return "count(*)"
        if f == "count_distinct":
            return "count(DISTINCT %s)" % self.rng.choice([self.int_col(t), self.str_col(t)])
        if f in ("min_s", "max_s"):
            return "%s(%s)" % (f[:3], self.str_expr(1, t))
        if f == "count":
            return "count(%s)" % self.rng.choice([self.num_col(t), self.str_col(t)])
        return "%s(%s)" % (f, self.num_expr(1, t))

    def query(self, join):
        rng = self.rng
        tables = ["t", "o"] if join else ["t"]
        def any_t():
            return rng.choice(tables)
        grouped = rng.random() < 0.4
        where = ""
        if rng.random() < 0.7:
            where = " WHERE " + self.cond(0, any_t())
        frm = " FROM t JOIN {R} o ON t.k = o.k" if join else " FROM t"
        if join and rng.random() < 0.3:
            frm += " AND t.b = o.b"
        if grouped:
            nkeys = rng.randint(0, 2)
            keys = [rng.choice([self.str_col(any_t()), self.int_col(any_t()), "%s.b" % any_t(), "(%s %% 4)" % self.int_col(any_t())]) for _ in range(nkeys)]
            keys = list(dict.fromkeys(keys))
            aggs = [self.agg(any_t()) for _ in range(rng.randint(1, 3))]
            items = keys + aggs
            sql = "SELECT " + ", ".join(items) + frm + where
            if keys:
                sql += " GROUP BY " + ", ".join(keys)
            if rng.random() < 0.25:
                sql += " HAVING count(*) %s %d" % (rng.choice([">", ">=", "<"]), rng.randint(0, 5))
        else:
            items = []
            for _ in range(rng.randint(1, 4)):
                r = rng.random()
                t = any_t()
                if r < 0.4:
                    items.append(self.num_expr(0, t))
                elif r < 0.7:
                    items.append(self.str_expr(0, t))
                elif r < 0.85:
                    items.append(self.cond(1, t))
                else:
                    items.append("%s.b" % t)
            distinct = rng.random() < 0.15
            sql = "SELECT " + ("DISTINCT " if distinct else "") + ", ".join(items) + frm + where
        ordered = rng.random() < 0.5
        if ordered:
            terms = []
            for i in range(len(items)):
                d = rng.choice(["", " DESC", " ASC"])
                nulls = rng.choice(["", "", " NULLS FIRST", " NULLS LAST"])
                terms.append("%d%s%s" % (i + 1, d, nulls))
            rng.shuffle(terms)
            sql += " ORDER BY " + ", ".join(terms)
            if rng.random() < 0.5:
                sql += " LIMIT %d" % rng.randint(0, 30)
                if rng.random() < 0.5:
                    sql += " OFFSET %d" % rng.randint(0, 20)
        return sql, ordered

def norm(v):
    if v is None:
        return None
    if isinstance(v, bool):
        return 1 if v else 0
    if isinstance(v, (int, float)):
        return float(v)
    return v

def norm_colq(cell, numeric):
    if cell == NULL:
        return None
    if numeric:
        if cell == "true":
            return 1.0
        if cell == "false":
            return 0.0
        try:
            return float(cell)
        except ValueError:
            return cell
    return cell

def same(a, b):
    if a is None or b is None:
        return a is None and b is None
    if isinstance(a, float) and isinstance(b, float):
        if math.isnan(a) or math.isnan(b):
            return math.isnan(a) and math.isnan(b)
        return a == b or abs(a - b) <= 1e-9 * max(abs(a), abs(b)) or abs(a - b) < 1e-9
    return a == b

def same_rows(xs, ys):
    return len(xs) == len(ys) and all(len(a) == len(b) and all(same(p, q) for p, q in zip(a, b)) for a, b in zip(xs, ys))

def sort_key(row):
    return [(0, 0.0, "") if v is None else (1, float("%.9g" % v) + 0.0, "") if isinstance(v, float) else (2, 0.0, v) for v in row]

def run_colq(colq, path, sql):
    p = subprocess.run([colq, "query", path, sql, "--null", NULL, "--mem-budget", "4K"], capture_output=True, text=True)
    return p

def main():
    colq = os.path.abspath(sys.argv[1])
    work = sys.argv[2]
    rounds = int(sys.argv[3]) if len(sys.argv) > 3 else 4
    per = int(sys.argv[4]) if len(sys.argv) > 4 else 60
    seed = int(sys.argv[5]) if len(sys.argv) > 5 else 7
    rng = random.Random(seed)
    total = 0
    for rnd in range(rounds):
        global rng_quote_all
        rng_quote_all = rnd % 3 == 2
        n = rng.choice([1, 50, 300, 1500])
        cols, rows = gen_table(rng, "t", n, 40)
        ocols, orows = gen_table(rng, "o", rng.choice([10, 200]), 40)
        tpath = os.path.join(work, "t%d.csv" % rnd)
        opath = os.path.join(work, "o%d.csv" % rnd)
        write_csv(tpath, cols, rows, rnd % 2 == 1)
        write_csv(opath, ocols, orows, False)
        tq = tpath[:-4] + ".colq"
        oq = opath[:-4] + ".colq"
        for src, dst in ((tpath, tq), (opath, oq)):
            br = str(rng.choice([7, 64, 1000]))
            subprocess.run([colq, "ingest", src, dst, "--block-rows", br, "--chunk-bytes", "4096", "-q"], check=True)
        db = sqlite3.connect(":memory:")
        for name, cs, rs in (("t", cols, rows), ("o", ocols, orows)):
            db.execute("CREATE TABLE %s (%s)" % (name, ", ".join(c for c, _ in cs)))
            db.executemany("INSERT INTO %s VALUES (%s)" % (name, ", ".join("?" * len(cs))), [[sql_value(v) for v in r] for r in rs])
        g = Q(rng)
        for qi in range(per):
            join = rng.random() < 0.25
            sql, ordered = g.query(join)
            lite_sql = sql.replace("{R}", "o")
            colq_sql = sql.replace("{R}", "'%s'" % oq)
            try:
                cur = db.execute(lite_sql)
                expect = [[norm(v) for v in r] for r in cur.fetchall()]
                lite_err = None
            except (sqlite3.OperationalError, OverflowError) as e:
                expect = None
                lite_err = str(e)
            p = run_colq(colq, tq, colq_sql)
            total += 1
            if lite_err is not None:
                if p.returncode == 0:
                    print("MISMATCH: SQLite failed (%s) but colq succeeded\n  %s" % (lite_err, colq_sql))
                    sys.exit(1)
                continue
            if p.returncode != 0:
                print("MISMATCH: colq failed\n  query: %s\n  error: %s" % (colq_sql, p.stderr))
                sys.exit(1)
            out = list(csv.reader(io.StringIO(p.stdout)))[1:]
            # a column is numeric when SQLite gave a number anywhere in it
            ncols = len(expect[0]) if expect else (len(out[0]) if out else 0)
            numeric = [any(isinstance(r[i], float) for r in expect) for i in range(ncols)]
            got = [[norm_colq(c, numeric[i] if i < len(numeric) else False) for i, c in enumerate(r)] for r in out]
            if ordered:
                ok = same_rows(got, expect)
            else:
                ok = same_rows(sorted(got, key=sort_key), sorted(expect, key=sort_key))
            if not ok:
                print("MISMATCH (%s)\n  query: %s\n  colq (%d rows): %s\n  sqlite (%d rows): %s" % (
                    "ordered" if ordered else "unordered", colq_sql, len(got), got[:12], len(expect), expect[:12]))
                a = sorted(got, key=sort_key) if not ordered else got
                b = sorted(expect, key=sort_key) if not ordered else expect
                for i, (x, y) in enumerate(zip(a, b)):
                    if not same_rows([x], [y]):
                        print("  first difference at row %d: colq %r, sqlite %r" % (i, x, y))
                        break
                sys.exit(1)
        # stddev and variance against Python's statistics module
        p = run_colq(colq, tq, "SELECT g, stddev(x), variance(y), count(x) FROM t GROUP BY g ORDER BY g")
        out = list(csv.reader(io.StringIO(p.stdout)))[1:]
        for r in out:
            gval = None if r[0] == NULL else r[0]
            xs = [row[3] for row in rows if row[2] == gval and row[3] is not None]
            ys = [row[4] for row in rows if row[2] == gval and row[4] is not None]
            sd = statistics.stdev(xs) if len(xs) > 1 else None
            var = statistics.variance(ys) if len(ys) > 1 else None
            got_sd = None if r[1] == NULL else float(r[1])
            got_var = None if r[2] == NULL else float(r[2])
            if not (same(got_sd, sd) or (sd is not None and got_sd is not None and abs(got_sd - sd) <= 1e-9 * abs(sd))) or not same(got_var, None if var is None else float(var)):
                print("MISMATCH in stddev/variance for group %r: colq %r %r, python %r %r" % (gval, got_sd, got_var, sd, var))
                sys.exit(1)
        total += 1
        db.close()
    print("differential test: %d queries over %d datasets agree with SQLite" % (total, rounds))

main()
