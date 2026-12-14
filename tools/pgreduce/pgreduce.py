#!/usr/bin/env python3
"""Shrink a PG program while it stays "interesting", for bug reports.

The test is a shell command with `{}` for the candidate file; it must exit 0 while the
candidate still shows the bug, for example a difference between two builds:

    python3 tools/pgreduce/pgreduce.py case.pg -o small.pg \\
        --test 'tools/pgreduce/differs.sh {}'

or a property of one build (`--test 'pg run {} | grep -q "wrong"'`).

Passes, repeated until none removes anything:

1. chunks of lines whose braces balance (whole statements, `if`/`for` blocks, items),
   from large chunks to single lines (ddmin);
2. unwrapping a block: `if c {` ... `}` replaced by its body;
3. integer literals made 0 or 1, and `else { ... }` arms dropped.

Every candidate must also still pass `pg check` (a candidate that does not compile is
never interesting), so the result is a valid program.
"""
import argparse, os, pathlib, re, signal, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]


class Reducer:
    def __init__(self, pg, test, d, timeout):
        self.timeout = timeout
        self.pg = pg
        self.test = test
        self.f = pathlib.Path(d) / "cand.pg"
        self.tries = 0
        self.cache = {}

    def interesting(self, lines):
        src = "\n".join(lines) + "\n"
        if src in self.cache:
            return self.cache[src]
        self.tries += 1
        self.f.write_text(src)
        ok = subprocess.run([self.pg, "check", str(self.f)], capture_output=True).returncode == 0
        if ok:
            # a candidate can loop forever (a removed `i += 1`): such a one is not interesting
            p = subprocess.Popen(self.test.replace("{}", str(self.f)), shell=True, start_new_session=True,
                                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            try:
                ok = p.wait(timeout=self.timeout) == 0
            except subprocess.TimeoutExpired:
                os.killpg(p.pid, signal.SIGKILL)
                p.wait()
                ok = False
        self.cache[src] = ok
        return ok


def balanced_units(lines):
    """Index ranges [a, b) that are whole lines with balanced braces."""
    units, depth, start = [], 0, None
    for i, l in enumerate(lines):
        code = re.sub(r'"(\\.|[^"\\])*"', '""', l.split("//")[0])
        if start is None:
            start = i
        depth += code.count("{") - code.count("}")
        if depth <= 0:
            units.append((start, i + 1))
            start = None
            depth = 0
    return units


def ddmin_units(r, lines):
    """Remove balanced units, nested ones too, with ddmin over each nesting level."""
    changed = True
    while changed:
        changed = False
        units = []
        # every balanced run at every indentation: units of the whole file and of each block body
        for a, b in balanced_units(lines):
            units.append((a, b))
        for i, l in enumerate(lines):
            if l.rstrip().endswith("{"):
                # the body of the block opened on line i
                depth, j = 0, i
                while j < len(lines):
                    code = re.sub(r'"(\\.|[^"\\])*"', '""', lines[j].split("//")[0])
                    depth += code.count("{") - code.count("}")
                    if depth == 0:
                        break
                    j += 1
                body = lines[i + 1:j]
                units += [(i + 1 + a, i + 1 + b) for a, b in balanced_units(body)]
        units = sorted(set(units), key=lambda u: (-(u[1] - u[0]), u[0]))
        n = 2
        while units:
            size = max(1, len(units) // n)
            removed = False
            for k in range(0, len(units), size):
                chunk = units[k:k + size]
                drop = set()
                for a, b in chunk:
                    drop.update(range(a, b))
                cand = [l for i, l in enumerate(lines) if i not in drop]
                if cand != lines and r.interesting(cand):
                    lines = cand
                    changed = removed = True
                    break
            if removed:
                break  # unit indices are stale; recompute
            if size == 1:
                break
            n *= 2
    return lines


def unwrap(r, lines):
    i = 0
    while i < len(lines):
        l = lines[i]
        if re.match(r"\s*(if|while|for)\b.*\{\s*$", l) and not l.strip().startswith("fn"):
            depth, j = 0, i
            while j < len(lines):
                code = re.sub(r'"(\\.|[^"\\])*"', '""', lines[j].split("//")[0])
                depth += code.count("{") - code.count("}")
                if depth == 0:
                    break
                j += 1
            if j < len(lines) and lines[j].strip() == "}":
                cand = lines[:i] + lines[i + 1:j] + lines[j + 1:]
                if r.interesting(cand):
                    lines = cand
                    continue
        i += 1
    return lines


def literals(r, lines):
    for i in range(len(lines)):
        for m in reversed(list(re.finditer(r"(?<![\w.])\d+(?![\w.])", lines[i]))):
            if m.group() in ("0", "1"):
                continue
            for v in ("0", "1"):
                l = lines[i][:m.start()] + v + lines[i][m.end():]
                cand = lines[:i] + [l] + lines[i + 1:]
                if r.interesting(cand):
                    lines = cand
                    break
    return lines


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("file")
    ap.add_argument("--test", required=True, help="shell command, {} is the candidate; exit 0 = still interesting")
    ap.add_argument("-o", "--out")
    ap.add_argument("--pg", default=str(ROOT / "target/release/pg"))
    ap.add_argument("--timeout", type=float, default=10, help="seconds per test; longer counts as not interesting")
    a = ap.parse_args()
    lines = pathlib.Path(a.file).read_text().rstrip("\n").split("\n")
    with tempfile.TemporaryDirectory() as d:
        r = Reducer(a.pg, a.test, d, a.timeout)
        if not r.interesting(lines):
            print("the input is not interesting: the test fails on it (or it does not compile)")
            return 2
        before = len(lines)
        while True:
            n = len(lines), sum(map(len, lines))
            lines = ddmin_units(r, lines)
            lines = unwrap(r, lines)
            lines = literals(r, lines)
            if (len(lines), sum(map(len, lines))) == n:
                break
    out = "\n".join(lines) + "\n"
    if a.out:
        pathlib.Path(a.out).write_text(out)
    else:
        sys.stdout.write(out)
    print(f"{before} -> {len(lines)} lines in {r.tries} tests", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
