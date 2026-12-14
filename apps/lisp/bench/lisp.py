#!/usr/bin/env python3
"""The same interpreter design in Python (tree walking, environments as frames,
tail calls in a loop), to compare the PG build against. Only the forms the benchmarks
use."""
import sys
sys.setrecursionlimit(100000)

def tokenize(s):
    out, i, n = [], 0, len(s)
    while i < n:
        c = s[i]
        if c.isspace(): i += 1
        elif c == ';':
            while i < n and s[i] != '\n': i += 1
        elif c in "()'": out.append(c); i += 1
        else:
            j = i
            while j < n and not s[j].isspace() and s[j] not in "()';": j += 1
            out.append(s[i:j]); i = j
    return out

def read(t, i):
    x = t[i]; i += 1
    if x == '(':
        xs = []
        while t[i] != ')':
            v, i = read(t, i); xs.append(v)
        return xs, i + 1
    if x == "'":
        v, i = read(t, i); return ['quote', v], i
    try: return int(x), i
    except ValueError: return ('#t' == x) if x in ('#t', '#f') else Sym(x), i

class Sym(str): pass

class Env:
    __slots__ = ('names', 'vals', 'parent')
    def __init__(self, names, vals, parent): self.names, self.vals, self.parent = names, vals, parent
    def find(self, k):
        e = self
        while e is not None:
            if k in e.names: return e
            e = e.parent
        raise NameError(k)

class Proc:
    def __init__(self, params, body, env): self.params, self.body, self.env = params, body, env

G = Env({}, None, None)
G.names = {'+': lambda *a: sum(a), '-': lambda a, *b: a - sum(b) if b else -a, '*': lambda a, b: a * b,
           '=': lambda a, b: a == b, '<': lambda a, b: a < b, '>=': lambda a, b: a >= b, '<=': lambda a, b: a <= b,
           'mod': lambda a, b: a % b, 'car': lambda x: x[0], 'cdr': lambda x: x[1:], 'cons': lambda a, b: [a] + b,
           'null?': lambda x: x == [], 'list': lambda *a: list(a), 'append': lambda *a: sum(a, []),
           'length': len, 'display': lambda x: out.append(str(x)), 'newline': lambda: out.append('\n')}
out = []

def lookup(env, k):
    e = env
    while e is not None:
        if k in e.names: return e.names[k]
        e = e.parent
    raise NameError(k)

def ev(x, env):
    while True:
        if isinstance(x, Sym): return lookup(env, x)
        if not isinstance(x, list): return x
        h = x[0]
        if h == 'quote': return x[1]
        if h == 'if':
            x = x[2] if ev(x[1], env) is not False else (x[3] if len(x) > 3 else None); continue
        if h == 'define':
            if isinstance(x[1], list):
                env.names[x[1][0]] = Proc(x[1][1:], x[2:], env)
            else:
                env.names[x[1]] = ev(x[2], env)
            return None
        if h == 'lambda': return Proc(x[1], x[2:], env)
        if h == 'let':
            env = Env({b[0]: ev(b[1], env) for b in x[1]}, None, env)
            for e in x[2:-1]: ev(e, env)
            x = x[-1]; continue
        if h == 'cond':
            for cl in x[1:]:
                if cl[0] == 'else' or ev(cl[0], env) is not False:
                    x = cl[-1]; break
            else: return None
            continue
        if h == 'and':
            for e in x[1:-1]:
                if ev(e, env) is False: return False
            x = x[-1]; continue
        if h == 'or':
            for e in x[1:-1]:
                v = ev(e, env)
                if v is not False: return v
            x = x[-1]; continue
        f = ev(h, env)
        args = [ev(a, env) for a in x[1:]]
        if isinstance(f, Proc):
            env = Env(dict(zip(f.params, args)), None, f.env)
            for e in f.body[:-1]: ev(e, env)
            x = f.body[-1]
        else:
            return f(*args)

PRELUDE = """
(define (map f xs) (if (null? xs) '() (cons (f (car xs)) (map f (cdr xs)))))
(define (filter p xs) (cond ((null? xs) '()) ((p (car xs)) (cons (car xs) (filter p (cdr xs)))) (else (filter p (cdr xs)))))
(define (foldl f acc xs) (if (null? xs) acc (foldl f (f acc (car xs)) (cdr xs))))
(define (range a b) (if (>= a b) '() (cons a (range (+ a 1) b))))
"""

def run(src):
    t = tokenize(src); i = 0
    while i < len(t):
        e, i = read(t, i); ev(e, G)

run(PRELUDE)
run(open(sys.argv[1]).read())
sys.stdout.write(''.join(out).replace('True', '#t').replace('False', '#f'))
