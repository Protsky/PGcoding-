#!/usr/bin/env python3
"""Generate pgsmith programs and check them under every difftest configuration.

    python3 tools/pgsmith/run.py [--seed S] [-n N] [--size K] [--dir DIR] [-j J]

Failing cases stay in DIR (default: a temporary directory that is printed).
"""
import argparse, pathlib, subprocess, sys, tempfile

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parents[1]

ap = argparse.ArgumentParser()
ap.add_argument("--seed", type=int, default=1)
ap.add_argument("-n", type=int, default=100)
ap.add_argument("--size", type=int, default=30)
ap.add_argument("--dir")
ap.add_argument("-j", type=int, default=4)
ap.add_argument("--no-sanitize", action="store_true")
a = ap.parse_args()
d = a.dir or tempfile.mkdtemp(prefix="pgsmith-")
print("cases in", d, flush=True)
subprocess.run([sys.executable, str(HERE / "pgsmith.py"), "--seed", str(a.seed), "-n", str(a.n),
                "--size", str(a.size), "--out", d], check=True)
cmd = [sys.executable, str(ROOT / "tools/difftest/difftest.py"), "--dir", d, "-j", str(a.j)]
if a.no_sanitize:
    cmd.append("--no-sanitize")
sys.exit(subprocess.run(cmd).returncode)
