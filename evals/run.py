#!/usr/bin/env python3
"""PG-Eval harness.

    python3 evals/run.py check-tasks                 # references pass their hidden tests
    python3 evals/run.py prompt [--card] > p.md      # the task sheet given to an agent
    python3 evals/run.py score DIR [--json out.json] # score DIR/<task id>.pg solutions

A solution passes when the file made of the solution followed by the task's
hidden tests type-checks and `pg test` passes. Failures are classified as
compile errors (with their codes) or test failures.
"""
import argparse, json, pathlib, re, subprocess, sys, tempfile

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent
sys.path.insert(0, str(HERE))
import tasks as _easy  # noqa: E402
import tasks_hard as _hard  # noqa: E402
import tasks_holdout as _holdout  # noqa: E402
import tasks_verify as _verify  # noqa: E402
SETS = {"easy": _easy.TASKS, "hard": _hard.TASKS, "holdout": _holdout.TASKS, "verify": _verify.TASKS}
TASKS = SETS["easy"]


def norm(text):
    return " ".join(text.split())


def spec_kept(code, header):
    """The solution contains the task's header (signature and contract) unchanged."""
    name = re.match(r"fn (\w+)", header).group(1)
    m = re.search(r"^fn %s\b.*?(?=\n\{|\{\s*$)" % re.escape(name), code, re.S | re.M)
    return bool(m) and norm(m.group(0)) == norm(header)


def all_proved(out, name):
    """Every obligation of NAME is proved; at least one `ensures` is."""
    mine = [l for l in out.splitlines()
            if re.search(r"\((?:return from|on entry in|after an iteration in|termination in|refinement in) %s\)" % re.escape(name), l)]
    return bool(mine) and all(l.split()[0] == "proved" for l in mine) and \
        any(" ensures " in l for l in mine)


def run_tests(pg, code, tests, verify=None, fix=False, spec=None, habits=False):
    if habits:
        # condition "+ habits": tools/habits/fix_habits.py (prototype fix edits), no agent
        sys.path.insert(0, str(ROOT / "tools/habits"))
        import fix_habits
        code, _ = fix_habits.fix(code, pg)
    if spec and not spec_kept(code, spec):
        return "spec_changed", [], ""
    with tempfile.TemporaryDirectory() as d:
        f = pathlib.Path(d) / "sol.pg"
        if fix:
            # condition "+ pg fix": the compiler's machine-applicable fixes, applied to
            # the solution alone (not to the hidden tests), with no agent in the loop
            f.write_text(code)
            subprocess.run([pg, "fix", str(f)], capture_output=True, text=True, timeout=120)
            code = f.read_text()
        f.write_text(code.rstrip() + "\n\n" + tests + "\n")
        c = subprocess.run([pg, "check", "--json", str(f)], capture_output=True, text=True, timeout=120)
        if c.returncode != 0:
            codes = sorted(set(re.findall(r'"code"\s*:\s*"(E\d+)"', c.stdout)))
            return "compile_error", codes, c.stdout[-2000:]
        t = subprocess.run([pg, "test", str(f)], capture_output=True, text=True, timeout=300,
                           env={"PG_NO_PROPERTIES": "1", "PATH": "/usr/bin:/bin:/usr/local/bin"})
        if t.returncode != 0:
            return "test_fail", [], (t.stdout + t.stderr)[-2000:]
        if spec:
            v = subprocess.run([pg, "verify", str(f)], capture_output=True, text=True, timeout=120)
            name = re.match(r"fn (\w+)", spec).group(1)
            if not all_proved(v.stdout, name):
                return "not_proved", [], v.stdout[-2000:]
        if verify:
            v = subprocess.run([pg, "verify", str(f)], capture_output=True, text=True, timeout=120)
            if not re.search(r"proved\s+\S+\s+ensures .*\(return from %s\)" % re.escape(verify), v.stdout):
                return "not_proved", [], v.stdout[-2000:]
        return "pass", [], ""


def cmd_check(a):
    bad = 0
    for t in TASKS:
        st, codes, log = run_tests(a.pg, t["reference"], t["tests"], t.get("verify"), spec=t["signature"] if t.get("spec") else None)
        if st != "pass":
            bad += 1
            print(f"FAIL {t['id']}: {st} {codes}\n{log}")
    print(f"{len(TASKS)} tasks: {bad} references fail")
    return 1 if bad else 0


def cmd_prompt(a):
    out = ["# PG tasks", "",
           "Write each function below in the PG programming language. For task ID, write a file",
           "`ID.pg` that contains the function with exactly the signature given, plus any types or",
           "helper functions it needs. Do not write `fn main` or tests: hidden tests are appended to",
           "your file and run with `pg test`.", ""]
    if a.skill:
        body = (ROOT / "skills/pg/SKILL.md").read_text().split("---", 2)[2]
        out += ["## PG skill", "", body.strip(), ""]
    if a.card or a.skill:
        out += ["## PG reference card", "", (ROOT / "docs/CARD.md").read_text(), ""]
    out.append("## Tasks")
    for t in TASKS:
        out += ["", f"### {t['id']}", "", t["prompt"], "", "```pg", t["signature"], "```"]
        if t.get("verify"):
            out += ["", f"(`pg verify` must report the postcondition of `{t['verify']}` as proved.)"]
    print("\n".join(out))
    return 0


def cmd_score(a):
    d = pathlib.Path(a.dir)
    res = {}
    for t in TASKS:
        f = d / f"{t['id']}.pg"
        if not f.exists():
            res[t["id"]] = dict(status="missing", codes=[])
            continue
        st, codes, log = run_tests(a.pg, f.read_text(), t["tests"], t.get("verify"), a.fix,
                                   spec=t["signature"] if t.get("spec") else None, habits=a.habits)
        res[t["id"]] = dict(status=st, codes=codes, log=log)
    n = len(TASKS)
    p = sum(r["status"] == "pass" for r in res.values())
    ce = sum(r["status"] == "compile_error" for r in res.values())
    np_ = sum(r["status"] == "not_proved" for r in res.values())
    tf = sum(r["status"] == "test_fail" for r in res.values())
    sc = sum(r["status"] == "spec_changed" for r in res.values())
    for k, r in res.items():
        print(f"{k:16} {r['status']:14} {' '.join(r['codes'])}")
    print(f"pass {p}/{n} ({100 * p / n:.1f}%), compile errors {ce}, test failures {tf}, not proved {np_}" + (f", spec changed {sc}" if sc else ""))
    if a.json:
        pathlib.Path(a.json).write_text(json.dumps(dict(pass_=p, n=n, results=res), indent=1))
    return 0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--pg", default=str(ROOT / "target/release/pg"))
    ap.add_argument("--set", default="easy", choices=sorted(SETS))
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("check-tasks")
    pp = sub.add_parser("prompt")
    pp.add_argument("--card", action="store_true")
    pp.add_argument("--skill", action="store_true", help="skills/pg/SKILL.md, then the card")
    sp = sub.add_parser("score")
    sp.add_argument("dir")
    sp.add_argument("--json")
    sp.add_argument("--fix", action="store_true", help="apply `pg fix` to each solution first")
    sp.add_argument("--habits", action="store_true", help="apply tools/habits/fix_habits.py to each solution first")
    a = ap.parse_args()
    global TASKS
    TASKS = SETS[a.set]
    return {"check-tasks": cmd_check, "prompt": cmd_prompt, "score": cmd_score}[a.cmd](a)


if __name__ == "__main__":
    sys.exit(main())
