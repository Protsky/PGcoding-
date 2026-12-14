#!/usr/bin/env python3
"""Check the ```pg blocks of the documentation.

Each block is tried as a whole file, then with its loose statements moved into
`fn main(io: Io)` (items stay at top level). A block that still does not
type-check is reported with the first diagnostic. Blocks that are meant to
fail (ERRORS.md shows wrong code next to its fix) or that use names defined
elsewhere carry a marker in the line before the fence:
`<!-- pg-doc: error E0xxx -->` or `<!-- pg-doc: skip -->`; without markers
this tool reports them, and a person decides.

    python3 tools/doctest/doctest.py [FILES...]   (default: README.md docs/*.md)
"""
import pathlib, re, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
PG = str(ROOT / "target/release/pg")
ITEM = re.compile(r"^(pub\s+)?(fn|struct|enum|trait|impl|type|const|import|test|@|///|//|extern|unsafe)\b|^@")


def split(block):
    items, stmts, depth, cur_item = [], [], 0, None
    for line in block.splitlines():
        if depth == 0:
            cur_item = bool(ITEM.match(line)) or (line.strip() == "" and cur_item)
        (items if cur_item else stmts).append(line)
        depth += line.count("{") - line.count("}") + line.count("(") - line.count(")") \
            + line.count("[") - line.count("]")
        depth = max(depth, 0)
    return "\n".join(items), "\n".join(stmts)


def check(src):
    with tempfile.TemporaryDirectory() as d:
        f = pathlib.Path(d) / "doc.pg"
        f.write_text(src)
        p = subprocess.run([PG, "check", str(f)], capture_output=True, text=True, timeout=60)
        return p.returncode == 0, (p.stdout + p.stderr)


def main():
    files = [pathlib.Path(a) for a in sys.argv[1:]] or [ROOT / "README.md"] + sorted((ROOT / "docs").glob("*.md"))
    total = ok = 0
    report = []
    for f in files:
        text = f.read_text()
        for m in re.finditer(r"(?:<!-- pg-doc: ([^>]*) -->\n)?```pg\n(.*?)```", text, re.S):
            marker, block = m.group(1), m.group(2)
            line = text[:m.start(2)].count("\n") + 1
            if marker and marker.strip() == "skip":
                continue
            total += 1
            good, out = check(block)
            if not good:
                items, stmts = split(block)
                if stmts.strip():
                    wrapped = items + "\n\nfn main(io: Io) {\n" + \
                        "\n".join("    " + l for l in stmts.splitlines()) + "\n}\n"
                    good, out2 = check(wrapped)
                    if not good:
                        out = out2
            want = marker.split()[1] if marker and marker.startswith("error") else None
            if want:
                good = (not good) and want in out
            if good:
                ok += 1
            else:
                first = next((l for l in out.splitlines() if l.startswith("error")), out[:200])
                report.append(f"{f.relative_to(ROOT)}:{line}: {first}")
    print("\n".join(report))
    print(f"{ok}/{total} documentation blocks check")
    return 0 if ok == total else 1


if __name__ == "__main__":
    sys.exit(main())
