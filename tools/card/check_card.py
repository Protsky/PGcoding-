#!/usr/bin/env python3
"""Check docs/CARD.md: at most 8 KiB, and every ```pg block type-checks, runs
(when it has a main) and passes its tests (when it has test blocks).

    python3 tools/card/check_card.py [--pg target/release/pg]
"""
import argparse, pathlib, re, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
LIMIT = 8 * 1024

ap = argparse.ArgumentParser()
ap.add_argument("--pg", default=str(ROOT / "target/release/pg"))
ap.add_argument("--card", default=str(ROOT / "docs/CARD.md"))
a = ap.parse_args()
text = pathlib.Path(a.card).read_text()
bad = 0
size = len(text.encode())
if size > LIMIT:
    print(f"FAIL size {size} bytes > {LIMIT}")
    bad += 1
skill = ROOT / "skills/pg/reference/CARD.md"
if pathlib.Path(a.card).resolve() == (ROOT / "docs/CARD.md").resolve() and skill.read_text() != text:
    print("FAIL skills/pg/reference/CARD.md differs from docs/CARD.md (copy it)")
    bad += 1
blocks = re.findall(r"```pg\n(.*?)```", text, re.S)
with tempfile.TemporaryDirectory() as d:
    for i, b in enumerate(blocks):
        f = pathlib.Path(d) / f"block{i}.pg"
        f.write_text(b)
        steps = [["check"]]
        if "fn main" in b:
            steps.append(["run"])
        if re.search(r'^test "', b, re.M):
            steps.append(["test"])
        for s in steps:
            p = subprocess.run([a.pg] + s + [str(f)], capture_output=True, text=True, timeout=120)
            if p.returncode != 0:
                bad += 1
                print(f"FAIL block {i} `pg {s[0]}`:\n{p.stdout}{p.stderr}")
# claims of the "Rules that differ" table: ok_*.pg must run, E*.pg must give that code
for f in sorted((ROOT / "tools/card/claims").glob("*.pg")):
    if f.name.startswith("ok_"):
        p = subprocess.run([a.pg, "run", str(f)], capture_output=True, text=True, timeout=120)
        if p.returncode != 0:
            bad += 1
            print(f"FAIL claim {f.name}:\n{p.stdout}{p.stderr}")
    else:
        code = f.stem
        p = subprocess.run([a.pg, "check", "--json", str(f)], capture_output=True, text=True, timeout=120)
        if f'"{code}"' not in p.stdout:
            bad += 1
            print(f"FAIL claim {f.name}: no {code} in\n{p.stdout}{p.stderr}")
print(f"{len(blocks)} blocks, {size} bytes: {bad} failures")
sys.exit(1 if bad else 0)
