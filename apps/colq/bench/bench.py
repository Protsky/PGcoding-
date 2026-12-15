#!/usr/bin/env python3
"""colq benchmark: ingest, scan+filter, block-skipping filter, group-by, join and an
external sort, against Python sqlite3, plain Python and a Rust std-only version of the
group-by, filter and sort pipelines (bench/rust).

    bench.py [--rows N] [--runs N] [--work DIR] [--keep]

Builds colq (`pg build --release`) and colq_rs (`rustc -O`), generates the data
(tests/gen_data.py) and a users table, then runs every command --runs times in a fresh
process, measuring wall time and peak RSS with wait4. It reports medians (and the
min-max spread) and checks that every implementation gives the same rows."""
import argparse
import math
import os
import random
import shutil
import statistics
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
APP = os.path.dirname(HERE)
PG = os.environ.get("PG", os.path.join(APP, "..", "..", "target", "release", "pg"))


MEASURE = None  # bench/measure.c, built into the work directory


def measure(cmd, out="/dev/null"):
    """Runs cmd with stdout to `out` (through the small C runner, so the peak RSS is the
    command's own); returns (wall seconds, peak RSS KiB)."""
    r = subprocess.run([MEASURE, out] + cmd, stderr=subprocess.PIPE, text=True)
    last = r.stderr.strip().split("\n")[-1]
    if r.returncode != 0 or not last.startswith("wall_s="):
        sys.exit("failed (exit %d): %s\n%s" % (r.returncode, " ".join(cmd), r.stderr))
    f = dict(kv.split("=") for kv in last.split())
    return float(f["wall_s"]), int(f["peak_rss_kb"])


def bench(name, cmd, runs, out, results, prep=None):
    walls, rss = [], []
    for _ in range(runs):
        if prep:
            prep()
        w, r = measure(cmd, out)
        walls.append(w)
        rss.append(r)
    med = statistics.median(walls)
    results.append((name, med, min(walls), max(walls), max(rss)))
    print("  %-44s median %7.3f s  (%.3f-%.3f)  peak RSS %7.1f MiB" % (name, med, min(walls), max(walls), max(rss) / 1024), flush=True)
    return med


def gen_users(path, n, seed=7):
    rng = random.Random(seed)
    regions = ["north", "south", "east", "west", "central", "islands"]
    with open(path, "w") as f:
        f.write("user_id,region,tier\n")
        for u in range(1, n + 1):
            if rng.random() < 0.9:  # 10% of the users have no row: inner join drops them
                f.write("%d,%s,%d\n" % (u, rng.choice(regions), rng.randint(1, 3)))


def parse_csv(path, header):
    import csv
    with open(path, newline="") as f:
        r = list(csv.reader(f))
    return r[1:] if header else r


def norm(v):
    try:
        x = float(v)
        if math.isnan(x):
            return "nan"
        return x
    except ValueError:
        return v


