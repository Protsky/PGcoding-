#!/usr/bin/env python3
"""fix_habits: rewrite habits from other languages that `pg fix` cannot fix today.

A prototype of the fix edits proposed in notes/FOR_COMPILER_SESSION.md section 1: it
runs `pg check --json`, and for the first diagnostic it recognises, it applies the
rewrite the diagnostic's own message or help points to; then it checks again, up to
40 rounds. Every rule is keyed on a diagnostic, so it never touches code the compiler
accepts.

| Diagnostic | Rewrite |
|---|---|
| E0100 `expected =` on a `let mut` line | `let mut x` -> `var x` (the whole file) |
| E0100 `expected type or trait name, found [` | `impl[T] Stack[T]` -> `impl Stack[T]` |
| E0309 `unknown name f` for a conversion | `str(x)`, `to_str(x)` -> `(x).to_str()`; `int(x)` -> `.to_int()`; `float(x)` -> `.to_float()`; `parse_int(s)` -> `(s).parse_int()`; `len(x)` -> `(x).len()`; `abs(x)` -> `(x).abs()`; `format_float(x, n)` -> `(x).to_fixed(n)`; `sqrt`, `floor`, `ceil`, `round` likewise |
| E0309 `unknown name Map` before `()` | `Map()`, `HashMap()`, `Set()`, `StrBuilder()` -> `.new()` (the compiler's own fix offers `map`) |
| E0333 with help "PG calls this `m`" | rename the method to `m` |
| E0344 `unknown variant V` with the list of variants | the closest name in the list (`Bool` -> `Boolean`); a `Json` variant written bare -> `json.V` |
| E0002 `unexpected character '` | `'a'` -> `"a"` on that line |

    python3 tools/habits/fix_habits.py FILE.pg [--write]
"""
import argparse, difflib, json, pathlib, re, subprocess, sys, tempfile

ROOT = pathlib.Path(__file__).resolve().parents[2]
CALLS = {"str": "to_str", "to_str": "to_str", "string": "to_str", "int": "to_int", "float": "to_float",
         "parse_int": "parse_int", "len": "len", "abs": "abs", "format_float": "to_fixed",
         "parse_float": "parse_float", "sqrt": "sqrt", "floor": "floor", "ceil": "ceil", "round": "round"}
CONTAINERS = ("Map", "HashMap", "Set", "StrBuilder")


def diagnostics(pg, code):
    with tempfile.TemporaryDirectory() as d:
        f = pathlib.Path(d) / "x.pg"
        f.write_text(code)
        p = subprocess.run([pg, "check", "--json", str(f)], capture_output=True, text=True, timeout=120)
    out = []
    for line in p.stdout.splitlines():
        try:
            out.append(json.loads(line))
        except ValueError:
            pass
    return [x for x in out if x.get("severity") == "error"]


def offset(code, line, col):
    lines = code.split("\n")
    return sum(len(l) + 1 for l in lines[:line - 1]) + col - 1


def close_paren(code, i):
    """i is at '('; return the index of its matching ')'."""
    depth = 0
    j = i
    while j < len(code):
        c = code[j]
        if c == '"':
            j += 1
            while j < len(code) and code[j] != '"':
                j += 2 if code[j] == "\\" else 1
        elif c == "(":
            depth += 1
        elif c == ")":
            depth -= 1
            if depth == 0:
                return j
        j += 1
    return -1


def split_args(s):
    out, depth, cur = [], 0, ""
    for c in s:
        if c in "([{":
            depth += 1
        elif c in ")]}":
            depth -= 1
        if c == "," and depth == 0:
            out.append(cur.strip())
            cur = ""
        else:
            cur += c
    out.append(cur.strip())
    return out


def rule(code, d):
    msg, help_ = d.get("message", ""), d.get("help") or ""
    line, col = d.get("line", 1), d.get("col", 1)
    lines = code.split("\n")
    text = lines[line - 1] if 0 < line <= len(lines) else ""
    if d["code"] == "E0100" and "let mut " in text:
        return code.replace("let mut ", "var "), "let mut -> var"
    if d["code"] == "E0100" and "found `[`" in msg and re.search(r"\bimpl\s*\[", text):
        return re.sub(r"\bimpl\s*\[[^\]]*\]\s*", "impl ", code), "impl[T] -> impl"
    if d["code"] == "E0309":
        m = re.search(r"unknown name `(\w+)`", msg)
        if m and m.group(1) in CONTAINERS:
            i = offset(code, line, col)
            name = m.group(1)
            if code.startswith(name + "()", i):
                return code[:i] + name + ".new()" + code[i + len(name) + 2:], f"{name}() -> {name}.new()"
        if m and m.group(1) in CALLS:
            i = offset(code, line, col)
            name = m.group(1)
            if code.startswith(name + "(", i):
                j = close_paren(code, i + len(name))
                if j > 0:
                    args = split_args(code[i + len(name) + 1:j])
                    new = f"({args[0]}).{CALLS[name]}({', '.join(args[1:])})"
                    return code[:i] + new + code[j + 1:], f"{name}(x) -> x.{CALLS[name]}()"
    if d["code"] == "E0333":
        m = re.search(r"no method `(\w+)`", msg)
        h = re.search(r"PG calls this `(\w+)`", help_)
        if m and h:
            i = offset(code, line, col)
            k = code.find(m.group(1), i)
            if k >= 0:
                return code[:k] + h.group(1) + code[k + len(m.group(1)):], f"{m.group(1)} -> {h.group(1)}"
    if d["code"] == "E0344":
        m = re.search(r"unknown variant `([\w.]+)`", msg)
        h = re.search(r"`(\w+)` has variants: (.*)", help_)
        if m and h:
            bare = m.group(1).split(".")[-1]
            variants = [v.strip() for v in h.group(2).split(",")]
            i = offset(code, line, col)
            k = code.find(bare, i)
            if k < 0:
                return None
            if bare in variants and h.group(1) == "Json" and not code[max(0, k - 5):k].endswith("json."):
                return code[:k] + "json." + code[k:], f"{bare} -> json.{bare}"
            close = difflib.get_close_matches(bare, variants, n=1, cutoff=0.5)
            if not close:
                close = [v for v in variants if v.startswith(bare) or bare.startswith(v)][:1]
            if close and close[0] != bare:
                return code[:k] + close[0] + code[k + len(bare):], f"{bare} -> {close[0]}"
    if d["code"] == "E0002" and "`'`" in msg:
        new = re.sub(r"'(\\.|[^'\\])'", lambda mm: '"' + mm.group(1).replace('"', '\\"') + '"', text)
        if new != text:
            lines[line - 1] = new
            return "\n".join(lines), "'c' -> \"c\""
    return None


def fix(code, pg=str(ROOT / "target/release/pg"), rounds=40):
    applied = []
    for _ in range(rounds):
        ds = diagnostics(pg, code)
        if not ds:
            break
        for d in ds:
            r = rule(code, d)
            if r:
                code, what = r
                applied.append(what)
                break
        else:
            break
    return code, applied


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("file")
    ap.add_argument("--write", action="store_true")
    ap.add_argument("--pg", default=str(ROOT / "target/release/pg"))
    a = ap.parse_args()
    p = pathlib.Path(a.file)
    code, applied = fix(p.read_text(), a.pg)
    for w in applied:
        print(w, file=sys.stderr)
    if a.write:
        p.write_text(code)
    else:
        sys.stdout.write(code)


if __name__ == "__main__":
    main()
