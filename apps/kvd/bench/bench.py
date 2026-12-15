#!/usr/bin/env python3
"""Benchmarks kvd against two in-memory baselines with the same API, using kvload as the
client for all three.

    python3 bench/bench.py KVD KVLOAD RUST_KV WORKDIR [RUNS]

Workloads (each run RUNS times, default 3, on a fresh server):
  small GET   8 connections, 20000 GETs of 100-byte values (1000 keys, preloaded)
  small PUT   8 connections, 20000 PUTs of 100-byte values
  1 MB mix    4 connections, 400 requests, half GET half PUT, 1 MiB values (16 keys)
Prints one line per run and a summary table (median of the runs) with the peak RSS
(VmHWM) of the server process.
"""
import json
import os
import statistics
import subprocess
import sys
import time

KVD, KVLOAD, RUST, WORK = sys.argv[1:5]
RUNS = int(sys.argv[5]) if len(sys.argv) > 5 else 3
HERE = os.path.dirname(os.path.abspath(__file__))

SERVERS = {
    "kvd": lambda d, pf: [KVD, "--dir", d, "--port", "0", "--port-file", pf],
    "kvd --sync": lambda d, pf: [KVD, "--dir", d, "--port", "0", "--port-file", pf, "--sync"],
    "python": lambda d, pf: [sys.executable, os.path.join(HERE, "py_kv.py"), pf],
    "rust": lambda d, pf: [RUST, pf],
}

WORKLOADS = {
    "small GET": (["--mix", "0:1:0", "-c", "8", "-n", "1000", "--keys", "1000", "--size", "100"],
                  ["--mix", "1:0:0", "-c", "8", "-n", "20000", "--keys", "1000", "--size", "100"]),
    "small PUT": (None, ["--mix", "0:1:0", "-c", "8", "-n", "20000", "--keys", "1000", "--size", "100"]),
    "1 MB mix": (["--mix", "0:1:0", "-c", "4", "-n", "16", "--keys", "16", "--size", "1048576"],
                 ["--mix", "1:1:0", "-c", "4", "-n", "400", "--keys", "16", "--size", "1048576"]),
}


def start(name, n):
    start.count += 1
    d = os.path.join(WORK, "%s-%d-%d" % (name.replace(" ", ""), n, start.count))
    os.makedirs(d)
    pf = os.path.join(d, "port")
    p = subprocess.Popen(SERVERS[name](d, pf), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    for _ in range(500):
        if os.path.exists(pf) and open(pf).read().endswith("\n"):
            return p, int(open(pf).read())
        time.sleep(0.01)
    raise SystemExit("%s did not start" % name)


start.count = 0


def hwm_kb(pid):
    for line in open("/proc/%d/status" % pid):
        if line.startswith("VmHWM:"):
            return int(line.split()[1])
    return 0


def kvload(port, args):
    r = subprocess.run([KVLOAD, "-p", str(port), "--json"] + args, capture_output=True, text=True, timeout=600)
    if r.returncode != 0:
        raise SystemExit("kvload failed: %s %s" % (r.stdout, r.stderr))
    return json.loads(r.stdout.strip().splitlines()[-1])


def main():
    names = sys.argv[6].split(",") if len(sys.argv) > 6 else list(SERVERS)
    results = {}
    for wl, (pre, args) in WORKLOADS.items():
        for name in names:
            for run in range(RUNS):
                p, port = start(name, run)
                try:
                    if pre:
                        kvload(port, pre)
                    j = kvload(port, args)
                    rss = hwm_kb(p.pid)
                finally:
                    p.kill()
                    p.wait()
                results.setdefault((wl, name), []).append((j["rps"], j["p50_us"], j["p99_us"], rss))
                print("%-10s %-11s run %d: %6d req/s  p50 %6d us  p99 %6d us  peak RSS %7d KB"
                      % (wl, name, run + 1, j["rps"], j["p50_us"], j["p99_us"], rss), flush=True)
    print()
    print("| workload | server | req/s (median, min-max) | p50 us | p99 us | peak RSS MB |")
    print("|---|---|---|---|---|---|")
    for (wl, name), rs in results.items():
        rps = [r[0] for r in rs]
        print("| %s | %s | %d (%d-%d) | %d | %d | %.1f |" % (
            wl, name, statistics.median(rps), min(rps), max(rps),
            statistics.median([r[1] for r in rs]), statistics.median([r[2] for r in rs]),
            max(r[3] for r in rs) / 1024))


if __name__ == "__main__":
    main()
