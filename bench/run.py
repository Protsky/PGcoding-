#!/usr/bin/env python3
"""Build and time the PG benchmark suite against C, C++, Rust and Zig.

Every program of a benchmark computes the same thing with the same algorithm and prints
the same output; the runner checks that output against the PG program's before timing
it. Each binary runs once to warm up and then `--runs` times; the table shows the median
wall-clock time (and the fastest run in RESULTS.md).

    python3 bench/run.py                 # all benchmarks, all languages found
    python3 bench/run.py nbody sort      # some benchmarks
    python3 bench/run.py --runs 10 --write   # also rewrite bench/RESULTS.md

Compilers come from $PG (default: target/release/pg, else `pg`), $CC (gcc), $CXX (g++),
$RUSTC (rustc) and $ZIG (zig); a language whose compiler is missing is skipped.
"""

import argparse
import math
import datetime
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCH = os.path.join(ROOT, "bench")

BENCHMARKS = [
    ("fib", "recursive calls: fib(35), the argument read at run time"),
    ("sieve", "array writes: primes below 20M"),
    ("nbody", "float arithmetic on structs: 5M steps"),
    ("spectral", "float loops and calls: spectral norm, n = 3000"),
    ("mandelbrot", "float loops: 4000x4000 points, 50 iterations"),
    ("fannkuch", "small integer arrays: fannkuch-redux, n = 10"),
    ("binarytrees", "allocation: binary trees, depth 18"),
    ("hashmap", "hash map: 1M inserts, 2M lookups"),
    ("strings", "string building, splitting, parsing: 300k lines"),
    ("sort", "sorting 3M integers"),
    ("pipeline", "iterator pipelines: map, filter, sum over 5M integers, 10 times"),
]


def tool(env, default):
    return os.environ.get(env, default)


def pg_compiler():
    if "PG" in os.environ:
        return os.environ["PG"]
    local = os.path.join(ROOT, "target", "release", "pg")
    return local if os.path.exists(local) else "pg"


LANGS = {
    # name: (extension, build command (src, out) -> argv, version command)
    "PG": ("pg", lambda s, o: [pg_compiler(), "build", "--release", s, "-o", o], lambda: [pg_compiler(), "--version"]),
    "C": ("c", lambda s, o: [tool("CC", "gcc"), "-O3", s, "-o", o, "-lm"], lambda: [tool("CC", "gcc"), "--version"]),
    "C++": ("cpp", lambda s, o: [tool("CXX", "g++"), "-O3", s, "-o", o], lambda: [tool("CXX", "g++"), "--version"]),
    "Rust": ("rs", lambda s, o: [tool("RUSTC", "rustc"), "-C", "opt-level=3", s, "-o", o], lambda: [tool("RUSTC", "rustc"), "--version"]),
    "Zig": (
        "zig",
        lambda s, o: [tool("ZIG", "zig"), "build-exe", "-O", "ReleaseFast", "-lc", s, "-femit-bin=" + o],
        lambda: [tool("ZIG", "zig"), "version"],
    ),
}
DIRS = {"PG": "pg", "C": "c", "C++": "cpp", "Rust": "rust", "Zig": "zig"}
FLAGS = {
    "PG": "pg build --release (C11 at -O3 with GCC 12 or later; overflow, bounds and contract checks kept)",
    "C": "gcc -O3 (the same level as PG's release builds)",
    "C++": "g++ -O3",
    "Rust": "rustc -C opt-level=3 (overflow checks off, bounds checks on)",
    "Zig": "zig build-exe -O ReleaseFast -lc (safety checks off)",
}


def available(lang):
    argv = LANGS[lang][2]()
    return shutil.which(argv[0]) is not None or os.path.exists(argv[0])


def version(lang):
    try:
        out = subprocess.run(LANGS[lang][2](), capture_output=True, text=True, timeout=60)
        return (out.stdout or out.stderr).strip().splitlines()[0]
    except Exception:
        return "?"


