"""Compare `rex cases` output with the oracle's, case by case.

    python3 compare.py cases.jsonl want.txt got.txt     prints differences, exit 1 if any

A case marked "g": false (a group inside a repetition) compares only each match's own
span, and the sub result only when the replacement names no group.
"""
import json, re, sys

DEC = json.JSONDecoder()

def split(line):
    """(spans, sub result or None) of one answer line; ERR and SKIP stand alone."""
    if line in ("ERR", "SKIP"):
        return line, None
    spans, end = DEC.raw_decode(line)
    rest = line[end:].strip()
    return spans, (rest or None)

def main():
    cases = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
    want = open(sys.argv[2]).read().split("\n")
    got = open(sys.argv[3]).read().split("\n")
    bad = skipped = 0
    for i, c in enumerate(cases):
        w = want[i]
        g = got[i] if i < len(got) else "<missing>"
        if w == "SKIP":
            skipped += 1
            continue
        if not c.get("g", True) and w != "ERR" and g not in ("ERR", "<missing>"):
            (ws, wr), (gs, gr) = split(w), split(g)
            ws, gs = [m[:2] for m in ws], [m[:2] for m in gs]
            if re.search(r"\\[1-9]|\\g<", c.get("r", "")):
                wr = gr = None
            same = ws == gs and wr == gr
        else:
            same = w == g
        if not same:
            bad += 1
            if bad <= 20:
                print(json.dumps(c, ensure_ascii=False))
                print("  want:", w)
                print("  got: ", g)
    print(f"{len(cases)} cases, {skipped} skipped, {bad} differences")
    sys.exit(1 if bad else 0)

main()
