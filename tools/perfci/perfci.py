#!/usr/bin/env python3
"""Performance regressions by instruction count, stable enough for shared CI runners.

Wall-clock times on shared machines vary by 5-10% between runs (bench/awfy/RESULTS.md),
which hides the 1-2% regressions a compiler change can bring. Instruction counts under
`valgrind --tool=cachegrind --cache-sim=no` are deterministic for these programs, so
any change is the compiler's. Each Are-We-Fast-Yet benchmark (`bench/awfy/`) runs at
about a hundredth of its timing iterations; its PG build and the C reference (gcc -O2)
are counted, which also gives a PG / C ratio that does not depend on the machine.

    python3 tools/perfci/perfci.py                       # print counts and PG / C
    python3 tools/perfci/perfci.py --write tools/perfci/baseline.json
    python3 tools/perfci/perfci.py --compare tools/perfci/baseline.json [--threshold 1.0]

`--compare` exits with status 1 if a PG count grew by more than the threshold (percent)
and lists the ones that shrank, so an improvement can be recorded with `--write`.
"""
import argparse, json, pathlib, re, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
AWFY = ROOT / "bench/awfy"
# name: iterations (bench/awfy/run.py uses about 100x more for timing)
BENCH = {
    "bounce": 200, "list": 100, "permute": 100, "queens": 200, "sieve": 300,
    "storage": 20, "towers": 100, "mandelbrot": 1, "nbody": 1, "richards": 5,
}


def count(exe, n):
    p = subprocess.run(["valgrind", "--tool=cachegrind", "--cache-sim=no",
                        "--cachegrind-out-file=/dev/null", str(exe), str(n)],
                       capture_output=True, text=True, timeout=600)
    m = re.search(r"I\s+refs:\s+([\d,]+)", p.stderr)
    if not m:
        raise RuntimeError(f"{exe}: no instruction count\n{p.stderr[-500:]}")
    return int(m.group(1).replace(",", "")), p.stdout.strip()


def git_rev():
    p = subprocess.run(["git", "rev-parse", "--short", "HEAD"], capture_output=True, text=True, cwd=ROOT)
    return p.stdout.strip()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pg", default=str(ROOT / "target/release/pg"))
    ap.add_argument("--only", action="append", default=[])
    ap.add_argument("--write")
    ap.add_argument("--compare")
    ap.add_argument("--threshold", type=float, default=1.0, help="percent")
    ap.add_argument("--no-c", action="store_true")
    a = ap.parse_args()
    names = [n for n in BENCH if not a.only or n in a.only]
    res = {}
    with tempfile.TemporaryDirectory() as d:
        for name in names:
            n = BENCH[name]
            pe = pathlib.Path(d) / f"pg_{name}"
            subprocess.run([a.pg, "build", "--release", str(AWFY / "pg" / f"{name}.pg"), "-o", str(pe)],
                           check=True, capture_output=True)
            pg_ir, pg_out = count(pe, n)
            row = {"iterations": n, "pg": pg_ir}
            if not a.no_c:
                ce = pathlib.Path(d) / f"c_{name}"
                subprocess.run(["gcc", "-O2", str(AWFY / "c" / f"{name}.c"), "-o", str(ce), "-lm"], check=True)
                c_ir, c_out = count(ce, n)
                if c_out != pg_out:
                    print(f"{name}: outputs differ: PG {pg_out!r}, C {c_out!r}")
                    return 2
                row["c"] = c_ir
            res[name] = row
            ratio = f"  PG/C {pg_ir / row['c']:.2f}x" if "c" in row else ""
            print(f"{name:<11} PG {pg_ir:>13,}{'  C ' + format(row['c'], '>13,') if 'c' in row else ''}{ratio}",
                  flush=True)
    if a.write:
        pathlib.Path(a.write).write_text(json.dumps({"compiler": git_rev(), "counts": res}, indent=1) + "\n")
        print(f"wrote {a.write}")
    if a.compare:
        base = json.loads(pathlib.Path(a.compare).read_text())
        worse, better = [], []
        for name, row in res.items():
            b = base["counts"].get(name)
            if not b or b["iterations"] != row["iterations"]:
                continue
            delta = 100.0 * (row["pg"] - b["pg"]) / b["pg"]
            line = f"{name}: {b['pg']:,} -> {row['pg']:,} ({delta:+.2f}%)"
            if delta > a.threshold:
                worse.append(line)
            elif delta < -a.threshold:
                better.append(line)
        print(f"against {a.compare} (compiler {base.get('compiler', '?')}):")
        for l in worse:
            print("  REGRESSION " + l)
        for l in better:
            print("  improvement " + l)
        if not worse and not better:
            print(f"  every count within {a.threshold}%")
        return 1 if worse else 0
    return 0


if __name__ == "__main__":
    sys.exit(main())
