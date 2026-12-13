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
use crate::tir::*;
use std::collections::{BTreeMap, HashMap, HashSet};

// ====================================================================== linear arithmetic

/// `sum(c_i * x_i) + k`
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Lin {
    c: BTreeMap<usize, i128>,
    k: i128,
}

const BIG: i128 = 1 << 60;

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

#[derive(Clone)]
enum Atom {
    Ge(Lin),
    Eq(Lin),
}

const MAX_DNF: usize = 256;

/// Disjunctive normal form; `None` if it would be too large.
fn dnf(f: &F) -> Option<Vec<Vec<Atom>>> {
    Some(match f {
        F::True => vec![vec![]],
        F::False => vec![],
        F::Ge(l) => vec![vec![Atom::Ge(l.clone())]],
        F::Eq(l) => vec![vec![Atom::Eq(l.clone())]],
        F::Or(fs) => {
            let mut out = Vec::new();
            for f in fs {
                out.extend(dnf(f)?);
                if out.len() > MAX_DNF {
                    return None;
                }
            }
            out
        }
        F::And(fs) => {
            let mut acc: Vec<Vec<Atom>> = vec![vec![]];
            for f in fs {
                let d = dnf(f)?;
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

/// Is `facts` (a conjunction) unsatisfiable? `None` if unknown.
fn unsat_all(facts: &[F]) -> Option<bool> {
    let d = dnf(&F::And(facts.to_vec()))?;
    for conj in d {
        if !unsat(&conj)? {
            return Some(false);
        }
    }
    Some(true)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Proved,
    Violated,
    Unknown,
}

fn prove(facts: &[F], goal: &F) -> Status {
    // drop facts whose normal form is too large: weaker assumptions are still sound
    let facts: Vec<F> = facts.iter().filter(|f| dnf(f).is_some()).cloned().collect();
    let Some(ng) = goal.not() else {
        return Status::Unknown;
    };
    let mut a = facts.clone();
    a.push(ng);
    if unsat_all(&a) == Some(true) {
        return Status::Proved;
    }
    let mut b = facts.clone();
    b.push(goal.clone());
    if unsat_all(&b) == Some(true) && unsat_all(&facts) == Some(false) {
        return Status::Violated;
    }
    Status::Unknown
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

#[derive(Clone)]
struct State {
    env: HashMap<LocalId, Val>,
    facts: Vec<F>,
    dead: bool,
}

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
    pub status: Status,
}

#[derive(Default, Debug)]
pub struct Report {
    pub obligations: Vec<Obligation>,
    /// functions whose preconditions are proved at every call site
    pub requires_proved: HashSet<String>,
    /// functions whose postconditions are proved at every return
    pub ensures_proved: HashSet<String>,
}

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

    fn val_key(&self, v: &Val) -> Option<String> {
        match v {
            Val::Int(l) | Val::Obj(l) => Some(l.key()),
            _ => None,
        }
    }

    fn fresh_val(&mut self, t: &Ty) -> Val {
        let l = self.fresh();
        if *t == Ty::Int {
            Val::Int(l)
        } else {
            Val::Obj(l)
        }
    }

    fn opaque(&mut self, key: Option<String>, t: &Ty) -> Val {
        let l = match key {
            Some(k) => self.atom(k).0,
            None => self.fresh(),
        };
        if *t == Ty::Int {
            Val::Int(l)
        } else if *t == Ty::Bool {
            Val::Unknown
        } else {
            Val::Obj(l)
        }
    }

    fn formula(&self, v: &Val) -> Option<F> {
        match v {
            Val::Bool(f) => Some(f.clone()),
            _ => None,
        }
    }

    fn eval(&mut self, e: &TExpr, st: &mut State) -> Val {
        if st.dead {
            return Val::Unknown;
        }
        match &e.kind {
            TExprKind::Int(i) => Val::Int(Lin::konst(*i as i128)),
            TExprKind::Bool(b) => Val::Bool(if *b { F::True } else { F::False }),
            TExprKind::Local(id) => match st.env.get(id) {
                Some(v) => v.clone(),
                None => {
                    let v = self.fresh_val(&e.ty);
                    st.env.insert(*id, v.clone());
                    v
                }
            },
            TExprKind::Binary(op, l, r) => self.binary(*op, l, r, &e.ty, st),
            TExprKind::Unary(UnOp::Neg, x) => match self.eval(x, st) {
                Val::Int(l) => l.scale(-1).map(Val::Int).unwrap_or(Val::Unknown),
                _ => Val::Unknown,
            },
            TExprKind::Unary(UnOp::Not, x) => match self.eval(x, st) {
                Val::Bool(f) => f.not().map(Val::Bool).unwrap_or(Val::Unknown),
                _ => Val::Unknown,
            },
            TExprKind::Call { func, targs, args } => {
                self.call(func, targs, args, &e.ty, e.span, st)
            }
            TExprKind::Builtin { op, args } => self.builtin(*op, args, &e.ty, st),
            TExprKind::Field(b, i) => {
                let bv = self.eval(b, st);
                let k = self.val_key(&bv).map(|k| format!("({}).f{}", k, i));
                self.opaque(k, &e.ty)
            }
            TExprKind::TupleField(b, i) => {
                let bv = self.eval(b, st);
                let k = self.val_key(&bv).map(|k| format!("({}).t{}", k, i));
                self.opaque(k, &e.ty)
            }
            TExprKind::Index(a, i) => {
                let av = self.eval(a, st);
                let iv = self.eval(i, st);
                let k = match (self.val_key(&av), self.val_key(&iv)) {
                    (Some(a), Some(i)) => Some(format!("({})[{}]", a, i)),
                    _ => None,
                };
                self.opaque(k, &e.ty)
            }
            TExprKind::Assert(c, _) => {
                let v = self.eval(c, st);
                if let Some(f) = self.formula(&v) {
                    st.facts.push(f);
                }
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
                let tv = self.block(t, &mut st_t);
                let mut st_e = st.clone();
                if let Some(f) = cf.as_ref().and_then(|f| f.not()) {
                    st_e.facts.push(f);
                }
                let ev = match el {
                    Some(b) => self.block(b, &mut st_e),
                    None => Val::Unknown,
                };
                self.join(st, st_t, st_e, tv, ev, cf, &e.ty)
            }
            TExprKind::Match(s, arms) => {
                let sv = self.eval(s, st);
                let mut outs = Vec::new();
                for a in arms {
                    let mut sa = st.clone();
                    self.bind_pattern(&a.pat, &sv, &s.ty, &mut sa);
                    if let Some(g) = &a.guard {
                        let gv = self.eval(g, &mut sa);
                        if let Some(f) = self.formula(&gv) {
                            sa.facts.push(f);
                        }
                    }
                    let v = self.eval(&a.body, &mut sa);
                    outs.push((sa, v));
                }
                // after the match: what all live arms agree on is lost, keep the old facts
                let assigned = arms.iter().fold(HashSet::new(), |mut acc, a| {
                    assigned_expr(&a.body, &mut acc);
                    acc
                });
                self.havoc(st, &assigned);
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
                    _ => self.fresh_val(&e.ty),
                }
            }
            TExprKind::Try(x) => {
                self.eval(x, st);
                // may return early; the obligations at that return are not modelled
                self.ensures_failed = true;
                self.fresh_val(&e.ty)
            }
            TExprKind::StructLit(xs)
            | TExprKind::Tuple(xs)
            | TExprKind::Array(xs)
            | TExprKind::Variant { args: xs, .. } => {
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
            _ => self.fresh_val(&e.ty),
        }
    }

    /// Merge the states after an `if`.
    #[allow(clippy::too_many_arguments)]
    fn join(
        &mut self,
        st: &mut State,
        t: State,
        el: State,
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
        // the facts each branch learned hold under its condition; merged integers are
        // new unknowns equal to the branch's value on each side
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
                (Some(Val::Bool(a)), Some(Val::Bool(b))) => {
                    st.env.insert(
                        id,
                        Val::Bool(F::Or(vec![
                            F::And(vec![a.clone()].into_iter().chain(side_t.clone()).collect()),
                            F::And(vec![b.clone()].into_iter().chain(side_e.clone()).collect()),
                        ])),
                    );
                }
                _ => {
                    let mut one = HashSet::new();
                    one.insert(id);
                    self.havoc(st, &one);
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
                    _ => Val::Unknown,
                };
                st.env.insert(*id, nv);
            }
        }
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
            })
        })();
        match r {
            Some(v) => v,
            None => {
                // non-linear: an opaque term keyed by its operands
                let k = format!("({}){:?}({})", x.key(), op, y.key());
                let v = self.opaque(Some(k), ty);
                if op == BinOp::Rem {
                    // 0 <= x % k < k for a positive constant k and x >= 0 is common; keep it simple:
                    if let (Val::Int(rv), Some(kk)) = (&v, y.as_const()) {
                        if kk > 0 {
                            if let Some(up) = Lin::konst(kk - 1).sub(rv) {
                                self.axioms.push(F::Or(vec![
                                    F::Ge(
                                        x.scale(-1)
                                            .unwrap_or(Lin::konst(0))
                                            .add(&Lin::konst(-1))
                                            .unwrap_or(Lin::konst(0)),
                                    ),
                                    F::And(vec![F::Ge(rv.clone()), F::Ge(up)]),
                                ]));
                            }
                        }
                    }
                }
                v
            }
        }
    }

    fn builtin(&mut self, op: Builtin, args: &[TArg], ty: &Ty, st: &mut State) -> Val {
        let vals: Vec<Val> = args.iter().map(|a| self.eval(&a.expr, st)).collect();
        // inout arguments (`xs.push(1)`) change their variable
        for a in args {
            if let Some(pl) = &a.inout {
                let mut s = HashSet::new();
                s.insert(pl.root);
                self.havoc(st, &s);
            }
        }
        match op {
            Builtin::Panic | Builtin::Todo => {
                st.dead = true;
                Val::Unknown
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
                    self.axioms.push(F::Ge(l.clone()));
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
                self.opaque(k, ty)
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
        let has_inout = args.iter().any(|a| a.inout.is_some());
        let callee = self.p.fns.get(func);
        // the precondition at this call site
        if let Some(f) = callee {
            if !f.requires.is_empty() && !self.quiet {
                let mut cst = State {
                    env: HashMap::new(),
                    facts: vec![],
                    dead: false,
                };
                for (pid, v) in f.params.iter().zip(vals.iter()) {
                    cst.env.insert(*pid, v.clone());
                }
                for r in &f.requires {
                    let (cond, text) = match &r.kind {
                        TExprKind::Assert(c, t) => (c, t.clone()),
                        _ => continue,
                    };
                    let saved = std::mem::replace(&mut self.quiet, true);
                    let gv = self.eval(cond, &mut cst);
                    self.quiet = saved;
                    let status = match self.formula(&gv) {
                        Some(goal) => {
                            let mut facts = st.facts.clone();
                            facts.extend(cst.facts.iter().cloned());
                            facts.extend(self.axioms.iter().cloned());
                            prove(&facts, &goal)
                        }
                        None => Status::Unknown,
                    };
                    self.out.push(Obligation {
                        span,
                        text,
                        func: func.to_string(),
                        site: self.cur.clone(),
                        is_requires: true,
                        status,
                    });
                }
            }
        }
        for a in args {
            if let Some(pl) = &a.inout {
                let mut s = HashSet::new();
                s.insert(pl.root);
                self.havoc(st, &s);
            }
        }
        if *ty == Ty::Never {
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
        // the callee's postcondition holds for the result
        if let Some(f) = callee {
            if !f.ensures.is_empty() && !has_inout {
                let mut cst = State {
                    env: HashMap::new(),
                    facts: vec![],
                    dead: false,
                };
                for (pid, v) in f.params.iter().zip(vals.iter()) {
                    cst.env.insert(*pid, v.clone());
                }
                if let Some(rid) = f.result_local {
                    cst.env.insert(rid, res.clone());
                }
                let saved = std::mem::replace(&mut self.quiet, true);
                for e in &f.ensures {
                    if let TExprKind::Assert(c, _) = &e.kind {
                        let v = self.eval(c, &mut cst);
                        if let Some(fm) = self.formula(&v) {
                            st.facts.push(fm);
                        }
                    }
                }
                self.quiet = saved;
                st.facts.extend(cst.facts);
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
                if pl.path.is_empty() {
                    let v = match v {
                        Val::Unknown => self.fresh_val(&pl.ty),
                        v => v,
                    };
                    st.env.insert(pl.root, v);
                } else {
                    let mut s = HashSet::new();
                    s.insert(pl.root);
                    self.havoc(st, &s);
                }
            }
            TStmt::Expr(e) => {
                self.eval(e, st);
            }
            TStmt::While(c, body) => {
                let mut assigned = HashSet::new();
                assigned_block(body, &mut assigned);
                assigned_expr(c, &mut assigned);
                self.havoc(st, &assigned);
                let cv = self.eval(c, st);
                let cf = self.formula(&cv);
                let mut sb = st.clone();
                if let Some(f) = &cf {
                    sb.facts.push(f.clone());
                }
                self.block(body, &mut sb);
                self.havoc(st, &assigned);
                if !has_break(body) {
                    if let Some(f) = cf.and_then(|f| f.not()) {
                        st.facts.push(f);
                    }
                }
            }
            TStmt::ForRange {
                var,
                lo,
                hi,
                inclusive,
                body,
            } => {
                let lv = self.eval(lo, st);
                let hv = self.eval(hi, st);
                let mut assigned = HashSet::new();
                assigned_block(body, &mut assigned);
                self.havoc(st, &assigned);
                let mut sb = st.clone();
                let i = self.fresh();
                if let (Val::Int(l), Val::Int(h)) = (&lv, &hv) {
                    if let (Some(a), Some(b)) = (i.sub(l), h.sub(&i)) {
                        sb.facts.push(F::Ge(a));
                        sb.facts.push(F::Ge(if *inclusive {
                            b
                        } else {
                            b.add(&Lin::konst(-1)).unwrap_or(Lin::konst(0))
                        }));
                    }
                }
                sb.env.insert(*var, Val::Int(i));
                self.block(body, &mut sb);
                self.havoc(st, &assigned);
            }
            TStmt::ForArray { var, arr, body } => {
                self.eval(arr, st);
                let mut assigned = HashSet::new();
                assigned_block(body, &mut assigned);
                self.havoc(st, &assigned);
                let mut sb = st.clone();
                let t = match &arr.ty {
                    Ty::Array(e) => (**e).clone(),
                    _ => Ty::Unit,
                };
                let v = self.fresh_val(&t);
                sb.env.insert(*var, v);
                self.block(body, &mut sb);
                self.havoc(st, &assigned);
            }
            TStmt::Return(e, span) => {
                let v = match e {
                    Some(e) => self.eval(e, st),
                    None => Val::Unknown,
                };
                self.check_ensures(v, *span, st);
                st.dead = true;
            }
            TStmt::Break | TStmt::Continue => st.dead = true,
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
                self.block_tail(t, &mut st_t, e.span);
                let mut st_e = st.clone();
                if let Some(f) = cf.as_ref().and_then(|f| f.not()) {
                    st_e.facts.push(f);
                }
                self.block_tail(el, &mut st_e, e.span);
            }
            TExprKind::Block(b) => self.block_tail(b, st, e.span),
            TExprKind::Match(s, arms) => {
                let sv = self.eval(s, st);
                for a in arms {
                    let mut sa = st.clone();
                    self.bind_pattern(&a.pat, &sv, &s.ty, &mut sa);
                    if let Some(g) = &a.guard {
                        let gv = self.eval(g, &mut sa);
                        if let Some(f) = self.formula(&gv) {
                            sa.facts.push(f);
                        }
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
        if st.dead {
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
            let saved = std::mem::replace(&mut self.quiet, true);
            let gv = self.eval(cond, &mut cst);
            self.quiet = saved;
            let status = match self.formula(&gv) {
                Some(goal) => {
                    let mut facts = cst.facts.clone();
                    facts.extend(self.axioms.iter().cloned());
                    prove(&facts, &goal)
                }
                None => Status::Unknown,
            };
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
                status,
            });
        }
    }

    fn function(&mut self, name: &str, f: &TFn) {
        self.cur = name.to_string();
        self.atoms.clear();
        self.axioms.clear();
        self.ensures_failed = false;
        let mut st = State {
            env: HashMap::new(),
            facts: vec![],
            dead: false,
        };
        for (id, l) in f.locals.iter().enumerate() {
            if l.is_param || l.is_capture {
                let v = self.fresh_val(&l.ty);
                st.env.insert(id, v);
            }
        }
        // assume the preconditions
        for r in &f.requires {
            if let TExprKind::Assert(c, _) = &r.kind {
                let saved = std::mem::replace(&mut self.quiet, true);
                let v = self.eval(c, &mut st);
                self.quiet = saved;
                if let Some(fm) = self.formula(&v) {
                    st.facts.push(fm);
                }
            }
        }
        let has_inout = f.params.iter().any(|&p| f.locals[p].inout);
        let start = self.out.len();
        self.block_tail(&f.body, &mut st, f.span);
        if self.ensures_failed || has_inout {
            for o in &mut self.out[start..] {
                if !o.is_requires {
                    o.status = Status::Unknown;
                }
            }
        }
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
            if f.locals.get(id).is_some_and(|l| l.ty == Ty::Int) {
                let l = v.fresh();
                st.env.insert(id, Val::Int(l));
            }
        }
    }
}

fn has_break(b: &TBlock) -> bool {
    fn s(st: &TStmt) -> bool {
        match st {
            TStmt::Break => true,
            TStmt::Expr(e) | TStmt::Let(_, e) | TStmt::Assign(_, e) => ex(e),
            _ => false, // breaks in nested loops belong to them
        }
    }
    fn ex(e: &TExpr) -> bool {
        match &e.kind {
            TExprKind::If(_, t, el) => has_break(t) || el.as_ref().is_some_and(has_break),
            TExprKind::Block(b) => has_break(b),
            TExprKind::Match(_, arms) => arms.iter().any(|a| ex(&a.body)),
            _ => false,
        }
    }
    b.stmts.iter().any(s) || b.tail.as_ref().is_some_and(|t| ex(t))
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
        TExprKind::Unary(_, a)
        | TExprKind::Field(a, _)
        | TExprKind::TupleField(a, _)
        | TExprKind::Try(a)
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
            TExprKind::Unary(_, a)
            | TExprKind::Field(a, _)
            | TExprKind::TupleField(a, _)
            | TExprKind::Try(a)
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
    let mut v = Verifier {
        p,
        atoms: HashMap::new(),
        axioms: vec![],
        n: 0,
        cur: String::new(),
        out: vec![],
        quiet: false,
        ensures_failed: false,
    };
    let mut names: Vec<&String> = p.fns.keys().collect();
    names.sort();
    for name in names {
        let f = &p.fns[name];
        v.function(name, f);
    }
    let mut rep = Report {
        obligations: v.out,
        ..Default::default()
    };
    let escaping = escaping_fns(p);
    let mut req_ok: HashMap<String, bool> = HashMap::new();
    let mut ens_ok: HashMap<String, bool> = HashMap::new();
    for o in &rep.obligations {
        let m = if o.is_requires {
            &mut req_ok
        } else {
            &mut ens_ok
        };
        let e = m.entry(o.func.clone()).or_insert(true);
        *e &= o.status == Status::Proved;
    }
    for (f, ok) in req_ok {
        if ok && !escaping.contains(&f) {
            rep.requires_proved.insert(f);
        }
    }
    for (f, ok) in ens_ok {
        if ok {
            rep.ensures_proved.insert(f);
        }
    }
    rep
}
