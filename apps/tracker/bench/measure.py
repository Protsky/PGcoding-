#!/usr/bin/env python3
"""Runs a command several times; prints wall time (median, min, max) and the peak RSS of
the child process (ru_maxrss from wait4), and keeps the last run's standard output.

    python3 bench/measure.py RUNS OUT_FILE -- COMMAND ARGS...
"""
import os
import statistics
import subprocess
import sys
import time


def main():
    runs = int(sys.argv[1])
    out = sys.argv[2]
    assert sys.argv[3] == "--"
    cmd = sys.argv[4:]
    walls, rss = [], []
    for _ in range(runs):
        with open(out, "w") as f:
            t0 = time.perf_counter()
            p = subprocess.Popen(cmd, stdout=f)
            _, status, usage = os.wait4(p.pid, 0)
            walls.append(time.perf_counter() - t0)
        if status != 0:
            sys.exit("command failed with status %d" % status)
        rss.append(usage.ru_maxrss)
    print("%s: %d runs, wall median %.2f s (min %.2f, max %.2f), peak RSS max %d KiB" % (
        os.path.basename(cmd[0]), runs, statistics.median(walls), min(walls), max(walls), max(rss)))


if __name__ == "__main__":
    main()
