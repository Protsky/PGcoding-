//! Uniqueness through `inout` parameters.
//!
//! Every element write `b.rows[i] = v` checks that the array is not shared (copy-on-write)
//! and, since the check may call the copying code, makes the C compiler reload whatever it
//! held in registers. `uniq.rs` moves the check before a loop; this module moves it out of
//! functions, across calls.
//!
//! An `inout` parameter *preserves uniqueness* when the function only ever uses it in ways
//! that cannot leave one of its arrays shared: element reads and writes (`b.rows[i]`,
//! `b.tasks[i].state = s`), `len`, `push`, `pop` and `sort`, reads and writes of fields that
//! hold no arrays, passing it `inout` to a function that preserves uniqueness of that
//! parameter, and passing it by value to a function that borrows it, has no `inout`
//! parameter and returns no value that can hold an array (`free(b, r, c) -> Bool`). Only
//! reading such a value as a whole (`let q = b.rows`), assigning a field that holds arrays
//! (`b.rows = xs`), a closure capture or an unknown call can create a second reference, and
//! the property is the greatest fixed point over the call graph (a recursive call keeps it).
//!
//! The arrays meant are those reachable from the parameter through struct fields alone
//! (`b`, `b.rows`, `s.board.cells`); arrays inside array elements or enum payloads have
//! their own counts and keep their checks.
//!
//! If such arrays are unique when the function starts, they stay unique throughout. So:
//!
//! - a function that preserves uniqueness of a parameter and is only called directly (no
//!   function value, trait method or contract wrapper) *assumes* it: every call site makes
//!   the arrays unique before the call, unless they already are because the caller's own
//!   parameter preserves uniqueness (recursion, helper chains: no check at all);
//! - any other function that preserves uniqueness makes them unique once, on entry.
//!
//! In both cases the function's element writes need no check. This is the uniqueness
//! typing of Clean (Barendsen and Smetsers) and of Futhark's in-place updates, inferred
//! instead of declared, and Perceus' reuse analysis (Reinking et al., PLDI 2021) carried
//! across calls the way Lean 4's borrow inference carries ownership.
use crate::tir::*;
use std::collections::{HashMap, HashSet};

/// Field indices from a parameter to one of its arrays (empty: the parameter itself).
pub type Path = Vec<usize>;

/// Whether a value of type `t` can hold, through struct fields and tuples, an array that a
/// copy of the value would share (or might, for a type parameter).
pub fn may_hold(p: &Program, t: &Ty) -> bool {
    fn go(p: &Program, t: &Ty, depth: usize) -> bool {
        match t {
            Ty::Array(_) | Ty::Param(_) | Ty::Var(_) => true,
            Ty::Tuple(ts) => ts.iter().any(|t| go(p, t, depth + 1)),
            Ty::Adt(n, args) => match p.structs.get(n) {
                Some(s) if depth < 8 => {
                    let sub: HashMap<String, Ty> = s
                        .type_params
                        .iter()
                        .cloned()
                        .zip(args.iter().cloned())
                        .collect();
                    s.fields
                        .iter()
                        .any(|(_, ft)| go(p, &ft.subst(&sub), depth + 1))
                }
                Some(_) => true,
                None => false,
            },
            _ => false,
        }
    }
    go(p, t, 0)
}

