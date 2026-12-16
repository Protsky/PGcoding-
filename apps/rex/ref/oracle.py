"""Differential oracle for rex: random patterns and texts, answered by Python's `re`.

    python3 oracle.py gen SEED N [MAXLEN] > cases.jsonl     random cases (texts up to MAXLEN)
    python3 oracle.py eval cases.jsonl > want.txt  Python's answers, one line per case

A case is {"p": pattern, "f": flags, "t": text, "r": replacement, "g": compare groups}.
An answer is the spans of every match (finditer) with its groups, then the result of
sub, or ERR when Python refuses the pattern. Groups are compared only when no group
sits inside a repetition that can match empty: there a linear-time engine keeps the
last iteration that moved, and Python's backtracking may report one more empty one.
"""
import json, random, re, sys

# Python 3.14 made \B match an empty text (rex does too); older versions did not
OLD_EMPTY_B = re.search(r"\B", "") is None

ALPHA = "abAB\n é_1.\t$^("

class Gen:
    def __init__(self, r):
        self.r = r
        self.groups = 0
        self.risky = False  # a group inside a nullable repetition

    def atom(self, depth, in_rep_nullable):
        r = self.r
        k = r.random()
        if depth > 2 or k < 0.35:
            return self.leaf(), r.random() < 0.15
        if k < 0.55:
            self.groups += 1
            if in_rep_nullable:
                self.risky = True
            s, nullable = self.alt(depth + 1, in_rep_nullable)
            return "(" + s + ")", nullable
        if k < 0.65:
            s, nullable = self.alt(depth + 1, in_rep_nullable)
            return "(?:" + s + ")", nullable
        if k < 0.75:
            return r.choice(["^", "$", r"\b", r"\B", r"\A", r"\Z"]), True
        return self.leaf(), False

    def leaf(self):
        r = self.r
        if r.random() < 0.03:
            # malformed or unusual syntax: both sides must refuse it, or agree on it
            return r.choice(["(", ")", "[", "[]", "[^]", "\\", "\\q", "*", "a**", "x{3,2}", "{", "{1",
                             "a{1,x}", "[b-a]", "\\x4", "\\u12", "(?", "(?P", "\\141", "[\\7]", "\\a", "\\U0001F600", "\\U00110000", "]", "}",
                             "[a-]", "[-a]", "[\\d-z]", "[]a]", "\\0", "[\\b]", "\\Z*", "\\012", "[\\d-]"])
        return r.choice(["a", "b", "a", ".", r"\d", r"\w", r"\s", r"\W", r"\D", r"\S", "[ab]", "[^a]",
                         "[a-c_]", "[^\\n]", r"\n", "é", "1", "_", r"\.", "[é1]", "[^é]", "A", "B",
                         r"\x61", r"\u00e9", r"\t", "[\\w.]", "[^\\s1]", "[\\x41-\\x43]", "[.$^]",
                         r"\$", r"\^", r"\(", r"\[", "\\-", r"\{", " ", "[ \\t]"])

    def rep(self, depth, in_rep_nullable):
        r = self.r
        q = r.choice(["", "", "", "*", "+", "?", "{2}", "{1,2}", "{0,2}", "{2,}", "{,1}"])
        lazy = "?" if q and r.random() < 0.3 else ""
        nullable_q = q in ("*", "?", "{0,2}", "{,1}")
        s, nullable = self.atom(depth, in_rep_nullable or (q != "" and (nullable_q or True)))
        if q and s in ("^", "$", r"\b", r"\B", r"\A", r"\Z"):
            q, lazy = "", ""
        if q:
            nullable = nullable or nullable_q
        return s + q + lazy, nullable

    def cat(self, depth, in_rep_nullable):
        n = self.r.randint(0, 3)
        parts = [self.rep(depth, in_rep_nullable) for _ in range(n)]
        return "".join(p for p, _ in parts), all(nl for _, nl in parts)

    def alt(self, depth, in_rep_nullable):
        n = 1 if self.r.random() < 0.7 else self.r.randint(2, 3)
        parts = [self.cat(depth, in_rep_nullable) for _ in range(n)]
        return "|".join(p for p, _ in parts), any(nl for _, nl in parts)

def gen(seed, n, maxlen=16):
    r = random.Random(seed)
    for _ in range(n):
        g = Gen(r)
        p, _ = g.alt(0, False)
        t = "".join(r.choice(ALPHA) for _ in range(r.randint(0, maxlen)))
        f = "".join(x for x in "ims" if r.random() < 0.25)
        repl = r.choice(["-", "", r"<\g<0>>", r"\0-\101", r"[\1]", r"\g<1>\g<1>", "x", r"\2\1", r"\n\t\\", r"\q", "\\", r"\g<x>", r"a\-b"])
        print(json.dumps({"p": p, "f": f, "t": t, "r": repl}))

def possessive(p, flags):
    try:
        from re import _parser as sp, _constants as sc
    except ImportError:
        return False
    def walk(items):
        for op, av in items:
            if op in (sc.POSSESSIVE_REPEAT, sc.ATOMIC_GROUP):
                return True
            for x in (av if isinstance(av, (list, tuple)) else [av]):
                if isinstance(x, sp.SubPattern) and walk(x.data):
                    return True
                if isinstance(x, (list, tuple)):
                    for y in x:
                        if isinstance(y, sp.SubPattern) and walk(y.data):
                            return True
        return False
    return walk(sp.parse(p, flags).data)

def answer(c):
    flags = re.ASCII
    for ch in c["f"]:
        flags |= {"i": re.I, "m": re.M, "s": re.S}[ch]
    try:
        rx = re.compile(c["p"], flags)
    except re.error:
        return "ERR"
    if possessive(c["p"], flags):
        # possessive repeats (Python 3.11) are not in rex's syntax
        return "SKIP"
    if OLD_EMPTY_B and c["t"] == "" and "\\B" in c["p"]:
        # before 3.14, Python's \B never matched an empty text; rex follows 3.14
        return "SKIP"
    out = []
    for m in rx.finditer(c["t"]):
        spans = [m.start(), m.end()]
        for g in range(1, rx.groups + 1):
            spans += list(m.span(g))
        out.append(spans)
    s = "[" + ", ".join("[" + ", ".join(str(x) for x in m) + "]" for m in out) + "]"
    if "r" in c:
        try:
            s += " " + json.dumps(rx.sub(c["r"], c["t"]), ensure_ascii=False)
        except (re.error, IndexError):
            s += " ERR"
    return s

def worker(conn):
    while True:
        c = conn.recv()
        conn.send(answer(c))

def evaluate(path):
    # Python's backtracking can take exponential time on some random patterns: give
    # each case two seconds and answer SKIP when it runs out
    import multiprocessing as mp
    cases = [json.loads(l) for l in open(path) if l.strip()]
    proc = None
    for c in cases:
        if proc is None:
            parent, child = mp.Pipe()
            proc = mp.Process(target=worker, args=(child,), daemon=True)
            proc.start()
        parent.send(c)
        if parent.poll(2.0):
            print(parent.recv(), flush=True)
        else:
            proc.kill()
            proc.join()
            proc = None
            print("SKIP", flush=True)

if __name__ == "__main__":
    if sys.argv[1] == "gen":
        gen(int(sys.argv[2]), int(sys.argv[3]), int(sys.argv[4]) if len(sys.argv) > 4 else 16)
    else:
        evaluate(sys.argv[2])
