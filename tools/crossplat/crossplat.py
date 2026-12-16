#!/usr/bin/env python3
"""Run the programs of tests/run on other platforms from a Linux x86-64 machine.

For each target whose tools are installed, every program is turned into C with
`pg emit-c`, cross-compiled with the runtime as it is, and

- aarch64 Linux (`aarch64-linux-gnu-gcc`, run under `qemu-aarch64`): run, and its output
  compared with the `.out` file exactly as `tests/e2e.rs` does (`#panic` marks an
  expected panic);
- Windows x86-64 (`x86_64-w64-mingw32-gcc`): compiled and linked as `pg build` does on
  Windows (`-lws2_32 -static`); run too when `--wine` is given and wine works.

This is not a substitute for CI on real machines (no macOS here, and an emulator hides
timing and memory-model differences); it catches code that does not build or behaves
differently on another architecture or C library.

    python3 tools/crossplat/crossplat.py            # every target found
    python3 tools/crossplat/crossplat.py --release  # -O2 instead of -O0
    sudo apt-get install gcc-aarch64-linux-gnu qemu-user gcc-mingw-w64-x86-64
"""

import argparse
import concurrent.futures as cf
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]

TARGETS = {
    "aarch64-linux": dict(cc="aarch64-linux-gnu-gcc", run=["qemu-aarch64"], libs=["-lm", "-static"]),
    "windows-x86_64": dict(cc="x86_64-w64-mingw32-gcc", run=None, libs=["-lm", "-lws2_32", "-static"]),
}


def check(pg, target, t, prog, tmp, opt, wine):
    name = prog.stem
    expected = prog.with_suffix(".out").read_bytes().decode() if prog.with_suffix(".out").exists() else ""
    c = tmp / f"{name}-{target}.c"
    exe = tmp / f"{name}-{target}{'.exe' if 'windows' in target else ''}"
    e = subprocess.run([pg, "emit-c", str(prog)], capture_output=True, text=True, cwd=ROOT)
    if e.returncode != 0:
        return None
    c.write_text(e.stdout)
    native = prog.with_suffix(".c")
    cmd = [t["cc"], "-std=gnu11", "-w", opt, "-ffp-contract=off", "-pthread", str(c)]
    if native.exists():
        cmd.append(str(native))
    cmd += ["-o", str(exe)] + t["libs"]
    b = subprocess.run(cmd, capture_output=True, text=True)
    if b.returncode != 0:
        return f"{name}: does not build for {target}\n{b.stderr[-1500:]}"
    run = t["run"] or (wine if "windows" in target else None)
    if not run:
        return ""
    stdin = prog.with_suffix(".in")
    try:
        r = subprocess.run(
            run + [str(exe)],
            stdin=open(stdin) if stdin.exists() else subprocess.DEVNULL,
            capture_output=True,
            cwd=ROOT,
            timeout=120,
        )
    except subprocess.TimeoutExpired:
        return f"{name}: timed out on {target}"
    out = r.stdout.decode(errors="replace")
    panic = "#panic" in expected
    if out.replace("#panic\n", "") != expected.replace("#panic\n", "") or (
        not panic and r.returncode != 0
    ):
        return f"{name}: differs on {target} (exit {r.returncode})\n--- expected\n{expected}--- got\n{out}--- stderr\n{r.stderr.decode(errors='replace')[-800:]}"
    return ""


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pg", default=str(ROOT / "target/release/pg"))
    ap.add_argument("--release", action="store_true")
    ap.add_argument("--wine", action="store_true", help="also run the Windows builds under wine")
    ap.add_argument("-j", type=int, default=os.cpu_count() or 2)
    ap.add_argument("names", nargs="*")
    args = ap.parse_args()
    wine = None
    if args.wine:
        w = shutil.which("wine") or shutil.which("wine64") or "/usr/lib/wine/wine64"
        wine = [w] if os.path.exists(w) else None
    progs = sorted((ROOT / "tests/run").glob("*.pg"))
    if args.names:
        progs = [p for p in progs if p.stem in args.names]
    opt = "-O2" if args.release else "-O0"
    tmp = pathlib.Path(tempfile.mkdtemp(prefix="pg-crossplat-"))
    total_fail = 0
    for target, t in TARGETS.items():
        if not shutil.which(t["cc"]) or (t["run"] and not shutil.which(t["run"][0])):
            print(f"{target}: skipped ({t['cc']} or its runner not found)")
            continue
        with cf.ThreadPoolExecutor(args.j) as ex:
            res = list(ex.map(lambda p: check(args.pg, target, t, p, tmp, opt, wine), progs))
        done = [r for r in res if r is not None]
        fails = [r for r in done if r]
        ran = "built and ran" if (t["run"] or wine) else "built"
        print(f"{target}: {len(done)} programs {ran}, {len(fails)} failures")
        for f in fails:
            print(f)
        total_fail += len(fails)
    shutil.rmtree(tmp, ignore_errors=True)
    sys.exit(1 if total_fail else 0)


if __name__ == "__main__":
    main()
