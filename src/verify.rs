//! Static contract checking.
//!
//! A small verifier for `requires` / `ensures` clauses over integer arithmetic. It walks
//! each function's typed IR symbolically, collecting facts (preconditions, branch
//! conditions, `let` bindings, `assert`s, the postconditions of called functions) as
//! linear constraints over integer unknowns, and asks a Fourier–Motzkin prover whether
//! each obligation follows:
//!
//! - every call site of a function with `requires` (the precondition, with the arguments
//!   substituted for the parameters), and
//! - every return point of a function with `ensures` (with `result` bound to the value).
//!
//! An obligation is *proved* (its negation is unsatisfiable), *violated* (it is false in
//! every state the analysis can reach there: a compile error), or *unknown* (it stays a run-time check).
//! Anything the analysis cannot model (floats, strings, loops' effects, non-linear
//! arithmetic) becomes an opaque unknown, so the analysis only loses precision, never
//! soundness. Contracts that are proved everywhere lose their run-time checks.

use crate::ast::Span;
use crate::ast::{BinOp, UnOp};
use crate::fiv::{Cmp, Iv};
use crate::tir::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

// ====================================================================== linear arithmetic

/// `sum(c_i * x_i) + k`
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Lin {
    c: BTreeMap<usize, i128>,
    k: i128,
}

/// Coefficients and constants beyond ±2^66 make the prover give up. This leaves room for
/// every 64-bit constant and their sums and differences (`Int.MIN - 1`, `Int.MAX - Int.MIN`),
/// and since every operation on them is checked in `i128`, a combination that would grow
/// past it is an `Option::None` (unknown), never a wrong answer.
const BIG: i128 = 1 << 66;

impl Lin {
    fn konst(k: i128) -> Lin {
        Lin {
            c: BTreeMap::new(),
            k,
        }
    }
    fn var(v: usize) -> Lin {
        let mut c = BTreeMap::new();
        c.insert(v, 1);
        Lin { c, k: 0 }
    }
    fn add(&self, o: &Lin) -> Option<Lin> {
        let mut r = self.clone();
        for (v, a) in &o.c {
            let e = r.c.entry(*v).or_insert(0);
            *e = e.checked_add(*a)?;
            if *e == 0 {
                r.c.remove(v);
            }
        }
        r.k = r.k.checked_add(o.k)?;
        r.ok()
    }
    fn scale(&self, m: i128) -> Option<Lin> {
        if m == 0 {
            return Some(Lin::konst(0));
        }
        let mut r = self.clone();
        for a in r.c.values_mut() {
            *a = a.checked_mul(m)?;
        }
        r.k = r.k.checked_mul(m)?;
        r.ok()
    }
    fn sub(&self, o: &Lin) -> Option<Lin> {
        self.add(&o.scale(-1)?)
    }
    fn ok(self) -> Option<Lin> {
        if self.k.abs() > BIG || self.c.values().any(|a| a.abs() > BIG) {
            None
        } else {
            Some(self)
        }
    }
    fn as_const(&self) -> Option<i128> {
        if self.c.is_empty() {
            Some(self.k)
        } else {
            None
        }
    }
    fn key(&self) -> String {
        let mut s = String::new();
        for (v, a) in &self.c {
            s.push_str(&format!("{}*x{}+", a, v));
        }
        s.push_str(&self.k.to_string());
        s
    }
}

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

/// A formula in negation normal form.
#[derive(Clone, Debug)]
enum F {
    True,
    False,
    /// `lin >= 0`
    Ge(Lin),
    /// `lin == 0`
    Eq(Lin),
    And(Vec<F>),
    Or(Vec<F>),
}

impl F {
    fn not(&self) -> Option<F> {
        Some(match self {
            F::True => F::False,
            F::False => F::True,
            F::Ge(l) => F::Ge(l.scale(-1)?.add(&Lin::konst(-1))?),
            F::Eq(l) => F::Or(vec![
                F::Ge(l.add(&Lin::konst(-1))?),
                F::Ge(l.scale(-1)?.add(&Lin::konst(-1))?),
            ]),
            F::And(fs) => F::Or(fs.iter().map(|f| f.not()).collect::<Option<_>>()?),
            F::Or(fs) => F::And(fs.iter().map(|f| f.not()).collect::<Option<_>>()?),
        })
    }
}

/// The variables of a formula.
fn f_vars(f: &F, out: &mut BTreeSet<usize>) {
    match f {
        F::True | F::False => {}
        F::Ge(l) | F::Eq(l) => out.extend(l.c.keys().copied()),
        F::And(fs) | F::Or(fs) => fs.iter().for_each(|f| f_vars(f, out)),
    }
}

/// Whether `f` has a constant beyond ±2^62 (only there can 64-bit ranges matter).
fn f_big_const(f: &F) -> bool {
    match f {
        F::True | F::False => false,
        F::Ge(l) | F::Eq(l) => l.k.abs() >= 1 << 62,
        F::And(fs) | F::Or(fs) => fs.iter().any(f_big_const),
    }
}

