#!/usr/bin/env python3
"""Re-run every solution of corpus/pg_corpus.jsonl against the current compiler.

A solution that passed when the corpus was built and fails now is a breaking change in
the language or the standard library (or a lost proof, for the `verify` set).

    python3 tools/corpus/check.py [-j 4]
"""
import argparse, concurrent.futures as cf, json, pathlib, sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "evals"))
import run as ev  # noqa: E402

ap = argparse.ArgumentParser()
ap.add_argument("-j", type=int, default=4)
ap.add_argument("--pg", default=str(ROOT / "target/release/pg"))
a = ap.parse_args()
recs = [json.loads(l) for l in (ROOT / "corpus/pg_corpus.jsonl").read_text().splitlines()]
tasks = {(st, t["id"]): t for st, ts in ev.SETS.items() for t in ts}


def one(r):
    t = tasks.get((r["set"], r["id"]))
    if t is None:
        return r, "task_removed", ""
    st, codes, log = ev.run_tests(a.pg, r["solution"], r["tests"], t.get("verify"),
                                  spec=t["signature"] if t.get("spec") else None)
    return r, st, " ".join(codes)


bad = 0
with cf.ThreadPoolExecutor(a.j) as ex:
    for r, st, codes in ex.map(one, recs):
        if st != "pass":
            bad += 1
            print(f"{r['set']}/{r['id']} ({r['source']}): {st} {codes}")
print(f"{len(recs)} solutions: {bad} no longer pass")
sys.exit(1 if bad else 0)