/// The arrays reachable from a value of type `t` through struct fields alone.
pub fn array_paths(p: &Program, t: &Ty) -> Vec<Path> {
    fn go(p: &Program, t: &Ty, path: &mut Path, out: &mut Vec<Path>) {
        match t {
            Ty::Array(_) => out.push(path.clone()),
            Ty::Adt(n, args) if path.len() < 4 => {
                if let Some(s) = p.structs.get(n) {
                    let sub: HashMap<String, Ty> = s
                        .type_params
                        .iter()
                        .cloned()
                        .zip(args.iter().cloned())
                        .collect();
                    for (i, (_, ft)) in s.fields.iter().enumerate() {
                        path.push(i);
                        go(p, &ft.subst(&sub), path, out);
                        path.pop();
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    go(p, t, &mut vec![], &mut out);
    out
}

pub struct Uniq {
    /// (function, parameter index): the parameter preserves uniqueness
    pub preserves: HashSet<(String, usize)>,
    /// (function, parameter index): its arrays are unique when the function starts
    pub assumes: HashSet<(String, usize)>,
}

struct Ck<'a> {
    p: &'a Program,
    pres: &'a HashSet<(String, usize)>,
    owned: &'a HashMap<String, Vec<bool>>,
    id: LocalId,
    ok: bool,
}

/// `e` is `id` or a chain of struct field reads from it: the field path.
fn chain(e: &TExpr, id: LocalId) -> Option<Path> {
    match &e.kind {
        TExprKind::Local(l) if *l == id => Some(vec![]),
        TExprKind::Field(b, i) => chain(b, id).map(|mut p| {
            p.push(*i);
            p
        }),
        _ => None,
    }
}

fn fields_only(pl: &TPlace) -> bool {
    pl.path.iter().all(|e| matches!(e, PlaceElem::Field(_)))
}

fn scalar_ret(p: &Program, t: &Ty) -> bool {
    matches!(
        t,
        Ty::Int | Ty::IntN(_) | Ty::Float | Ty::Bool | Ty::Unit | Ty::Never
    ) && !may_hold(p, t)
}

impl Ck<'_> {
    fn fail(&mut self) {
        self.ok = false;
    }

    /// A whole read of `e`, which is `id` or a field chain from it.
    fn whole(&mut self, e: &TExpr) {
        if may_hold(self.p, &e.ty) {
            self.fail();
        }
    }

    fn place(&mut self, pl: &TPlace) {
        for el in &pl.path {
            if let PlaceElem::Index(ix) = el {
                self.expr(ix);
            }
        }
    }

    /// The place is written as a whole (assigned, or handed out `inout` to unknown code).
    fn place_written(&mut self, pl: &TPlace) {
        if pl.root == self.id && fields_only(pl) && may_hold(self.p, &pl.ty) {
            self.fail();
        }
        self.place(pl);
    }

    fn args(&mut self, func: Option<&str>, args: &[TArg]) {
        let callee = func.and_then(|f| self.p.fns.get(f).map(|t| (f, t)));
        for (i, a) in args.iter().enumerate() {
            match &a.inout {
                Some(pl) => {
                    if pl.root == self.id && fields_only(pl) && may_hold(self.p, &pl.ty) {
                        let fine =
                            callee.is_some_and(|(f, _)| self.pres.contains(&(f.to_string(), i)));
                        if !fine {
                            self.fail();
                        }
                    }
                    self.place(pl);
                }
                None => {
                    // `m.get_or(k, d)` may become `m.take_or(k, d)` (`Codegen::map_take`),
                    // which takes `m` inout
                    let take = func
                        .and_then(|f| f.strip_suffix(".get_or"))
                        .map(|pre| format!("{pre}.take_or"))
                        .filter(|t| self.p.fns.contains_key(t));
                    if i == 0 && chain(&a.expr, self.id).is_some() && may_hold(self.p, &a.expr.ty) {
                        if let Some(t) = take {
                            if !self.pres.contains(&(t, 0)) {
                                self.fail();
                            }
                        }
                    }
                    if chain(&a.expr, self.id).is_some() {
                        // a borrowed argument of a function that can keep no copy of it
                        let fine = callee.is_some_and(|(f, t)| {
                            !self
                                .owned
                                .get(f)
                                .and_then(|v| v.get(i))
                                .copied()
                                .unwrap_or(true)
                                && t.params.iter().all(|&q| !t.locals[q].inout)
                                && scalar_ret(self.p, &t.ret)
                                && !self.p.trait_methods.contains(f)
                        });
                        if !fine {
                            self.whole(&a.expr);
                        }
                    } else {
                        self.expr(&a.expr);
                    }
                }
            }
        }
    }

    fn expr(&mut self, e: &TExpr) {
        if !self.ok {
            return;
        }
        if chain(e, self.id).is_some() {
            return self.whole(e);
        }
        match &e.kind {
            TExprKind::Index(base, ix) => {
                if chain(base, self.id).is_none() {
                    self.expr(base);
                }
                self.expr(ix);
            }
            TExprKind::Builtin { op, args } => {
                let on_arr = |a: &TArg| match &a.inout {
                    Some(pl) => pl.root == self.id && fields_only(pl),
                    None => chain(&a.expr, self.id).is_some(),
                };
                match op {
                    Builtin::ArrLen | Builtin::ArrPush | Builtin::ArrPop | Builtin::ArrSort
                        if args.first().is_some_and(on_arr) =>
                    {
                        if let Some(pl) = &args[0].inout {
                            self.place(pl);
                        }
                        for a in &args[1..] {
                            match &a.inout {
                                Some(pl) => self.place_written(pl),
                                None => self.expr(&a.expr),
                            }
                        }
                    }
                    _ => {
                        for a in args {
                            match &a.inout {
                                Some(pl) => self.place_written(pl),
                                None => self.expr(&a.expr),
                            }
                        }
                    }
                }
            }
            TExprKind::Call { func, args, .. } => self.args(Some(func), args),
            TExprKind::CallValue { callee, args } => {
                self.expr(callee);
                for a in args {
                    self.expr(a);
                }
            }
            TExprKind::Lambda { captures, .. } => {
                if captures.contains(&self.id) {
                    self.fail();
                }
            }
            TExprKind::Quant { lo, hi, body, .. } => {
                self.expr(lo);
                self.expr(hi);
                self.expr(body);
            }
            TExprKind::Variant { args, .. }
            | TExprKind::StructLit(args)
            | TExprKind::Tuple(args)
            | TExprKind::Array(args) => {
                for a in args {
                    self.expr(a);
                }
            }
            TExprKind::Field(b, _)
            | TExprKind::TupleField(b, _)
            | TExprKind::ToDyn(b)
            | TExprKind::Unary(_, b)
            | TExprKind::Try(b, _)
            | TExprKind::Assert(b, _) => self.expr(b),
            TExprKind::Binary(_, l, r) => {
                self.expr(l);
                self.expr(r);
            }
            TExprKind::If(c, t, f) => {
                self.expr(c);
                self.block(t);
                if let Some(f) = f {
                    self.block(f);
                }
            }
            TExprKind::Match(s, arms) => {
                self.expr(s);
                for a in arms {
                    if let Some(g) = &a.guard {
                        self.expr(g);
                    }
                    self.expr(&a.body);
                }
            }
            TExprKind::Block(b) => self.block(b),
            TExprKind::Interp(parts) => {
                for p in parts {
                    if let TPart::Expr(x) = p {
                        self.expr(x);
                    }
                }
            }
            TExprKind::Local(_)
            | TExprKind::Int(_)
            | TExprKind::Float(_)
            | TExprKind::Bool(_)
            | TExprKind::Str(_)
            | TExprKind::Unit
            | TExprKind::FnRef { .. } => {}
        }
    }

    fn block(&mut self, b: &TBlock) {
        for s in &b.stmts {
            self.stmt(s);
        }
        if let Some(t) = &b.tail {
            self.expr(t);
        }
    }

    fn stmt(&mut self, s: &TStmt) {
        match s {
            TStmt::Let(_, e) | TStmt::Expr(e) => self.expr(e),
            TStmt::Assign(pl, e) => {
                self.place_written(pl);
                self.expr(e);
            }
            TStmt::While(c, body) => {
                self.expr(c);
                self.block(body);
            }
            TStmt::ForRange {
                lo, hi, inv, body, ..
            } => {
                self.expr(lo);
                self.expr(hi);
                for e in inv {
                    self.expr(e);
                }
                self.block(body);
            }
            TStmt::ForArray { arr, body, .. } => {
                self.expr(arr);
                self.block(body);
            }
            TStmt::Return(e, _) => {
                if let Some(e) = e {
                    self.expr(e);
                }
            }
            TStmt::Break | TStmt::Continue => {}
        }
    }
}

pub fn analyze(
    p: &Program,
    owned: &HashMap<String, Vec<bool>>,
    escaping: &HashSet<String>,
) -> Uniq {
    // greatest fixed point: start from every inout parameter that holds arrays
    let mut pres: HashSet<(String, usize)> = HashSet::new();
    for (name, f) in &p.fns {
        for (i, &pid) in f.params.iter().enumerate() {
            if f.locals[pid].inout && may_hold(p, &f.locals[pid].ty) {
                pres.insert((name.clone(), i));
            }
        }
    }
    loop {
        let mut drop = vec![];
        for (name, i) in &pres {
            let f = &p.fns[name];
            let mut ck = Ck {
                p,
                pres: &pres,
                owned,
                id: f.params[*i],
                ok: true,
            };
            for e in f.requires.iter().chain(f.ensures.iter()) {
                ck.expr(e);
            }
            ck.block(&f.body);
            if !ck.ok {
                drop.push((name.clone(), *i));
            }
        }
        if drop.is_empty() {
            break;
        }
        for k in drop {
            pres.remove(&k);
        }
    }
    let assumes = pres
        .iter()
        .filter(|(name, _)| {
            let f = &p.fns[name];
            !escaping.contains(name)
                && !p.trait_methods.contains(name)
                && !f.is_lambda
                && f.type_params.is_empty()
                && f.requires.is_empty()
                && f.ensures.is_empty()
                && f.test_name.is_none()
        })
        .cloned()
        .collect();
    Uniq {
        preserves: pres,
        assumes,
    }
}