def cpu():
    try:
        with open("/proc/cpuinfo") as f:
            for line in f:
                if line.startswith("model name"):
                    return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or platform.machine()


def run_once(exe):
    t0 = time.perf_counter()
    p = subprocess.run([exe], capture_output=True, text=True)
    return time.perf_counter() - t0, p.stdout, p.returncode


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("names", nargs="*", help="benchmarks to run (default: all)")
    ap.add_argument("--runs", type=int, default=5)
    ap.add_argument("--langs", default="PG,C,C++,Rust,Zig")
    ap.add_argument("--write", action="store_true", help="rewrite bench/RESULTS.md")
    args = ap.parse_args()
    names = args.names or [b for b, _ in BENCHMARKS]
    by_lower = {l.lower(): l for l in LANGS}
    langs = []
    for l in args.langs.split(","):
        if l.strip().lower() not in by_lower:
            ap.error(f"unknown language {l!r} (known: {', '.join(LANGS)})")
        langs.append(by_lower[l.strip().lower()])
    unknown = [n for n in names if n not in dict(BENCHMARKS)]
    if unknown:
        ap.error(f"unknown benchmark {unknown[0]!r}")
    missing = [l for l in langs if not available(l)]
    for l in missing:
        print(f"skipping {l}: {LANGS[l][2]()[0]} not found", file=sys.stderr)
    langs = [l for l in langs if l not in missing]
    tmp = tempfile.mkdtemp(prefix="pg-bench-")
    results = {}  # (bench, lang) -> (median, best) or a string
    for name in names:
        reference = None
        for lang in langs:
            ext = LANGS[lang][0]
            src = os.path.join(BENCH, DIRS[lang], f"{name}.{ext}")
            if not os.path.exists(src):
                continue
            exe = os.path.join(tmp, f"{name}-{DIRS[lang]}")
            b = subprocess.run(LANGS[lang][1](src, exe), capture_output=True, text=True)
            if b.returncode != 0:
                results[(name, lang)] = "build failed"
                print(f"{name} {lang}: build failed\n{b.stderr}", file=sys.stderr)
                continue
            _, out, code = run_once(exe)  # warm-up, and the output to compare
            if code != 0:
                results[(name, lang)] = f"exit {code}"
                continue
            if reference is None:
                reference = out
            elif out != reference:
                results[(name, lang)] = "wrong output"
                print(f"{name} {lang}: output differs\n{out}\nexpected\n{reference}", file=sys.stderr)
                continue
            times = [run_once(exe)[0] for _ in range(args.runs)]
            results[(name, lang)] = (statistics.median(times), min(times), max(times))
            print(f"{name:12} {lang:5} {statistics.median(times):8.3f} s", file=sys.stderr)
    shutil.rmtree(tmp, ignore_errors=True)

    def cell(name, lang, best=False):
        r = results.get((name, lang))
        if r is None:
            return "–"
        if isinstance(r, str):
            return r
        return f"{r[1 if best else 0]:.3f}"

    # rows whose ratio says more about the C compiler or the allocator than about PG
    # (see the notes below the table): marked, and left out of the geometric mean
    caveat = {"fib", "binarytrees"}
    head = "| Benchmark | " + " | ".join(langs) + " | PG / C | PG spread |"
    rule = "|---" * (len(langs) + 3) + "|"
    rows, logs = [], []
    for name in names:
        ratio, spread = "", ""
        p, c = results.get((name, "PG")), results.get((name, "C"))
        if isinstance(p, tuple) and isinstance(c, tuple):
            ratio = f"{p[0] / c[0]:.2f}x"
            if name in caveat:
                ratio += " (see note)"
            else:
                logs.append(math.log(p[0] / c[0]))
        if isinstance(p, tuple):
            spread = f"{100 * (p[2] - p[1]) / p[0]:.0f}%"
        rows.append(f"| {name} | " + " | ".join(cell(name, l) for l in langs) + f" | {ratio} | {spread} |")
    if logs:
        gm = math.exp(sum(logs) / len(logs))
        rows.append(
            "| **geometric mean** (without the marked rows) | "
            + " | ".join("" for _ in langs)
            + f" | **{gm:.2f}x** | |"
        )
    table = "\n".join([head, rule] + rows)
    print(table)
    if args.write:
        desc = dict(BENCHMARKS)
        md = [
            "# Benchmark results",
            "",
            "Generated by `python3 bench/run.py --write` "
            f"on {datetime.date.today().isoformat()}. Median wall-clock seconds of "
            f"{args.runs} runs after a warm-up (lower is better); every program's output was "
            "checked against the PG program's first. The sources are in `bench/<language>/`. "
            "*PG spread* is (slowest - fastest) / median of PG's runs: ratios that differ by "
            "less than it are noise.",
            "",
            table,
            "",
            "Fastest run of each:",
            "",
            "| Benchmark | " + " | ".join(langs) + " |",
            "|---" * (len(langs) + 1) + "|",
        ]
        md += [f"| {n} | " + " | ".join(cell(n, l, True) for l in langs) + " |" for n in names]
        md += ["", "## What each benchmark measures", ""]
        md += [f"- **{n}**: {desc.get(n, '')}" for n in names]
        md += ["", "## Machine and compilers", "", f"- CPU: {cpu()} ({os.cpu_count()} threads)", f"- OS: {platform.platform()}"]
        md += [f"- {l}: `{version(l)}`; {FLAGS[l]}" for l in langs]
        md += [
            "",
            "Each language uses its own standard library where it has one (C has no hash map",
            "or growable string, so its versions are written by hand), its usual release flags,",
            "and no hand-tuned SIMD, threads or custom allocators. PG keeps its safety checks",
            "in release builds; Zig's ReleaseFast removes its own. Timings vary between",
            "machines and runs by a few percent; run the script to reproduce them.",
            "",
            "Notes on single rows:",
            "",
            "- **fib**: GCC infers that `fib` has no side effects and, after inlining it into",
            "  itself, merges the repeated calls (`fib(n - 2)` appears twice), which makes the",
            "  recursion nearly linear. It does this for the shape of C that PG generates (and",
            "  for C written the same way, with the sum in its own statement), not for the",
            "  one-line C version here. Read this row as what GCC makes of each program, not as",
            "  the cost of a call.",
            "- **binarytrees**: PG's runtime keeps freed enum nodes on per-size free lists and",
            "  reuses them (in programs without threads), part of every PG program; the C, C++,",
            "  Rust and Zig versions call the general-purpose allocator for every node, as the",
            "  rules above say. A C version with its own pool or arena would be faster than both.",
            "  Read this row as PG's allocator against `malloc`, not as faster tree code.",
            "- **spectral**: the PG version states the range of its indices as preconditions",
            "  (`requires 0 <= i && i < 1000000 ...`). The verifier proves them at every call",
            "  and then that the index arithmetic cannot overflow, so those overflow checks are",
            "  not compiled; every other check stays.",
            "- **sort**: each language uses its standard sort. C's `qsort` calls the comparison",
            "  through a function pointer; PG's `[Int].sort()` is a merge sort specialized for",
            "  integers; C++'s `std::sort` is an inlined introsort, Rust's `sort` an inlined",
            "  driftsort and Zig's `std.mem.sort` an inlined block sort.",
            "- **pipeline**: the PG version is an iterator chain (`xs.iter().map(f).filter(g)",
            "  .fold(0, h)`), as is the Rust one; C, C++ (`std::accumulate`) and Zig use a loop.",
            "  PG compiles such a chain into one loop over the array. Rust and Zig, both built",
            "  on LLVM, run this loop about twice as fast as GCC runs the C loop, also at -O3;",
            "  PG goes through GCC, so read this row as PG against the C it compiles to.",
            "",
        ]
        with open(os.path.join(BENCH, "RESULTS.md"), "w") as f:
            f.write("\n".join(md))


if __name__ == "__main__":
    main()