/// The facts of `extra` about variables connected to the goal `g` through `facts`.
fn relevant(extra: &[F], facts: &[F], g: &F) -> Vec<F> {
    if extra.is_empty() {
        return vec![];
    }
    let mut seen = BTreeSet::new();
    f_vars(g, &mut seen);
    let sets: Vec<BTreeSet<usize>> = facts
        .iter()
        .map(|f| {
            let mut v = BTreeSet::new();
            f_vars(f, &mut v);
            v
        })
        .collect();
    let mut used = vec![false; sets.len()];
    loop {
        let mut grew = false;
        for (i, vs) in sets.iter().enumerate() {
            if !used[i] && vs.iter().any(|v| seen.contains(v)) {
                used[i] = true;
                seen.extend(vs.iter().copied());
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    extra
        .iter()
        .filter(|f| {
            let mut v = BTreeSet::new();
            f_vars(f, &mut v);
            v.iter().any(|x| seen.contains(x))
        })
        .cloned()
        .collect()
}

#[derive(Clone)]
enum Atom {
    Ge(Lin),
    Eq(Lin),
}

const MAX_DNF: usize = 256;

/// The number of cases in `dnf(f)`, `None` exactly when `dnf` gives up (the same partial
/// sums and products are compared with `MAX_DNF`): counting is linear in the size of `f`,
/// so a formula that is too large is rejected before any case is built (a straight-line
/// date computation spent 0.3 s per obligation building 256 cases only to give up).
fn dnf_size(f: &F) -> Option<usize> {
    Some(match f {
        F::True | F::Ge(_) | F::Eq(_) => 1,
        F::False => 0,
        F::Or(fs) => {
            let mut out = 0usize;
            for f in fs {
                out += dnf_size(f)?;
                if out > MAX_DNF {
                    return None;
                }
            }
            out
        }
        F::And(fs) => {
            let mut acc = 1usize;
            for f in fs {
                let d = dnf_size(f)?;
                acc = acc.checked_mul(d)?;
                if acc > MAX_DNF {
                    return None;
                }
            }
            acc
        }
    })
}

/// Disjunctive normal form; `None` if it would be too large.
fn dnf(f: &F) -> Option<Vec<Vec<Atom>>> {
    dnf_size(f)?;
    dnf_build(f)
}

fn dnf_build(f: &F) -> Option<Vec<Vec<Atom>>> {
    Some(match f {
        F::True => vec![vec![]],
        F::False => vec![],
        F::Ge(l) => vec![vec![Atom::Ge(l.clone())]],
        F::Eq(l) => vec![vec![Atom::Eq(l.clone())]],
        F::Or(fs) => {
            let mut out = Vec::new();
            for f in fs {
                out.extend(dnf_build(f)?);
                if out.len() > MAX_DNF {
                    return None;
                }
            }
            out
        }
        F::And(fs) => {
            let mut acc: Vec<Vec<Atom>> = vec![vec![]];
            for f in fs {
                let d = dnf_build(f)?;
                let mut next = Vec::new();
                for a in &acc {
                    for b in &d {
                        let mut c = a.clone();
                        c.extend(b.iter().cloned());
                        next.push(c);
                    }
                }
                if next.len() > MAX_DNF {
                    return None;
                }
                acc = next;
            }
            acc
        }
    })
}

const MAX_CONSTRAINTS: usize = 400;

/// Is a conjunction of linear constraints unsatisfiable over the integers?
/// `Some(true)`: certainly unsatisfiable; `Some(false)`: satisfiable over the rationals
/// after tightening (treated as "possibly satisfiable"); `None`: gave up.
fn unsat(atoms: &[Atom]) -> Option<bool> {
    let mut ge: Vec<Lin> = Vec::new();
    let mut eqs: Vec<Lin> = Vec::new();
    for a in atoms {
        match a {
            Atom::Ge(l) => ge.push(l.clone()),
            Atom::Eq(l) => eqs.push(l.clone()),
        }
    }
    // eliminate equalities by substitution where a coefficient is +-1
    while let Some(e) = eqs.pop() {
        let g = e.c.values().fold(0, |g, a| gcd(g, *a));
        if g == 0 {
            if e.k != 0 {
                return Some(true);
            }
            continue;
        }
        if e.k % g != 0 {
            return Some(true); // no integer solution
        }
        let e = Lin {
            c: e.c.iter().map(|(v, a)| (*v, a / g)).collect(),
            k: e.k / g,
        };
        if let Some((&v, &a)) = e.c.iter().find(|(_, a)| a.abs() == 1) {
            // x_v = -(e - a x_v) / a
            let mut rest = e.clone();
            rest.c.remove(&v);
            let val = rest.scale(-a)?; // since a = +-1, 1/a = a
            let subst = |l: &Lin| -> Option<Lin> {
                match l.c.get(&v) {
                    None => Some(l.clone()),
                    Some(&b) => {
                        let mut r = l.clone();
                        r.c.remove(&v);
                        r.add(&val.scale(b)?)
                    }
                }
            };
            for l in ge.iter_mut() {
                *l = subst(l)?;
            }
            for l in eqs.iter_mut() {
                *l = subst(l)?;
            }
        } else {
            ge.push(e.clone());
            ge.push(e.scale(-1)?);
        }
    }
    let mut cons: Vec<Lin> = Vec::new();
    for l in ge {
        match norm(l) {
            Norm::Contradiction => return Some(true),
            Norm::Trivial => {}
            Norm::C(l) => cons.push(l),
        }
    }
    loop {
        cons.sort();
        cons.dedup();
        let vars: HashSet<usize> = cons.iter().flat_map(|l| l.c.keys().copied()).collect();
        if vars.is_empty() {
            return Some(false);
        }
        // eliminate the variable with the fewest new constraints
        let best = vars
            .iter()
            .map(|&v| {
                let p = cons
                    .iter()
                    .filter(|l| l.c.get(&v).is_some_and(|a| *a > 0))
                    .count();
                let n = cons
                    .iter()
                    .filter(|l| l.c.get(&v).is_some_and(|a| *a < 0))
                    .count();
                (p * n, v)
            })
            .min()
            .unwrap()
            .1;
        let (with, mut next): (Vec<Lin>, Vec<Lin>) =
            cons.into_iter().partition(|l| l.c.contains_key(&best));
        let pos: Vec<&Lin> = with.iter().filter(|l| l.c[&best] > 0).collect();
        let neg: Vec<&Lin> = with.iter().filter(|l| l.c[&best] < 0).collect();
        for p in &pos {
            for n in &neg {
                let a = p.c[&best];
                let b = -n.c[&best];
                let comb = p.scale(b)?.add(&n.scale(a)?)?;
                match norm(comb) {
                    Norm::Contradiction => return Some(true),
                    Norm::Trivial => {}
                    Norm::C(l) => next.push(l),
                }
            }
        }
        if next.len() > MAX_CONSTRAINTS {
            return None;
        }
        cons = next;
    }
}

enum Norm {
    Contradiction,
    Trivial,
    C(Lin),
}

/// Divide by the gcd of the coefficients and round the constant down (integer tightening).
fn norm(l: Lin) -> Norm {
    if l.c.is_empty() {
        return if l.k < 0 {
            Norm::Contradiction
        } else {
            Norm::Trivial
        };
    }
    let g = l.c.values().fold(0, |g, a| gcd(g, *a));
    if g <= 1 {
        return Norm::C(l);
    }
    Norm::C(Lin {
        c: l.c.iter().map(|(v, a)| (*v, a / g)).collect(),
        k: l.k.div_euclid(g),
    })
}

/// Is `facts` (a conjunction) unsatisfiable? `None` if unknown. Each lemma
/// `(premise, conclusion)` is added to every disjunct of the normal form that implies its
/// premise (so case splits such as `n <= 0 || ...` still meet lemmas like `n == 0 => n*n == 0`).
fn unsat_all(facts: &[F], lemmas: &[(F, F)]) -> Option<bool> {
    let d = dnf(&F::And(facts.to_vec()))?;
    let use_lemmas = !lemmas.is_empty() && d.len() <= 32;
    for conj in d {
        if unsat(&conj)? {
            continue;
        }
        if !use_lemmas {
            return Some(false);
        }
        let mut c = conj;
        let mut applied = vec![false; lemmas.len()];
        // a lemma can only help when its premise is about atoms the case constrains and
        // its conclusion mentions one of them: the others are skipped unchecked (each
        // check is a full elimination, and there can be hundreds of lemmas)
        let lvars: Vec<(BTreeSet<usize>, BTreeSet<usize>)> = lemmas
            .iter()
            .map(|(p, q)| {
                let (mut a, mut b) = (BTreeSet::new(), BTreeSet::new());
                f_vars(p, &mut a);
                f_vars(q, &mut b);
                (a, b)
            })
            .collect();
        for _round in 0..2 {
            let mut changed = false;
            let cv: BTreeSet<usize> = c
                .iter()
                .flat_map(|a| match a {
                    Atom::Ge(l) | Atom::Eq(l) => l.c.keys().copied().collect::<Vec<_>>(),
                })
                .collect();
            for (i, (prem, concl)) in lemmas.iter().enumerate() {
                if applied[i] {
                    continue;
                }
                let (pv, qv) = &lvars[i];
                if !pv.is_subset(&cv) || qv.is_disjoint(&cv) {
                    continue;
                }
                let Some(alts) = prem.not().and_then(|np| dnf(&np)) else {
                    continue;
                };
                let implied = alts.iter().all(|alt| {
                    let mut cc = c.clone();
                    cc.extend(alt.iter().cloned());
                    unsat(&cc) == Some(true)
                });
                if !implied {
                    continue;
                }
                if let Some(dc) = dnf(concl) {
                    if dc.len() == 1 {
                        c.extend(dc[0].iter().cloned());
                        applied[i] = true;
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        if !unsat(&c)? {
            return Some(false);
        }
    }
    Some(true)
}

/// `unsat_all`, one connected part at a time: facts that share no atom (directly or
/// through a lemma) are independent, so the conjunction is unsatisfiable exactly when one
/// part is. Checking the parts apart keeps the normal form from multiplying the cases of
/// unrelated facts (a function with fifty calls, each with an `if` in its result).
fn unsat_parts(facts: &[F], lemmas: &[(F, F)]) -> Option<bool> {
    if facts.len() < 2 {
        return unsat_all(facts, lemmas);
    }
    let vars: Vec<BTreeSet<usize>> = facts
        .iter()
        .map(|f| {
            let mut s = BTreeSet::new();
            f_vars(f, &mut s);
            s
        })
        .collect();
    let lvars: Vec<BTreeSet<usize>> = lemmas
        .iter()
        .map(|(p, c)| {
            let mut s = BTreeSet::new();
            f_vars(p, &mut s);
            f_vars(c, &mut s);
            s
        })
        .collect();
    // union-find over atoms; a lemma joins all of its atoms
    let mut parent: HashMap<usize, usize> = HashMap::new();
    fn find(p: &mut HashMap<usize, usize>, x: usize) -> usize {
        let mut r = x;
        while let Some(&q) = p.get(&r) {
            if q == r {
                break;
            }
            r = q;
        }
        let mut y = x;
        while let Some(&q) = p.get(&y) {
            if q == r {
                break;
            }
            p.insert(y, r);
            y = q;
        }
        r
    }
    for set in vars.iter().chain(lvars.iter()) {
        let mut it = set.iter();
        let Some(&first) = it.next() else { continue };
        parent.entry(first).or_insert(first);
        for &v in it {
            parent.entry(v).or_insert(v);
            let (a, b) = (find(&mut parent, first), find(&mut parent, v));
            if a != b {
                parent.insert(b, a);
            }
        }
    }
    // facts without atoms (`true`, `false`, constants) form a part of their own
    let mut parts: Vec<(Option<usize>, Vec<F>)> = Vec::new();
    for (f, vs) in facts.iter().zip(&vars) {
        let root = vs.iter().next().map(|&v| find(&mut parent, v));
        match parts.iter_mut().find(|(r, _)| *r == root) {
            Some((_, fs)) => fs.push(f.clone()),
            None => parts.push((root, vec![f.clone()])),
        }
    }
    if parts.len() == 1 {
        return unsat_all(facts, lemmas);
    }
    parts.sort_by_key(|(_, fs)| fs.iter().map(f_size).sum::<usize>());
    let mut unknown = false;
    for (root, fs) in parts {
        let ls: Vec<(F, F)> = match root {
            None => vec![],
            Some(r) => lemmas
                .iter()
                .zip(&lvars)
                .filter(|(_, vs)| vs.iter().next().is_some_and(|&v| find(&mut parent, v) == r))
                .map(|(l, _)| l.clone())
                .collect(),
        };
        match unsat_all(&fs, &ls) {
            Some(true) => return Some(true),
            Some(false) => {}
            None => unknown = true,
        }
    }
    if unknown { None } else { Some(false) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Proved,
    Violated,
    Unknown,
}

/// The number of comparisons and connectives in `f`.
fn f_size(f: &F) -> usize {
    match f {
        F::And(fs) | F::Or(fs) => 1 + fs.iter().map(f_size).sum::<usize>(),
        _ => 1,
    }
}

/// The facts connected to `goal` through shared atoms (and those with none): the others
/// cannot help prove it unless they contradict each other.
fn slice(facts: &[F], goal: &F) -> Vec<F> {
    let mut vs = BTreeSet::new();
    f_vars(goal, &mut vs);
    let fv: Vec<BTreeSet<usize>> = facts
        .iter()
        .map(|f| {
            let mut s = BTreeSet::new();
            f_vars(f, &mut s);
            s
        })
        .collect();
    let mut taken = vec![false; facts.len()];
    loop {
        let mut changed = false;
        for (i, s) in fv.iter().enumerate() {
            if !taken[i] && (s.is_empty() || !s.is_disjoint(&vs)) {
                taken[i] = true;
                vs.extend(s.iter().copied());
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    facts
        .iter()
        .zip(taken)
        .filter(|(_, t)| *t)
        .map(|(f, _)| f.clone())
        .collect()
}

fn prove(facts: &[F], goal: &F, lemmas: &[(F, F)]) -> Status {
    let original = facts;
    // drop facts whose normal form is too large: weaker assumptions are still sound
    let facts: Vec<F> = facts.iter().filter(|f| dnf(f).is_some()).cloned().collect();
    let Some(ng) = goal.not() else {
        return Status::Unknown;
    };
    let mut a = facts.clone();
    a.push(ng);
    if unsat_parts(&a, lemmas) == Some(true) {
        return Status::Proved;
    }
    let mut b = facts.clone();
    b.push(goal.clone());
    if unsat_parts(&b, lemmas) == Some(true) && unsat_parts(&facts, lemmas) == Some(false) {
        return Status::Violated;
    }
    smt::prove(original, goal, lemmas).unwrap_or(Status::Unknown)
}

/// Optional SMT backend: with `PG_Z3` set (to `1` for `z3` on the PATH, or to a solver
/// command that reads SMT-LIB 2 on standard input), obligations the built-in procedure
/// leaves open are passed to the solver as linear integer arithmetic.
mod smt {
    use super::{F, Lin, Status};
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::sync::OnceLock;

    fn solver() -> Option<&'static Vec<String>> {
        static S: OnceLock<Option<Vec<String>>> = OnceLock::new();
        S.get_or_init(|| {
            let v = std::env::var("PG_Z3").ok()?;
            let cmd: Vec<String> = if v == "1" || v.is_empty() {
                vec!["z3".into(), "-in".into(), "-smt2".into(), "-T:5".into()]
            } else {
                v.split_whitespace().map(String::from).collect()
            };
            Some(cmd)
        })
        .as_ref()
    }

    fn lin(l: &Lin) -> String {
        let mut terms: Vec<String> =
            l.c.iter()
                .map(|(v, c)| format!("(* {} x{})", num(*c), v))
                .collect();
        terms.push(num(l.k));
        if terms.len() == 1 {
            terms.pop().unwrap()
        } else {
            format!("(+ {})", terms.join(" "))
        }
    }

    fn num(n: i128) -> String {
        if n < 0 {
            format!("(- {})", -n)
        } else {
            n.to_string()
        }
    }

    fn form(f: &F) -> String {
        match f {
            F::True => "true".into(),
            F::False => "false".into(),
            F::Ge(l) => format!("(>= {} 0)", lin(l)),
            F::Eq(l) => format!("(= {} 0)", lin(l)),
            F::And(fs) if fs.is_empty() => "true".into(),
            F::Or(fs) if fs.is_empty() => "false".into(),
            F::And(fs) => format!(
                "(and {})",
                fs.iter().map(form).collect::<Vec<_>>().join(" ")
            ),
            F::Or(fs) => format!("(or {})", fs.iter().map(form).collect::<Vec<_>>().join(" ")),
        }
    }

    fn vars(f: &F, out: &mut std::collections::BTreeSet<usize>) {
        match f {
            F::Ge(l) | F::Eq(l) => out.extend(l.c.keys().copied()),
            F::And(fs) | F::Or(fs) => fs.iter().for_each(|g| vars(g, out)),
            _ => {}
        }
    }

    /// `Some(true)` if the conjunction is unsatisfiable, `Some(false)` if satisfiable.
    fn unsat(assertions: &[String], all: &[&F]) -> Option<bool> {
        let cmd = solver()?;
        let mut vs = std::collections::BTreeSet::new();
        for f in all {
            vars(f, &mut vs);
        }
        let mut q = String::from("(set-logic QF_LIA)\n");
        for v in vs {
            q.push_str(&format!("(declare-const x{} Int)\n", v));
        }
        for a in assertions {
            q.push_str(&format!("(assert {})\n", a));
        }
        q.push_str("(check-sat)\n");
        let mut child = Command::new(&cmd[0])
            .args(&cmd[1..])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        child.stdin.take()?.write_all(q.as_bytes()).ok()?;
        let out = child.wait_with_output().ok()?;
        match String::from_utf8_lossy(&out.stdout).trim() {
            "unsat" => Some(true),
            "sat" => Some(false),
            _ => None,
        }
    }

    pub(super) fn prove(facts: &[F], goal: &F, lemmas: &[(F, F)]) -> Option<Status> {
        solver()?;
        let mut all: Vec<&F> = facts.iter().collect();
        all.push(goal);
        for (p, c) in lemmas {
            all.push(p);
            all.push(c);
        }
        let mut base: Vec<String> = facts.iter().map(form).collect();
        for (p, c) in lemmas {
            base.push(format!("(=> {} {})", form(p), form(c)));
        }
        let mut neg = base.clone();
        neg.push(format!("(not {})", form(goal)));
        if unsat(&neg, &all)? {
            return Some(Status::Proved);
        }
        let mut pos = base.clone();
        pos.push(form(goal));
        if unsat(&pos, &all)? && !unsat(&base, &all)? {
            return Some(Status::Violated);
        }
        Some(Status::Unknown)
    }
}

// ====================================================================== symbolic execution

#[derive(Clone, Debug)]
enum Val {
    Int(Lin),
    Bool(F),
    /// the identity of a non-integer value (for keys of opaque terms such as `xs.len()`)
    Obj(Lin),
    Unknown,
}

#[derive(Clone, Default)]
struct State {
    env: HashMap<LocalId, Val>,
    facts: Vec<F>,
    /// universally quantified facts, instantiated at the index terms seen so far
    qfacts: Vec<QFact>,
    /// facts from unfolded function definitions: used only when a goal fails without them
    defs: Vec<F>,
    /// bounds of `Float` values, by the key of their identity (see `fiv.rs`)
    fiv: HashMap<String, Iv>,
    dead: bool,
    /// the field atoms already given their struct's inferred bounds in this state
    fbound: BTreeSet<String>,
    /// unpacked parameters (`unpacked_params`) written since they were last published:
    /// their fields may be out of their inferred bounds
    dirty: BTreeSet<LocalId>,
    /// the clean value a dirty parameter had when it became dirty: a field still the same
    /// is in its bounds
    clean: BTreeMap<LocalId, Val>,
}

/// `forall var in lo..hi: body`, with the environment it was stated in.
#[derive(Clone)]
struct QFact {
    var: LocalId,
    lo: Lin,
    /// exclusive end
    hi: Lin,
    body: TExpr,
    env: HashMap<LocalId, Val>,
}

const MAX_INSTANCES: usize = 32;

/// One proof obligation and its outcome.
#[derive(Clone, Debug)]
pub struct Obligation {
    pub span: Span,
    /// `requires n >= 0` / `ensures result >= 0`
    pub text: String,
    /// the function whose contract it is
    pub func: String,
    /// the function where the obligation arises (the caller, for preconditions)
    pub site: String,
    pub is_requires: bool,
    /// for a loop invariant: where it must hold ("on entry", "after an iteration")
    pub invariant: Option<&'static str>,
    pub status: Status,
}

#[derive(Default, Debug)]
pub struct Report {
    pub obligations: Vec<Obligation>,
    /// functions whose preconditions are proved at every call site
    pub requires_proved: HashSet<String>,
    /// functions whose postconditions are proved at every return
    pub ensures_proved: HashSet<String>,
    /// loop invariants (by clause position) proved on entry and preserved
    pub invariants_proved: HashSet<(u32, u32, u32)>,
    /// `Int` additions, subtractions and multiplications, by function and position, whose
    /// result was proved to fit in 64 bits on every path (no overflow check needed)
    pub ops_proved: HashSet<(String, u32, u32, u32)>,
    /// array indexing proved in bounds on every path, by function, position and whether
    /// it is an element place (`a[i] = ...`, at the index) or a read (`a[i]`, at the
    /// expression): no bounds check needed
    pub ix_proved: HashSet<IxKey>,
    /// array lengths (`a.len()`, by function and position) proved to be the same
    /// constant on every path
    pub len_const: HashMap<(String, u32, u32, u32), i128>,
}

/// The key of an array index: function, file, line, column, element place.
pub type IxKey = (String, u32, u32, u32, bool);

/// Every array or string length is at most 2^57: each element takes at least one byte
/// (`()` is stored as a byte) in memory the program allocated, and a 64-bit address space
/// has at most 2^57 bytes (2^32 on wasm32). With it, `i + 1` under `i < a.len()` is
/// proved not to overflow.
const MAX_LEN: i128 = 1 << 57;
/// A sum or difference proved within ±2^62 fits in 64 bits, so needs no overflow check.
const SUM_LIM: i128 = 1 << 62;

struct Verifier<'a> {
    p: &'a Program,
    atoms: HashMap<String, usize>,
    axioms: Vec<F>,
    n: usize,
    cur: String,
    out: Vec<Obligation>,
    /// while translating a callee's contract: do not record obligations
    quiet: bool,
    /// postcondition obligations of the current function: (ensures, result local)
    ensures_failed: bool,
    /// index terms seen in the current function (instantiation candidates)
    terms: Vec<Lin>,
    /// conditional axioms: the conclusion is assumed where the premise is provable
    lemmas: Vec<(F, F)>,
    /// monomial atoms: variable -> its factors (sorted)
    mono: HashMap<usize, Vec<usize>>,
    /// while unfolding a function's definition (one level only)
    unfolding: bool,
    /// functions whose body can be unfolded at a call: no `return`, not too large
    unfoldable: HashMap<String, bool>,
    /// the operands of the last integer `binary` (for the overflow proof of a product)
    last_ops: Option<(Lin, Lin)>,
    /// overflow outcome of each `Int` `+ - *`, by (function, position): proved on every
    /// evaluation so far
    ops: HashMap<(String, u32, u32, u32), bool>,
    /// nesting of loop-invariant inference runs (see `infer_loop`)
    infer_depth: u32,
    /// prover calls left for loop-invariant inference in the current function
    infer_budget: u32,
    /// the same for the `NonNeg` and `Below` candidates (entry and step proofs), apart so
    /// that they never take proofs from the others
    extra_budget: u32,
    /// bounds outcome of each array index, by `IxKey`: proved on every evaluation so far
    ixs: HashMap<IxKey, bool>,
    /// `a.len()` calls: the constant proved on every path so far (`None`: not one)
    lconst: HashMap<(String, u32, u32, u32), Option<i128>>,
    /// candidate array lengths (`len_pool`)
    lens: Vec<i128>,
    /// while `refine` evaluates the parts of a condition again
    refining: bool,
    /// inferred parameter bounds (Houdini): function -> (parameter index, lower?, k), each
    /// meaning `param >= k` (lower) or `param <= k`, assumed at entry
    hyp: HashMap<String, Vec<(usize, bool, i128)>>,
    /// candidates a call site did not establish in this pass
    refuted: HashSet<(String, usize, bool, i128)>,
    /// call sites whose candidates were checked: (callee, file, line, col)
    checked: HashSet<(String, u32, u32, u32)>,
    /// array fields whose length is the same in every value of their struct (see
    /// `field_lens`), and the field atoms already given that length
    flen: HashMap<(String, usize), i128>,
    /// `inout` array parameters (function, position) whose length the function never
    /// changes (`len_keeping`)
    lkeep: HashSet<(String, usize)>,
    /// `inout` struct parameters whose fields the function writes directly (`b.x = v`),
    /// by function (`unpacked_params`)
    unpacked: HashMap<String, Vec<LocalId>>,
    /// those of the function being verified
    cur_unpacked: Vec<LocalId>,
    flen_done: HashSet<String>,
    /// a Houdini round: only the call sites matter, so obligations are not proved (which
    /// can only leave out facts, and so only refute more candidates)
    skip_goals: bool,
    /// inferred bounds of `Int` struct fields, by (struct, field): (lower, k); the
    /// candidates a write breaks; the write sites checked (struct literals and field
    /// assignments, by position and field)
    fhyp: HashMap<(String, usize), Vec<(bool, i128)>>,
    frefuted: HashSet<(String, usize, bool, i128)>,
    fchecked: HashSet<(u32, u32, u32, usize)>,
    /// inferred bounds of `Int` function results: (lower, k); those a return breaks; the
    /// functions verified in this round
    rhyp: HashMap<String, Vec<(bool, i128)>>,
    rrefuted: HashSet<(String, bool, i128)>,
    rverified: HashSet<String>,
    /// atoms whose value is a function of other values (products, `/` and `%` of
    /// non-constants, call results): the procedure treats them as unknowns, so facts about
    /// them can be satisfiable for it and impossible for the program
    derived: HashSet<usize>,
    /// the ranges of the integer values of the current function (`Int`: 64 bits, `UInt8`:
    /// 0..=255, ...): used only when a goal fails without them, so proofs stay fast
    tyax: Vec<F>,
    /// the same for `Int` values (64 bits): only for goals with constants near 2^63
    tyax_int: Vec<F>,
    /// integer element reads `a[i]` of this function: (array key, index, value)
    reads: Vec<(String, Lin, Lin)>,
    /// arrays made by `a[i] = v`: new array key -> (old array, index, value)
    stores: HashMap<String, (Val, Lin, Lin)>,
    /// string literals by the atom that stands for them: pure functions of their text
    /// (`char_count`, `len`) are evaluated, so `pad_left_with(3, "0")` proves its
    /// `requires char_count(fill) == 1`
    str_lits: HashMap<usize, String>,
}

/// Prover calls that loop-invariant inference may make in one function (32 since loops
/// over arrays and the `Rate` candidates also use it): a candidate that
/// needs the prover once they are spent is dropped (deterministic, so builds are
/// reproducible).
const INFER_BUDGET: u32 = 32;
/// Proofs for the `NonNeg` and `Below` candidates in one function (see `extra_budget`).
const EXTRA_BUDGET: u32 = 24;

/// A candidate loop invariant relating a variable at the head of an iteration to its
/// value when the loop was entered (see `infer_loop`).
#[derive(Clone)]
enum Cand {
    /// the integer variable is at least its entry value
    Ge(LocalId, Lin),
    /// the integer variable is at most its entry value
    Le(LocalId, Lin),
    /// the array variable keeps its entry length
    Len(LocalId, Lin),
    /// the integer variable has grown by at most the number of iterations run so far:
    /// `v <= entry + base`, where `base` is that number at the start of an iteration
    /// (`i - lo` for a range loop's counter `i`), one more at its end. A counter bumped
    /// at most once per iteration of a loop over an array is then bounded by the
    /// array's length, and its overflow check goes.
    Rate(LocalId, Lin, Lin),
    /// the integer variable is non-negative (kept only if it is on entry)
    NonNeg(LocalId),
    /// the integer variable is below a length known on entry, `v < len` (kept only if it
    /// is on entry): a probe `i = (i + 1) & mask` over a table whose `mask` is its length
    /// minus one keeps its index in range, and the check on `t[i]` goes
    Below(LocalId, Lin),
}

impl<'a> Verifier<'a> {
    fn fresh(&mut self) -> Lin {
        self.n += 1;
        Lin::var(self.n)
    }

    fn atom(&mut self, key: String) -> (Lin, bool) {
        if let Some(&v) = self.atoms.get(&key) {
            return (Lin::var(v), false);
        }
        self.n += 1;
        self.atoms.insert(key, self.n);
        (Lin::var(self.n), true)
    }

    /// The text of a string literal, if `v` is one.
    fn str_lit(&self, v: &Val) -> Option<String> {
        match v {
            Val::Obj(l) if l.k == 0 && l.c.len() == 1 => {
                let (&id, &a) = l.c.iter().next()?;
                if a == 1 {
                    self.str_lits.get(&id).cloned()
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn val_key(&self, v: &Val) -> Option<String> {
        match v {
            Val::Int(l) | Val::Obj(l) => Some(l.key()),
            _ => None,
        }
    }

    /// The length of the array or string with value `v` (an atom, `>= 0`).
    fn len_of(&mut self, v: &Val) -> Option<Lin> {
        let k = format!("len({})", self.val_key(v)?);
        let (l, new) = self.atom(k);
        if new {
            self.len_axioms(&l);
        }
        Some(l)
    }

    /// `0 <= len <= MAX_LEN` for a new length atom.
    fn len_axioms(&mut self, l: &Lin) {
        self.axioms.push(F::Ge(l.clone()));
        if let Some(room) = Lin::konst(MAX_LEN).sub(l) {
            self.axioms.push(F::Ge(room));
        }
    }

    /// The array `new` has the length of `old`: `new` shares its length atom when it has
    /// none yet (so that a loop's "keeps its length" invariant is seen without a proof),
    /// otherwise a fact says so.
    fn same_len(&mut self, old: &Val, new: &Val, st: &mut State) {
        let (Some(ko), Some(kn)) = (self.val_key(old), self.val_key(new)) else {
            return;
        };
        let Some(a0) = self.len_of(old) else { return };
        let kn = format!("len({})", kn);
        match self.atoms.get(&kn).copied() {
            None => {
                if let Some(&i) = self.atoms.get(&format!("len({})", ko)) {
                    self.atoms.insert(kn, i);
                }
            }
            Some(_) => {
                if let Some(d) = self.len_of(new).and_then(|a1| a1.sub(&a0)) {
                    st.facts.push(F::Eq(d));
                }
            }
        }
    }

    /// A write through the place `pl` that the model does not follow: its variable gets a
    /// new value, which keeps what the write cannot change. Through `a[i]...` the array
    /// keeps its length; through `s.f...` the other fields keep their values (integers)
    /// and lengths (arrays), and `s.f[i]...` keeps the length of `s.f`.
    fn havoc_place(&mut self, pl: &TPlace, st: &mut State) {
        let old = st.env.get(&pl.root).cloned();
        let mut s = HashSet::new();
        s.insert(pl.root);
        self.havoc(st, &s);
        let (Some(old), Some(new)) = (old, st.env.get(&pl.root).cloned()) else {
            return;
        };
        match pl.path.first() {
            Some(PlaceElem::Index(_)) => self.same_len(&old, &new, st),
            Some(PlaceElem::Field(j)) => {
                let Some(t) = self
                    .p
                    .fns
                    .get(&self.cur)
                    .and_then(|f| f.locals.get(pl.root))
                    .map(|l| l.ty.clone())
                else {
                    return;
                };
                if !matches!((&old, &new), (Val::Obj(_), Val::Obj(_))) {
                    return;
                }
                let fts = self.struct_fields(&t).unwrap_or_default();
                for (k, ft) in fts.iter().enumerate() {
                    let keep_len = matches!(ft, Ty::Array(_))
                        && (k != *j || matches!(pl.path.get(1), Some(PlaceElem::Index(_))));
                    if k == *j && !keep_len {
                        continue;
                    }
                    match ft {
                        Ty::Int => {
                            let (fo, fnew) =
                                (self.field_of(&old, k, ft), self.field_of(&new, k, ft));
                            if let (Val::Int(a), Val::Int(b)) = (&fo, &fnew) {
                                if let Some(d) = b.sub(a) {
                                    st.facts.push(F::Eq(d));
                                }
                            }
                        }
                        Ty::Array(_) if keep_len => {
                            let (fo, fnew) =
                                (self.field_of(&old, k, ft), self.field_of(&new, k, ft));
                            self.same_len(&fo, &fnew, st);
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    /// The atom of the length of `v`, if it has one.
    fn len_atom(&self, v: &Val) -> Option<usize> {
        let k = self.val_key(v)?;
        self.atoms.get(&format!("len({})", k)).copied()
    }

    /// Whether the length of the value `v` already has an atom.
    fn has_len(&self, v: &Val) -> bool {
        self.val_key(v)
            .is_some_and(|k| self.atoms.contains_key(&format!("len({})", k)))
    }

    /// `lo <= l <= hi` for the range of the integer type `t` (nothing for other types).
    fn ty_range(l: &Lin, t: &Ty) -> Option<F> {
        let (lo, hi) = match t {
            Ty::Int => (i64::MIN as i128, i64::MAX as i128),
            Ty::IntN(w) => {
                let (a, b) = w.range();
                (a as i128, b as i128)
            }
            _ => return None,
        };
        let a = l.add(&Lin::konst(-lo))?;
        let b = Lin::konst(hi).sub(l)?;
        Some(F::And(vec![F::Ge(a), F::Ge(b)]))
    }

    /// Record the range of the type `t` for the new value `l`.
    fn note_range(&mut self, l: &Lin, t: &Ty) {
        if let Some(f) = Self::ty_range(l, t) {
            if *t == Ty::Int {
                self.tyax_int.push(f);
            } else {
                self.tyax.push(f);
            }
        }
    }

    /// `r` is `min(a, b)` (or `max`): `b` when it is strictly smaller (larger), else `a`.
    fn min_max(is_min: bool, a: &Lin, b: &Lin, r: &Lin) -> Option<F> {
        let (lt, ge) = if is_min {
            (a.sub(b)?.add(&Lin::konst(-1))?, b.sub(a)?)
        } else {
            (b.sub(a)?.add(&Lin::konst(-1))?, a.sub(b)?)
        };
        Some(F::Or(vec![
            F::And(vec![F::Ge(lt), F::Eq(r.sub(b)?)]),
            F::And(vec![F::Ge(ge), F::Eq(r.sub(a)?)]),
        ]))
    }

    /// What `&`, `|`, `^` and `>>` (with a constant shift) give, as lemmas on the result
    /// `v` of `x op y`, for 64-bit two's complement values.
    fn bit_lemmas(&mut self, op: BinOp, x: &Lin, y: &Lin, v: &Lin) {
        let ge = |a: &Lin, b: &Lin| a.sub(b).map(F::Ge);
        let nonneg = |a: &Lin| F::Ge(a.clone());
        let mut add = |c: F, d: Option<F>| {
            if let Some(d) = d {
                self.lemmas.push((c, d));
            }
        };
        match op {
            BinOp::BitAnd => {
                // a non-negative operand clears the sign bit and keeps a subset of its bits
                for (a, b) in [(x, y), (y, x)] {
                    let _ = b;
                    add(nonneg(a), ge(a, v).map(|hi| F::And(vec![nonneg(v), hi])));
                }
                // two negative operands: the result is negative and at most each
                let neg = |a: &Lin| a.scale(-1).and_then(|n| n.add(&Lin::konst(-1))).map(F::Ge);
                if let (Some(nx), Some(ny), Some(nv)) = (neg(x), neg(y), neg(v)) {
                    add(
                        F::And(vec![nx, ny]),
                        ge(x, v).and_then(|a| Some(F::And(vec![nv, a, ge(y, v)?]))),
                    );
                }
            }
            BinOp::BitOr | BinOp::BitXor => {
                // two non-negative operands: non-negative, at most their sum, and below
                // the power of two above both
                let both = F::And(vec![nonneg(x), nonneg(y)]);
                let sum = x.add(y).and_then(|s| ge(&s, v));
                let mut c = vec![nonneg(v)];
                c.extend(sum);
                if op == BinOp::BitOr {
                    c.extend(ge(v, x));
                    c.extend(ge(v, y));
                }
                add(both.clone(), Some(F::And(c)));
                for k in [1u32, 2, 4, 7, 8, 15, 16, 31, 32] {
                    let m = Lin::konst((1i128 << k) - 1);
                    let (Some(cx), Some(cy), Some(cv)) = (ge(&m, x), ge(&m, y), ge(&m, v)) else {
                        continue;
                    };
                    add(F::And(vec![both.clone(), cx, cy]), Some(cv));
                }
            }
            BinOp::Shr => {
                // arithmetic shift by a constant: floor(x / 2^k)
                if let Some(k) = y.as_const().filter(|k| (0..=62).contains(k)) {
                    let p = 1i128 << k;
                    let kv = v.scale(p);
                    let lo = kv.as_ref().and_then(|kv| ge(x, kv));
                    let hi = kv
                        .and_then(|kv| kv.add(&Lin::konst(p - 1)))
                        .and_then(|t| ge(&t, x));
                    if let (Some(lo), Some(hi)) = (lo, hi) {
                        add(F::True, Some(F::And(vec![lo, hi])));
                    }
                }
            }
            _ => {}
        }
    }

    /// The element `a[i]` (of type `t`): the same term for the same array and index
    /// expression, equal to any other read of `a` at an equal index, and after
    /// `a = old` with `[j] = v`, equal to `v` at `j` and to `old[i]` elsewhere.
    fn read_elem(&mut self, av: &Val, iv: &Val, t: &Ty, depth: u32) -> Val {
        let (Some(ak), Some(ik)) = (self.val_key(av), self.val_key(iv)) else {
            return self.opaque(None, t);
        };
        let k = format!("({})[{}]", ak, ik);
        let new = !self.atoms.contains_key(&k);
        let v = self.opaque(Some(k), t);
        let (true, Val::Int(i), Val::Int(x)) = (new, iv, &v) else {
            return v;
        };
        let same_arr = self.reads.iter().filter(|r| r.0 == ak).count();
        if same_arr < 32 {
            let others: Vec<(Lin, Lin)> = self
                .reads
                .iter()
                .filter(|r| r.0 == ak)
                .map(|r| (r.1.clone(), r.2.clone()))
                .collect();
            for (j, y) in others {
                if let (Some(dij), Some(dxy)) = (i.sub(&j), x.sub(&y)) {
                    self.lemmas.push((F::Eq(dij), F::Eq(dxy)));
                }
            }
        }
        self.reads.push((ak.clone(), i.clone(), x.clone()));
        if depth < 4 {
            if let Some((old, j, sv)) = self.stores.get(&ak).cloned() {
                if let (Some(dij), Some(dxv)) = (i.sub(&j), x.sub(&sv)) {
                    self.lemmas.push((F::Eq(dij.clone()), F::Eq(dxv)));
                    if let (Some(ne), Val::Int(ox)) =
                        (F::Eq(dij).not(), self.read_elem(&old, iv, t, depth + 1))
                    {
                        if let Some(d) = x.sub(&ox) {
                            self.lemmas.push((ne, F::Eq(d)));
                        }
                    }
                }
            }
        }
        v
    }

    /// The field types of the struct type `t`.
    fn struct_fields(&self, t: &Ty) -> Option<Vec<Ty>> {
        let Ty::Adt(n, targs) = t else { return None };
        let si = self.p.structs.get(n)?;
        let sub: HashMap<String, Ty> = si
            .type_params
            .iter()
            .cloned()
            .zip(targs.iter().cloned())
            .collect();
        Some(si.fields.iter().map(|(_, ft)| ft.subst(&sub)).collect())
    }

    /// Field `i` (of type `t`) of the struct value `v`.
    fn field_of(&mut self, v: &Val, i: usize, t: &Ty) -> Val {
        let k = self.val_key(v).map(|k| format!("({}).f{}", k, i));
        self.opaque(k, t)
    }

    /// The inferred bounds of field `i` of a struct of type `sty` for its value `f`, as
    /// facts of `st` (the strongest each way; once per field atom and state). Facts, not
    /// axioms: the atom may be that of the value stored, which only has the bounds from
    /// the write on.
    fn field_bounds(&mut self, sty: &Ty, i: usize, f: &Val, st: &mut State) {
        let Ty::Adt(name, _) = sty else { return };
        if !self.fhyp.contains_key(&(name.clone(), i)) {
            return;
        }
        let Some(l) = self.bounded_value(name, i, f) else {
            return;
        };
        let hs = &self.fhyp[&(name.clone(), i)];
        if !st.fbound.insert(l.key()) {
            return;
        }
        let lo = hs.iter().filter(|h| h.0).map(|h| h.1).max();
        let hi = hs.iter().filter(|h| !h.0).map(|h| h.1).min();
        if let Some(g) = lo.and_then(|k| l.sub(&Lin::konst(k))) {
            st.facts.push(F::Ge(g));
        }
        if let Some(g) = hi.and_then(|k| Lin::konst(k).sub(&l)) {
            st.facts.push(F::Ge(g));
        }
    }

    /// What inferred bounds on a value are about: an `Int`'s value, an array's length.
    fn bounded(&mut self, v: &Val) -> Val {
        match v {
            Val::Int(_) => v.clone(),
            Val::Obj(_) => self.len_of(v).map_or(Val::Unknown, Val::Int),
            _ => Val::Unknown,
        }
    }

    /// What a field's inferred bounds are about: an `Int` field's value, an array field's
    /// length.
    fn bounded_value(&mut self, sname: &str, i: usize, f: &Val) -> Option<Lin> {
        let ft = self.p.structs.get(sname)?.fields.get(i)?.1.clone();
        match (ft, f) {
            (Ty::Int, Val::Int(l)) => Some(l.clone()),
            (Ty::Array(_), Val::Obj(_)) => self.len_of(f),
            _ => None,
        }
    }

    /// The term a parameter candidate bounds, from the parameters' values `vals`: the
    /// parameter `pi` itself (an array's length), or for `pi >= PAIR` the sum of two
    /// integer parameters (`from + to <= 3`: octagon-style relations, Miné 2006).
    fn param_term(&mut self, pi: usize, vals: &[Val]) -> Val {
        if pi >= PAIR {
            let (i, j) = ((pi - PAIR) / 1024, (pi - PAIR) % 1024);
            return match (vals.get(i), vals.get(j)) {
                (Some(Val::Int(a)), Some(Val::Int(b))) => {
                    a.add(b).map(Val::Int).unwrap_or(Val::Unknown)
                }
                _ => Val::Unknown,
            };
        }
        let v = vals.get(pi).cloned().unwrap_or(Val::Unknown);
        self.bounded(&v)
    }

    /// How many of the candidate bounds `ks` (weakest first) on `v` follow from `facts`:
    /// `v >= k` implies every weaker one, so they hold up to some point, found by a
    /// binary search.
    fn holding_prefix(&self, v: &Val, lower: bool, ks: &[i128], facts: &[F]) -> usize {
        let Val::Int(l) = v else { return 0 };
        if ks.is_empty() {
            return 0;
        }
        let goal = |k: i128| -> Option<F> {
            if lower {
                l.sub(&Lin::konst(k)).map(F::Ge)
            } else {
                Lin::konst(k).sub(l).map(F::Ge)
            }
        };
        // the facts about `l` (the same for every candidate) in disjunctive normal form,
        // once: each probe then only adds its negated goal to each conjunct
        let mut vs = BTreeSet::new();
        let conjs = goal(0).and_then(|g| {
            let small: Vec<F> = facts.iter().filter(|f| f_size(f) <= 40).cloned().collect();
            let a = slice(&small, &g);
            for f in a.iter().chain([&g]) {
                f_vars(f, &mut vs);
            }
            dnf(&F::And(a))
        });
        let lemmas = self.lemmas.iter().any(|(_, c)| {
            let mut cv = BTreeSet::new();
            f_vars(c, &mut cv);
            !cv.is_disjoint(&vs)
        });
        let plain = |k: i128| -> bool {
            let Some(ng) = goal(k).and_then(|g| g.not()) else {
                return false;
            };
            match (&conjs, &ng) {
                (Some(cs), F::Ge(n)) => cs.iter().all(|c| {
                    let mut c = c.clone();
                    c.push(Atom::Ge(n.clone()));
                    unsat(&c) == Some(true)
                }),
                _ => goal(k).is_some_and(|g| self.holds_quick(&g, facts)),
            }
        };
        // the strongest candidate usually holds (the others follow from it)
        if plain(ks[ks.len() - 1]) {
            return ks.len();
        }
        let (mut lo, mut hi) = (0, ks.len() - 1);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if plain(ks[mid]) {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        // past what the facts alone give, the lemmas (`x & 255`, `abs(x)`) may give more
        let (mut l2, mut h2) = (
            lo,
            if lemmas || conjs.is_none() {
                ks.len()
            } else {
                lo
            },
        );
        while l2 < h2 {
            let mid = (l2 + h2) / 2;
            if goal(ks[mid]).is_some_and(|g| self.holds_quick(&g, facts)) {
                l2 = mid + 1;
            } else {
                h2 = mid;
            }
        }
        l2
    }

    /// The candidates of `hs` (`(lower, k)`) that `v` does not satisfy in `st`.
    fn failing(&mut self, hs: &[(bool, i128)], v: &Val, st: &State) -> Vec<(bool, i128)> {
        let mut facts = self.context(st, &State::default());
        // the unfolded definitions too (`r == a - b` of a checked operation)
        facts.extend(st.defs.iter().cloned());
        let mut out = vec![];
        for lower in [true, false] {
            let mut ks: Vec<i128> = hs.iter().filter(|h| h.0 == lower).map(|h| h.1).collect();
            ks.sort_unstable();
            if !lower {
                ks.reverse();
            }
            ks.dedup();
            let n = self.holding_prefix(v, lower, &ks, &facts);
            out.extend(ks[n..].iter().map(|&k| (lower, k)));
        }
        out
    }

    /// In a Houdini round, at a return of the function being verified with value `v`:
    /// refute the candidate bounds of its result that `v` does not satisfy.
    fn check_result(&mut self, v: &Val, st: &State) {
        if !self.skip_goals || self.quiet || self.unfolding || st.dead {
            return;
        }
        let cur = self.cur.clone();
        let Some(hs) = self.rhyp.get(&cur) else {
            return;
        };
        let hs: Vec<(bool, i128)> = hs
            .iter()
            .filter(|h| !self.rrefuted.contains(&(cur.clone(), h.0, h.1)))
            .copied()
            .collect();
        let v = &self.bounded(v);
        for (lo, k) in self.failing(&hs, v, st) {
            self.rrefuted.insert((cur.clone(), lo, k));
        }
    }

    /// The inferred bounds of every field of the clean value of the unpacked parameter `id`,
    /// as facts.
    fn clean_bounds(&mut self, id: LocalId, st: &mut State) {
        let Some(v) = st.env.get(&id).cloned() else {
            return;
        };
        let Some(t) = self
            .p
            .fns
            .get(&self.cur)
            .and_then(|f| f.locals.get(id))
            .map(|l| l.ty.clone())
        else {
            return;
        };
        let fts = self.struct_fields(&t).unwrap_or_default();
        for (i, ft) in fts.iter().enumerate() {
            let fv = self.field_of(&v, i, ft);
            self.field_bounds(&t, i, &fv, st);
        }
    }

    /// In a Houdini round, for the unpacked parameter `id` about to be joined from the
    /// branch states `a` and `b`: per field with candidate bounds, the strongest lower and
    /// upper candidate that holds on both sides.
    fn field_hull(
        &mut self,
        id: LocalId,
        a: &State,
        b: &State,
    ) -> Vec<(usize, Option<i128>, Option<i128>)> {
        let mut out = vec![];
        if !self.skip_goals || self.quiet || self.unfolding || self.infer_depth > 0 {
            return out;
        }
        let Some(t) = self
            .p
            .fns
            .get(&self.cur)
            .and_then(|f| f.locals.get(id))
            .map(|l| l.ty.clone())
        else {
            return out;
        };
        let Ty::Adt(sname, _) = &t else { return out };
        let (Some(va), Some(vb)) = (a.env.get(&id).cloned(), b.env.get(&id).cloned()) else {
            return out;
        };
        let fts = self.struct_fields(&t).unwrap_or_default();
        // the plain facts of each side (no quantifier instantiation: candidate bounds
        // are about fields set by plain arithmetic)
        let side = |s: &State, ax: &[F]| -> Vec<F> {
            s.facts
                .iter()
                .chain(ax.iter())
                .chain(s.defs.iter())
                .cloned()
                .collect()
        };
        let (fa, fb) = (side(a, &self.axioms), side(b, &self.axioms));
        for (i, ft) in fts.iter().enumerate() {
            let Some(hs) = self.fhyp.get(&(sname.clone(), i)).cloned() else {
                continue;
            };
            let hs: Vec<(bool, i128)> = hs
                .iter()
                .filter(|h| !self.frefuted.contains(&(sname.clone(), i, h.0, h.1)))
                .copied()
                .collect();
            let xa = self.field_of(&va, i, ft);
            let xb = self.field_of(&vb, i, ft);
            // the same value on both sides keeps the facts it has
            if same(&xa, &xb) {
                continue;
            }
            let (Some(la), Some(lb)) = (
                self.bounded_value(sname, i, &xa),
                self.bounded_value(sname, i, &xb),
            ) else {
                continue;
            };
            let mut best = [None, None];
            for (n, lower) in [true, false].into_iter().enumerate() {
                let mut ks: Vec<i128> = hs.iter().filter(|h| h.0 == lower).map(|h| h.1).collect();
                ks.sort_unstable();
                if !lower {
                    ks.reverse();
                }
                ks.dedup();
                let na = self.holding_prefix(&Val::Int(la.clone()), lower, &ks, &fa);
                let nb = self.holding_prefix(&Val::Int(lb.clone()), lower, &ks, &fb);
                let m = na.min(nb);
                if m > 0 {
                    best[n] = Some(ks[m - 1]);
                }
            }
            if best[0].is_some() || best[1].is_some() {
                out.push((i, best[0], best[1]));
            }
        }
        out
    }

    /// Publish every dirty unpacked parameter (at a loop's entry, the end of its body, a
    /// `break` or `continue`): loop heads and exits then see their fields in bounds.
    fn publish_dirty(&mut self, st: &mut State) {
        let ids: Vec<LocalId> = st.dirty.iter().copied().collect();
        for id in ids {
            self.publish(id, st);
        }
        st.dirty.clear();
        st.clean.clear();
    }

    /// In a Houdini round, where the unpacked parameter `id` is published (a return, a use
    /// of it whole, a loop boundary): refute the candidate bounds its fields do not
    /// satisfy.
    fn publish(&mut self, id: LocalId, st: &State) {
        if !self.skip_goals || self.quiet || self.unfolding || st.dead {
            return;
        }
        let Some(v) = st.env.get(&id).cloned() else {
            return;
        };
        let Some(t) = self
            .p
            .fns
            .get(&self.cur)
            .and_then(|f| f.locals.get(id))
            .map(|l| l.ty.clone())
        else {
            return;
        };
        let Ty::Adt(sname, _) = &t else { return };
        let fts = self.struct_fields(&t).unwrap_or_default();
        for (i, ft) in fts.iter().enumerate() {
            let key = (sname.clone(), i);
            let Some(hs) = self.fhyp.get(&key).cloned() else {
                continue;
            };
            let fv = self.field_of(&v, i, ft);
            if let Some(cv) = st.clean.get(&id) {
                if same(&fv, &self.field_of(cv, i, ft)) {
                    continue;
                }
            }
            let bv = match self.bounded_value(sname, i, &fv) {
                Some(l) => Val::Int(l),
                None => Val::Unknown,
            };
            let hs: Vec<(bool, i128)> = hs
                .iter()
                .filter(|h| !self.frefuted.contains(&(sname.clone(), i, h.0, h.1)))
                .copied()
                .collect();
            let fl = self.failing(&hs, &bv, st);
            for (lo, k) in fl {
                self.frefuted.insert((sname.clone(), i, lo, k));
            }
        }
    }

    /// In a Houdini round, the write of `v` to field `i` of struct `sname` at `site`:
    /// refute the candidate bounds it does not establish.
    fn check_field_write(&mut self, sname: &str, i: usize, v: &Val, site: Span, st: &State) {
        if !self.skip_goals || self.quiet || self.unfolding || st.dead {
            return;
        }
        let key = (sname.to_string(), i);
        let Some(hs) = self.fhyp.get(&key).cloned() else {
            return;
        };
        self.fchecked.insert((site.file, site.line, site.col, i));
        let v = &match self.bounded_value(sname, i, v) {
            Some(l) => Val::Int(l),
            None => Val::Unknown,
        };
        let hs: Vec<(bool, i128)> = hs
            .iter()
            .filter(|h| !self.frefuted.contains(&(key.0.clone(), i, h.0, h.1)))
            .copied()
            .collect();
        for (lo, k) in self.failing(&hs, v, st) {
            self.frefuted.insert((key.0.clone(), i, lo, k));
        }
    }

    /// `len(f) == L` for the value `f` of field `i` of a struct of type `st` whose arrays
    /// in that field all have length `L` (an axiom: it holds of every value of the type).
    fn field_len_axiom(&mut self, st: &Ty, i: usize, f: &Val) {
        let Ty::Adt(name, _) = st else { return };
        let Some(&n) = self.flen.get(&(name.clone(), i)) else {
            return;
        };
        let Some(k) = self.val_key(f) else { return };
        if !self.flen_done.insert(k) {
            return;
        }
        if let Some(d) = self.len_of(f).and_then(|l| l.add(&Lin::konst(-n))) {
            self.axioms.push(F::Eq(d));
        }
    }

    /// Make field `i` of the new struct value `nv` the value `fv`: the same atom when
    /// `fv` is one, else an equation on this path.
    fn set_field(&mut self, nv: &Val, i: usize, fv: &Val, st: &mut State) {
        let Some(k) = self.val_key(nv).map(|k| format!("({}).f{}", k, i)) else {
            return;
        };
        match fv {
            Val::Int(l) | Val::Obj(l)
                if l.k == 0 && l.c.len() == 1 && l.c.values().all(|&a| a == 1) =>
            {
                let (&id, _) = l.c.iter().next().unwrap();
                if !self.atoms.contains_key(&k) {
                    self.atoms.insert(k, id);
                    return;
                }
                if let (Val::Int(_), Some(&old)) = (fv, self.atoms.get(&k)) {
                    if let Some(d) = Lin::var(old).sub(l) {
                        st.facts.push(F::Eq(d));
                    }
                }
            }
            // any other integer (`-x`, `x + 1`): an equation on this path
            Val::Int(l) => {
                let (a, _) = self.atom(k);
                if let Some(d) = a.sub(l) {
                    st.facts.push(F::Eq(d));
                }
            }
            _ => {}
        }
    }

    /// The struct value `old` (of type `t`) with the field at `path` set to `v`: a new
    /// identity whose other fields are those of `old`. `None` when `t` is no struct.
    fn with_field(
        &mut self,
        old: &Val,
        t: &Ty,
        path: &[usize],
        v: &Val,
        st: &mut State,
    ) -> Option<Val> {
        let fts = self.struct_fields(t)?;
        let (&i, rest) = path.split_first()?;
        let ft = fts.get(i)?.clone();
        let nv = Val::Obj(self.fresh());
        for (j, fty) in fts.iter().enumerate() {
            if j == i {
                continue;
            }
            if matches!(old, Val::Obj(_)) && !matches!(fty, Ty::Bool) {
                let fv = self.field_of(old, j, fty);
                self.set_field(&nv, j, &fv, st);
            }
        }
        let fv = if rest.is_empty() {
            v.clone()
        } else {
            let sub = match old {
                Val::Obj(_) => self.field_of(old, i, &ft),
                _ => Val::Unknown,
            };
            self.with_field(&sub, &ft, rest, v, st)
                .unwrap_or(Val::Unknown)
        };
        self.set_field(&nv, i, &fv, st);
        Some(nv)
    }

    /// A new struct value (of type `t`) whose integer fields are those of `a` under the
    /// facts `side_a` and those of `b` under `side_b`.
    fn join_struct(
        &mut self,
        a: &Val,
        b: &Val,
        t: &Ty,
        side_a: &mut Vec<F>,
        side_b: &mut Vec<F>,
        depth: u32,
    ) -> Option<Val> {
        if depth > 2 {
            return None;
        }
        let fts = self.struct_fields(t)?;
        let r = Val::Obj(self.fresh());
        for (j, ft) in fts.iter().enumerate() {
            match ft {
                Ty::Int | Ty::IntN(_) => {
                    let (fa, fb) = (self.field_of(a, j, ft), self.field_of(b, j, ft));
                    if let (Val::Int(la), Val::Int(lb)) = (&fa, &fb) {
                        if la == lb {
                            let mut tmp = State::default();
                            self.set_field(&r, j, &fa, &mut tmp);
                            continue;
                        }
                        let Val::Int(lr) = self.field_of(&r, j, ft) else {
                            continue;
                        };
                        if let (Some(da), Some(db)) = (lr.sub(la), lr.sub(lb)) {
                            side_a.push(F::Eq(da));
                            side_b.push(F::Eq(db));
                        }
                    }
                }
                Ty::Adt(..) => {
                    let (fa, fb) = (self.field_of(a, j, ft), self.field_of(b, j, ft));
                    if same(&fa, &fb) {
                        let mut tmp = State::default();
                        self.set_field(&r, j, &fa, &mut tmp);
                    } else if let Some(fr) =
                        self.join_struct(&fa, &fb, ft, side_a, side_b, depth + 1)
                    {
                        let mut tmp = State::default();
                        self.set_field(&r, j, &fr, &mut tmp);
                    }
                }
                // an array or string: the same value, or a new one with the length of
                // each side's
                Ty::Array(_) | Ty::Str => {
                    let (fa, fb) = (self.field_of(a, j, ft), self.field_of(b, j, ft));
                    if same(&fa, &fb) {
                        let mut tmp = State::default();
                        self.set_field(&r, j, &fa, &mut tmp);
                    } else if self.has_len(&fa) || self.has_len(&fb) {
                        let fr = self.field_of(&r, j, ft);
                        if let (Some(lr), Some(la), Some(lb)) =
                            (self.len_of(&fr), self.len_of(&fa), self.len_of(&fb))
                        {
                            if let (Some(da), Some(db)) = (lr.sub(&la), lr.sub(&lb)) {
                                side_a.push(F::Eq(da));
                                side_b.push(F::Eq(db));
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Some(r)
    }

    fn fresh_val(&mut self, t: &Ty) -> Val {
        let l = self.fresh();
        if matches!(t, Ty::Int | Ty::IntN(_)) {
            self.note_range(&l, t);
            Val::Int(l)
        } else {
            Val::Obj(l)
        }
    }

    fn opaque(&mut self, key: Option<String>, t: &Ty) -> Val {
        let (l, new) = match key {
            Some(k) => self.atom(k),
            None => (self.fresh(), true),
        };
        if matches!(t, Ty::Int | Ty::IntN(_)) {
            if new {
                self.note_range(&l, t);
            }
            Val::Int(l)
        } else if *t == Ty::Bool {
            Val::Unknown
        } else {
            Val::Obj(l)
        }
    }

    /// What is known about a `Float` value.
    fn fget(&self, v: &Val, st: &State) -> Iv {
        match v {
            Val::Obj(l) => st.fiv.get(&l.key()).copied().unwrap_or(Iv::TOP),
            _ => Iv::TOP,
        }
    }

    /// Record bounds of a `Float` value (meeting what was known).
    fn fset(&self, v: &Val, iv: Iv, st: &mut State) {
        if let Val::Obj(l) = v {
            let k = l.key();
            let m = match st.fiv.get(&k) {
                Some(old) => old.meet(&iv),
                None => iv,
            };
            if m.no_number() && !m.nan {
                // no value satisfies what was assumed: this path cannot run
                st.dead = true;
            }
            st.fiv.insert(k, m);
        }
    }

    /// A new `Float` value with these bounds.
    fn fval(&mut self, iv: Iv, st: &mut State) -> Val {
        let v = Val::Obj(self.fresh());
        self.fset(&v, iv, st);
        v
    }

    /// Narrow the bounds of `Float` values from a condition known to be `holds` (already
    /// evaluated in `st`: its parts are evaluated again, quietly).
    fn refine(&mut self, c: &TExpr, holds: bool, st: &mut State) {
        let saved = std::mem::replace(&mut self.refining, true);
        self.refine_parts(c, holds, st);
        self.refining = saved;
    }

    fn refine_parts(&mut self, c: &TExpr, holds: bool, st: &mut State) {
        match &c.kind {
            TExprKind::Binary(BinOp::And, a, b) if holds => {
                self.refine_parts(a, true, st);
                self.refine_parts(b, true, st);
            }
            TExprKind::Binary(BinOp::Or, a, b) if !holds => {
                self.refine_parts(a, false, st);
                self.refine_parts(b, false, st);
            }
            TExprKind::Unary(UnOp::Not, x) => self.refine_parts(x, !holds, st),
            TExprKind::Binary(op, l, r) if l.ty == Ty::Float => {
                let Some(cmp) = cmp_of(*op) else { return };
                let a = self.eval_quiet(l, st);
                let b = self.eval_quiet(r, st);
                let (ia, ib) = (self.fget(&a, st), self.fget(&b, st));
                self.fset(&a, ia.constrain(cmp, &ib, holds), st);
                self.fset(&b, ib.constrain(cmp.flip(), &ia, holds), st);
            }
            TExprKind::Builtin { op, args }
                if matches!(
                    op,
                    Builtin::FloatIsNan | Builtin::FloatIsFinite | Builtin::FloatIsInf
                ) && !args.is_empty() =>
            {
                let v = self.eval_quiet(&args[0].expr, st);
                let inf = f64::INFINITY;
                let iv = match (op, holds) {
                    (Builtin::FloatIsNan, true) => Iv::range(inf, -inf, true),
                    (Builtin::FloatIsNan, false) => Iv::range(-inf, inf, false),
                    (Builtin::FloatIsFinite, true) => Iv::range(-f64::MAX, f64::MAX, false),
                    (Builtin::FloatIsInf, false) => return,
                    (Builtin::FloatIsInf, true) => Iv::range(-inf, inf, false),
                    _ => return,
                };
                self.fset(&v, iv, st);
            }
            _ => {}
        }
    }

    fn formula(&self, v: &Val) -> Option<F> {
        match v {
            Val::Bool(f) => Some(f.clone()),
            _ => None,
        }
    }

    /// Evaluate without recording obligations.
    fn eval_quiet(&mut self, e: &TExpr, st: &mut State) -> Val {
        let saved = std::mem::replace(&mut self.quiet, true);
        let v = self.eval(e, st);
        self.quiet = saved;
        v
    }

    /// Everything known in `st` (plus `extra`): its facts, the axioms and instances of its
    /// quantified facts at the index terms seen so far.
    fn context(&mut self, st: &State, extra: &State) -> Vec<F> {
        let mut facts: Vec<F> = st.facts.clone();
        facts.extend(extra.facts.iter().cloned());
        facts.extend(self.axioms.iter().cloned());
        let qfacts: Vec<QFact> = st
            .qfacts
            .iter()
            .chain(extra.qfacts.iter())
            .cloned()
            .collect();
        let mut n = 0;
        for qf in &qfacts {
            for t in self.terms.clone() {
                if n >= MAX_INSTANCES {
                    break;
                }
                let (Some(a), Some(b)) = (t.sub(&qf.lo), qf.hi.sub(&t)) else {
                    continue;
                };
                let Some(b) = b.add(&Lin::konst(-1)) else {
                    continue;
                };
                let inside = F::And(vec![F::Ge(a), F::Ge(b)]);
                if prove(&facts, &inside, &[]) != Status::Proved {
                    continue;
                }
                n += 1;
                let mut est = State {
                    env: qf.env.clone(),
                    ..State::default()
                };
                est.env.insert(qf.var, Val::Int(t.clone()));
                let v = self.eval_quiet(&qf.body, &mut est);
                if let Some(f) = self.formula(&v) {
                    facts.push(f);
                }
                facts.extend(est.facts);
            }
        }
        facts
    }

    /// Assume a condition: quantified facts are kept for instantiation.
    fn assume(&mut self, c: &TExpr, st: &mut State) {
        match &c.kind {
            TExprKind::Binary(BinOp::And, a, b) => {
                self.assume(a, st);
                self.assume(b, st);
            }
            TExprKind::Quant {
                all,
                var,
                lo,
                hi,
                inclusive,
                body,
            } => {
                let (Val::Int(l), Val::Int(h)) = (self.eval_quiet(lo, st), self.eval_quiet(hi, st))
                else {
                    return;
                };
                let Some(h) = (if *inclusive {
                    h.add(&Lin::konst(1))
                } else {
                    Some(h)
                }) else {
                    return;
                };
                if *all {
                    st.qfacts.push(QFact {
                        var: *var,
                        lo: l,
                        hi: h,
                        body: (**body).clone(),
                        env: st.env.clone(),
                    });
                } else {
                    // a witness
                    let i = self.fresh();
                    if let (Some(a), Some(b)) = (i.sub(&l), h.sub(&i)) {
                        st.facts.push(F::Ge(a));
                        st.facts
                            .push(F::Ge(b.add(&Lin::konst(-1)).unwrap_or(Lin::konst(0))));
                    }
                    let saved = st.env.insert(*var, Val::Int(i));
                    self.assume(body, st);
                    match saved {
                        Some(v) => st.env.insert(*var, v),
                        None => st.env.remove(var),
                    };
                }
            }
            _ => {
                let v = self.eval_quiet(c, st);
                if let Some(f) = self.formula(&v) {
                    st.facts.push(f);
                }
                self.refine(c, true, st);
            }
        }
    }

    /// Try to prove a condition evaluated in `est`, knowing `est` and `base`.
    fn goal(&mut self, c: &TExpr, est: &mut State, base: &State) -> Status {
        match &c.kind {
            TExprKind::Binary(BinOp::And, a, b) => {
                let sa = self.goal(a, est, base);
                let sb = self.goal(b, est, base);
                match (sa, sb) {
                    (Status::Proved, Status::Proved) => Status::Proved,
                    (Status::Violated, _) | (_, Status::Violated) => Status::Violated,
                    _ => Status::Unknown,
                }
            }
            TExprKind::Quant {
                all: true,
                var,
                lo,
                hi,
                inclusive,
                body,
            } => {
                let (Val::Int(l), Val::Int(h)) =
                    (self.eval_quiet(lo, est), self.eval_quiet(hi, est))
                else {
                    return Status::Unknown;
                };
                // an arbitrary index in the range
                let i = self.fresh();
                let mut e2 = est.clone();
                let (Some(a), Some(b)) = (i.sub(&l), h.sub(&i)) else {
                    return Status::Unknown;
                };
                e2.facts.push(F::Ge(a));
                e2.facts.push(F::Ge(if *inclusive {
                    b
                } else {
                    b.add(&Lin::konst(-1)).unwrap_or(Lin::konst(0))
                }));
                e2.env.insert(*var, Val::Int(i));
                match self.goal(body, &mut e2, base) {
                    Status::Proved => return Status::Proved,
                    // the range may be empty in some states
                    _ => {}
                }
                // a small constant range: each index in turn
                let (Some(lc), Some(hc)) = (l.as_const(), h.as_const()) else {
                    return Status::Unknown;
                };
                let hc = if *inclusive { hc } else { hc - 1 };
                if hc < lc || hc - lc >= 8 {
                    return Status::Unknown;
                }
                for k in lc..=hc {
                    let mut e3 = est.clone();
                    e3.env.insert(*var, Val::Int(Lin::konst(k)));
                    if self.goal(body, &mut e3, base) != Status::Proved {
                        return Status::Unknown;
                    }
                }
                Status::Proved
            }
            _ => {
                let gv = self.eval_quiet(c, est);
                match self.formula(&gv) {
                    Some(g) => {
                        let facts = self.context(est, base);
                        self.prove_with_defs(facts, &g, est, base)
                    }
                    None => Status::Unknown,
                }
            }
        }
    }

    /// Whether a call to `f` may be replaced by its body: a plain function with no early
    /// `return` and a small body.
    fn can_unfold(&mut self, name: &str, f: &TFn) -> bool {
        if let Some(&ok) = self.unfoldable.get(name) {
            return ok;
        }
        let text = format!("{:?}", f.body);
        let ok = !f.is_lambda
            && f.captures.is_empty()
            && !self.p.lemmas.contains(name)
            && f.type_params.is_empty()
            && f.body.tail.is_some()
            && text.len() < 20_000
            && !text.contains("Return(");
        self.unfoldable.insert(name.to_string(), ok);
        ok
    }

    /// In a lemma, a panic must be unreachable: an erased proof cannot stop the program.
    fn lemma_unreachable(&mut self, span: Span, st: &State) {
        if self.quiet || self.skip_goals || st.dead || !self.p.lemmas.contains(&self.cur) {
            return;
        }
        let status = self.lin_status(F::Ge(Lin::konst(-1)), st);
        self.out.push(Obligation {
            span,
            text: "this panic is unreachable".into(),
            func: self.cur.clone(),
            site: self.cur.clone(),
            is_requires: false,
            invariant: Some("unreachable"),
            status,
        });
    }

    /// Whether formula `g` holds in state `st`.
    /// Whether `g` follows from the facts connected to it (no unfolded definitions, no
    /// solver): a cheap check for the many candidate bounds Houdini tries.
    fn holds_quick(&self, g: &F, facts: &[F]) -> bool {
        // small facts only (at most 40 nodes): a large disjunction costs far more
        // than one candidate bound is worth
        fn small(f: &F, budget: &mut i32) -> bool {
            *budget -= 1;
            *budget >= 0
                && match f {
                    F::And(fs) | F::Or(fs) => fs.iter().all(|f| small(f, budget)),
                    _ => true,
                }
        }
        let small_facts: Vec<F> = facts
            .iter()
            .filter(|f| small(f, &mut 40))
            .cloned()
            .collect();
        let mut a = slice(&small_facts, g);
        let Some(ng) = g.not() else { return false };
        a.push(ng);
        if unsat_all(&a, &[]) == Some(true) {
            return true;
        }
        // the lemmas about the atoms in play (`x & 255`, `abs(x)`): their premises are
        // checked case by case, as in `prove`
        let mut vs = BTreeSet::new();
        for f in &a {
            f_vars(f, &mut vs);
        }
        let lemmas: Vec<(F, F)> = self
            .lemmas
            .iter()
            .filter(|(_, c)| {
                let mut cv = BTreeSet::new();
                f_vars(c, &mut cv);
                cv.iter().any(|v| vs.contains(v))
            })
            .take(16)
            .cloned()
            .collect();
        !lemmas.is_empty() && unsat_all(&a, &lemmas) == Some(true)
    }

    fn lin_status(&mut self, g: F, st: &State) -> Status {
        let facts = self.context(st, &State::default());
        self.prove_with_defs(facts, &g, st, &State::default())
    }

    /// Prove `g` from `facts`; failing that, also from the unfolded definitions.
    fn prove_with_defs(&mut self, facts: Vec<F>, g: &F, st: &State, base: &State) -> Status {
        let lemmas = self.lemmas.clone();
        let s = prove(&facts, g, &lemmas);
        if s == Status::Proved {
            return s;
        }
        let mut all = facts;
        all.extend(st.defs.iter().cloned());
        all.extend(base.defs.iter().cloned());
        let mut ranges = relevant(&self.tyax, &all, g);
        if f_big_const(g) {
            ranges.extend(relevant(&self.tyax_int, &all, g));
        }
        if st.defs.is_empty() && base.defs.is_empty() && ranges.is_empty() {
            return if s == Status::Violated {
                self.confirm_violation(st, base)
            } else {
                s
            };
        }
        // a violation found without the type ranges may be a model no value can reach
        // (it is confirmed below with them); an unknown goal may follow from them
        all.extend(ranges);
        match prove(&all, g, &lemmas) {
            Status::Violated => self.confirm_violation(st, base),
            s => s,
        }
    }

    /// A goal that fails wherever the facts hold is broken only if the facts can hold: when
    /// they say something about a derived atom (`x * x % 7 == 3`), the procedure's model
    /// may be one the program can never reach, so the goal is only unknown (checked at run
    /// time) instead of an error.
    fn confirm_violation(&self, st: &State, base: &State) -> Status {
        let mut vs = BTreeSet::new();
        for f in st.facts.iter().chain(base.facts.iter()) {
            f_vars(f, &mut vs);
        }
        if vs.iter().any(|v| self.derived.contains(v)) {
            Status::Unknown
        } else {
            Status::Violated
        }
    }

    /// Record a loop-termination obligation for the measure assert `e`.
    fn termination(&mut self, e: &TExpr, status: Status, what: &str) {
        let TExprKind::Assert(_, text) = &e.kind else {
            return;
        };
        if self.quiet {
            return;
        }
        self.out.push(Obligation {
            span: e.span,
            text: format!("{} ({})", text.trim_start_matches("loop "), what),
            func: self.cur.clone(),
            site: self.cur.clone(),
            is_requires: false,
            invariant: Some("loop termination"),
            status,
        });
    }

    /// Record the obligation that the invariant `inv` (an assert) holds in `st`.
    fn inv_goal(&mut self, inv: &TExpr, st: &State, phase: &'static str, force_unknown: bool) {
        let TExprKind::Assert(c, text) = &inv.kind else {
            return;
        };
        if self.quiet || self.skip_goals {
            return;
        }
        let mut est = st.clone();
        let status = if force_unknown {
            Status::Unknown
        } else {
            self.goal(c, &mut est, &State::default())
        };
        self.out.push(Obligation {
            span: inv.span,
            text: text.clone(),
            func: self.cur.clone(),
            site: self.cur.clone(),
            is_requires: false,
            invariant: Some(phase),
            status,
        });
    }

    /// The atom for the product of two variables (a monomial over base variables).
    /// After an `Int` `+ - *`: record whether its result provably fits in 64 bits here.
    /// The prover gives up when a constant passes 2^66 (`BIG`), also while it combines
    /// constraints, so the goal is kept well below: a sum fits when each side is safe by
    /// the signs of its operands or the result is within ±2^62 there (`sum_fits`). A
    /// product of two non-constant factors fits when both
    /// are within ±B for B in 2^10, 2^15, 2^20, 2^25, 2^29 or 3037000499 (the square root of
    /// `i64::MAX`); the first B that holds also bounds the product by ±B² for what
    /// follows, when B² is at most 2^52 (true on every path that continues, since an
    /// overflow stops the program).
    /// `x.abs()` at `span` with result `v`: it cannot overflow when `|x|` is small (only
    /// the most negative integer has no absolute value); recorded like an operation.
    fn abs_site(&mut self, span: Span, v: &Val, st: &mut State) {
        if st.dead || self.skip_goals || self.quiet || self.unfolding {
            return;
        }
        const LIM: i128 = 1 << 52;
        let proved = match v {
            Val::Int(l) => match Lin::konst(LIM).sub(l) {
                Some(g) => self.lin_status(F::Ge(g), st) == Status::Proved,
                None => false,
            },
            _ => false,
        };
        let key = (self.cur.clone(), span.file, span.line, span.col);
        *self.ops.entry(key).or_insert(true) &= proved;
    }

    fn overflow(&mut self, op: BinOp, span: Span, v: &Val, st: &mut State) {
        if st.dead {
            return;
        }
        const LIM: i128 = SUM_LIM;
        // -b <= l <= b
        let within = |l: &Lin, b: i128| -> Option<F> {
            Some(F::And(vec![
                F::Ge(l.add(&Lin::konst(b))?),
                F::Ge(Lin::konst(b).sub(l)?),
            ]))
        };
        let product = match (&self.last_ops, op) {
            // (not in a loop-inference run: its facts would only serve the candidates)
            (Some((x, y)), BinOp::Mul)
                if x.as_const().is_none() && y.as_const().is_none() && self.infer_depth == 0 =>
            {
                Some((x.clone(), y.clone()))
            }
            _ => None,
        };
        if self.skip_goals {
            return;
        }
        let record = !self.quiet && !self.unfolding;
        let proved = match &product {
            Some((x, y)) => {
                let mut ok = false;
                for b in [
                    1i128 << 10,
                    1 << 15,
                    1 << 20,
                    1 << 25,
                    1 << 29,
                    3_037_000_499,
                ] {
                    let (Some(fx), Some(fy)) = (within(x, b), within(y, b)) else {
                        break;
                    };
                    if self.lin_status(F::And(vec![fx, fy]), st) == Status::Proved {
                        ok = true;
                        if let (Some(r), true) = (in_range_of(v), b * b <= 1 << 52) {
                            if let Some(f) = within(&r, b * b) {
                                st.facts.push(f);
                            }
                        }
                        break;
                    }
                }
                ok
            }
            None if record => match self.sum_fits(op, v, LIM) {
                Some(g) => self.lin_status(g, st) == Status::Proved,
                None => false,
            },
            None => false,
        };
        if record {
            let key = (self.cur.clone(), span.file, span.line, span.col);
            *self.ops.entry(key).or_insert(true) &= proved;
        }
    }

    /// Record whether index `i` is provably within the bounds of the array with value `a`
    /// An element passed `inout` (`&a[i]`, `&s.f[i].g`, the receiver of `s.f[i].q.push(x)`):
    /// the generated code indexes the array as a place, so the first index (after struct
    /// fields) is recorded as an element place's. Only an index without calls, which can
    /// be evaluated again.
    fn inout_index(&mut self, pl: &TPlace, st: &mut State) {
        let (fp, ix) = match pl.path.first() {
            Some(PlaceElem::Index(ix)) => (vec![], ix),
            _ => match fields_index_more(&pl.path).or_else(|| field_then_index(&pl.path)) {
                Some(x) => x,
                None => return,
            },
        };
        if !simple_index(ix) {
            return;
        }
        let Some(mut arr) = st.env.get(&pl.root).cloned() else {
            return;
        };
        let mut t = self
            .p
            .fns
            .get(&self.cur)
            .and_then(|f| f.locals.get(pl.root))
            .map(|l| l.ty.clone());
        for &i in &fp {
            let ft = t
                .as_ref()
                .and_then(|t| self.struct_fields(t))
                .and_then(|fs| fs.get(i).cloned());
            arr = match (&arr, &ft) {
                (Val::Obj(_), Some(ft)) => {
                    let fv = self.field_of(&arr, i, ft);
                    if let Some(t) = &t {
                        self.field_len_axiom(t, i, &fv);
                        if !st.dirty.contains(&pl.root) {
                            self.field_bounds(t, i, &fv, st);
                        }
                    }
                    fv
                }
                _ => Val::Unknown,
            };
            t = ft;
        }
        if let (Val::Obj(_), Some(Ty::Array(_))) = (&arr, &t) {
            let iv = self.eval(ix, st);
            self.bounds(ix.span, true, &arr, &iv, st);
        }
    }

    /// The length `v` given by `a.len()` at `span`: recorded when it is the same constant
    /// on every path (found among the candidate lengths), under the same conditions as
    /// `bounds`.
    fn len_site(&mut self, span: Span, v: &Val, st: &State) {
        if st.dead || self.refining || self.infer_depth > 0 || self.skip_goals {
            return;
        }
        let key = (self.cur.clone(), span.file, span.line, span.col);
        if self.quiet || self.unfolding {
            self.lconst.insert(key, None);
            return;
        }
        let mut k = None;
        if let Val::Int(l) = v {
            if let Some(c) = l.as_const() {
                k = Some(c);
            } else {
                let facts = self.context(st, &State::default());
                let up: Vec<i128> = self.lens.clone();
                let n = self.holding_prefix(v, true, &up, &facts);
                if n > 0 {
                    let lo = up[n - 1];
                    let hi = Lin::konst(lo).sub(l);
                    if hi.is_some_and(|g| self.holds_quick(&F::Ge(g), &facts)) {
                        k = Some(lo);
                    }
                }
            }
        }
        let e = self.lconst.entry(key).or_insert(k);
        if *e != k {
            *e = None;
        }
    }

    /// in state `st`, for the index at `span` (`place`: an element place).
    /// An index evaluated where the generated code may evaluate it in other states (a
    /// contract or measure translated quietly, an unfolded body) is recorded as not
    /// proved; one evaluated again by `refine`, or in a loop-inference run (whose
    /// assumptions are not yet proved), is not recorded.
    fn bounds(&mut self, span: Span, place: bool, a: &Val, i: &Val, st: &State) {
        if st.dead || self.refining || self.infer_depth > 0 || self.skip_goals {
            return;
        }
        let key = (self.cur.clone(), span.file, span.line, span.col, place);
        if self.quiet || self.unfolding {
            self.ixs.insert(key, false);
            return;
        }
        let goal = match (self.len_of(a), i) {
            (Some(len), Val::Int(i)) => len
                .sub(i)
                .and_then(|d| d.add(&Lin::konst(-1)))
                .map(|d| F::And(vec![F::Ge(i.clone()), F::Ge(d)])),
            _ => None,
        };
        let proved = match goal {
            Some(g) => self.lin_status(g, st) == Status::Proved,
            None => false,
        };
        *self.ixs.entry(key).or_insert(true) &= proved;
    }

    /// The goal that `x + y`, `x - y` (or a product with a constant) with value `v` fits
    /// in 64 bits. Both operands are
    /// already 64-bit values, so the result cannot pass the top when the added term is
    /// `<= 0` (for `+`, either operand; for `-`, when `y >= 0`) and cannot pass the bottom
    /// when it is `>= 0`; otherwise that side needs the result within ±`lim`.
    fn sum_fits(&self, op: BinOp, v: &Val, lim: i128) -> Option<F> {
        let r = in_range_of(v)?;
        let (x, y) = self.last_ops.clone()?;
        let ge0 = |l: &Lin| F::Ge(l.clone());
        let le0 = |l: &Lin| l.scale(-1).map(F::Ge);
        let upper = F::Ge(Lin::konst(lim).sub(&r)?);
        let lower = F::Ge(r.add(&Lin::konst(lim))?);
        Some(match op {
            BinOp::Add => F::And(vec![
                F::Or(vec![upper, le0(&x)?, le0(&y)?]),
                F::Or(vec![lower, ge0(&x), ge0(&y)]),
            ]),
            BinOp::Sub => F::And(vec![
                F::Or(vec![upper, ge0(&y)]),
                F::Or(vec![lower, le0(&y)?]),
            ]),
            // a product with a constant factor: no sign argument
            _ => F::And(vec![upper, lower]),
        })
    }

    /// After `x / c` or `x % c` with a constant `c > 0` (truncating, as in C): the quotient
    /// lies between 0 and `x`, and the remainder within ±(c - 1). Facts, so that bounds
    /// on `x` carry over to what is computed from the quotient.
    fn quotient_bounds(&mut self, op: BinOp, v: &Val, st: &mut State) {
        let (Some((x, y)), Val::Int(q)) = (self.last_ops.clone(), v) else {
            return;
        };
        let Some(c) = y.as_const().filter(|c| *c > 0) else {
            return;
        };
        if x.as_const().is_some() {
            return;
        }
        let f = (|| -> Option<F> {
            Some(if op == BinOp::Div {
                let (nx, nq) = (x.scale(-1)?, q.scale(-1)?);
                F::Or(vec![
                    F::And(vec![F::Ge(x.clone()), F::Ge(q.clone()), F::Ge(x.sub(q)?)]),
                    F::And(vec![F::Ge(nx), F::Ge(nq), F::Ge(q.sub(&x)?)]),
                ])
            } else {
                F::And(vec![
                    F::Ge(q.add(&Lin::konst(c - 1))?),
                    F::Ge(Lin::konst(c - 1).sub(q)?),
                ])
            })
        })();
        if let Some(f) = f {
            st.facts.push(f);
        }
    }

    fn mono_atom(&mut self, v: usize, w: usize) -> Option<Lin> {
        let mut f = self.mono.get(&v).cloned().unwrap_or(vec![v]);
        f.extend(self.mono.get(&w).cloned().unwrap_or(vec![w]));
        f.sort();
        if f.len() > 4 {
            return None;
        }
        let (m, new) = self.atom(format!("mono{:?}", f));
        if new {
            let mv = *m.c.keys().next()?;
            self.derived.insert(mv);
            // congruence: a monomial that differs from this one only in the variable
            // of some factors (`a` here, `b` there, as often) is equal when `a == b`
            if self.mono.len() < 64 {
                let others: Vec<(usize, Vec<usize>)> = self
                    .mono
                    .iter()
                    .filter(|(_, g)| g.len() == f.len())
                    .map(|(k, g)| (*k, g.clone()))
                    .collect();
                for (k, g) in others {
                    let (mut a, mut b) = (f.clone(), g.clone());
                    for x in &f {
                        if let Some(p) = b.iter().position(|y| y == x) {
                            b.remove(p);
                            a.remove(a.iter().position(|y| y == x).unwrap());
                        }
                    }
                    let one = |xs: &[usize]| xs.iter().all(|x| *x == xs[0]);
                    if a.is_empty() || !one(&a) || !one(&b) {
                        continue;
                    }
                    if let (Some(d), Some(dm)) =
                        (Lin::var(a[0]).sub(&Lin::var(b[0])), m.sub(&Lin::var(k)))
                    {
                        self.lemmas.push((F::Eq(d), F::Eq(dm)));
                    }
                }
            }
            self.mono.insert(mv, f.clone());
            let x = |i: usize| Lin::var(f[i]);
            let neg = |l: Lin| l.scale(-1).unwrap_or(Lin::konst(0));
            // even powers are non-negative
            let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
            for v in &f {
                *counts.entry(*v).or_insert(0) += 1;
            }
            // a zero factor makes the product zero
            for v in counts.keys() {
                self.lemmas.push((F::Eq(Lin::var(*v)), F::Eq(m.clone())));
            }
            if counts.values().all(|c| c % 2 == 0) {
                self.axioms.push(F::Ge(m.clone()));
            }
            if f.len() == 2 && f[0] == f[1] {
                // u*u >= u and u*u >= -u over the integers
                if let (Some(a), Some(b)) = (m.sub(&x(0)), m.add(&x(0))) {
                    self.axioms.push(F::Ge(a));
                    self.axioms.push(F::Ge(b));
                }
            } else if f.len() == 2 {
                let (u, w) = (x(0), x(1));
                let ge0 = |l: &Lin| F::Ge(l.clone());
                let le0 = |l: &Lin| F::Ge(neg(l.clone()));
                let ge1 = |l: &Lin| F::Ge(l.add(&Lin::konst(-1)).unwrap_or(Lin::konst(0)));
                let pos = F::Ge(m.clone());
                let negm = F::Ge(neg(m.clone()));
                self.lemmas
                    .push((F::And(vec![ge0(&u), ge0(&w)]), pos.clone()));
                self.lemmas.push((F::And(vec![le0(&u), le0(&w)]), pos));
                self.lemmas
                    .push((F::And(vec![ge0(&u), le0(&w)]), negm.clone()));
                self.lemmas.push((F::And(vec![le0(&u), ge0(&w)]), negm));
                if let (Some(a), Some(b)) = (m.sub(&w), m.sub(&u)) {
                    self.lemmas.push((F::And(vec![ge1(&u), ge0(&w)]), F::Ge(a)));
                    self.lemmas.push((F::And(vec![ge1(&w), ge0(&u)]), F::Ge(b)));
                }
            } else {
                let prem = F::And(counts.keys().map(|v| F::Ge(Lin::var(*v))).collect());
                self.lemmas.push((prem, F::Ge(m.clone())));
            }
        }
        Some(m)
    }

    /// `x * y` as a polynomial: products of variables become monomial atoms.
    fn mul_poly(&mut self, x: &Lin, y: &Lin) -> Option<Lin> {
        if x.c.len() * y.c.len() > 16 {
            return None;
        }
        let mut r = Lin::konst(x.k.checked_mul(y.k)?);
        let mut xv = x.clone();
        xv.k = 0;
        let mut yv = y.clone();
        yv.k = 0;
        r = r.add(&xv.scale(y.k)?)?.add(&yv.scale(x.k)?)?;
        for (v, a) in &x.c {
            for (w, b) in &y.c {
                let m = self.mono_atom(*v, *w)?;
                r = r.add(&m.scale(a.checked_mul(*b)?)?)?;
            }
        }
        Some(r)
    }

    fn eval(&mut self, e: &TExpr, st: &mut State) -> Val {
        if st.dead {
            return Val::Unknown;
        }
        match &e.kind {
            TExprKind::Int(i) => Val::Int(Lin::konst(*i as i128)),
            TExprKind::Str(text) => {
                let (l, _) = self.atom(format!("str:{:?}", text));
                if let Some(&id) = l.c.keys().next() {
                    self.str_lits.insert(id, text.clone());
                }
                Val::Obj(l)
            }
            TExprKind::Float(x) => self.fval(Iv::konst(*x), st),
            TExprKind::Bool(b) => Val::Bool(if *b { F::True } else { F::False }),
            // a dirty unpacked parameter used whole: published here
            TExprKind::Local(id) if st.dirty.contains(id) => {
                self.publish(*id, st);
                st.dirty.remove(id);
                st.clean.remove(id);
                st.env.get(id).cloned().unwrap_or(Val::Unknown)
            }
            TExprKind::Local(id) => match st.env.get(id) {
                Some(v) => v.clone(),
                None => {
                    let v = self.fresh_val(&e.ty);
                    st.env.insert(*id, v.clone());
                    v
                }
            },
            TExprKind::Binary(op, l, r) => {
                self.last_ops = None;
                let v = self.binary(*op, l, r, &e.ty, st);
                if e.ty == Ty::Int && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul) {
                    self.overflow(*op, e.span, &v, st);
                }
                if e.ty == Ty::Int && matches!(op, BinOp::Div | BinOp::Rem) {
                    self.quotient_bounds(*op, &v, st);
                }
                v
            }
            TExprKind::Unary(UnOp::Neg, x) => match self.eval(x, st) {
                Val::Int(l) => l.scale(-1).map(Val::Int).unwrap_or(Val::Unknown),
                v if x.ty == Ty::Float => {
                    let iv = self.fget(&v, st).neg();
                    self.fval(iv, st)
                }
                _ => Val::Unknown,
            },
            TExprKind::Unary(UnOp::Not, x) => match self.eval(x, st) {
                Val::Bool(f) => f.not().map(Val::Bool).unwrap_or(Val::Unknown),
                _ => Val::Unknown,
            },
            TExprKind::Call { func, targs, args } => {
                self.call(func, targs, args, &e.ty, e.span, st)
            }
            TExprKind::Builtin { op, args } => {
                if matches!(op, Builtin::Panic | Builtin::Todo) {
                    self.lemma_unreachable(e.span, st);
                }
                for a in args {
                    if let Some(pl) = &a.inout {
                        self.inout_index(pl, st);
                    }
                }
                let v = self.builtin(*op, args, &e.ty, st);
                if *op == Builtin::ArrLen {
                    self.len_site(e.span, &v, st);
                }
                if *op == Builtin::IntAbs {
                    self.abs_site(e.span, &v, st);
                }
                v
            }
            TExprKind::Field(b, i) => {
                // a field of an unpacked parameter written since it was published: read
                // without publishing the value, and without the inferred bounds
                let dirty = match &b.kind {
                    TExprKind::Local(id) => st.dirty.contains(id),
                    _ => false,
                };
                let bv = match (&b.kind, dirty) {
                    (TExprKind::Local(id), true) => st.env.get(id).cloned().unwrap_or(Val::Unknown),
                    _ => self.eval(b, st),
                };
                let k = self.val_key(&bv).map(|k| format!("({}).f{}", k, i));
                let fv = self.opaque(k, &e.ty);
                self.field_len_axiom(&b.ty, *i, &fv);
                if !dirty {
                    self.field_bounds(&b.ty, *i, &fv, st);
                }
                fv
            }
            TExprKind::TupleField(b, i) => {
                let bv = self.eval(b, st);
                let k = self.val_key(&bv).map(|k| format!("({}).t{}", k, i));
                self.opaque(k, &e.ty)
            }
            TExprKind::Index(a, i) => {
                let av = self.eval(a, st);
                let iv = self.eval(i, st);
                if let Val::Int(t) = &iv {
                    if !self.terms.contains(t) && self.terms.len() < 64 {
                        self.terms.push(t.clone());
                    }
                }
                if matches!(a.ty, Ty::Array(_)) {
                    self.bounds(e.span, false, &av, &iv, st);
                }
                self.read_elem(&av, &iv, &e.ty, 0)
            }
            TExprKind::Assert(c, text) => {
                self.eval(c, st);
                let kind = if text.starts_with("decreases ") {
                    Some((text.as_str(), "termination"))
                } else {
                    text.strip_prefix("refine ").map(|r| (r, "refinement"))
                };
                let in_lemma = self.p.lemmas.contains(&self.cur);
                let plain = !["invariant ", "loop decreases ", "requires ", "ensures "]
                    .iter()
                    .any(|p| text.starts_with(p));
                // in a lemma (erased from the program) an assertion is a proof step
                let kind = kind.or(if in_lemma && plain {
                    Some((text.as_str(), "assert"))
                } else {
                    None
                });
                if let Some((rest, kind)) = kind {
                    if !self.quiet && !self.skip_goals {
                        let base = st.clone();
                        let mut est = st.clone();
                        let status = self.goal(c, &mut est, &base);
                        self.out.push(Obligation {
                            span: e.span,
                            text: rest.to_string(),
                            func: self.cur.clone(),
                            site: self.cur.clone(),
                            is_requires: false,
                            invariant: Some(kind),
                            status,
                        });
                    }
                }
                self.assume(c, st);
                Val::Unknown
            }
            TExprKind::Block(b) => self.block(b, st),
            TExprKind::If(c, t, el) => {
                let cv = self.eval(c, st);
                let cf = self.formula(&cv);
                let mut st_t = st.clone();
                if let Some(f) = &cf {
                    st_t.facts.push(f.clone());
                }
                self.refine(c, true, &mut st_t);
                let tv = self.block(t, &mut st_t);
                let mut st_e = st.clone();
                if let Some(f) = cf.as_ref().and_then(|f| f.not()) {
                    st_e.facts.push(f);
                }
                self.refine(c, false, &mut st_e);
                let ev = match el {
                    Some(b) => self.block(b, &mut st_e),
                    None => Val::Unknown,
                };
                self.join(st, st_t, st_e, tv, ev, cf, &e.ty)
            }
            TExprKind::Match(s, arms) => {
                let sv = self.eval(s, st);
                // a scrutinee that is a place (`s.tasks[c].q1`): its index as a place
                if let Some(pl) = crate::codegen::expr_place(s) {
                    self.inout_index(&pl, st);
                }
                let mut outs = Vec::new();
                for a in arms {
                    let mut sa = st.clone();
                    self.bind_pattern(&a.pat, &sv, &s.ty, &mut sa);
                    if let Some(g) = &a.guard {
                        let gv = self.eval(g, &mut sa);
                        if let Some(f) = self.formula(&gv) {
                            sa.facts.push(f);
                        }
                        self.refine(g, true, &mut sa);
                    }
                    let v = self.eval(&a.body, &mut sa);
                    // the arms join: dirty unpacked parameters are published at each arm's end
                    self.publish_dirty(&mut sa);
                    outs.push((sa, v));
                }
                // after the match: what all live arms agree on is lost, keep the old facts
                let assigned = arms.iter().fold(HashSet::new(), |mut acc, a| {
                    assigned_expr(&a.body, &mut acc);
                    acc
                });
                self.havoc(st, &assigned);
                st.dirty.clear();
                st.clean.clear();
                if outs.iter().all(|(s, _)| s.dead) {
                    st.dead = true;
                }
                // the value: if every live arm produced the same integer, keep it
                let live: Vec<&Val> = outs
                    .iter()
                    .filter(|(s, _)| !s.dead)
                    .map(|(_, v)| v)
                    .collect();
                match live.first() {
                    Some(Val::Int(l))
                        if live.iter().all(|v| matches!(v, Val::Int(m) if m == l)) =>
                    {
                        Val::Int(l.clone())
                    }
                    _ => {
                        let r = self.fresh_val(&e.ty);
                        // an integer: it is one arm's value, with what that arm knows of it
                        // (its facts about the value's atoms, a few small ones)
                        let base = st.facts.len();
                        if let Val::Int(rl) = &r {
                            let mut alts = vec![];
                            for (sa, v) in outs.iter().filter(|(s, _)| !s.dead) {
                                let Val::Int(vl) = v else {
                                    alts.clear();
                                    break;
                                };
                                let Some(d) = rl.sub(vl) else {
                                    alts.clear();
                                    break;
                                };
                                let new: Vec<F> = sa.facts.get(base..).unwrap_or(&[]).to_vec();
                                let mut conj = vec![F::Eq(d)];
                                conj.extend(
                                    slice(&new, &F::Ge(vl.clone()))
                                        .into_iter()
                                        .filter(|f| f_size(f) <= 8)
                                        .take(6),
                                );
                                alts.push(F::And(conj));
                            }
                            if !alts.is_empty() && alts.len() <= 8 {
                                st.facts.push(F::Or(alts));
                            }
                        }
                        r
                    }
                }
            }
            TExprKind::Try(x, _) => {
                self.eval(x, st);
                // may return early; the obligations at that return are not modelled
                self.ensures_failed = true;
                self.fresh_val(&e.ty)
            }
            TExprKind::StructLit(xs) | TExprKind::Tuple(xs) => {
                // a fresh identity whose integer fields are known: reading `.f{i}` (or
                // `.t{i}`) of it later gives the same term as the value stored here
                let vals: Vec<Val> = xs.iter().map(|x| self.eval(x, st)).collect();
                if let (TExprKind::StructLit(_), Ty::Adt(name, _)) = (&e.kind, &e.ty) {
                    for (i, fv) in vals.iter().enumerate() {
                        self.check_field_write(name, i, fv, e.span, st);
                    }
                }
                let v = self.fresh_val(&e.ty);
                if let Val::Obj(l) = &v {
                    let tag = if matches!(e.kind, TExprKind::Tuple(_)) {
                        "t"
                    } else {
                        "f"
                    };
                    for (i, fv) in vals.iter().enumerate() {
                        if tag == "f" {
                            self.set_field(&v, i, fv, st);
                        } else if let Val::Int(x) = fv {
                            let (a, _) = self.atom(format!("({}).{}{}", l.key(), tag, i));
                            if let Some(d) = a.sub(x) {
                                st.facts.push(F::Eq(d));
                            }
                        }
                    }
                }
                v
            }
            TExprKind::Array(xs) => {
                for x in xs {
                    self.eval(x, st);
                }
                let v = self.fresh_val(&e.ty);
                if let Some(d) = self
                    .len_of(&v)
                    .and_then(|l| l.sub(&Lin::konst(xs.len() as i128)))
                {
                    st.facts.push(F::Eq(d));
                }
                v
            }
            TExprKind::Variant { args: xs, .. } => {
                for x in xs {
                    self.eval(x, st);
                }
                self.fresh_val(&e.ty)
            }
            TExprKind::CallValue { callee, args } => {
                self.eval(callee, st);
                for a in args {
                    self.eval(a, st);
                }
                self.fresh_val(&e.ty)
            }
            TExprKind::Interp(parts) => {
                for p in parts {
                    if let TPart::Expr(x) = p {
                        self.eval(x, st);
                    }
                }
                Val::Unknown
            }
            TExprKind::ToDyn(x) => {
                self.eval(x, st);
                self.fresh_val(&e.ty)
            }
            TExprKind::Quant { lo, hi, .. } => {
                self.eval(lo, st);
                self.eval(hi, st);
                Val::Unknown
            }
            _ => self.fresh_val(&e.ty),
        }
    }

    /// Merge the states after an `if`.
    #[allow(clippy::too_many_arguments)]
    fn join(
        &mut self,
        st: &mut State,
        mut t: State,
        mut el: State,
        tv: Val,
        ev: Val,
        cf: Option<F>,
        ty: &Ty,
    ) -> Val {
        let mut assigned = HashSet::new();
        for (id, v) in &t.env {
            if !matches!(st.env.get(id), Some(o) if same(o, v)) {
                assigned.insert(*id);
            }
        }
        for (id, v) in &el.env {
            if !matches!(st.env.get(id), Some(o) if same(o, v)) {
                assigned.insert(*id);
            }
        }
        // the branches join: an unpacked parameter dirty on one side only gets, on the
        // clean side, the bounds of its fields as facts of that side, and stays dirty
        let both: BTreeSet<LocalId> = t.dirty.union(&el.dirty).copied().collect();
        for &id in &both {
            if !t.dead && !t.dirty.contains(&id) {
                self.clean_bounds(id, &mut t);
            }
            if !el.dead && !el.dirty.contains(&id) {
                self.clean_bounds(id, &mut el);
            }
        }
        st.dirty = both.clone();
        st.clean = both
            .iter()
            .filter_map(|id| {
                let side = |s: &State| -> Option<Val> {
                    if s.dirty.contains(id) {
                        s.clean.get(id).cloned()
                    } else {
                        s.env.get(id).cloned()
                    }
                };
                match (t.dead, el.dead) {
                    (true, _) => side(&el).map(|v| (*id, v)),
                    (_, true) => side(&t).map(|v| (*id, v)),
                    _ => match (side(&t), side(&el)) {
                        (Some(a), Some(b)) if same(&a, &b) => Some((*id, a)),
                        _ => None,
                    },
                }
            })
            .collect();
        let hulls: Vec<(LocalId, Vec<(usize, Option<i128>, Option<i128>)>)> = if t.dead || el.dead {
            vec![]
        } else {
            both.iter()
                .map(|&id| (id, self.field_hull(id, &t, &el)))
                .collect()
        };
        match (t.dead, el.dead) {
            (true, true) => {
                st.dead = true;
                return Val::Unknown;
            }
            // one branch leaves: the other's facts hold afterwards
            (true, false) => {
                *st = el;
                return ev;
            }
            (false, true) => {
                *st = t;
                return tv;
            }
            _ => {}
        }
        // float bounds: what holds on both sides
        let merged: HashMap<String, Iv> = t
            .fiv
            .iter()
            .filter_map(|(k, a)| el.fiv.get(k).map(|b| (k.clone(), a.hull(b))))
            .collect();
        st.fiv = merged;
        // the facts each branch learned hold under its condition; merged integers are
        // new unknowns equal to the branch's value on each side
        // definitions unfolded in a branch hold when its condition does
        let d0 = st.defs.len();
        if let Some(c) = &cf {
            let dt: Vec<F> = t.defs.get(d0..).map(|f| f.to_vec()).unwrap_or_default();
            let de: Vec<F> = el.defs.get(d0..).map(|f| f.to_vec()).unwrap_or_default();
            if let (false, Some(nc)) = (dt.is_empty(), c.not()) {
                st.defs.push(F::Or(vec![nc, F::And(dt)]));
            }
            if !de.is_empty() {
                st.defs.push(F::Or(vec![c.clone(), F::And(de)]));
            }
        }
        let n0 = st.facts.len();
        let mut side_t: Vec<F> = t.facts.get(n0..).map(|f| f.to_vec()).unwrap_or_default();
        let mut side_e: Vec<F> = el.facts.get(n0..).map(|f| f.to_vec()).unwrap_or_default();
        if let Some(c) = &cf {
            side_t.push(c.clone());
            if let Some(nc) = c.not() {
                side_e.push(nc);
            }
        }
        let mut ids: Vec<LocalId> = assigned.into_iter().collect();
        ids.sort();
        for id in ids {
            match (t.env.get(&id), el.env.get(&id)) {
                (Some(Val::Int(a)), Some(Val::Int(b))) => {
                    let r = self.fresh();
                    if let (Some(ra), Some(rb)) = (r.sub(a), r.sub(b)) {
                        side_t.push(F::Eq(ra));
                        side_e.push(F::Eq(rb));
                    }
                    st.env.insert(id, Val::Int(r));
                }
                (Some(a @ Val::Obj(_)), Some(b @ Val::Obj(_)))
                    if t.fiv.contains_key(&self.val_key(a).unwrap_or_default())
                        && el.fiv.contains_key(&self.val_key(b).unwrap_or_default()) =>
                {
                    let iv = self.fget(a, &t).hull(&self.fget(b, &el));
                    let v = self.fval(iv, st);
                    st.env.insert(id, v);
                }
                (Some(Val::Bool(a)), Some(Val::Bool(b))) => {
                    st.env.insert(
                        id,
                        Val::Bool(F::Or(vec![
                            F::And(vec![a.clone()].into_iter().chain(side_t.clone()).collect()),
                            F::And(vec![b.clone()].into_iter().chain(side_e.clone()).collect()),
                        ])),
                    );
                }
                // an array or string whose length is known on a side: a new value with
                // the length of each side's
                (Some(a @ Val::Obj(_)), Some(b @ Val::Obj(_)))
                    if self.has_len(a) || self.has_len(b) =>
                {
                    let (a, b) = (a.clone(), b.clone());
                    let r = Val::Obj(self.fresh());
                    if let (Some(lr), Some(la), Some(lb)) =
                        (self.len_of(&r), self.len_of(&a), self.len_of(&b))
                    {
                        if let (Some(da), Some(db)) = (lr.sub(&la), lr.sub(&lb)) {
                            side_t.push(F::Eq(da));
                            side_e.push(F::Eq(db));
                        }
                    }
                    st.env.insert(id, r);
                }
                (Some(a @ Val::Obj(_)), Some(b @ Val::Obj(_))) => {
                    let (a, b) = (a.clone(), b.clone());
                    let lt = self
                        .p
                        .fns
                        .get(&self.cur)
                        .and_then(|f| f.locals.get(id))
                        .map(|l| l.ty.clone());
                    match lt
                        .and_then(|lt| self.join_struct(&a, &b, &lt, &mut side_t, &mut side_e, 0))
                    {
                        Some(r) => {
                            st.env.insert(id, r);
                        }
                        None => {
                            let mut one = HashSet::new();
                            one.insert(id);
                            self.havoc(st, &one);
                        }
                    }
                }
                _ => {
                    let mut one = HashSet::new();
                    one.insert(id);
                    self.havoc(st, &one);
                }
            }
        }
        // the bounds the fields of a dirty unpacked parameter have on both sides, as plain
        // facts (the joined facts are a disjunction too large for the candidate checks)
        for (id, hs) in hulls {
            let Some(v) = st.env.get(&id).cloned() else {
                continue;
            };
            let Some(Ty::Adt(sname, _)) = self
                .p
                .fns
                .get(&self.cur)
                .and_then(|f| f.locals.get(id))
                .map(|l| l.ty.clone())
            else {
                continue;
            };
            let Some(t) = self
                .p
                .fns
                .get(&self.cur)
                .and_then(|f| f.locals.get(id))
                .map(|l| l.ty.clone())
            else {
                continue;
            };
            let fts = self.struct_fields(&t).unwrap_or_default();
            for (i, lo, hi) in hs {
                let Some(ft) = fts.get(i) else { continue };
                let fv = self.field_of(&v, i, ft);
                let Some(l) = self.bounded_value(&sname, i, &fv) else {
                    continue;
                };
                if let Some(g) = lo.and_then(|k| l.sub(&Lin::konst(k))) {
                    st.facts.push(F::Ge(g));
                }
                if let Some(g) = hi.and_then(|k| Lin::konst(k).sub(&l)) {
                    st.facts.push(F::Ge(g));
                }
            }
        }
        let res = match (tv, ev) {
            (Val::Int(a), Val::Int(b)) => {
                let r = self.fresh();
                if let (Some(ra), Some(rb)) = (r.sub(&a), r.sub(&b)) {
                    side_t.push(F::Eq(ra));
                    side_e.push(F::Eq(rb));
                }
                Val::Int(r)
            }
            (Val::Bool(a), Val::Bool(b)) => Val::Bool(F::Or(vec![
                F::And(vec![a].into_iter().chain(side_t.clone()).collect()),
                F::And(vec![b].into_iter().chain(side_e.clone()).collect()),
            ])),
            (a @ Val::Obj(_), b @ Val::Obj(_)) if *ty == Ty::Float => {
                let iv = self.fget(&a, &t).hull(&self.fget(&b, &el));
                self.fval(iv, st)
            }
            (a @ Val::Obj(_), b @ Val::Obj(_)) if same(&a, &b) => a,
            (a @ Val::Obj(_), b @ Val::Obj(_)) => self
                .join_struct(&a, &b, ty, &mut side_t, &mut side_e, 0)
                .unwrap_or_else(|| self.fresh_val(ty)),
            _ => self.fresh_val(ty),
        };
        if side_t.len() + side_e.len() > 0 {
            st.facts.push(F::Or(vec![F::And(side_t), F::And(side_e)]));
        }
        res
    }

    fn havoc(&mut self, st: &mut State, ids: &HashSet<LocalId>) {
        for id in ids {
            if let Some(v) = st.env.get(id).cloned() {
                let nv = match v {
                    Val::Int(_) => Val::Int(self.fresh()),
                    Val::Obj(_) => Val::Obj(self.fresh()),
                    // an arbitrary truth value: `b >= 0` for a new unknown `b`
                    Val::Bool(_) => Val::Bool(F::Ge(self.fresh())),
                    _ => Val::Unknown,
                };
                st.env.insert(*id, nv);
            }
        }
    }

    /// Candidate invariants for a loop that assigns `ids`, from the state `entry` before
    /// it: each integer variable stays at least (and at most) its entry value, and each
    /// array variable keeps its entry length. They hold on entry by construction;
    /// `infer_loop` keeps those that every iteration preserves.
    fn loop_cands(
        &mut self,
        entry: &State,
        ids: &HashSet<LocalId>,
        base: Option<&Lin>,
        indexed: &HashSet<LocalId>,
    ) -> Vec<Cand> {
        let Some(f) = self.p.fns.get(&self.cur) else {
            return vec![];
        };
        let mut ids: Vec<LocalId> = ids.iter().copied().collect();
        ids.sort();
        let mut out = vec![];
        for id in ids {
            let is_arr = matches!(f.locals.get(id).map(|l| &l.ty), Some(Ty::Array(_)));
            match entry.env.get(&id) {
                Some(Val::Int(l)) => {
                    out.push(Cand::Ge(id, l.clone()));
                    out.push(Cand::Le(id, l.clone()));
                    if let Some(b) = base {
                        out.push(Cand::Rate(id, l.clone(), b.clone()));
                    }
                }
                Some(v @ Val::Obj(_)) if is_arr => {
                    let v = v.clone();
                    if let Some(l) = self.len_of(&v) {
                        out.push(Cand::Len(id, l));
                    }
                }
                _ => {}
            }
        }
        // bounds that are not relative to the entry value, for the integers the loop
        // changes: kept only if they hold on entry (one proof each, within the budget)
        // (only for the integers the body uses as an index, `a[v]`: the others would cost
        // proofs for no check)
        let ints: Vec<LocalId> = out
            .iter()
            .filter_map(|c| match c {
                Cand::Ge(id, _) if indexed.contains(id) => Some(*id),
                _ => None,
            })
            .collect();
        if ints.is_empty() {
            return out;
        }
        // the lengths most recently seen (those computed just before the loop): a length
        // atom is a fixed number, so `v < len` is a claim about the loop whatever the
        // array is now
        let mut lens: Vec<usize> = self
            .atoms
            .iter()
            .filter(|(k, _)| k.starts_with("len("))
            .map(|(_, v)| *v)
            .collect();
        lens.sort_unstable_by(|a, b| b.cmp(a));
        lens.truncate(3);
        for id in ints {
            let mut extra = vec![Cand::NonNeg(id)];
            extra.extend(lens.iter().map(|a| Cand::Below(id, Lin::var(*a))));
            for c in extra {
                if self.extra_budget == 0 {
                    return out;
                }
                let Some(g) = self.cand_formula(&c, entry) else {
                    continue;
                };
                self.extra_budget -= 1;
                let facts = self.context(entry, &State::default());
                let lemmas = self.lemmas.clone();
                if prove(&facts, &g, &lemmas) == Status::Proved {
                    out.push(c);
                } else if matches!(c, Cand::NonNeg(_)) {
                    // an index is non-negative first
                    break;
                }
            }
        }
        out
    }

    /// The proof budget candidate `c` draws on.
    fn budget_of(&mut self, c: &Cand) -> &mut u32 {
        match c {
            Cand::NonNeg(_) | Cand::Below(..) => &mut self.extra_budget,
            _ => &mut self.infer_budget,
        }
    }

    /// The formula of candidate `c` in state `st`.
    fn cand_formula(&mut self, c: &Cand, st: &State) -> Option<F> {
        match (
            c,
            st.env.get(match c {
                Cand::Ge(id, _)
                | Cand::Le(id, _)
                | Cand::Len(id, _)
                | Cand::Rate(id, ..)
                | Cand::NonNeg(id)
                | Cand::Below(id, _) => id,
            }),
        ) {
            (Cand::Ge(_, e), Some(Val::Int(v))) => Some(F::Ge(v.sub(e)?)),
            (Cand::NonNeg(_), Some(Val::Int(v))) => Some(F::Ge(v.clone())),
            (Cand::Below(_, n), Some(Val::Int(v))) => Some(F::Ge(n.sub(v)?.add(&Lin::konst(-1))?)),
            (Cand::Rate(_, e, b), Some(Val::Int(v))) => Some(F::Ge(e.add(b)?.sub(v)?)),
            (Cand::Le(_, e), Some(Val::Int(v))) => Some(F::Ge(e.sub(v)?)),
            (Cand::Len(_, e), Some(v @ Val::Obj(_))) => {
                let v = v.clone();
                Some(F::Eq(self.len_of(&v)?.sub(e)?))
            }
            _ => None,
        }
    }

    /// The formula of candidate `c` at the end of an iteration in state `st`: one more
    /// iteration has run, so a `Rate` bound is one higher.
    fn cand_end_formula(&mut self, c: &Cand, st: &State) -> Option<F> {
        match c {
            Cand::Rate(id, e, b) => {
                let b1 = b.add(&Lin::konst(1))?;
                self.cand_formula(&Cand::Rate(*id, e.clone(), b1), st)
            }
            _ => self.cand_formula(c, st),
        }
    }

    /// Decide candidate `c` at the end of an iteration without the prover when its variable
    /// changed by a constant `k` since the start `head` (where `c` is assumed): `>=` holds
    /// when `k >= 0`, `<=` when `k <= 0`, and an unchanged array keeps its length. A
    /// constant step the wrong way drops the candidate. Otherwise `None`.
    fn cand_step(&self, c: &Cand, head: &State, end: &State) -> Option<bool> {
        let id = match c {
            Cand::Ge(id, _)
            | Cand::Le(id, _)
            | Cand::Len(id, _)
            | Cand::Rate(id, ..)
            | Cand::NonNeg(id)
            | Cand::Below(id, _) => id,
        };
        match (c, head.env.get(id), end.env.get(id)) {
            (Cand::NonNeg(_), Some(Val::Int(h)), Some(Val::Int(e))) => {
                let k = e.sub(h)?.as_const()?;
                if k >= 0 { Some(true) } else { None }
            }
            (Cand::Below(..), ..) => None,
            (Cand::Rate(..), Some(Val::Int(h)), Some(Val::Int(e))) => {
                Some(e.sub(h)?.as_const()? <= 1)
            }
            (Cand::Ge(..) | Cand::Le(..), Some(Val::Int(h)), Some(Val::Int(e))) => {
                let k = e.sub(h)?.as_const()?;
                Some(if matches!(c, Cand::Ge(..)) {
                    k >= 0
                } else {
                    k <= 0
                })
            }
            (Cand::Len(..), Some(h @ Val::Obj(_)), Some(e @ Val::Obj(_))) if same(h, e) => {
                Some(true)
            }
            // a new value that shares the length atom (`same_len`)
            (Cand::Len(..), Some(h @ Val::Obj(_)), Some(e @ Val::Obj(_)))
                if self.len_atom(h).is_some() && self.len_atom(h) == self.len_atom(e) =>
            {
                Some(true)
            }
            _ => None,
        }
    }

    /// Infer loop invariants among `cands` (Houdini): assume them all in `head`, the state
    /// at the start of an arbitrary iteration, run one iteration with `run`, and keep
    /// those that still hold at its end; repeat until none is dropped. What is left holds
    /// on entry and is preserved by every iteration, so it holds at the start of each.
    /// The runs record no obligation and no proved check (`quiet`). An iteration that
    /// may `continue` is not modelled (its end is not the end of the body): nothing is
    /// inferred for it. Inference does not nest more than two loops deep, which bounds
    /// its cost; deeper loops just get no inferred invariants.
    /// `infer_loop` on the candidates relative to entry values, then on the `NonNeg` and
    /// `Below` ones with the invariants found first assumed: the second pass cannot cost
    /// the first any invariant (more facts at the head can make the prover give up), and
    /// it is sound because the first invariants hold at the head of every iteration.
    fn infer_two(
        &mut self,
        cands: Vec<Cand>,
        head: &State,
        run: &mut dyn FnMut(&mut Self, &mut State),
    ) -> Vec<(Cand, F)> {
        let (extra, base): (Vec<Cand>, Vec<Cand>) = cands
            .into_iter()
            .partition(|c| matches!(c, Cand::NonNeg(_) | Cand::Below(..)));
        let mut out = self.infer_loop(base, head, run, 3);
        if !extra.is_empty() {
            let mut h = head.clone();
            h.facts.extend(out.iter().map(|(_, f)| f.clone()));
            // loops nested in the body get no inference of their own in this pass: it
            // would spend the budget of the loops that follow (and they keep, havocked,
            // what the first pass gave them)
            let depth = std::mem::replace(&mut self.infer_depth, 1);
            // two rounds: a probe's bounds hold at once or not at all
            let more = self.infer_loop(
                extra,
                &h,
                &mut |v, s| {
                    let d = std::mem::replace(&mut v.infer_depth, 2);
                    run(v, s);
                    v.infer_depth = d;
                },
                2,
            );
            self.infer_depth = depth;
            out.extend(more);
        }
        out
    }

    fn infer_loop(
        &mut self,
        mut cands: Vec<Cand>,
        head: &State,
        run: &mut dyn FnMut(&mut Self, &mut State),
        rounds: usize,
    ) -> Vec<(Cand, F)> {
        if cands.is_empty() || self.infer_depth >= 2 || self.unfolding {
            return vec![];
        }
        let saved = std::mem::replace(&mut self.quiet, true);
        self.infer_depth += 1;
        let mut kept = vec![];
        for _ in 0..rounds {
            // what the run adds to the function-wide context (atoms, axioms, lemmas, index
            // terms) is about its own values only: dropped after the round, so the
            // context stays small (proofs slow down as it grows)
            let snap = (
                self.n,
                self.axioms.len(),
                self.lemmas.len(),
                self.terms.len(),
                self.tyax.len(),
                self.tyax_int.len(),
            );
            let mut s = head.clone();
            let mut live = vec![];
            for c in &cands {
                if let Some(f) = self.cand_formula(c, &s) {
                    s.facts.push(f);
                    live.push(c.clone());
                }
            }
            cands = live;
            run(self, &mut s);
            let mut keep = vec![];
            for c in &cands {
                let holds = s.dead
                    || match self.cand_step(c, head, &s) {
                        Some(h) => h,
                        None if *self.budget_of(c) == 0 => false,
                        None => match self.cand_end_formula(c, &s) {
                            Some(f) => {
                                // without the unfolded definitions (`st.defs`): the
                                // retry with them is the costly part
                                *self.budget_of(c) -= 1;
                                let facts = self.context(&s, &State::default());
                                let lemmas = self.lemmas.clone();
                                prove(&facts, &f, &lemmas) == Status::Proved
                            }
                            None => false,
                        },
                    };
                if holds {
                    keep.push(c.clone());
                }
            }
            let (n0, a0, l0, t0, y0, i0) = snap;
            self.tyax.truncate(y0);
            self.tyax_int.truncate(i0);
            self.atoms.retain(|_, v| *v <= n0);
            self.mono.retain(|k, _| *k <= n0);
            self.derived.retain(|k| *k <= n0);
            self.axioms.truncate(a0);
            self.lemmas.truncate(l0);
            self.terms.truncate(t0);
            if keep.len() == cands.len() {
                kept = keep;
                break;
            }
            cands = keep;
            if cands.is_empty() {
                break;
            }
        }
        self.infer_depth -= 1;
        self.quiet = saved;
        let mut out = vec![];
        for c in kept {
            if let Some(f) = self.cand_formula(&c, head) {
                out.push((c, f));
            }
        }
        out
    }

    fn bind_pattern(&mut self, p: &TPat, v: &Val, t: &Ty, st: &mut State) {
        match p {
            TPat::Int(k) => {
                if let Val::Int(l) = v {
                    if let Some(d) = l.sub(&Lin::konst(*k as i128)) {
                        st.facts.push(F::Eq(d));
                    }
                }
            }
            TPat::Bool(b) => {
                if let Val::Bool(f) = v {
                    let f = if *b { Some(f.clone()) } else { f.not() };
                    if let Some(f) = f {
                        st.facts.push(f);
                    }
                }
            }
            TPat::Bind(id) => {
                let nv = match v {
                    Val::Int(_) | Val::Bool(_) | Val::Obj(_) => v.clone(),
                    Val::Unknown => self.fresh_val(t),
                };
                st.env.insert(*id, nv);
            }
            _ => {
                // bindings inside constructors: fresh values
                let mut ids = Vec::new();
                pat_ids(p, &mut ids);
                for id in ids {
                    let v = self.fresh();
                    st.env.insert(id, Val::Obj(v));
                }
                // integers bound inside: typed fresh
                fix_int_binds(self, p, st);
            }
        }
    }

    fn binary(&mut self, op: BinOp, l: &TExpr, r: &TExpr, ty: &Ty, st: &mut State) -> Val {
        let v = self.binary_val(op, l, r, ty, st);
        // integer arithmetic panics outside its type's range: a result that exists fits
        if let Val::Int(x) = &v {
            if matches!(ty, Ty::IntN(_))
                && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div)
            {
                if let Some(f) = Self::ty_range(x, ty) {
                    st.defs.push(f);
                }
            }
        }
        v
    }

    fn binary_val(&mut self, op: BinOp, l: &TExpr, r: &TExpr, ty: &Ty, st: &mut State) -> Val {
        if matches!(op, BinOp::And | BinOp::Or) {
            let a = self.eval(l, st);
            // the right side is evaluated only in some states: evaluate on a copy
            let mut st2 = st.clone();
            if let Some(f) = self.formula(&a) {
                let f = if op == BinOp::And { Some(f) } else { f.not() };
                if let Some(f) = f {
                    st2.facts.push(f);
                }
            }
            self.refine(l, op == BinOp::And, &mut st2);
            let b = self.eval(r, &mut st2);
            return match (self.formula(&a), self.formula(&b)) {
                (Some(x), Some(y)) => Val::Bool(if op == BinOp::And {
                    F::And(vec![x, y])
                } else {
                    F::Or(vec![x, y])
                }),
                _ => Val::Unknown,
            };
        }
        let a = self.eval(l, st);
        let b = self.eval(r, st);
        // operands of this operation only, never of one inside them
        self.last_ops = None;
        if l.ty == Ty::Float && r.ty == Ty::Float {
            let (ia, ib) = (self.fget(&a, st), self.fget(&b, st));
            if let Some(cmp) = cmp_of(op) {
                // the same value: equal unless it is NaN
                let same_val = matches!((&a, &b), (Val::Obj(x), Val::Obj(y)) if x == y);
                let d = if same_val && !ia.nan {
                    Some(matches!(cmp, Cmp::Le | Cmp::Ge | Cmp::Eq))
                } else if same_val && matches!(cmp, Cmp::Lt | Cmp::Gt) {
                    Some(false)
                } else {
                    ia.decide(cmp, &ib)
                };
                return match d {
                    Some(true) => Val::Bool(F::True),
                    Some(false) => Val::Bool(F::False),
                    None => Val::Unknown,
                };
            }
            let iv = match op {
                BinOp::Add => ia.add(&ib),
                BinOp::Sub => ia.sub(&ib),
                BinOp::Mul if matches!((&a, &b), (Val::Obj(x), Val::Obj(y)) if x == y) => ia.sqr(),
                BinOp::Mul => ia.mul(&ib),
                BinOp::Div => ia.div(&ib),
                _ => Iv::TOP,
            };
            return self.fval(iv, st);
        }
        let (x, y) = match (&a, &b) {
            (Val::Int(x), Val::Int(y)) => (x.clone(), y.clone()),
            (Val::Bool(x), Val::Bool(y)) if matches!(op, BinOp::Eq | BinOp::Ne) => {
                let (x, y) = (x.clone(), y.clone());
                let (Some(nx), Some(ny)) = (x.not(), y.not()) else {
                    return Val::Unknown;
                };
                let eq = F::Or(vec![F::And(vec![x, y]), F::And(vec![nx, ny])]);
                return if op == BinOp::Eq {
                    Val::Bool(eq)
                } else {
                    eq.not().map(Val::Bool).unwrap_or(Val::Unknown)
                };
            }
            _ => {
                return if *ty == Ty::Bool {
                    Val::Unknown
                } else {
                    self.fresh_val(ty)
                };
            }
        };
        self.last_ops = Some((x.clone(), y.clone()));
        if op == BinOp::Mul && x.as_const().is_none() && y.as_const().is_none() {
            if let Some(p) = self.mul_poly(&x, &y) {
                return Val::Int(p);
            }
        }
        let r = (|| -> Option<Val> {
            Some(match op {
                BinOp::Add => Val::Int(x.add(&y)?),
                BinOp::Sub => Val::Int(x.sub(&y)?),
                BinOp::Mul => match (x.as_const(), y.as_const()) {
                    (Some(k), _) => Val::Int(y.scale(k)?),
                    (_, Some(k)) => Val::Int(x.scale(k)?),
                    _ => return None,
                },
                BinOp::Div | BinOp::Rem => match (x.as_const(), y.as_const()) {
                    (Some(a), Some(b)) if b != 0 => {
                        Val::Int(Lin::konst(if op == BinOp::Div { a / b } else { a % b }))
                    }
                    _ => return None,
                },
                BinOp::Eq => Val::Bool(F::Eq(x.sub(&y)?)),
                BinOp::Ne => Val::Bool(F::Eq(x.sub(&y)?).not()?),
                BinOp::Ge => Val::Bool(F::Ge(x.sub(&y)?)),
                BinOp::Le => Val::Bool(F::Ge(y.sub(&x)?)),
                BinOp::Gt => Val::Bool(F::Ge(x.sub(&y)?.add(&Lin::konst(-1))?)),
                BinOp::Lt => Val::Bool(F::Ge(y.sub(&x)?.add(&Lin::konst(-1))?)),
                BinOp::And | BinOp::Or => unreachable!(),
                // `<<` panics unless the result is exact: `a << k` is `a * 2^k`
                BinOp::Shl => match y.as_const() {
                    Some(k) if (0..=62).contains(&k) => Val::Int(x.scale(1i128 << k)?),
                    _ => return None,
                },
                BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shr => {
                    return None;
                }
            })
        })();
        match r {
            Some(v) => v,
            None => {
                // non-linear: an opaque term keyed by its operands
                let k = format!("({}){:?}({})", x.key(), op, y.key());
                if !matches!(ty, Ty::Int | Ty::IntN(_)) {
                    return self.opaque(Some(k), ty);
                }
                let (v, new) = self.atom(k);
                if let Some(&id) = v.c.keys().next() {
                    self.derived.insert(id);
                }
                // division and remainder by a positive constant (truncating, as in C)
                if let (true, Some(kk)) = (new, y.as_const()) {
                    if kk > 0 && matches!(op, BinOp::Div | BinOp::Rem) {
                        let xn = x.scale(-1).unwrap_or(Lin::konst(0));
                        let nonneg = F::Ge(x.clone());
                        let nonpos = F::Ge(xn);
                        let bounds = |lo: Lin, hi: Lin| -> Option<F> {
                            Some(F::And(vec![F::Ge(lo), F::Ge(hi)]))
                        };
                        let pairs = if op == BinOp::Div {
                            // x >= 0: k*q <= x <= k*q + k - 1;  x <= 0: x <= k*q <= x + k - 1
                            let kq = v.scale(kk).unwrap_or(Lin::konst(0));
                            (
                                x.sub(&kq).and_then(|a| {
                                    kq.add(&Lin::konst(kk - 1))?
                                        .sub(&x)
                                        .and_then(|b| bounds(a, b))
                                }),
                                kq.sub(&x).and_then(|a| {
                                    x.add(&Lin::konst(kk - 1))?
                                        .sub(&kq)
                                        .and_then(|b| bounds(a, b))
                                }),
                            )
                        } else {
                            // x >= 0: 0 <= r <= k - 1;  x <= 0: -(k - 1) <= r <= 0
                            (
                                Lin::konst(kk - 1)
                                    .sub(&v)
                                    .and_then(|b| bounds(v.clone(), b)),
                                v.add(&Lin::konst(kk - 1))
                                    .and_then(|a| bounds(a, v.scale(-1)?)),
                            )
                        };
                        if let Some(c) = pairs.0 {
                            self.lemmas.push((nonneg, c));
                        }
                        if let Some(c) = pairs.1 {
                            self.lemmas.push((nonpos, c));
                        }
                    }
                }
                if new {
                    self.bit_lemmas(op, &x, &y, &v);
                }
                // remainder by a positive variable: |r| < y, with the sign of x
                if new && op == BinOp::Rem && y.as_const().is_none() {
                    let ypos = F::Ge(y.add(&Lin::konst(-1)).unwrap_or(Lin::konst(0)));
                    let ym1 = y.add(&Lin::konst(-1));
                    if let Some(ym1) = ym1 {
                        if let Some(hi) = ym1.sub(&v) {
                            self.lemmas.push((
                                F::And(vec![F::Ge(x.clone()), ypos.clone()]),
                                F::And(vec![F::Ge(v.clone()), F::Ge(hi)]),
                            ));
                        }
                        if let (Some(lo), Some(xn), Some(vn)) =
                            (v.add(&ym1), x.scale(-1), v.scale(-1))
                        {
                            self.lemmas.push((
                                F::And(vec![F::Ge(xn), ypos]),
                                F::And(vec![F::Ge(lo), F::Ge(vn)]),
                            ));
                        }
                    }
                }
                Val::Int(v)
            }
        }
    }

    fn builtin(&mut self, op: Builtin, args: &[TArg], ty: &Ty, st: &mut State) -> Val {
        let vals: Vec<Val> = args.iter().map(|a| self.eval(&a.expr, st)).collect();
        // `xs.push(x)` on an array variable: one element longer
        let pushed = match (op, args.first().and_then(|a| a.inout.as_ref())) {
            (Builtin::ArrPush, Some(pl)) if pl.path.is_empty() => vals
                .first()
                .and_then(|v| self.len_of(v))
                .map(|l| (pl.root, l)),
            _ => None,
        };
        // inout arguments (`xs.push(1)`) change their variable
        for a in args {
            if let Some(pl) = &a.inout {
                self.havoc_place(pl, st);
            }
        }
        if let Some((root, l0)) = pushed {
            if let Some(nv) = st.env.get(&root).cloned() {
                if let Some(d) = self
                    .len_of(&nv)
                    .and_then(|l1| l1.sub(&l0))
                    .and_then(|d| d.add(&Lin::konst(-1)))
                {
                    st.facts.push(F::Eq(d));
                }
            }
        }
        match op {
            // `[x, ...].repeat(n)`: n times as long (it stops the program when n < 0)
            Builtin::ArrRepeat => {
                let r = self.fresh_val(ty);
                let k = match args.first().map(|a| &a.expr.kind) {
                    Some(TExprKind::Array(xs)) => Some(xs.len() as i128),
                    _ => None,
                };
                if let (Some(k), Some(Val::Int(n))) = (k, vals.get(1)) {
                    st.facts.push(F::Ge(n.clone()));
                    if let Some(d) = n
                        .scale(k)
                        .and_then(|kn| self.len_of(&r).and_then(|l| l.sub(&kn)))
                    {
                        st.facts.push(F::Eq(d));
                    }
                }
                r
            }
            Builtin::Panic | Builtin::Todo => {
                st.dead = true;
                Val::Unknown
            }
            // widening keeps the value
            Builtin::WToInt if matches!(vals.first(), Some(Val::Int(_))) => vals[0].clone(),
            // checked narrowing: the same value, which is in range once the check passed
            Builtin::IntToW(w) if matches!(vals.first(), Some(Val::Int(_))) => {
                if let Some(Val::Int(x)) = vals.first() {
                    if let Some(f) = Self::ty_range(x, &Ty::IntN(w)) {
                        st.defs.push(f);
                    }
                }
                vals[0].clone()
            }
            Builtin::StrLen if vals.first().and_then(|v| self.str_lit(v)).is_some() => {
                let n = vals
                    .first()
                    .and_then(|v| self.str_lit(v))
                    .map_or(0, |t| t.len());
                Val::Int(Lin::konst(n as i128))
            }
            Builtin::ArrLen | Builtin::StrLen => {
                let k = vals
                    .first()
                    .and_then(|v| self.val_key(v))
                    .map(|k| format!("len({})", k));
                let (l, new) = match k {
                    Some(k) => self.atom(k),
                    None => (self.fresh(), true),
                };
                if new {
                    self.len_axioms(&l);
                }
                Val::Int(l)
            }
            Builtin::IntAbs => {
                let k = vals
                    .first()
                    .and_then(|v| self.val_key(v))
                    .map(|k| format!("abs({})", k));
                let (l, new) = match k {
                    Some(k) => self.atom(k),
                    None => (self.fresh(), true),
                };
                if new {
                    if let Some(Val::Int(x)) = vals.first() {
                        if let (Some(a), Some(b)) = (l.sub(x), l.add(x)) {
                            self.axioms.push(F::Ge(l.clone()));
                            self.axioms.push(F::Or(vec![
                                F::And(vec![F::Eq(a), F::Ge(x.clone())]),
                                F::And(vec![F::Eq(b), F::Ge(x.scale(-1).unwrap_or(Lin::konst(0)))]),
                            ]));
                        }
                    }
                }
                Val::Int(l)
            }
            _ => {
                let keys: Option<Vec<String>> = vals.iter().map(|v| self.val_key(v)).collect();
                // only operations on plain values are functions of their arguments
                let name = format!("{:?}", op);
                let pure_op = ["Arr", "Str", "Int", "Float"]
                    .iter()
                    .any(|p| name.starts_with(p))
                    || op == Builtin::Show;
                let pure = pure_op
                    && !args
                        .iter()
                        .any(|a| a.inout.is_some() || is_effectful(&a.expr.ty));
                let k = keys
                    .filter(|_| pure)
                    .map(|ks| format!("{}({})", name, ks.join(",")));
                let res = self.opaque(k, ty);
                let arg = |i: usize| vals.get(i).map(|v| self.fget(v, st)).unwrap_or(Iv::TOP);
                let (x, y) = (arg(0), arg(1));
                let pi = std::f64::consts::PI.next_up();
                let iv = match op {
                    Builtin::FloatSqrt => Some(x.sqrt()),
                    Builtin::FloatAbs => Some(x.abs()),
                    Builtin::FloatFloor => Some(x.monotone(f64::floor)),
                    Builtin::FloatCeil => Some(x.monotone(f64::ceil)),
                    Builtin::FloatRound => Some(x.monotone(f64::round)),
                    Builtin::FloatSin | Builtin::FloatCos => Some(x.bounded(-1.0, 1.0, true)),
                    Builtin::FloatMath(f) => match f {
                        "trunc" => Some(x.monotone(f64::trunc)),
                        "exp" | "cosh" => Some(x.bounded(0.0, f64::INFINITY, false)),
                        "tanh" => Some(x.bounded(-1.0, 1.0, false)),
                        "atan" => Some(x.bounded(-pi / 2.0, pi / 2.0, false)),
                        _ => None,
                    },
                    Builtin::FloatMath2("atan2") => Some(Iv::range(-pi, pi, x.nan || y.nan)),
                    Builtin::FloatMath2("hypot") => Some(Iv::range(0.0, f64::INFINITY, true)),
                    Builtin::IntToFloat | Builtin::WToFloat => {
                        let m = 9.223372036854775808e18;
                        Some(match vals.first() {
                            Some(Val::Int(l)) if l.as_const().is_some() => {
                                Iv::konst(l.as_const().unwrap_or(0) as f64)
                            }
                            _ => Iv::range(-m, m, false),
                        })
                    }
                    _ => None,
                };
                if let Some(iv) = iv {
                    self.fset(&res, iv, st);
                }
                let decided = match op {
                    Builtin::FloatIsNan if x.no_number() => Some(true),
                    Builtin::FloatIsNan if !x.nan => Some(false),
                    Builtin::FloatIsFinite if x.no_number() => Some(false),
                    Builtin::FloatIsFinite
                        if !x.nan && x.lo > f64::NEG_INFINITY && x.hi < f64::INFINITY =>
                    {
                        Some(true)
                    }
                    Builtin::FloatIsInf
                        if !x.no_number() && x.lo > f64::NEG_INFINITY && x.hi < f64::INFINITY =>
                    {
                        Some(false)
                    }
                    _ => None,
                };
                match decided {
                    Some(true) => Val::Bool(F::True),
                    Some(false) => Val::Bool(F::False),
                    None => res,
                }
            }
        }
    }

    fn call(
        &mut self,
        func: &str,
        _targs: &[Ty],
        args: &[TArg],
        ty: &Ty,
        span: Span,
        st: &mut State,
    ) -> Val {
        let vals: Vec<Val> = args.iter().map(|a| self.eval(&a.expr, st)).collect();
        if st.dead {
            return Val::Unknown;
        }
        if func == "std.char_count" {
            if let Some(t) = vals.first().and_then(|v| self.str_lit(v)) {
                return Val::Int(Lin::konst(t.chars().count() as i128));
            }
        }
        // `min` / `max` of integers: one of the two, on the right side of the other
        if let ("std.min" | "std.max", [Val::Int(a), Val::Int(b)]) = (func, vals.as_slice()) {
            let r = self.fresh();
            if let Some(f) = Self::min_max(func == "std.min", a, b, &r) {
                st.facts.push(f);
            }
            if let Ty::IntN(_) = ty {
                self.note_range(&r, ty);
            }
            return Val::Int(r);
        }
        let has_inout = args.iter().any(|a| a.inout.is_some());
        let callee = self.p.fns.get(func);
        // the precondition at this call site
        if let Some(f) = callee {
            if !f.requires.is_empty() && !self.quiet && !self.skip_goals {
                let mut cst = State {
                    fiv: st.fiv.clone(),
                    ..State::default()
                };
                for (pid, v) in f.params.iter().zip(vals.iter()) {
                    cst.env.insert(*pid, v.clone());
                }
                for r in &f.requires {
                    let (cond, text) = match &r.kind {
                        TExprKind::Assert(c, t) => (c, t.clone()),
                        _ => continue,
                    };
                    let status = self.goal(cond, &mut cst, st);
                    self.out.push(Obligation {
                        span,
                        text,
                        func: func.to_string(),
                        site: self.cur.clone(),
                        is_requires: true,
                        invariant: None,
                        status,
                    });
                }
            }
        }
        // the inferred parameter bounds at this call site
        if !self.quiet && !self.unfolding {
            if let Some(hs) = self.hyp.get(func).cloned() {
                self.checked
                    .insert((func.to_string(), span.file, span.line, span.col));
                // per parameter and direction, the candidates still standing, weakest
                // first: `p >= k` implies every weaker one, so a binary search finds the
                // strongest that holds here and refutes those above it
                let mut groups: BTreeMap<(usize, bool), Vec<i128>> = BTreeMap::new();
                for (pi, lower, k) in hs {
                    if !self.refuted.contains(&(func.to_string(), pi, lower, k)) {
                        groups.entry((pi, lower)).or_default().push(k);
                    }
                }
                let facts = if groups.is_empty() {
                    vec![]
                } else {
                    self.context(st, &State::default())
                };
                for ((pi, lower), mut ks) in groups {
                    // weakest first: the smallest `k` of `p >= k`, the largest of `p <= k`
                    ks.sort_unstable();
                    if !lower {
                        ks.reverse();
                    }
                    ks.dedup();
                    let v = self.param_term(pi, &vals);
                    let lo = self.holding_prefix(&v, lower, &ks, &facts);
                    for &k in &ks[lo..] {
                        self.refuted.insert((func.to_string(), pi, lower, k));
                    }
                }
            }
        }
        // each `inout` argument gets a new value; the values the callee's parameters end
        // with are those (`None` for a place the model cannot follow)
        for a in args {
            if let Some(pl) = &a.inout {
                self.inout_index(pl, st);
            }
        }
        let mut post: Option<Vec<Val>> = Some(vec![]);
        for (ai, (a, v)) in args.iter().zip(vals.iter()).enumerate() {
            let Some(pl) = &a.inout else {
                if let Some(p) = &mut post {
                    p.push(v.clone());
                }
                continue;
            };
            let fpath: Option<Vec<usize>> = pl
                .path
                .iter()
                .map(|e| match e {
                    PlaceElem::Field(i) => Some(*i),
                    _ => None,
                })
                .collect();
            let rt = self
                .p
                .fns
                .get(&self.cur)
                .and_then(|f| f.locals.get(pl.root))
                .map(|l| l.ty.clone());
            let mut done = None;
            if let (Some(fp), Some(rt)) = (fpath, rt) {
                let nv = self.fresh_val(&a.expr.ty);
                if fp.is_empty() {
                    st.env.insert(pl.root, nv.clone());
                    done = Some(nv);
                } else if let Some(old) = st.env.get(&pl.root).cloned() {
                    if let Some(r) = self.with_field(&old, &rt, &fp, &nv, st) {
                        st.env.insert(pl.root, r);
                        done = Some(nv);
                    }
                }
            }
            match done {
                Some(nv) => {
                    // a callee that keeps the array's length
                    if self.lkeep.contains(&(func.to_string(), ai)) {
                        self.same_len(v, &nv, st);
                    }
                    if let Some(p) = &mut post {
                        p.push(nv);
                    }
                }
                None => {
                    self.havoc_place(pl, st);
                    post = None;
                }
            }
        }
        if *ty == Ty::Never {
            self.lemma_unreachable(span, st);
            st.dead = true;
            return Val::Unknown;
        }
        // the result: a pure call is a function of its arguments
        let keys: Option<Vec<String>> = vals.iter().map(|v| self.val_key(v)).collect();
        let pure = !has_inout && !args.iter().any(|a| is_effectful(&a.expr.ty));
        let res = self.opaque(
            keys.filter(|_| pure)
                .map(|ks| format!("{}({})", func, ks.join(","))),
            ty,
        );
        if let Val::Int(l) | Val::Obj(l) = &res {
            self.derived.extend(l.c.keys().copied());
        }
        // the inferred bounds of the result (the strongest each way)
        let rb = if self.rhyp.contains_key(func) {
            self.bounded(&res)
        } else {
            Val::Unknown
        };
        if let (Some(hs), Val::Int(l)) = (self.rhyp.get(func), &rb) {
            let lo = hs.iter().filter(|h| h.0).map(|h| h.1).max();
            let hi = hs.iter().filter(|h| !h.0).map(|h| h.1).min();
            if let Some(g) = lo.and_then(|k| l.sub(&Lin::konst(k))) {
                st.facts.push(F::Ge(g));
            }
            if let Some(g) = hi.and_then(|k| Lin::konst(k).sub(l)) {
                st.facts.push(F::Ge(g));
            }
        }
        // a pure call equals the callee's body over the arguments (unfolded one level)
        if let (Some(f), Val::Int(r), true) = (callee, &res, pure && !self.unfolding) {
            if self.can_unfold(func, f) {
                let mut cst = State::default();
                for (pid, v) in f.params.iter().zip(vals.iter()) {
                    cst.env.insert(*pid, v.clone());
                }
                let saved = std::mem::replace(&mut self.quiet, true);
                self.unfolding = true;
                for e in &f.requires {
                    if let TExprKind::Assert(c, _) = &e.kind {
                        self.assume(c, &mut cst);
                    }
                }
                let v = self.block(&f.body, &mut cst);
                self.unfolding = false;
                self.quiet = saved;
                if let Some(d) = match &v {
                    Val::Int(b) => r.sub(b),
                    _ => None,
                } {
                    if !cst.dead {
                        cst.facts.push(F::Eq(d));
                        st.defs.extend(cst.facts);
                    }
                }
            }
        }
        // `clamp(x, lo, hi)` (its `requires lo <= hi` checked above) is
        // `min(max(x, lo), hi)`
        if let ("std.clamp", [Val::Int(x), Val::Int(lo), Val::Int(hi)], Val::Int(r)) =
            (func, vals.as_slice(), &res)
        {
            let m = self.fresh();
            if let (Some(f1), Some(f2)) = (
                Self::min_max(false, x, lo, &m),
                Self::min_max(true, &m, hi, r),
            ) {
                st.facts.push(f1);
                st.facts.push(f2);
            }
        }
        // the callee's postcondition holds for the result
        if let Some(f) = callee {
            let post = if has_inout { post } else { Some(vals.clone()) };
            if let (false, Some(post)) = (f.ensures.is_empty(), post) {
                let mut cst = State {
                    fiv: std::mem::take(&mut st.fiv),
                    ..State::default()
                };
                for (pid, v) in f.params.iter().zip(post.iter()) {
                    cst.env.insert(*pid, v.clone());
                }
                if let Some(rid) = f.result_local {
                    cst.env.insert(rid, res.clone());
                }
                let saved = std::mem::replace(&mut self.quiet, true);
                for e in &f.ensures {
                    if let TExprKind::Assert(c, _) = &e.kind {
                        self.assume(c, &mut cst);
                    }
                }
                self.quiet = saved;
                st.facts.extend(cst.facts);
                st.qfacts.extend(cst.qfacts);
                st.fiv = cst.fiv;
                if cst.dead {
                    st.dead = true;
                }
            }
        }
        res
    }

    fn block(&mut self, b: &TBlock, st: &mut State) -> Val {
        for s in &b.stmts {
            self.stmt(s, st);
        }
        match &b.tail {
            Some(t) => self.eval(t, st),
            None => Val::Unknown,
        }
    }

    fn stmt(&mut self, s: &TStmt, st: &mut State) {
        if st.dead {
            return;
        }
        match s {
            TStmt::Let(id, e) => {
                let v = self.eval(e, st);
                let v = match v {
                    Val::Unknown => self.fresh_val(&e.ty),
                    v => v,
                };
                st.env.insert(*id, v);
            }
            TStmt::Assign(pl, e) => {
                let v = self.eval(e, st);
                if let (Some(PlaceElem::Field(j)), Some(f)) =
                    (pl.path.last(), self.p.fns.get(&self.cur))
                {
                    if pl.path.len() == 1 && !self.unfolding && self.cur_unpacked.contains(&pl.root)
                    {
                        // checked where the value is published; the clean value it
                        // leaves has every field in bounds, so the fields not written
                        // keep them
                        if !st.dirty.contains(&pl.root) {
                            self.clean_bounds(pl.root, st);
                            if let Some(cv) = st.env.get(&pl.root).cloned() {
                                st.clean.insert(pl.root, cv);
                            }
                        }
                        st.dirty.insert(pl.root);
                        if self.skip_goals && !self.quiet && !st.dead {
                            self.fchecked
                                .insert((pl.span.file, pl.span.line, pl.span.col, *j));
                        }
                    } else if let Some((Some(owner), _)) = place_owner(self.p, f, pl) {
                        self.check_field_write(&owner, *j, &v, pl.span, st);
                    }
                }
                if pl.path.is_empty() {
                    let v = match v {
                        Val::Unknown => self.fresh_val(&pl.ty),
                        v => v,
                    };
                    st.env.insert(pl.root, v);
                } else if let Some(path) = pl
                    .path
                    .iter()
                    .map(|e| match e {
                        PlaceElem::Field(i) => Some(*i),
                        _ => None,
                    })
                    .collect::<Option<Vec<usize>>>()
                {
                    // a field place `s.a.b` of a struct variable: a new struct value whose
                    // other fields are the old ones
                    let old = st.env.get(&pl.root).cloned().unwrap_or(Val::Unknown);
                    let rt = self
                        .p
                        .fns
                        .get(&self.cur)
                        .and_then(|f| f.locals.get(pl.root))
                        .map(|l| l.ty.clone());
                    let nv = rt.and_then(|rt| self.with_field(&old, &rt, &path, &v, st));
                    match nv {
                        Some(nv) => {
                            st.env.insert(pl.root, nv);
                        }
                        None => {
                            let mut s = HashSet::new();
                            s.insert(pl.root);
                            self.havoc(st, &s);
                        }
                    }
                } else if let Some((fp, ix)) = field_then_index(&pl.path) {
                    // `s.f.g[i] = v`: the array in the field gets a new value of the same
                    // length (with the store remembered), and the struct a new value with
                    // that array
                    let old = st.env.get(&pl.root).cloned().unwrap_or(Val::Unknown);
                    let iv = self.eval(ix, st);
                    let rt = self
                        .p
                        .fns
                        .get(&self.cur)
                        .and_then(|f| f.locals.get(pl.root))
                        .map(|l| l.ty.clone());
                    let mut arr = old.clone();
                    let mut t = rt.clone();
                    for &i in &fp {
                        let ft = t
                            .as_ref()
                            .and_then(|t| self.struct_fields(t))
                            .and_then(|fs| fs.get(i).cloned());
                        arr = match (&arr, &ft) {
                            (Val::Obj(_), Some(ft)) => {
                                let fv = self.field_of(&arr, i, ft);
                                if let Some(t) = &t {
                                    self.field_len_axiom(t, i, &fv);
                                    if !st.dirty.contains(&pl.root) {
                                        self.field_bounds(t, i, &fv, st);
                                    }
                                }
                                fv
                            }
                            _ => Val::Unknown,
                        };
                        t = ft;
                    }
                    let na = Val::Obj(self.fresh());
                    if let (Val::Obj(_), Some(Ty::Array(_))) = (&arr, &t) {
                        self.bounds(ix.span, true, &arr, &iv, st);
                        if let (Some(l0), Some(l1)) = (self.len_of(&arr), self.len_of(&na)) {
                            if let Some(d) = l1.sub(&l0) {
                                st.facts.push(F::Eq(d));
                            }
                        }
                        if let (Val::Int(sv), Val::Int(il), Val::Obj(nl)) = (&v, &iv, &na) {
                            self.stores
                                .insert(nl.key(), (arr.clone(), il.clone(), sv.clone()));
                        }
                    }
                    let nv = rt.and_then(|rt| self.with_field(&old, &rt, &fp, &na, st));
                    match nv {
                        Some(nv) => {
                            st.env.insert(pl.root, nv);
                        }
                        None => {
                            let mut s = HashSet::new();
                            s.insert(pl.root);
                            self.havoc(st, &s);
                        }
                    }
                } else if let Some((fp, ix)) = fields_index_more(&pl.path) {
                    // `s.f[i].g... = v`: the index checked against the array in the field
                    // (evaluated after the value, as in the generated code); the struct
                    // variable gets a new value
                    let old = st.env.get(&pl.root).cloned().unwrap_or(Val::Unknown);
                    let iv = self.eval(ix, st);
                    let mut t = self
                        .p
                        .fns
                        .get(&self.cur)
                        .and_then(|f| f.locals.get(pl.root))
                        .map(|l| l.ty.clone());
                    let mut arr = old;
                    for &i in &fp {
                        let ft = t
                            .as_ref()
                            .and_then(|t| self.struct_fields(t))
                            .and_then(|fs| fs.get(i).cloned());
                        arr = match (&arr, &ft) {
                            (Val::Obj(_), Some(ft)) => {
                                let fv = self.field_of(&arr, i, ft);
                                if let Some(t) = &t {
                                    self.field_len_axiom(t, i, &fv);
                                    if !st.dirty.contains(&pl.root) {
                                        self.field_bounds(t, i, &fv, st);
                                    }
                                }
                                fv
                            }
                            _ => Val::Unknown,
                        };
                        t = ft;
                    }
                    if let (Val::Obj(_), Some(Ty::Array(_))) = (&arr, &t) {
                        self.bounds(ix.span, true, &arr, &iv, st);
                    }
                    self.havoc_place(pl, st);
                } else {
                    // an element place `a[i]...` of an array variable: the index is
                    // evaluated after the value (as in the generated code), and the
                    // array keeps its length
                    let old = st.env.get(&pl.root).cloned();
                    let mut ixv = Val::Unknown;
                    let elem = match (pl.path.first(), &old) {
                        (Some(PlaceElem::Index(ix)), Some(av)) => {
                            let iv = self.eval(ix, st);
                            self.bounds(ix.span, true, av, &iv, st);
                            ixv = iv;
                            self.len_of(av)
                        }
                        _ => None,
                    };
                    let mut s = HashSet::new();
                    s.insert(pl.root);
                    self.havoc(st, &s);
                    // `a[i] = v` on an array of integers: remember the store
                    if let (
                        [PlaceElem::Index(_)],
                        Some(o @ Val::Obj(_)),
                        Val::Int(sv),
                        Val::Int(il),
                        Some(Val::Obj(nl)),
                    ) = (pl.path.as_slice(), &old, &v, &ixv, st.env.get(&pl.root))
                    {
                        self.stores
                            .insert(nl.key(), (o.clone(), il.clone(), sv.clone()));
                    }
                    if let (Some(l0), Some(nv)) = (elem, st.env.get(&pl.root).cloned()) {
                        if let Some(d) = self.len_of(&nv).and_then(|l1| l1.sub(&l0)) {
                            st.facts.push(F::Eq(d));
                        }
                    }
                }
            }
            TStmt::Expr(e) => {
                self.eval(e, st);
            }
            TStmt::While(c, body) => {
                self.publish_dirty(st);
                // invariants are asserts at the start of the condition block
                let (invs, cond): (Vec<TExpr>, &TExpr) = match &c.kind {
                    TExprKind::Block(b) if b.stmts.iter().any(is_invariant) => (
                        b.stmts
                            .iter()
                            .filter_map(|s| match s {
                                TStmt::Expr(e) => Some(e.clone()),
                                _ => None,
                            })
                            .collect(),
                        b.tail.as_deref().unwrap_or(c),
                    ),
                    _ => (vec![], c),
                };
                for inv in &invs {
                    self.inv_goal(inv, st, "on entry", false);
                }
                let mut assigned = HashSet::new();
                assigned_block(body, &mut assigned);
                assigned_expr(c, &mut assigned);
                let entry = st.clone();
                // the state at the head of an arbitrary iteration
                self.havoc(st, &assigned);
                for inv in &invs {
                    if let TExprKind::Assert(ic, _) = &inv.kind {
                        self.assume(ic, st);
                    }
                }
                if !has_jump(body, true) {
                    let mut ix = indexed_in(body);
                    crate::tir::walk_expr(
                        c,
                        &mut |e| {
                            if let TExprKind::Index(_, i) = &e.kind {
                                if let TExprKind::Local(id) = &i.kind {
                                    ix.insert(*id);
                                }
                            }
                        },
                        &mut |_| {},
                    );
                    let cands = self.loop_cands(&entry, &assigned, None, &ix);
                    let inferred = self.infer_two(cands, st, &mut |v, s| {
                        let cv = v.eval(cond, s);
                        if let Some(f) = v.formula(&cv) {
                            s.facts.push(f);
                        }
                        v.refine(cond, true, s);
                        v.block(body, s);
                    });
                    st.facts.extend(inferred.into_iter().map(|(_, f)| f));
                }
                let cv = self.eval(cond, st);
                let cf = self.formula(&cv);
                let mut sb = st.clone();
                if let Some(f) = &cf {
                    sb.facts.push(f.clone());
                }
                self.refine(cond, true, &mut sb);
                // `decreases m`: m >= 0 when an iteration starts, smaller when the next starts
                let measure = match body.stmts.first() {
                    Some(TStmt::Expr(
                        e @ TExpr {
                            kind: TExprKind::Assert(m, text),
                            ..
                        },
                    )) if text.starts_with("loop decreases ") => Some((e.clone(), (**m).clone())),
                    _ => None,
                };
                let m0 = measure.as_ref().map(|(_, m)| self.eval_quiet(m, &mut sb));
                if let (Some((e, _)), Some(m0)) = (&measure, &m0) {
                    let status = match m0 {
                        Val::Int(l) => self.lin_status(F::Ge(l.clone()), &sb),
                        _ => Status::Unknown,
                    };
                    self.termination(e, status, "non-negative");
                }
                self.block(body, &mut sb);
                self.publish_dirty(&mut sb);
                let cont = has_jump(body, true);
                if !sb.dead || cont {
                    for inv in &invs {
                        self.inv_goal(inv, &sb, "after an iteration", cont);
                    }
                }
                if let (Some((e, m)), Some(m0)) = (&measure, &m0) {
                    let status = if sb.dead && !cont {
                        Status::Proved
                    } else if cont {
                        Status::Unknown
                    } else {
                        let mut s1 = sb.clone();
                        match (m0, self.eval_quiet(m, &mut s1)) {
                            (Val::Int(a), Val::Int(b)) => {
                                match a.sub(&b).and_then(|d| d.add(&Lin::konst(-1))) {
                                    Some(d) => self.lin_status(F::Ge(d), &s1),
                                    None => Status::Unknown,
                                }
                            }
                            _ => Status::Unknown,
                        }
                    };
                    self.termination(e, status, "smaller after an iteration");
                }
                if has_jump(body, false) {
                    // `break` leaves from the middle of an iteration
                    self.havoc(st, &assigned);
                } else if let Some(f) = cf.and_then(|f| f.not()) {
                    st.facts.push(f);
                }
            }
            TStmt::ForRange {
                var,
                lo,
                hi,
                inclusive,
                inv,
                body,
            } => {
                self.publish_dirty(st);
                let lv = self.eval(lo, st);
                let hv = self.eval(hi, st);
                let l = match lv {
                    Val::Int(l) => l,
                    _ => self.fresh(),
                };
                // the exclusive end
                let end = match hv {
                    Val::Int(h) if *inclusive => {
                        h.add(&Lin::konst(1)).unwrap_or_else(|| self.fresh())
                    }
                    Val::Int(h) => h,
                    _ => self.fresh(),
                };
                if !inv.is_empty() {
                    // before the first iteration (or after an empty loop)
                    let mut e0 = st.clone();
                    e0.env.insert(*var, Val::Int(l.clone()));
                    for i in inv {
                        self.inv_goal(i, &e0, "on entry", false);
                    }
                }
                let mut assigned = HashSet::new();
                assigned_block(body, &mut assigned);
                let pre = st.clone();
                self.havoc(st, &assigned);
                let mut sb = st.clone();
                let i = self.fresh();
                if let (Some(a), Some(b)) = (i.sub(&l), end.sub(&i)) {
                    sb.facts.push(F::Ge(a));
                    sb.facts
                        .push(F::Ge(b.add(&Lin::konst(-1)).unwrap_or(Lin::konst(0))));
                }
                sb.env.insert(*var, Val::Int(i.clone()));
                for iv in inv {
                    if let TExprKind::Assert(ic, _) = &iv.kind {
                        self.assume(ic, &mut sb);
                    }
                }
                if !has_jump(body, true) {
                    let base = i.sub(&l);
                    let cands = self.loop_cands(&pre, &assigned, base.as_ref(), &indexed_in(body));
                    let inferred = self.infer_two(cands, &sb, &mut |v, s| {
                        v.block(body, s);
                    });
                    sb.facts.extend(inferred.iter().map(|(_, f)| f.clone()));
                    // they also hold after the loop, unless it can stop with `break`;
                    // a counter has then grown by at most the number of iterations,
                    // `end - lo` if the loop ran, none if it did not
                    if !has_jump(body, false) {
                        let ran = end.sub(&l);
                        for (c, f) in inferred {
                            match (&c, &ran) {
                                (Cand::Rate(id, e, _), Some(r)) => {
                                    let a = self.cand_formula(&Cand::Ge(*id, e.clone()), st);
                                    let b = self
                                        .cand_formula(&Cand::Rate(*id, e.clone(), r.clone()), st);
                                    if let (Some(F::Ge(a)), Some(b)) = (a, b) {
                                        // `v <= e` or `v <= e + ran`
                                        if let Some(le) = a.scale(-1) {
                                            st.facts.push(F::Or(vec![F::Ge(le), b]));
                                        }
                                    }
                                }
                                (Cand::Rate(..), None) => {}
                                _ => st.facts.push(f),
                            }
                        }
                    }
                }
                self.block(body, &mut sb);
                self.publish_dirty(&mut sb);
                if !inv.is_empty() {
                    let cont = has_jump(body, true);
                    if !sb.dead || cont {
                        let mut e1 = sb.clone();
                        if let Some(n) = i.add(&Lin::konst(1)) {
                            e1.env.insert(*var, Val::Int(n));
                        }
                        for iv in inv {
                            self.inv_goal(iv, &e1, "after an iteration", cont);
                        }
                    }
                    if !has_jump(body, false) {
                        // either the loop did not run, or it ran to the end with the
                        // invariant holding for `var == end`
                        let mut t = pre.clone();
                        let mut el = st.clone();
                        let ran = end.sub(&l).and_then(|d| d.add(&Lin::konst(-1)));
                        if let Some(d) = &ran {
                            el.facts.push(F::Ge(d.clone()));
                            if let Some(nd) = F::Ge(d.clone()).not() {
                                t.facts.push(nd);
                            }
                        }
                        el.env.insert(*var, Val::Int(end.clone()));
                        for iv in inv {
                            if let TExprKind::Assert(ic, _) = &iv.kind {
                                self.assume(ic, &mut el);
                            }
                        }
                        el.env.remove(var);
                        t.env.remove(var);
                        *st = pre;
                        let cf = ran.map(|d| {
                            F::Ge(
                                d.scale(-1)
                                    .unwrap_or(Lin::konst(0))
                                    .add(&Lin::konst(-1))
                                    .unwrap_or(Lin::konst(0)),
                            )
                        });
                        self.join(st, t, el, Val::Unknown, Val::Unknown, cf, &Ty::Unit);
                    }
                }
            }
            TStmt::ForArray { var, arr, body } => {
                self.publish_dirty(st);
                let av = self.eval(arr, st);
                // the loop runs over the array's value at the start (later changes to
                // the variable do not change it): `len` iterations
                let len = self.len_of(&av);
                let mut assigned = HashSet::new();
                assigned_block(body, &mut assigned);
                let pre = st.clone();
                self.havoc(st, &assigned);
                let mut sb = st.clone();
                let t = match &arr.ty {
                    Ty::Array(e) => (**e).clone(),
                    _ => Ty::Unit,
                };
                let v = self.fresh_val(&t);
                sb.env.insert(*var, v);
                let mut post = vec![];
                if let (Some(n), false) = (&len, has_jump(body, true)) {
                    // the number of iterations run so far: 0 <= i < len
                    let i = self.fresh();
                    sb.facts.push(F::Ge(i.clone()));
                    if let Some(d) = n.sub(&i).and_then(|d| d.add(&Lin::konst(-1))) {
                        sb.facts.push(F::Ge(d));
                    }
                    let cands = self.loop_cands(&pre, &assigned, Some(&i), &indexed_in(body));
                    let inferred = self.infer_two(cands, &sb, &mut |v, s| {
                        v.block(body, s);
                    });
                    sb.facts.extend(inferred.iter().map(|(_, f)| f.clone()));
                    if !has_jump(body, false) {
                        for (c, f) in inferred {
                            match c {
                                // after `len` iterations (`len >= 0`)
                                Cand::Rate(id, e, _) => {
                                    if let Some(f) =
                                        self.cand_formula(&Cand::Rate(id, e, n.clone()), st)
                                    {
                                        post.push(f);
                                    }
                                }
                                _ => post.push(f),
                            }
                        }
                    }
                }
                self.block(body, &mut sb);
                self.publish_dirty(&mut sb);
                if post.is_empty() {
                    self.havoc(st, &assigned);
                } else {
                    st.facts.extend(post);
                }
            }
            TStmt::Return(e, span) => {
                let v = match e {
                    Some(e) => self.eval(e, st),
                    None => Val::Unknown,
                };
                self.check_ensures(v, *span, st);
                st.dead = true;
            }
            TStmt::Break | TStmt::Continue => {
                self.publish_dirty(st);
                st.dead = true;
            }
        }
    }

    /// Check the postcondition at every branch of the function's final expression,
    /// so that a violation is reported where the bad value is produced.
    fn block_tail(&mut self, b: &TBlock, st: &mut State, span: Span) {
        for s in &b.stmts {
            self.stmt(s, st);
        }
        match &b.tail {
            Some(t) => self.tail(t, st),
            None => {
                if !st.dead && b.ty != Ty::Never {
                    self.check_ensures(Val::Unknown, span, st);
                }
            }
        }
    }

    fn tail(&mut self, e: &TExpr, st: &mut State) {
        if st.dead {
            return;
        }
        match &e.kind {
            TExprKind::If(c, t, Some(el)) => {
                let cv = self.eval(c, st);
                let cf = self.formula(&cv);
                let mut st_t = st.clone();
                if let Some(f) = &cf {
                    st_t.facts.push(f.clone());
                }
                self.refine(c, true, &mut st_t);
                self.block_tail(t, &mut st_t, e.span);
                let mut st_e = st.clone();
                if let Some(f) = cf.as_ref().and_then(|f| f.not()) {
                    st_e.facts.push(f);
                }
                self.refine(c, false, &mut st_e);
                self.block_tail(el, &mut st_e, e.span);
            }
            TExprKind::If(c, t, None) => {
                // each path to the end separately: through the branch, or past it
                let cv = self.eval(c, st);
                let cf = self.formula(&cv);
                let mut st_t = st.clone();
                if let Some(f) = &cf {
                    st_t.facts.push(f.clone());
                }
                self.refine(c, true, &mut st_t);
                self.block_tail(t, &mut st_t, e.span);
                let mut st_e = st.clone();
                if let Some(f) = cf.as_ref().and_then(|f| f.not()) {
                    st_e.facts.push(f);
                }
                self.refine(c, false, &mut st_e);
                self.check_ensures(Val::Unknown, e.span, &st_e);
            }
            TExprKind::Block(b) => self.block_tail(b, st, e.span),
            TExprKind::Match(s, arms) => {
                let sv = self.eval(s, st);
                // a scrutinee that is a place (`s.tasks[c].q1`): its index as a place
                if let Some(pl) = crate::codegen::expr_place(s) {
                    self.inout_index(&pl, st);
                }
                for a in arms {
                    let mut sa = st.clone();
                    self.bind_pattern(&a.pat, &sv, &s.ty, &mut sa);
                    if let Some(g) = &a.guard {
                        let gv = self.eval(g, &mut sa);
                        if let Some(f) = self.formula(&gv) {
                            sa.facts.push(f);
                        }
                        self.refine(g, true, &mut sa);
                    }
                    self.tail(&a.body, &mut sa);
                }
            }
            _ => {
                let v = self.eval(e, st);
                if !st.dead && e.ty != Ty::Never {
                    self.check_ensures(v, e.span, st);
                }
            }
        }
    }

    fn check_ensures(&mut self, v: Val, span: Span, st: &State) {
        for &id in &st.dirty {
            self.publish(id, st);
        }
        self.check_result(&v, st);
        if st.dead || self.quiet || self.skip_goals {
            return;
        }
        let Some(f) = self.p.fns.get(&self.cur) else {
            return;
        };
        if f.ensures.is_empty() {
            return;
        }
        let f = f.clone();
        let mut cst = st.clone();
        if let Some(rid) = f.result_local {
            let v = match v {
                Val::Unknown => self.fresh_val(&f.ret),
                v => v,
            };
            cst.env.insert(rid, v);
        }
        for e in &f.ensures {
            let (cond, text) = match &e.kind {
                TExprKind::Assert(c, t) => (c, t.clone()),
                _ => continue,
            };
            let mut est = cst.clone();
            let status = self.goal(cond, &mut est, &State::default());
            let span = if span == Span::default() {
                e.span
            } else {
                span
            };
            self.out.push(Obligation {
                span,
                text,
                func: self.cur.clone(),
                site: self.cur.clone(),
                is_requires: false,
                invariant: None,
                status,
            });
        }
    }

    fn function(&mut self, name: &str, f: &TFn) {
        // `PG_VERIFY_TIMES=MS`: report each function that takes MS ms or more
        let timed = std::env::var("PG_VERIFY_TIMES")
            .ok()
            .and_then(|v| v.parse::<u128>().ok())
            .map(|ms| (ms, std::time::Instant::now()));
        self.function_inner(name, f);
        if let Some((ms, t0)) = timed {
            let el = t0.elapsed().as_millis();
            if el >= ms {
                eprintln!("verify: {} ms in {}", el, name);
            }
        }
    }

    fn function_inner(&mut self, name: &str, f: &TFn) {
        self.cur = name.to_string();
        if self.skip_goals && !self.quiet {
            self.rverified.insert(name.to_string());
        }
        self.atoms.clear();
        self.axioms.clear();
        self.flen_done.clear();
        self.terms.clear();
        self.lemmas.clear();
        self.reads.clear();
        self.stores.clear();
        self.mono.clear();
        self.derived.clear();
        self.tyax.clear();
        self.tyax_int.clear();
        self.ensures_failed = false;
        self.infer_budget = INFER_BUDGET;
        self.extra_budget = EXTRA_BUDGET;
        let mut st = State::default();
        for (id, l) in f.locals.iter().enumerate() {
            if l.is_param || l.is_capture {
                let v = self.fresh_val(&l.ty);
                st.env.insert(id, v);
            }
        }
        self.cur_unpacked = self.unpacked.get(name).cloned().unwrap_or_default();
        // assume the preconditions
        for r in &f.requires {
            if let TExprKind::Assert(c, _) = &r.kind {
                let saved = std::mem::replace(&mut self.quiet, true);
                self.assume(c, &mut st);
                self.quiet = saved;
            }
        }
        // assume the inferred parameter bounds
        // (the strongest per parameter and direction: it implies the others)
        if let Some(hs) = self.hyp.get(name).cloned() {
            let mut best: BTreeMap<(usize, bool), i128> = BTreeMap::new();
            for (pi, lower, k) in hs {
                let e = best.entry((pi, lower)).or_insert(k);
                *e = if lower { (*e).max(k) } else { (*e).min(k) };
            }
            let pvals: Vec<Val> = f
                .params
                .iter()
                .map(|pid| st.env.get(pid).cloned().unwrap_or(Val::Unknown))
                .collect();
            for ((pi, lower), k) in best {
                if let Val::Int(l) = self.param_term(pi, &pvals) {
                    let g = if lower {
                        l.sub(&Lin::konst(k))
                    } else {
                        Lin::konst(k).sub(&l)
                    };
                    if let Some(g) = g {
                        st.facts.push(F::Ge(g));
                    }
                }
            }
        }
        let start = self.out.len();
        self.block_tail(&f.body, &mut st, f.span);
        if self.ensures_failed {
            for o in &mut self.out[start..] {
                if !o.is_requires && o.invariant.is_none() {
                    o.status = Status::Unknown;
                }
            }
        }
    }
}

/// A place path of one or more fields, an index and more (`.f[i].g`): the fields and the
/// index.
fn fields_index_more(path: &[PlaceElem]) -> Option<(Vec<usize>, &TExpr)> {
    let k = path.iter().position(|e| matches!(e, PlaceElem::Index(_)))?;
    if k == 0 || k + 1 == path.len() {
        return None;
    }
    let PlaceElem::Index(ix) = &path[k] else {
        return None;
    };
    let fp = path[..k]
        .iter()
        .map(|e| match e {
            PlaceElem::Field(i) => Some(*i),
            _ => None,
        })
        .collect::<Option<Vec<usize>>>()?;
    Some((fp, ix))
}

/// A place path of one or more fields and then an index (`.f.g[i]`).
fn field_then_index(path: &[PlaceElem]) -> Option<(Vec<usize>, &TExpr)> {
    let (last, fields) = path.split_last()?;
    let PlaceElem::Index(ix) = last else {
        return None;
    };
    if fields.is_empty() {
        return None;
    }
    let fp = fields
        .iter()
        .map(|e| match e {
            PlaceElem::Field(i) => Some(*i),
            _ => None,
        })
        .collect::<Option<Vec<usize>>>()?;
    Some((fp, ix))
}

/// An index expression without calls (locals, constants, arithmetic): evaluating it again
/// changes nothing.
fn simple_index(e: &TExpr) -> bool {
    match &e.kind {
        TExprKind::Local(_) | TExprKind::Int(_) => true,
        TExprKind::Binary(_, a, b) => simple_index(a) && simple_index(b),
        _ => false,
    }
}

fn same(a: &Val, b: &Val) -> bool {
    match (a, b) {
        (Val::Int(x), Val::Int(y)) | (Val::Obj(x), Val::Obj(y)) => x == y,
        _ => false,
    }
}

/// Arguments that make a call depend on more than their values.
fn is_effectful(t: &Ty) -> bool {
    match t {
        Ty::Fn(..) | Ty::Dyn(_) => true,
        Ty::Adt(n, a) => {
            crate::check::is_cap(t)
                || crate::check::RESOURCE_TYPES.contains(&n.as_str())
                || a.iter().any(is_effectful)
        }
        Ty::Array(e) => is_effectful(e),
        Ty::Tuple(ts) => ts.iter().any(is_effectful),
        _ => crate::check::is_cap(t),
    }
}

fn pat_ids(p: &TPat, out: &mut Vec<LocalId>) {
    match p {
        TPat::Bind(id) => out.push(*id),
        TPat::Tuple(ps) | TPat::Variant(_, ps) => ps.iter().for_each(|p| pat_ids(p, out)),
        TPat::Or(alts) => pat_ids(&alts[0], out),
        TPat::Slice(pre, rest, suf) => {
            pre.iter().chain(suf.iter()).for_each(|p| pat_ids(p, out));
            if let Some(Some(id)) = rest {
                out.push(*id);
            }
        }
        _ => {}
    }
}

/// Integer bindings inside constructor patterns get integer unknowns.
fn fix_int_binds(v: &mut Verifier, p: &TPat, st: &mut State) {
    let mut ids = Vec::new();
    pat_ids(p, &mut ids);
    let prog = v.p;
    let f = prog.fns.get(&v.cur);
    for id in ids {
        if let Some(f) = f {
            if f.locals
                .get(id)
                .is_some_and(|l| matches!(l.ty, Ty::Int | Ty::IntN(_)))
            {
                let l = v.fresh();
                let t = f.locals[id].ty.clone();
                v.note_range(&l, &t);
                st.env.insert(id, Val::Int(l));
            }
        }
    }
}

fn is_invariant(s: &TStmt) -> bool {
    matches!(s, TStmt::Expr(TExpr { kind: TExprKind::Assert(_, t), .. }) if t.starts_with("invariant "))
}

/// Whether a loop body can `continue` (`cont`) or `break` out of this loop.
pub fn has_jump(b: &TBlock, cont: bool) -> bool {
    fn s(st: &TStmt, cont: bool) -> bool {
        match st {
            TStmt::Break => !cont,
            TStmt::Continue => cont,
            TStmt::Expr(e) | TStmt::Let(_, e) | TStmt::Assign(_, e) | TStmt::Return(Some(e), _) => {
                ex(e, cont)
            }
            _ => false, // jumps in nested loops belong to them
        }
    }
    fn ex(e: &TExpr, cont: bool) -> bool {
        match &e.kind {
            TExprKind::If(c, t, el) => {
                ex(c, cont) || has_jump(t, cont) || el.as_ref().is_some_and(|b| has_jump(b, cont))
            }
            TExprKind::Block(b) => has_jump(b, cont),
            TExprKind::Match(s, arms) => {
                ex(s, cont)
                    || arms
                        .iter()
                        .any(|a| ex(&a.body, cont) || a.guard.as_ref().is_some_and(|g| ex(g, cont)))
            }
            _ => false,
        }
    }
    b.stmts.iter().any(|x| s(x, cont)) || b.tail.as_ref().is_some_and(|t| ex(t, cont))
}

/// Loop bodies with more expressions than this get no `NonNeg` / `Below` candidates: the
/// second inference pass verifies the whole body again (an interpreter's dispatch loop:
/// +50% checking time for no check removed), while the loops it helps (probes, scans,
/// searches) are small.
const EXTRA_MAX_BODY: usize = 250;

/// The locals used as an index, `a[v]` or `a[v] = x`, in `b` (none if `b` is larger than
/// `EXTRA_MAX_BODY` expressions).
fn indexed_in(b: &TBlock) -> HashSet<LocalId> {
    let mut out = HashSet::new();
    let mut size = 0usize;
    crate::tir::walk_block(
        b,
        &mut |e| {
            size += 1;
            if let TExprKind::Index(_, i) = &e.kind {
                if let TExprKind::Local(id) = &i.kind {
                    out.insert(*id);
                }
            }
        },
        &mut |_| {},
    );
    if size > EXTRA_MAX_BODY {
        return HashSet::new();
    }
    // writes `a[v] = x`: the index is in the place
    let mut places = vec![];
    crate::tir::walk_block(b, &mut |_| {}, &mut |st| {
        if let TStmt::Assign(pl, _) = st {
            places.push(pl.clone());
        }
    });
    for pl in places {
        for el in &pl.path {
            if let PlaceElem::Index(ix) = el {
                if let TExprKind::Local(id) = &ix.kind {
                    out.insert(*id);
                }
            }
        }
    }
    out
}

fn assigned_block(b: &TBlock, out: &mut HashSet<LocalId>) {
    for s in &b.stmts {
        match s {
            TStmt::Assign(pl, e) => {
                out.insert(pl.root);
                assigned_expr(e, out);
            }
            TStmt::Let(_, e) | TStmt::Expr(e) => assigned_expr(e, out),
            TStmt::While(c, body) => {
                assigned_expr(c, out);
                assigned_block(body, out);
            }
            TStmt::ForRange { lo, hi, body, .. } => {
                assigned_expr(lo, out);
                assigned_expr(hi, out);
                assigned_block(body, out);
            }
            TStmt::ForArray { arr, body, .. } => {
                assigned_expr(arr, out);
                assigned_block(body, out);
            }
            TStmt::Return(Some(e), _) => assigned_expr(e, out),
            _ => {}
        }
    }
    if let Some(t) = &b.tail {
        assigned_expr(t, out);
    }
}

fn assigned_expr(e: &TExpr, out: &mut HashSet<LocalId>) {
    match &e.kind {
        TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => {
            for a in args {
                if let Some(pl) = &a.inout {
                    out.insert(pl.root);
                }
                assigned_expr(&a.expr, out);
            }
        }
        TExprKind::If(c, t, el) => {
            assigned_expr(c, out);
            assigned_block(t, out);
            if let Some(b) = el {
                assigned_block(b, out);
            }
        }
        TExprKind::Block(b) => assigned_block(b, out),
        TExprKind::Match(s, arms) => {
            assigned_expr(s, out);
            for a in arms {
                if let Some(g) = &a.guard {
                    assigned_expr(g, out);
                }
                assigned_expr(&a.body, out);
            }
        }
        TExprKind::Binary(_, a, b) | TExprKind::Index(a, b) => {
            assigned_expr(a, out);
            assigned_expr(b, out);
        }
        TExprKind::Quant { lo, hi, body, .. } => {
            assigned_expr(lo, out);
            assigned_expr(hi, out);
            assigned_expr(body, out);
        }
        TExprKind::Unary(_, a)
        | TExprKind::Field(a, _)
        | TExprKind::TupleField(a, _)
        | TExprKind::Try(a, _)
        | TExprKind::Assert(a, _)
        | TExprKind::ToDyn(a) => assigned_expr(a, out),
        TExprKind::StructLit(xs)
        | TExprKind::Tuple(xs)
        | TExprKind::Array(xs)
        | TExprKind::Variant { args: xs, .. } => xs.iter().for_each(|x| assigned_expr(x, out)),
        TExprKind::CallValue { callee, args } => {
            assigned_expr(callee, out);
            args.iter().for_each(|x| assigned_expr(x, out));
        }
        TExprKind::Interp(parts) => {
            for p in parts {
                if let TPart::Expr(x) = p {
                    assigned_expr(x, out);
                }
            }
        }
        _ => {}
    }
}

/// Functions referenced other than by direct calls (as values, or as trait methods
/// dispatched by type): their callers are not all visible, so keep their run-time checks.
pub fn escaping_fns(p: &Program) -> HashSet<String> {
    fn walk_e(e: &TExpr, out: &mut HashSet<String>) {
        match &e.kind {
            TExprKind::FnRef { func, .. } | TExprKind::Lambda { func, .. } => {
                out.insert(func.clone());
            }
            _ => {}
        }
        let mut sub = |x: &TExpr| walk_e(x, out);
        match &e.kind {
            TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => {
                args.iter().for_each(|a| sub(&a.expr))
            }
            TExprKind::If(c, t, el) => {
                sub(c);
                walk_b(t, out);
                if let Some(b) = el {
                    walk_b(b, out);
                }
            }
            TExprKind::Block(b) => walk_b(b, out),
            TExprKind::Match(s, arms) => {
                walk_e(s, out);
                for a in arms {
                    if let Some(g) = &a.guard {
                        walk_e(g, out);
                    }
                    walk_e(&a.body, out);
                }
            }
            TExprKind::Binary(_, a, b) | TExprKind::Index(a, b) => {
                walk_e(a, out);
                walk_e(b, out);
            }
            TExprKind::Quant { lo, hi, body, .. } => {
                walk_e(lo, out);
                walk_e(hi, out);
                walk_e(body, out);
            }
            TExprKind::Unary(_, a)
            | TExprKind::Field(a, _)
            | TExprKind::TupleField(a, _)
            | TExprKind::Try(a, _)
            | TExprKind::Assert(a, _)
            | TExprKind::ToDyn(a) => walk_e(a, out),
            TExprKind::StructLit(xs)
            | TExprKind::Tuple(xs)
            | TExprKind::Array(xs)
            | TExprKind::Variant { args: xs, .. } => xs.iter().for_each(|x| walk_e(x, out)),
            TExprKind::CallValue { callee, args } => {
                walk_e(callee, out);
                args.iter().for_each(|x| walk_e(x, out));
            }
            TExprKind::Interp(parts) => {
                for p in parts {
                    if let TPart::Expr(x) = p {
                        walk_e(x, out);
                    }
                }
            }
            _ => {}
        }
    }
    fn walk_b(b: &TBlock, out: &mut HashSet<String>) {
        for s in &b.stmts {
            match s {
                TStmt::Let(_, e)
                | TStmt::Assign(_, e)
                | TStmt::Expr(e)
                | TStmt::Return(Some(e), _) => walk_e(e, out),
                TStmt::While(c, body) => {
                    walk_e(c, out);
                    walk_b(body, out);
                }
                TStmt::ForRange { lo, hi, body, .. } => {
                    walk_e(lo, out);
                    walk_e(hi, out);
                    walk_b(body, out);
                }
                TStmt::ForArray { arr, body, .. } => {
                    walk_e(arr, out);
                    walk_b(body, out);
                }
                _ => {}
            }
        }
        if let Some(t) = &b.tail {
            walk_e(t, out);
        }
    }
    let mut out = HashSet::new();
    for f in p.fns.values() {
        walk_b(&f.body, &mut out);
    }
    // methods that may be reached through a trait
    let trait_method_names: HashSet<&str> = p
        .trait_methods
        .iter()
        .filter_map(|q| q.rsplit('.').next())
        .collect();
    for ((_, m), fq) in &p.methods {
        if trait_method_names.contains(m.as_str()) {
            out.insert(fq.clone());
        }
    }
    if let Some(m) = &p.main {
        out.insert(m.clone());
    }
    out
}

pub fn verify(p: &Program) -> Report {
    let escaping = escaping_fns(p);
    // Houdini (Flanagan & Leino, FME 2001): guess bounds on the `Int` parameters of the
    // functions whose every call site is known, assume them at entry, check them at every
    // call site, drop those some site does not establish, and repeat until none fails. The
    // survivors hold at every call by induction on the calls, and let the bodies prove
    // their arithmetic cannot overflow (`n - 1` under `n != 0` with `n >= 0`).
    let lens = len_pool(p);
    let pool = bound_pool(p);
    let mut hyp = houdini_candidates(p, &escaping, &lens, &pool);
    let flen = field_lens(p);
    let lkeep = len_keeping(p);
    let unpacked = unpacked_params(p);
    let (mut fhyp, fsites) = field_candidates(p, &pool);
    let mut rhyp = result_candidates(p, &pool, &lens);
    // standard-library functions the program cannot reach are not verified: nothing of
    // theirs is generated. Should one run after all, it keeps every check, and so do the
    // `requires` of whatever it calls, which also get no inferred bounds.
    let needed = needed_fns(p);
    let unchecked_calls = skipped_callees(p, &needed);
    hyp.retain(|f, _| needed.contains(f) && !unchecked_calls.contains(f));
    rhyp.retain(|f, _| needed.contains(f) && !unchecked_calls.contains(f));
    let new_v = |hyp: &HashMap<String, Vec<(usize, bool, i128)>>,
                 fhyp: &HashMap<(String, usize), Vec<(bool, i128)>>,
                 rhyp: &HashMap<String, Vec<(bool, i128)>>| Verifier {
        p,
        atoms: HashMap::new(),
        axioms: vec![],
        n: 0,
        cur: String::new(),
        out: vec![],
        quiet: false,
        ensures_failed: false,
        terms: vec![],
        lemmas: vec![],
        mono: HashMap::new(),
        derived: HashSet::new(),
        tyax: vec![],
        tyax_int: vec![],
        reads: vec![],
        stores: HashMap::new(),
        str_lits: HashMap::new(),
        unfolding: false,
        unfoldable: HashMap::new(),
        last_ops: None,
        ops: HashMap::new(),
        infer_depth: 0,
        infer_budget: 0,
        extra_budget: 0,
        ixs: HashMap::new(),
        lconst: HashMap::new(),
        lens: lens.clone(),
        refining: false,
        hyp: hyp.clone(),
        refuted: HashSet::new(),
        checked: HashSet::new(),
        flen: flen.clone(),
        lkeep: lkeep.clone(),
        unpacked: unpacked.clone(),
        cur_unpacked: vec![],
        flen_done: HashSet::new(),
        skip_goals: false,
        fhyp: fhyp.clone(),
        frefuted: HashSet::new(),
        fchecked: HashSet::new(),
        rhyp: rhyp.clone(),
        rrefuted: HashSet::new(),
        rverified: HashSet::new(),
    };
    // every function but the standard library's, verified in each round while the field
    // bounds are in play (they are facts everywhere a field is read)
    let user: BTreeSet<&str> = p
        .fns
        .keys()
        .filter(|n| !n.starts_with("std.") && needed.contains(n.as_str()))
        .map(|n| n.as_str())
        .collect();
    if !hyp.is_empty() || !fhyp.is_empty() || !rhyp.is_empty() {
        let sites = call_sites(p);
        let mut callers: HashMap<&str, BTreeSet<&str>> = HashMap::new();
        for (f, ss) in &sites {
            for s in ss {
                callers.entry(f.as_str()).or_default().insert(s.3.as_str());
            }
        }
        // only the callers of a candidate's function can refute it; after the first round,
        // only the functions whose own assumptions weakened
        let mut dirty: BTreeSet<&str> = hyp
            .keys()
            .filter_map(|f| callers.get(f.as_str()))
            .flatten()
            .copied()
            .filter(|f| needed.contains(*f))
            .collect();
        if !fhyp.is_empty() || !rhyp.is_empty() {
            dirty = user.clone();
        }
        let readers = field_readers(p);
        let mut hv = new_v(&hyp, &fhyp, &rhyp);
        hv.skip_goals = true;
        let mut round = 0;
        // widening: the round in which a bound (a function's parameter, a field, a
        // result; one side) last lost a candidate. A bound that loses candidates in two
        // rounds running is climbing the ladder of constants one rung per round (a
        // counter field bumped by one): it loses the rest of that side at once, so the
        // rounds stay few (kite's VM: 28 rounds of 0.3-1 s each before)
        let mut last_h: HashMap<(String, usize, bool), usize> = HashMap::new();
        let mut last_f: HashMap<(String, usize, bool), usize> = HashMap::new();
        let mut last_r: HashMap<(String, bool), usize> = HashMap::new();
        fn widen<K: std::hash::Hash + Eq>(
            last: &mut HashMap<K, usize>,
            key: K,
            round: usize,
        ) -> bool {
            let prev = last.insert(key, round);
            round > 0 && prev == Some(round - 1)
        }
        while !dirty.is_empty() {
            hv.hyp = hyp.clone();
            hv.fhyp = fhyp.clone();
            hv.rhyp = rhyp.clone();
            hv.refuted.clear();
            for f in &dirty {
                if let Some(tf) = p.fns.get(*f) {
                    hv.function(f, tf);
                }
            }
            hv.out.clear();
            let mut next = BTreeSet::new();
            hyp.retain(|f, hs| {
                // a call site the walk did not check (code it does not visit) refutes all
                let all_seen = sites.get(f).map_or(true, |ss| {
                    ss.iter()
                        .all(|s| hv.checked.contains(&(f.clone(), s.0, s.1, s.2)))
                });
                let before = hs.len();
                if !all_seen {
                    hs.clear();
                } else {
                    let lost: BTreeSet<(usize, bool)> = hs
                        .iter()
                        .filter(|&&(pi, lo, k)| hv.refuted.contains(&(f.clone(), pi, lo, k)))
                        .map(|&(pi, lo, _)| (pi, lo))
                        .collect();
                    let wide: BTreeSet<(usize, bool)> = lost
                        .iter()
                        .filter(|&&(pi, lo)| widen(&mut last_h, (f.clone(), pi, lo), round))
                        .copied()
                        .collect();
                    hs.retain(|&(pi, lo, k)| {
                        !wide.contains(&(pi, lo)) && !hv.refuted.contains(&(f.clone(), pi, lo, k))
                    });
                }
                if hs.len() != before {
                    if let Some((k, _)) = p.fns.get_key_value(f) {
                        next.insert(k.as_str());
                    }
                }
                !hs.is_empty()
            });
            // field bounds: refutations stay (the candidates only shrink), and so do the
            // checked sites (one is checked again whenever the facts there may weaken:
            // the functions reading a field whose bounds weakened, or calling a function
            // whose result bounds did, are verified again)
            let mut fchanged: Vec<(String, usize)> = vec![];
            fhyp.retain(|key, hs| {
                let all_seen = fsites
                    .get(key)
                    .map_or(false, |ss| ss.iter().all(|s| hv.fchecked.contains(s)));
                let before = hs.len();
                if !all_seen {
                    hs.clear();
                } else {
                    let lost: BTreeSet<bool> = hs
                        .iter()
                        .filter(|&&(lo, k)| hv.frefuted.contains(&(key.0.clone(), key.1, lo, k)))
                        .map(|&(lo, _)| lo)
                        .collect();
                    let wide: BTreeSet<bool> = lost
                        .into_iter()
                        .filter(|&lo| widen(&mut last_f, (key.0.clone(), key.1, lo), round))
                        .collect();
                    hs.retain(|&(lo, k)| {
                        !wide.contains(&lo) && !hv.frefuted.contains(&(key.0.clone(), key.1, lo, k))
                    });
                }
                if hs.len() != before {
                    fchanged.push(key.clone());
                }
                !hs.is_empty()
            });
            // result bounds: a function not verified in this round (none of its returns
            // checked) keeps none
            let mut rchanged: Vec<String> = vec![];
            rhyp.retain(|f, hs| {
                let before = hs.len();
                if !hv.rverified.contains(f) {
                    hs.clear();
                } else {
                    let lost: BTreeSet<bool> = hs
                        .iter()
                        .filter(|&&(lo, k)| hv.rrefuted.contains(&(f.clone(), lo, k)))
                        .map(|&(lo, _)| lo)
                        .collect();
                    let wide: BTreeSet<bool> = lost
                        .into_iter()
                        .filter(|&lo| widen(&mut last_r, (f.clone(), lo), round))
                        .collect();
                    hs.retain(|&(lo, k)| {
                        !wide.contains(&lo) && !hv.rrefuted.contains(&(f.clone(), lo, k))
                    });
                }
                if hs.len() != before {
                    rchanged.push(f.clone());
                }
                !hs.is_empty()
            });
            for k in &fchanged {
                next.extend(readers.get(k).into_iter().flatten().copied());
            }
            for f in &rchanged {
                next.extend(callers.get(f.as_str()).into_iter().flatten().copied());
            }
            next.retain(|f| user.contains(f));
            if std::env::var("PG_HOUDINI_DEBUG").is_ok() {
                let mut ks: Vec<_> = hyp.iter().collect();
                ks.sort();
                eprintln!("round {} {:?}", round, ks);
                let mut fs: Vec<_> = fhyp.iter().collect();
                fs.sort();
                eprintln!("fields {:?}", fs);
                let mut rs: Vec<_> = rhyp.iter().collect();
                rs.sort();
                eprintln!("results {:?}", rs);
            }
            dirty = next;
            round += 1;
            if round >= 40 {
                hyp.clear();
                fhyp.clear();
                rhyp.clear();
                break;
            }
        }
    }
    let mut v = new_v(&hyp, &fhyp, &rhyp);
    let mut names: Vec<&String> = p
        .fns
        .keys()
        .filter(|n| needed.contains(n.as_str()))
        .collect();
    names.sort();
    for name in names {
        let f = &p.fns[name];
        v.function(name, f);
    }
    let v_ops = std::mem::take(&mut v.ops);
    let v_ixs = std::mem::take(&mut v.ixs);
    let v_lconst = std::mem::take(&mut v.lconst);
    // Inferred hypotheses hold for this whole program only: they may remove overflow and
    // bounds checks, but contracts are judged (proved, left to run time or reported as
    // broken) modularly, from their own clauses, as without inference.
    let out = if hyp.is_empty() && fhyp.is_empty() && rhyp.is_empty() {
        v.out
    } else {
        let (h0, f0, r0) = (HashMap::new(), HashMap::new(), HashMap::new());
        let mut pv = new_v(&h0, &f0, &r0);
        let mut names: Vec<&String> = p
            .fns
            .keys()
            .filter(|n| needed.contains(n.as_str()))
            .collect();
        names.sort();
        for name in names {
            pv.function(name, &p.fns[name]);
        }
        pv.out
    };
    let mut rep = Report {
        obligations: out,
        ..Default::default()
    };
    let mut req_ok: HashMap<String, bool> = HashMap::new();
    let mut ens_ok: HashMap<String, bool> = HashMap::new();
    let mut inv_ok: HashMap<(u32, u32, u32), bool> = HashMap::new();
    for o in &rep.obligations {
        if o.invariant.is_some() {
            let e = inv_ok
                .entry((o.span.file, o.span.line, o.span.col))
                .or_insert(true);
            *e &= o.status == Status::Proved;
            continue;
        }
        let m = if o.is_requires {
            &mut req_ok
        } else {
            &mut ens_ok
        };
        let e = m.entry(o.func.clone()).or_insert(true);
        *e &= o.status == Status::Proved;
    }
    for (f, ok) in req_ok {
        if ok && !escaping.contains(&f) && !unchecked_calls.contains(&f) {
            rep.requires_proved.insert(f);
        }
    }
    for (f, ok) in ens_ok {
        if ok {
            rep.ensures_proved.insert(f);
        }
    }
    for (k, ok) in inv_ok {
        if ok {
            rep.invariants_proved.insert(k);
        }
    }
    rep.ops_proved = v_ops.into_iter().filter(|e| e.1).map(|e| e.0).collect();
    rep.ix_proved = v_ixs.into_iter().filter(|e| e.1).map(|e| e.0).collect();
    rep.len_const = v_lconst
        .into_iter()
        .filter_map(|(k, c)| c.map(|c| (k, c)))
        .collect();
    rep
}

fn in_range_of(v: &Val) -> Option<Lin> {
    match v {
        Val::Int(l) => Some(l.clone()),
        _ => None,
    }
}

fn cmp_of(op: BinOp) -> Option<Cmp> {
    Some(match op {
        BinOp::Lt => Cmp::Lt,
        BinOp::Le => Cmp::Le,
        BinOp::Gt => Cmp::Gt,
        BinOp::Ge => Cmp::Ge,
        BinOp::Eq => Cmp::Eq,
        BinOp::Ne => Cmp::Ne,
        _ => return None,
    })
}

/// The calls of each function in the program, by position (bodies and contracts).
/// Array fields of non-generic structs with the same length `L` in every value: every
/// struct literal gives the field an array literal of `L` elements or `[x].repeat(k)`
/// with `k` a literal, and no place ending at a field of that position is assigned or
/// passed `inout` anywhere (so nothing pushes, pops or replaces it; storing to an element
/// keeps the length). Then `len(s.f) == L` holds of every value of the struct: the only
/// other ways to make one copy a value that has it. A library's users may build
/// values it cannot see: whole programs only.
fn field_lens(p: &Program) -> HashMap<(String, usize), i128> {
    if p.main.is_none() {
        return HashMap::new();
    }
    fn lit_len(e: &TExpr) -> Option<i128> {
        match &e.kind {
            TExprKind::Array(xs) => Some(xs.len() as i128),
            TExprKind::Builtin {
                op: Builtin::ArrRepeat,
                args,
            } if args.len() == 2 => {
                let TExprKind::Array(xs) = &args[0].expr.kind else {
                    return None;
                };
                let TExprKind::Int(k) = args[1].expr.kind else {
                    return None;
                };
                (k >= 0).then(|| xs.len() as i128 * k as i128)
            }
            _ => None,
        }
    }
    let mut cand: HashMap<(String, usize), Option<i128>> = HashMap::new();
    let mut changed: HashSet<(Option<String>, usize)> = HashSet::new();
    for f in p.fns.values() {
        let mut ch2: Vec<(Option<String>, usize)> = vec![];
        let mut ve = |e: &TExpr| match (&e.kind, &e.ty) {
            (TExprKind::StructLit(args), Ty::Adt(name, _)) => {
                let Some(si) = p.structs.get(name) else {
                    return;
                };
                if !si.type_params.is_empty() {
                    return;
                }
                for (j, a) in args.iter().enumerate() {
                    if !matches!(si.fields.get(j), Some((_, Ty::Array(_)))) {
                        continue;
                    }
                    let l = lit_len(a);
                    let c = cand.entry((name.clone(), j)).or_insert(l);
                    if *c != l {
                        *c = None;
                    }
                }
            }
            (TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. }, _) => {
                for pl in args.iter().filter_map(|a| a.inout.as_ref()) {
                    changed.extend(place_owner(p, f, pl));
                }
            }
            _ => {}
        };
        let mut vs = |s: &TStmt| {
            if let TStmt::Assign(pl, _) = s {
                ch2.extend(place_owner(p, f, pl));
            }
        };
        walk_block(&f.body, &mut ve, &mut vs);
        for c in f.requires.iter().chain(f.ensures.iter()) {
            walk_expr(c, &mut ve, &mut vs);
        }
        changed.extend(ch2);
    }
    cand.into_iter()
        .filter_map(|((s, j), l)| {
            let gone = changed.contains(&(Some(s.clone()), j)) || changed.contains(&(None, j));
            (!gone).then_some(((s, j), l?))
        })
        .collect()
}

/// The struct fields (by name and position) a place goes through.
fn place_fields(p: &Program, f: &TFn, pl: &TPlace, keys: &mut Vec<(String, usize)>) {
    let mut t = f.locals.get(pl.root).map(|l| l.ty.clone());
    for el in &pl.path {
        t = match (el, t) {
            (PlaceElem::Field(j), Some(Ty::Adt(n, targs))) => {
                keys.push((n.clone(), *j));
                p.structs.get(&n).and_then(|si| {
                    let sub: HashMap<String, Ty> = si
                        .type_params
                        .iter()
                        .cloned()
                        .zip(targs.iter().cloned())
                        .collect();
                    si.fields.get(*j).map(|(_, ft)| ft.subst(&sub))
                })
            }
            (PlaceElem::TupleField(j), Some(Ty::Tuple(ts))) => ts.get(*j).cloned(),
            (PlaceElem::Index(_), Some(Ty::Array(e))) => Some(*e),
            _ => None,
        };
    }
}

/// The functions reading each struct field (by name and position): field expressions,
/// and the fields a place goes through.
fn field_readers(p: &Program) -> HashMap<(String, usize), BTreeSet<&str>> {
    let mut out: HashMap<(String, usize), BTreeSet<&str>> = HashMap::new();
    for (name, f) in &p.fns {
        let mut keys: Vec<(String, usize)> = vec![];
        let mut pk: Vec<(String, usize)> = vec![];
        let mut ve = |e: &TExpr| match &e.kind {
            TExprKind::Field(b, i) => {
                if let Ty::Adt(n, _) = &b.ty {
                    keys.push((n.clone(), *i));
                }
            }
            TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => {
                for pl in args.iter().filter_map(|a| a.inout.as_ref()) {
                    place_fields(p, f, pl, &mut keys);
                }
            }
            _ => {}
        };
        let mut vs = |st: &TStmt| {
            if let TStmt::Assign(pl, _) = st {
                place_fields(p, f, pl, &mut pk);
            }
        };
        walk_block(&f.body, &mut ve, &mut vs);
        for c in f.requires.iter().chain(f.ensures.iter()) {
            walk_expr(c, &mut ve, &mut vs);
        }
        for k in keys.into_iter().chain(pk) {
            out.entry(k).or_default().insert(name.as_str());
        }
    }
    out
}

/// The struct whose field a place ends at (`None`: not known, so any struct's), and the
/// field.
fn place_owner(p: &Program, f: &TFn, pl: &TPlace) -> Option<(Option<String>, usize)> {
    let (Some(PlaceElem::Field(i)), prefix) =
        (pl.path.last(), &pl.path[..pl.path.len().saturating_sub(1)])
    else {
        return None;
    };
    let mut t = f.locals.get(pl.root).map(|l| l.ty.clone());
    for el in prefix {
        t = match (el, t) {
            (PlaceElem::Field(j), Some(Ty::Adt(n, targs))) => p.structs.get(&n).and_then(|si| {
                let sub: HashMap<String, Ty> = si
                    .type_params
                    .iter()
                    .cloned()
                    .zip(targs.iter().cloned())
                    .collect();
                si.fields.get(*j).map(|(_, ft)| ft.subst(&sub))
            }),
            (PlaceElem::TupleField(j), Some(Ty::Tuple(ts))) => ts.get(*j).cloned(),
            (PlaceElem::Index(_), Some(Ty::Array(e))) => Some(*e),
            _ => None,
        };
    }
    match t {
        Some(Ty::Adt(n, _)) => Some((Some(n), *i)),
        _ => Some((None, *i)),
    }
}

/// The constants bounds are guessed from: those of the program's own functions, their
/// negations and the neighbours of both, and 0: the 48 nearest zero.
fn bound_pool(p: &Program) -> Vec<i128> {
    let mut ks = BTreeSet::new();
    for (name, f) in &p.fns {
        if name.starts_with("std.") {
            continue;
        }
        walk_block(
            &f.body,
            &mut |e: &TExpr| {
                if let TExprKind::Int(k) = &e.kind {
                    ks.insert(*k as i128);
                }
            },
            &mut |_| {},
        );
    }
    let mut cand = BTreeSet::new();
    cand.insert(0i128);
    for k in ks {
        // and their negations: `x - 150` makes `-150` a bound
        if k.abs() <= 1 << 40 {
            cand.extend([k - 1, k, k + 1, -k - 1, -k, -k + 1]);
        }
    }
    let mut cand: Vec<i128> = cand.into_iter().collect();
    cand.sort_by_key(|k| (k.abs(), *k));
    cand.truncate(48);
    cand
}

/// Candidate bounds for the `Int` results of the functions with a direct call (inferred
/// postconditions): `>=` and `<=` each constant of the pool. Each return of the function
/// must establish them, as the function is verified with all its candidates assumed at
/// its calls. Whole programs only.
fn result_candidates(
    p: &Program,
    pool: &[i128],
    lens: &[i128],
) -> HashMap<String, Vec<(bool, i128)>> {
    let mut out = HashMap::new();
    if p.main.is_none() {
        return out;
    }
    let mut called: HashSet<String> = HashSet::new();
    for f in p.fns.values() {
        walk_block(
            &f.body,
            &mut |e: &TExpr| {
                if let TExprKind::Call { func, .. } = &e.kind {
                    called.insert(func.clone());
                }
            },
            &mut |_| {},
        );
    }
    for (name, f) in &p.fns {
        let ks = match f.ret {
            Ty::Int => pool,
            // an array result's bounds are about its length
            Ty::Array(_) => lens,
            _ => continue,
        };
        if name.starts_with("std.")
            || f.test_name.is_some()
            || p.trait_methods.contains(name)
            || !called.contains(name)
        {
            continue;
        }
        let hs: Vec<(bool, i128)> = ks.iter().flat_map(|&k| [(true, k), (false, k)]).collect();
        out.insert(name.clone(), hs);
    }
    out
}

/// Candidate bounds for the `Int` fields of non-generic structs (Houdini object
/// invariants, as in ESC/Java): `>=` and `<=` each small constant of the functions that
/// write the field (and their neighbours), and 0; with every write site of each field
/// (struct literals and assignments to a place ending at it). A field passed `inout`
/// somewhere, or written through a place whose struct is not known, gets none; nor does
/// a struct an `extern` function returns. Whole programs only.
#[allow(clippy::type_complexity)]
fn field_candidates(
    p: &Program,
    pool: &[i128],
) -> (
    HashMap<(String, usize), Vec<(bool, i128)>>,
    HashMap<(String, usize), Vec<(u32, u32, u32, usize)>>,
) {
    let mut out = HashMap::new();
    let mut sites: HashMap<(String, usize), Vec<(u32, u32, u32, usize)>> = HashMap::new();
    if p.main.is_none() {
        return (out, sites);
    }
    // the lengths of the program's array literals and `[x].repeat(k)`, for array fields
    let lens = len_pool(p);
    let eligible = |n: &str| {
        p.structs.get(n).is_some_and(|si| si.type_params.is_empty())
            && !p
                .externs
                .values()
                .any(|x| matches!(&x.ret, Ty::Adt(m, _) if m == n))
    };
    let mut writers: HashMap<(String, usize), BTreeSet<String>> = HashMap::new();
    let mut excluded: HashSet<(String, usize)> = HashSet::new();
    let mut excluded_idx: HashSet<usize> = HashSet::new();
    for (name, f) in &p.fns {
        let mut found: Vec<((String, usize), (u32, u32, u32, usize))> = vec![];
        let mut inout: Vec<(Option<String>, usize)> = vec![];
        let mut assigned: Vec<(Option<String>, usize, (u32, u32, u32))> = vec![];
        let mut ve = |e: &TExpr| match (&e.kind, &e.ty) {
            (TExprKind::StructLit(xs), Ty::Adt(n, _)) => {
                for (j, x) in xs.iter().enumerate() {
                    if matches!(x.ty, Ty::Int | Ty::Array(_)) {
                        found.push(((n.clone(), j), (e.span.file, e.span.line, e.span.col, j)));
                    }
                }
            }
            (TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. }, _) => {
                for pl in args.iter().filter_map(|a| a.inout.as_ref()) {
                    inout.extend(place_owner(p, f, pl));
                }
            }
            _ => {}
        };
        let mut vs = |st: &TStmt| {
            if let TStmt::Assign(pl, _) = st {
                if let Some((o, j)) = place_owner(p, f, pl) {
                    assigned.push((o, j, (pl.span.file, pl.span.line, pl.span.col)));
                }
            }
        };
        walk_block(&f.body, &mut ve, &mut vs);
        for c in f.requires.iter().chain(f.ensures.iter()) {
            walk_expr(c, &mut ve, &mut vs);
        }
        for (o, j) in inout {
            match o {
                Some(o) => excluded.insert((o, j)),
                None => excluded_idx.insert(j),
            };
        }
        for (o, j, (fl, l, c)) in assigned {
            match o {
                Some(o) => found.push(((o, j), (fl, l, c, j))),
                None => {
                    excluded_idx.insert(j);
                }
            }
        }
        for (k, site) in found {
            writers.entry(k.clone()).or_default().insert(name.clone());
            sites.entry(k).or_default().push(site);
        }
    }
    for (key, ws) in &writers {
        let (sn, j) = key;
        let ft = p
            .structs
            .get(sn)
            .and_then(|si| si.fields.get(*j))
            .map(|f| &f.1);
        let pool = match ft {
            Some(Ty::Int) => pool,
            Some(Ty::Array(_)) => &lens[..],
            _ => continue,
        };
        if !eligible(sn) || excluded.contains(key) || excluded_idx.contains(j) {
            continue;
        }
        let _ = ws;
        let hs: Vec<(bool, i128)> = pool.iter().flat_map(|&k| [(true, k), (false, k)]).collect();
        out.insert(key.clone(), hs);
    }
    sites.retain(|k, _| out.contains_key(k));
    (out, sites)
}

/// The functions each function names: calls, function values and closures, in its body
/// and its contracts. A call of a trait method names every function of that method's
/// name, whichever type implements it.
fn named_fns(p: &Program, f: &TFn) -> Vec<String> {
    let out: std::cell::RefCell<Vec<String>> = Default::default();
    let mut ve = |e: &TExpr| match &e.kind {
        TExprKind::Call { func, .. }
        | TExprKind::FnRef { func, .. }
        | TExprKind::Lambda { func, .. } => out.borrow_mut().push(func.clone()),
        _ => {}
    };
    walk_block(&f.body, &mut ve, &mut |_| {});
    for c in f.requires.iter().chain(f.ensures.iter()) {
        walk_expr(c, &mut ve, &mut |_| {});
    }
    let mut v = out.into_inner();
    let traits: Vec<String> = v
        .iter()
        .filter(|n| p.trait_methods.contains(*n))
        .map(|n| n.rsplit('.').next().unwrap_or("").to_string())
        .collect();
    if !traits.is_empty() {
        for n in p.fns.keys() {
            if traits
                .iter()
                .any(|m| n.rsplit('.').next() == Some(m.as_str()))
            {
                v.push(n.clone());
            }
        }
    }
    v
}

/// Whether `n` is a function of the prelude (`std.`) or of a standard-library module
/// (`std_json.`).
fn is_std_fn(n: &str) -> bool {
    let m = n.split('.').next().unwrap_or("");
    m == "std"
        || m.strip_prefix("std_")
            .is_some_and(|s| crate::STD_MODULES.iter().any(|(name, _)| *name == s))
}

/// The functions to verify: every function outside the standard library, every trait
/// method body (the generated code calls those implicitly: `==`, `{x}`, hashing, sorting),
/// and the standard-library functions these reach.
fn needed_fns(p: &Program) -> HashSet<String> {
    let trait_names: HashSet<&str> = p
        .trait_sigs
        .values()
        .flatten()
        .map(|(m, _, _)| m.as_str())
        .collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut work: Vec<String> = vec![];
    for n in p.fns.keys() {
        let last = n.rsplit('.').next().unwrap_or("");
        if !is_std_fn(n) || trait_names.contains(last) {
            seen.insert(n.clone());
            work.push(n.clone());
        }
    }
    while let Some(n) = work.pop() {
        let Some(f) = p.fns.get(&n) else { continue };
        for g in named_fns(p, f) {
            if p.fns.contains_key(&g) && seen.insert(g.clone()) {
                work.push(g);
            }
        }
    }
    seen
}

/// The functions that some function left unverified calls: their `requires` cannot be
/// dropped, since those call sites were never checked.
fn skipped_callees(p: &Program, needed: &HashSet<String>) -> HashSet<String> {
    let mut out = HashSet::new();
    for (n, f) in &p.fns {
        if !needed.contains(n) {
            out.extend(named_fns(p, f));
        }
    }
    out
}

fn call_sites(p: &Program) -> HashMap<String, Vec<(u32, u32, u32, String)>> {
    let mut out: HashMap<String, Vec<(u32, u32, u32, String)>> = HashMap::new();
    for (name, f) in &p.fns {
        let mut ve = |e: &TExpr| {
            if let TExprKind::Call { func, .. } = &e.kind {
                out.entry(func.clone()).or_default().push((
                    e.span.file,
                    e.span.line,
                    e.span.col,
                    name.clone(),
                ));
            }
        };
        walk_block(&f.body, &mut ve, &mut |_| {});
        for c in f.requires.iter().chain(f.ensures.iter()) {
            walk_expr(c, &mut ve, &mut |_| {});
        }
    }
    out
}

/// The `inout` struct parameters of each function that it writes a field of directly
/// (`b.x = v`) and no closure of it captures. Their inferred field bounds hold where the
/// value is published (each return, each use of it whole, each loop boundary) rather
/// than after every write, so a field may leave its range between two writes
/// (`b.x += b.xv` before a clamp), as with an unpacked object in Boogie or Spec#.
fn unpacked_params(p: &Program) -> HashMap<String, Vec<LocalId>> {
    let mut out = HashMap::new();
    for (name, f) in &p.fns {
        let mut written: BTreeSet<LocalId> = BTreeSet::new();
        let mut captured: HashSet<LocalId> = HashSet::new();
        walk_block(
            &f.body,
            &mut |e: &TExpr| {
                if let TExprKind::Lambda { captures, .. } = &e.kind {
                    captured.extend(captures.iter().copied());
                }
            },
            &mut |s: &TStmt| {
                if let TStmt::Assign(pl, _) = s {
                    if matches!(pl.path.as_slice(), [PlaceElem::Field(_)]) {
                        written.insert(pl.root);
                    }
                }
            },
        );
        let ids: Vec<LocalId> = written
            .into_iter()
            .filter(|id| {
                !captured.contains(id)
                    && f.params.contains(id)
                    && f.locals.get(*id).is_some_and(|l| {
                        l.inout
                            && matches!(&l.ty, Ty::Adt(n, a) if a.is_empty() && p.structs.contains_key(n))
                    })
            })
            .collect();
        if !ids.is_empty() {
            out.insert(name.clone(), ids);
        }
    }
    out
}

/// The `inout` array parameters (function, position) whose length the function never
/// changes: it writes only their elements (`v[i] = x`, `v[i].f = x`, `&v[i]`), and passes
/// them whole only to parameters of the same kind (the greatest such set: recursion keeps
/// the length if every call does).
fn len_keeping(p: &Program) -> HashSet<(String, usize)> {
    let mut keep: HashSet<(String, usize)> = HashSet::new();
    for (name, f) in &p.fns {
        for (i, pid) in f.params.iter().enumerate() {
            let arr = f
                .locals
                .get(*pid)
                .is_some_and(|l| l.inout && matches!(l.ty, Ty::Array(_)));
            if arr {
                keep.insert((name.clone(), i));
            }
        }
    }
    let elem = |pl: &TPlace| matches!(pl.path.first(), Some(PlaceElem::Index(_)));
    loop {
        let mut gone = vec![];
        for (name, i) in &keep {
            let f = &p.fns[name];
            let pid = f.params[*i];
            let ok = std::cell::Cell::new(true);
            walk_block(
                &f.body,
                &mut |e: &TExpr| match &e.kind {
                    TExprKind::Call { func, args, .. } => {
                        for (ai, a) in args.iter().enumerate() {
                            if let Some(pl) = &a.inout {
                                if pl.root == pid
                                    && !elem(pl)
                                    && !(pl.path.is_empty() && keep.contains(&(func.clone(), ai)))
                                {
                                    ok.set(false);
                                }
                            }
                        }
                    }
                    TExprKind::Builtin { args, .. } => {
                        for a in args {
                            if let Some(pl) = &a.inout {
                                if pl.root == pid && !elem(pl) {
                                    ok.set(false);
                                }
                            }
                        }
                    }
                    _ => {}
                },
                &mut |s: &TStmt| {
                    if let TStmt::Assign(pl, _) = s {
                        if pl.root == pid && !elem(pl) {
                            ok.set(false);
                        }
                    }
                },
            );
            if !ok.get() {
                gone.push((name.clone(), *i));
            }
        }
        if gone.is_empty() {
            return keep;
        }
        for g in gone {
            keep.remove(&g);
        }
    }
}

/// The lengths of the program's array literals and `[x].repeat(k)` (and 0), at most 32:
/// the candidate bounds on array lengths.
fn len_pool(p: &Program) -> Vec<i128> {
    let mut lens = BTreeSet::new();
    lens.insert(0i128);
    for (name, f) in &p.fns {
        if name.starts_with("std.") {
            continue;
        }
        walk_block(
            &f.body,
            &mut |e: &TExpr| match &e.kind {
                TExprKind::Array(xs) => {
                    lens.insert(xs.len() as i128);
                }
                TExprKind::Builtin {
                    op: Builtin::ArrRepeat,
                    args,
                } if args.len() == 2 => {
                    if let (TExprKind::Array(xs), TExprKind::Int(k)) =
                        (&args[0].expr.kind, &args[1].expr.kind)
                    {
                        if *k >= 0 && *k <= 1 << 40 {
                            lens.insert(xs.len() as i128 * *k as i128);
                        }
                    }
                }
                _ => {}
            },
            &mut |_| {},
        );
    }
    let mut lens: Vec<i128> = lens.into_iter().collect();
    lens.truncate(32);
    lens
}

/// Candidate bounds for Houdini: for each `Int` parameter of a function called only
/// directly, `>=` and `<=` each small constant of the function and its callers (and their
/// neighbours), and 0.
/// Parameter candidates at or above this index bound the sum of two parameters.
const PAIR: usize = 1 << 20;

fn houdini_candidates(
    p: &Program,
    escaping: &HashSet<String>,
    lens: &[i128],
    pool: &[i128],
) -> HashMap<String, Vec<(usize, bool, i128)>> {
    fn lits(b: &TBlock, out: &mut BTreeSet<i128>) {
        walk_block(
            b,
            &mut |e: &TExpr| {
                if let TExprKind::Int(k) = &e.kind {
                    out.insert(*k as i128);
                }
            },
            &mut |_| {},
        );
    }
    let mut callers: HashMap<String, BTreeSet<String>> = HashMap::new();
    for (name, f) in &p.fns {
        walk_block(
            &f.body,
            &mut |e: &TExpr| {
                if let TExprKind::Call { func, .. } = &e.kind {
                    callers
                        .entry(func.clone())
                        .or_default()
                        .insert(name.clone());
                }
            },
            &mut |_| {},
        );
    }
    let mut out = HashMap::new();
    // a library's functions may have callers outside it
    if p.main.is_none() {
        return out;
    }
    for (name, f) in &p.fns {
        if escaping.contains(name)
            || f.is_lambda
            || !f.captures.is_empty()
            || f.test_name.is_some()
            || p.trait_methods.contains(name)
            || name.starts_with("std.")
            || !callers.contains_key(name)
        {
            continue;
        }
        let ints: Vec<usize> = f
            .params
            .iter()
            .enumerate()
            .filter(|(_, pid)| f.locals.get(**pid).map_or(false, |l| l.ty == Ty::Int))
            .map(|(i, _)| i)
            .collect();
        let arrs: Vec<usize> = f
            .params
            .iter()
            .enumerate()
            .filter(|(_, pid)| {
                f.locals
                    .get(**pid)
                    .map_or(false, |l| matches!(l.ty, Ty::Array(_)))
            })
            .map(|(i, _)| i)
            .collect();
        if ints.is_empty() && arrs.is_empty() {
            continue;
        }
        let mut ks = BTreeSet::new();
        lits(&f.body, &mut ks);
        for c in &callers[name] {
            if let Some(cf) = p.fns.get(c) {
                lits(&cf.body, &mut ks);
            }
        }
        let mut cand = BTreeSet::new();
        cand.insert(0i128);
        for k in ks {
            if k.abs() <= 1 << 40 {
                cand.insert(k - 1);
                cand.insert(k);
                cand.insert(k + 1);
            }
        }
        // the constants nearest zero first, at most 16, and those of the whole program
        let mut cand: Vec<i128> = cand.into_iter().collect();
        cand.sort_by_key(|k| k.abs());
        cand.truncate(16);
        cand.extend(pool.iter().copied());
        cand.sort_unstable();
        cand.dedup();
        let mut hs = vec![];
        for &i in &ints {
            for &k in &cand {
                hs.push((i, true, k));
                hs.push((i, false, k));
            }
        }
        // sums of two integer parameters, bounded by the small constants
        if ints.len() <= 4 {
            let small: Vec<i128> = cand.iter().copied().filter(|k| k.abs() <= 64).collect();
            for (a, &i) in ints.iter().enumerate() {
                for &j in &ints[a + 1..] {
                    for &k in &small {
                        hs.push((PAIR + i * 1024 + j, true, k));
                        hs.push((PAIR + i * 1024 + j, false, k));
                    }
                }
            }
        }
        // an array parameter's bounds are about its length
        for i in arrs {
            for &k in lens {
                hs.push((i, true, k));
                hs.push((i, false, k));
            }
        }
        out.insert(name.clone(), hs);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A formula of random shape (a fixed generator: the test is deterministic).
    fn random_f(seed: &mut u64, depth: u32) -> F {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let r = (*seed >> 33) % 7;
        if depth == 0 || r < 2 {
            return match r % 4 {
                0 => F::True,
                1 => F::False,
                2 => F::Eq(Lin::konst(0)),
                _ => F::Ge(Lin::konst(1)),
            };
        }
        let n = 1 + (*seed >> 40) as usize % 5;
        let fs = (0..n).map(|_| random_f(seed, depth - 1)).collect();
        if r % 2 == 0 { F::And(fs) } else { F::Or(fs) }
    }

    /// `dnf_size` rejects exactly the formulas `dnf_build` gives up on, and otherwise
    /// counts its cases.
    #[test]
    fn dnf_size_matches_dnf() {
        let mut seed = 7u64;
        let (mut big, mut small) = (0, 0);
        for _ in 0..20000 {
            let f = random_f(&mut seed, 5);
            let built = dnf_build(&f).map(|d| d.len());
            assert_eq!(dnf_size(&f), built, "{:?}", f);
            if built.is_none() {
                big += 1
            } else {
                small += 1
            }
        }
        // both outcomes are exercised
        assert!(big > 100 && small > 100, "{} {}", big, small);
    }
}