def same_rows(a, b, ordered):
    """Rows equal up to float rounding (relative 1e-9); unordered unless `ordered`."""
    if len(a) != len(b):
        return "row counts differ: %d vs %d" % (len(a), len(b))
    na = [[norm(v) for v in r] for r in a]
    nb = [[norm(v) for v in r] for r in b]
    if not ordered:
        na.sort(key=repr)
        nb.sort(key=repr)
    for i, (x, y) in enumerate(zip(na, nb)):
        if len(x) != len(y):
            return "row %d: %r vs %r" % (i, x, y)
        for u, v in zip(x, y):
            if isinstance(u, float) and isinstance(v, float):
                if not math.isclose(u, v, rel_tol=1e-9, abs_tol=1e-9):
                    return "row %d: %r vs %r" % (i, x, y)
            elif u != v:
                return "row %d: %r vs %r" % (i, x, y)
    return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--rows", type=int, default=2000000)
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--work")
    ap.add_argument("--keep", action="store_true")
    ap.add_argument("--budget", default="32M")
    a = ap.parse_args()
    work = a.work or tempfile.mkdtemp(prefix="colq-bench-")
    os.makedirs(work, exist_ok=True)
    W = lambda n: os.path.join(work, n)
    py = sys.executable
    runs = a.runs
    results = []
    try:
        global MEASURE
        print("building colq, colq_rs and measure ...", flush=True)
        MEASURE = W("measure")
        subprocess.run(["cc", "-O2", "-o", MEASURE, os.path.join(HERE, "measure.c")], check=True)
        subprocess.run([PG, "build", "--release", os.path.join(APP, "src", "main.pg"), "-o", W("colq")], check=True, cwd=APP, stdout=subprocess.DEVNULL)
        subprocess.run(["rustc", "-O", "--edition", "2021", "-o", W("colq_rs"), os.path.join(HERE, "rust", "src", "main.rs")], check=True)
        users = max(1000, a.rows // 20)
        print("generating %d rows (%d users) ..." % (a.rows, users), flush=True)
        subprocess.run([py, os.path.join(APP, "tests", "gen_data.py"), str(a.rows), W("data.csv"), "42", "--users", str(users)], check=True)
        gen_users(W("users.csv"), users)
        size = os.path.getsize(W("data.csv"))
        print("data.csv: %.1f MB; users.csv: %.1f MB; %d runs per command, medians" % (size / 1e6, os.path.getsize(W("users.csv")) / 1e6, runs), flush=True)
        colq, rs = W("colq"), W("colq_rs")
        data, db = W("data.colq"), W("data.db")

        print("\ningest", flush=True)
        t = bench("colq ingest", [colq, "ingest", "-q", W("data.csv"), data], runs, "/dev/null", results)
        print("  -> %.1f MB/s, %.0f rows/s" % (size / 1e6 / t, a.rows / t))
        subprocess.run([colq, "ingest", "-q", W("users.csv"), W("users.colq")], check=True)
        rmdb = lambda: os.path.exists(db) and os.remove(db)
        bench("Python sqlite3 load (csv module + executemany)", [py, os.path.join(HERE, "py_sqlite.py"), "load", W("data.csv"), W("users.csv"), db], runs, "/dev/null", results, prep=rmdb)
        bench("plain Python: csv parse + type every field", [py, os.path.join(HERE, "py_plain.py"), "parse", W("data.csv")], runs, "/dev/null", results)
        print("  sizes: CSV %.1f MB, .colq %.1f MB, sqlite db %.1f MB" % (size / 1e6, os.path.getsize(data) / 1e6, os.path.getsize(db) / 1e6))

        queries = [
            ("scan+filter", "SELECT id, price FROM t WHERE price > 450 AND qty < 10", "filter", False),
            ("group-by user_id", "SELECT user_id, count(*), sum(qty), avg(price) FROM t GROUP BY user_id", "groupby", False),
            ("join + group-by", "SELECT u.region, count(*), sum(a.qty) FROM t a JOIN '%s' u ON a.user_id = u.user_id GROUP BY u.region ORDER BY 1" % W("users.colq"), "join", True),
            ("sort beyond the budget", "SELECT id, score, category FROM t ORDER BY category, score DESC", "sort", True),
        ]
        sqlite_sql = {
            "join": "SELECT u.region, count(*), sum(a.qty) FROM t a JOIN users u ON a.user_id = u.user_id GROUP BY u.region ORDER BY 1",
        }
        ts0 = 1700000000 + int(a.rows * 2.5 * 0.5)
        skip_sql = "SELECT count(*), sum(qty), min(ts) FROM t WHERE ts BETWEEN %d AND %d" % (ts0, ts0 + 2000)
        problems = []
        for name, sql, op, ordered in queries + [("filter with block skipping (ts range)", skip_sql, None, False)]:
            print("\n%s: %s" % (name, sql), flush=True)
            cq = [colq, "query", "--mem-budget", a.budget, "--tmpdir", work, data, sql]
            bench("colq", cq, runs, W("out_colq.csv"), results)
            st = subprocess.run(cq[:2] + ["--stats"] + cq[2:], capture_output=True, text=True, check=True)
            print("  colq --stats: " + " / ".join(l for l in st.stderr.strip().split("\n")))
            if op in ("groupby", "filter", "sort"):
                rcmd = [rs, op, data] + ([str(int(a.budget[:-1]) << 20), work] if op == "sort" else [])
                bench("Rust std-only (same algorithm)", rcmd, runs, W("out_rs.csv"), results)
                with open(W("out_colq.csv"), "rb") as f1, open(W("out_rs.csv"), "rb") as f2:
                    if f1.read() != f2.read():
                        problems.append("%s: colq and Rust outputs differ" % name)
            ssql = sqlite_sql.get(op, sql)
            bench("Python sqlite3 (loaded db, no index)", [py, os.path.join(HERE, "py_sqlite.py"), "query", db, ssql], runs, W("out_sqlite.csv"), results)
            if op:
                pcmd = [py, os.path.join(HERE, "py_plain.py"), op, W("data.csv")] + ([W("users.csv")] if op == "join" else [])
                bench("plain Python (from the CSV)", pcmd, runs, W("out_py.csv"), results)
            mine = parse_csv(W("out_colq.csv"), True)
            for other in ("out_sqlite.csv", "out_py.csv") if op else ("out_sqlite.csv",):
                # sqlite has no stable sort; compare the sort as a multiset there
                d = same_rows(mine, parse_csv(W(other), False), ordered and not (op == "sort" and other == "out_sqlite.csv"))
                if d:
                    problems.append("%s: colq vs %s: %s" % (name, other, d))
            print("  results agree (%d rows)" % len(mine) if not [p for p in problems if p.startswith(name)] else "  RESULTS DIFFER", flush=True)
        print()
        if problems:
            print("\n".join(problems))
            sys.exit(1)
        print("all implementations agree")
    finally:
        if not a.keep and not a.work:
            shutil.rmtree(work, ignore_errors=True)


main()
