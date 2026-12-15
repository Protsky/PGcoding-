#!/usr/bin/env python3
"""Generates a CSV with several column types for colq's tests and benchmarks.

    gen_data.py ROWS OUT.csv [SEED] [--users N]

Columns: id (Int, unique), user_id (Int), category (Str, 12 values), city (Str, ~500
values, some NULL), price (Float), qty (Int, some NULL), score (Float, negative and
positive), flag (Bool), note (Str: free text, some quoted with commas, quotes and
line breaks), ts (Int, increasing). Writes CRLF line ends for a fraction of rows so
both line ends are exercised."""
import random
import sys

def main():
    rows = int(sys.argv[1])
    out = sys.argv[2]
    seed = int(sys.argv[3]) if len(sys.argv) > 3 and not sys.argv[3].startswith("--") else 1
    users = 100000
    if "--users" in sys.argv:
        users = int(sys.argv[sys.argv.index("--users") + 1])
    rng = random.Random(seed)
    cats = ["books", "music", "garden", "toys", "food", "tools", "sport", "home", "kids", "auto", "games", "health"]
    cities = ["city%03d" % i for i in range(500)]
    words = ["alpha", "beta", "gamma", "delta", "x", "lorem", "ipsum", "dolor", "sit", "amet"]
    ids = list(range(1, rows + 1))
    rng.shuffle(ids)
    ts = 1700000000
    with open(out, "w", newline="") as f:
        f.write("id,user_id,category,city,price,qty,score,flag,note,ts\n")
        for i in range(rows):
            ts += rng.randint(0, 5)
            city = "" if rng.random() < 0.02 else rng.choice(cities)
            qty = "" if rng.random() < 0.05 else str(rng.randint(0, 100))
            price = "%.2f" % rng.uniform(0.5, 500.0)
            score = repr(round(rng.gauss(0, 100), 6))
            r = rng.random()
            if r < 0.01:
                note = '"%s, %s ""quoted"""' % (rng.choice(words), rng.choice(words))
            elif r < 0.012:
                note = '"multi\nline %d"' % i
            elif r < 0.05:
                note = ""
            else:
                note = " ".join(rng.choice(words) for _ in range(rng.randint(1, 4)))
            end = "\r\n" if i % 7 == 0 else "\n"
            f.write("%d,%d,%s,%s,%s,%s,%s,%s,%s,%d%s" % (
                ids[i], rng.randint(1, users), rng.choice(cats), city, price, qty, score,
                "true" if rng.random() < 0.5 else "false", note, ts, end))

main()
