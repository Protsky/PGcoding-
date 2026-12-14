#!/usr/bin/env python3
"""vacuity: find contracts that are proved but say nothing.

A proof is only as good as its specification. Two kinds of contract pass `pg verify`
without constraining the program, and both are easy for a person or an agent to write:

  vacuous precondition   the `requires` clauses contradict each other (or the body never
                         returns), so every `ensures` is proved. Detected by adding
                         `ensures false` to the function: if that is proved too, nothing
                         the function promises means anything.
  body-blind ensures     the `ensures` clause follows from the `requires` clauses and the
                         types alone, so it would be proved for any body. Detected by
                         replacing the body with a call whose result the verifier cannot
                         know: an `ensures` that is still proved does not test the body.

Each function is checked on its own copy of the file (a contradiction in one function
must not leak into its callers).

    python3 tools/vacuity/vacuity.py FILE.pg ... [--pg target/release/pg]

Exit status 1 if any finding. A finding is not always a mistake (`ensures result >= 0`
on a function returning `Nat` restates the type), but it never counts as evidence that
the body is right.
"""
import argparse, pathlib, re, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
FN = re.compile(r"^([ \t]*)(?:pub\s+)?fn\s+(\w+)", re.M)
PROVED = re.compile(r"^\s*proved\s+\S+\s+(ensures .*) \(return from ([\w.:]+)\)\s*$", re.M)

HAVOC = """

fn pg_vacuity_havoc(inout k: {T}) -> {T} {
    k
}
"""


def skip_string(src, i):
    """i is at an opening quote; return the index after the closing quote."""
    i += 1
    depth = 0
    while i < len(src):
        c = src[i]
        if c == "\\":
            i += 2
            continue
        if c == "{":
            depth += 1
        elif c == "}":
            depth -= 1
        elif c == '"' and depth == 0:
            return i + 1
        elif c == '"':
            i = skip_string(src, i)
            continue
        i += 1
    return i


def skip_comment(src, i):
    j = src.find("\n", i)
    return len(src) if j < 0 else j


def functions(src):
    """Yield dicts: name, header (signature + clauses), body_open, body_close, ret."""
    for m in FN.finditer(src):
        i = m.end()
        paren = 0
        open_at = None
        while i < len(src):
            c = src[i]
            if c == '"':
                i = skip_string(src, i)
                continue
            if src.startswith("//", i):
                i = skip_comment(src, i)
                continue
            if c in "([":
                paren += 1
            elif c in ")]":
                paren -= 1
            elif c == "{" and paren == 0:
                open_at = i
                break
            elif c == ";" or (c == "\n" and FN.match(src, i + 1)):
                break
            i += 1
        if open_at is None:
            continue
        depth = 0
        i = open_at
        close_at = None
        while i < len(src):
            c = src[i]
            if c == '"':
                i = skip_string(src, i)
                continue
            if src.startswith("//", i):
                i = skip_comment(src, i)
                continue
            if c == "{":
                depth += 1
            elif c == "}":
                depth -= 1
                if depth == 0:
                    close_at = i
                    break
            i += 1
        if close_at is None:
            continue
        header = src[m.start():open_at]
        sig_end = header.rfind(")")
        clauses = header[sig_end + 1:]
        ret = ""
        if "->" in clauses:
            ret = re.split(r"\b(?:requires|ensures|decreases)\b", clauses.split("->", 1)[1])[0].strip()
        yield {
            "name": m.group(2),
            "indent": m.group(1).replace("\n", ""),
            "start": m.start(),
            "open": open_at,
            "close": close_at,
            "requires": bool(re.search(r"\brequires\b", clauses)),
            "ensures": bool(re.search(r"\bensures\b", clauses)),
            "ret": ret,
            "line": src.count("\n", 0, m.start()) + 1,
        }


def int_like(ret, aliases):
    seen = set()
    while ret in aliases and ret not in seen:
        seen.add(ret)
        ret = aliases[ret]
    return ret if ret in ("Int", "Bool") else None


def type_aliases(src):
    out = {}
    for m in re.finditer(r"^\s*(?:pub\s+)?type\s+(\w+)\s*=\s*(\w+)", src, re.M):
        out[m.group(1)] = m.group(2)
    return out


def verify(pg, src, d, tag):
    f = pathlib.Path(d) / f"{tag}.pg"
    f.write_text(src)
    p = subprocess.run([pg, "verify", str(f)], capture_output=True, text=True, timeout=300)
    out = p.stdout + p.stderr
    return {(name.split(".")[-1].split("::")[-1], expr) for expr, name in PROVED.findall(out)}, out


def check_file(pg, path, d):
    src = path.read_text()
    aliases = type_aliases(src)
    base, base_out = verify(pg, src, d, "base")
    if "error[" in base_out and not base:
        return [f"{path}: does not verify cleanly; skipped"], 0
    findings = []
    checked = 0
    for k, fn in enumerate(functions(src)):
        if fn["name"] == "main" or fn["name"].startswith("pg_vacuity"):
            continue
        if fn["requires"]:
            checked += 1
            mod = src[:fn["open"]] + "ensures false\n" + fn["indent"] + src[fn["open"]:]
            got, out = verify(pg, mod, d, f"f{k}")
            if (fn["name"], "ensures false") in got:
                findings.append(
                    f"{path}:{fn['line']}: `{fn['name']}`: `ensures false` is proved: "
                    "its `requires` clauses contradict each other, or its body never returns"
                )
                continue
        kind = int_like(fn["ret"], aliases)
        if fn["ensures"] and kind:
            checked += 1
            ind = fn["indent"] + "    "
            init = "0" if kind == "Int" else "false"
            # a call the verifier cannot unfold (inout argument) gives any value; binding
            # it with `let` at the declared return type adds that type's refinement
            body = ("{\n" + f"{ind}var pg_h: {kind} = {init}\n"
                    + f"{ind}let pg_r: {fn['ret']} = pg_vacuity_havoc(&pg_h)\n{ind}pg_r\n" + fn["indent"] + "}")
            mod = src[:fn["open"]] + body + src[fn["close"] + 1:] + HAVOC.replace("{T}", kind)
            got, out = verify(pg, mod, d, f"h{k}")
            for name, expr in sorted(got):
                if name == fn["name"] and expr != "ensures true" and (name, expr) in base:
                    findings.append(
                        f"{path}:{fn['line']}: `{fn['name']}`: `{expr}` is proved for any "
                        "body (it follows from the requires clauses and the types)"
                    )
    return findings, checked


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("files", nargs="+")
    ap.add_argument("--pg", default=str(ROOT / "target/release/pg"))
    a = ap.parse_args()
    total = []
    n = 0
    with tempfile.TemporaryDirectory() as d:
        for f in a.files:
            got, checked = check_file(a.pg, pathlib.Path(f), d)
            n += checked
            for line in got:
                print(line, flush=True)
            total += [g for g in got if "skipped" not in g]
    print(f"{n} contracts checked, {len(total)} findings")
    return 1 if total else 0


if __name__ == "__main__":
    sys.exit(main())
