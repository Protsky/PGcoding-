#!/usr/bin/env python3
"""Build corpus/pg_corpus.jsonl: PG solutions filtered by the compiler (MultiPL-T style).

Sources: the reference solution of every PG-Eval task, and every agent solution in the
given directories that passes the task's hidden tests (and, for the verification set,
keeps the contract and is fully proved). Identical solutions (up to white space) are kept
once. Each record: set, task id, prompt, signature, solution, tests, source
(`reference` or the run's label), and the `pg verify` lines of the solution.

    python3 tools/corpus/build.py LABEL=SET:DIR ...   # e.g. hard-C-sonnet=hard:/tmp/x/HC
"""
import json, pathlib, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "evals"))
import run as ev  # noqa: E402

PG = str(ROOT / "target/release/pg")


def verify_lines(code):
    with tempfile.TemporaryDirectory() as d:
        f = pathlib.Path(d) / "s.pg"
        f.write_text(code)
        p = subprocess.run([PG, "verify", str(f)], capture_output=True, text=True, timeout=120)
        return [" ".join(l.split()[:1] + l.split()[2:]) for l in p.stdout.splitlines()
                if l.strip().startswith(("proved", "runtime"))]


def main():
    runs = []
    for arg in sys.argv[1:]:
        label, rest = arg.split("=", 1)
        st, d = rest.split(":", 1)
        runs.append((label, st, pathlib.Path(d)))
    seen, out = set(), []
    stats = {}
    for st, tasks in ev.SETS.items():
        for t in tasks:
            cands = [("reference", t["reference"])]
            for label, rst, d in runs:
                if rst == st and (d / f"{t['id']}.pg").exists():
                    cands.append((label, (d / f"{t['id']}.pg").read_text()))
            for src, code in cands:
                key = (st, t["id"], " ".join(code.split()))
                if key in seen:
                    continue
                status, _, _ = ev.run_tests(PG, code, t["tests"], t.get("verify"),
                                            spec=t["signature"] if t.get("spec") else None)
                stats[(st, status)] = stats.get((st, status), 0) + 1
                if status != "pass":
                    continue
                seen.add(key)
                out.append(dict(set=st, id=t["id"], prompt=t["prompt"], signature=t["signature"],
                                solution=code.strip(), tests=t["tests"], source=src,
                                verify=verify_lines(code)))
    dst = ROOT / "corpus/pg_corpus.jsonl"
    dst.write_text("".join(json.dumps(r) + "\n" for r in out))
    for (st, status), n in sorted(stats.items()):
        print(f"{st:8} {status:14} {n}")
    print(f"{len(out)} solutions for {len({(r['set'], r['id']) for r in out})} tasks -> {dst.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
