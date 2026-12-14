#!/usr/bin/env python3
"""Writes N lines of a reproducible web access log, 2% of them malformed in assorted ways.

    python3 tests/gen.py N OUT.log
"""
import random, sys

n, out = int(sys.argv[1]), sys.argv[2]
r = random.Random(11)
ips = [f"10.{r.randint(0, 3)}.{r.randint(0, 255)}.{r.randint(1, 254)}" for _ in range(3000)]
paths = ["/", "/index.html", "/api/users/{}", "/api/users/{}/orders", "/api/orders/{}/items/{}",
         "/static/app.js", "/static/style.css", "/search?q=pg+lang", "/login", "/api/health"]
methods = ["GET"] * 8 + ["POST", "DELETE"]
statuses = [200] * 80 + [304] * 8 + [404] * 6 + [500] * 2 + [301] * 4
months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"]
with open(out, "w") as f:
    for i in range(n):
        ip = ips[min(int(r.paretovariate(1.2)) - 1, len(ips) - 1)]
        p = r.choice(paths).format(r.randint(1, 5000), r.randint(1, 50))
        st = r.choice(statuses)
        size = "-" if st == 304 else str(r.randint(100, 60000))
        lat = round(r.lognormvariate(-3.5, 0.9), 4)
        ts = f"{r.randint(1, 28):02d}/{r.choice(months)}/2026:{r.randint(0, 23):02d}:{r.randint(0, 59):02d}:{r.randint(0, 59):02d} +0000"
        line = f'{ip} - - [{ts}] "{r.choice(methods)} {p} HTTP/1.1" {st} {size} {lat}'
        if r.random() < 0.02:
            k = r.randint(0, 4)
            if k == 0: line = line[: r.randint(0, len(line) - 1)]
            elif k == 1: line = line.replace(f'" {st} ', '" abc ', 1)
            elif k == 2: line = line.replace("[", "", 1)
            elif k == 3: line = line.rsplit(" ", 1)[0] + " fast"
            else: line = ""
        f.write(line + "\n")
