#!/usr/bin/env python3
"""Differential testing of the PG compiler across build configurations.

Every program in tests/run (and examples/) is built and run under several
configurations: debug and release, gcc and clang, moves off, several C units,
and AddressSanitizer + UBSan on the release C. Each run's stdout must match
the program's .out file (or, for programs without one, the first
configuration's output); programs whose .out contains "#panic" must exit with
a failure, and a sanitizer report is always a failure.

The CI suite runs tests/run only in the default debug configuration, so this
catches bugs that appear only with optimisation, a different C compiler, or
memory errors that do not change the output.

    python3 tools/difftest/difftest.py [--pg target/release/pg] [--only NAME] [-j N] [--keep DIR]
"""
import argparse, concurrent.futures as cf, os, pathlib, shutil, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]

def configs(have_clang):
    c = [
        ("debug", [], {}),
        ("release", ["--release"], {}),
        ("release-nomoves", ["--release", "--no-moves"], {}),
        ("release-units4", ["--release"], {"PG_UNITS": "4", "PG_NO_CACHE": "1"}),
        ("release-nocontracts", ["--release", "--no-contracts"], {}),
    ]
    if have_clang:
        c += [("debug-clang", ["--cc", "clang"], {}),
              ("release-clang", ["--release", "--cc", "clang"], {})]
    return c

def run(cmd, env=None, stdin=None, timeout=120, cwd=None):
    e = dict(os.environ)
    e.update(env or {})
    try:
        p = subprocess.run(cmd, env=e, stdin=stdin, capture_output=True, timeout=timeout, cwd=cwd)
        return p.returncode, p.stdout.decode("utf-8", "replace"), p.stderr.decode("utf-8", "replace")
    except subprocess.TimeoutExpired:
        return "timeout", "", "timeout"

def norm(s):
    return s.replace("#panic\n", "")

def keep_case(pg, prog, name, keep):
    """Saves the C and the program of a failing configuration under KEEP/<program>/<name>."""
    cfg = {n: (f, e) for n, f, e in configs(True)}.get(name)
    if not keep or cfg is None:
        return
    flags, env = cfg
    d = pathlib.Path(keep) / prog.stem
    d.mkdir(parents=True, exist_ok=True)
    _, c, _ = run([pg, "emit-c"] + flags + [str(prog)], env)
    (d / f"{name}.c").write_text(c)
    run([pg, "build"] + flags + ["-o", str(d / name), str(prog)], dict(env, PG_NO_CACHE="1"))

def check_one(pg, prog, cfgs, sanitize, cc, keep=None):
    expected_path = prog.with_suffix(".out")
    expected = expected_path.read_bytes().decode() if expected_path.exists() else None
    stdin_path = prog.with_suffix(".in")
    native = prog.with_suffix(".c")
    expect_panic = expected is not None and "#panic" in expected
    failures, ref = [], None
    for name, flags, env in cfgs:
        if expect_panic and "--no-contracts" in flags:
            continue  # the panic may be the contract this configuration drops
        cmd = [pg, "run"] + flags
        if native.exists():
            cmd += ["--link", str(native)]
        cmd.append(str(prog))
        stdin = open(stdin_path) if stdin_path.exists() else subprocess.DEVNULL
        code, out, err = run(cmd, env, stdin)
        if ref is None and expected is None:
            ref = out
        want = norm(expected) if expected is not None else ref
        ok = out == want and (expect_panic or code == 0) and "Sanitizer" not in err
        if expect_panic and code == 0:
            ok = False
        if not ok:
            failures.append((name, code, out, err))
            keep_case(pg, prog, name, keep)
    if sanitize:
        with tempfile.TemporaryDirectory() as d:
            c = pathlib.Path(d) / "p.c"
            code, out, err = run([pg, "emit-c", "--release", str(prog)])
            if code != 0:
                failures.append(("asan-emit", code, out, err))
            else:
                c.write_text(out)
                exe = pathlib.Path(d) / "p"
                bc = [cc, "-std=gnu11", "-w", "-O1", "-g", "-fsanitize=address,undefined",
                      "-fno-sanitize-recover=undefined", str(c)] + ([str(native)] if native.exists() else []) + \
                     ["-o", str(exe), "-lm", "-pthread"]
                code, o2, e2 = run(bc)
                if code != 0:
                    failures.append(("asan-build", code, o2, e2[-2000:]))
                else:
                    stdin = open(stdin_path) if stdin_path.exists() else subprocess.DEVNULL
                    # a panic caught with __catch_panic leaves the panicking frames' memory
                    # (as a panic that ends the program does): not a leak to report
                    caught = "__catch_panic(" in prog.read_text()
                    env = {"ASAN_OPTIONS": "detect_leaks=%d" % (0 if expect_panic or caught else 1)}
                    code, o3, e3 = run([str(exe)], env, stdin)
                    want = norm(expected) if expected is not None else ref
                    if o3 != want or "Sanitizer" in e3 or "runtime error" in e3 or (code != 0 and not expect_panic):
                        failures.append(("release-asan-ubsan", code, o3, e3[-3000:]))
    return prog, failures

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pg", default=str(ROOT / "target/release/pg"))
    ap.add_argument("--only", action="append", default=[])
    ap.add_argument("--dir", action="append", default=[], help="test the .pg files of DIR instead")
    ap.add_argument("--no-sanitize", action="store_true")
    ap.add_argument("-j", type=int, default=os.cpu_count() or 2)
    ap.add_argument("--keep", help="save the C and the program of each failing configuration here")
    a = ap.parse_args()
    have_clang = shutil.which("clang") is not None
    cc = "gcc" if shutil.which("gcc") else "cc"  # clang here may lack the sanitizer runtimes
    # examples that need arguments or files are skipped: they have no .out
    progs = sorted((ROOT / "tests/run").glob("*.pg")) + [
        p for p in sorted((ROOT / "examples").glob("*.pg")) if p.name != "csvstat.pg"]
    if a.dir:
        progs = [p for d in a.dir for p in sorted(pathlib.Path(d).glob("*.pg"))]
    if a.only:
        progs = [p for p in progs if any(o in p.name for o in a.only)]
    cfgs = configs(have_clang)
    bad = 0
    with cf.ThreadPoolExecutor(a.j) as ex:
        futs = [ex.submit(check_one, a.pg, p, cfgs, not a.no_sanitize, cc, a.keep) for p in progs]
        for f in cf.as_completed(futs):
            prog, fails = f.result()
            for name, code, out, err in fails:
                bad += 1
                print(f"FAIL {prog} [{name}] exit={code}")
                print("  stdout:", out[-600:].replace("\n", "\n          "))
                print("  stderr:", err[-1500:].replace("\n", "\n          "))
    print(f"{len(progs)} programs x {len(cfgs) + (0 if a.no_sanitize else 1)} configurations: {bad} failures")
    sys.exit(1 if bad else 0)

if __name__ == "__main__":
    main()
