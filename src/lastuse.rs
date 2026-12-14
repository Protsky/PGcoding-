//! Last-use analysis: finds the reads of a local after which the local is dead, so that the
//! code generator can *move* the value (no retain now, no release later) instead of copying
//! a reference. A unique array that is moved stays unique, so a later in-place update needs
//! no copy.
//!
//! From the moves it also infers which parameters a function *consumes*. Such parameters are
//! passed owned: the caller hands over its reference (moving it when the argument is a last
//! use) and the callee releases it. This is borrow inference in the style of Perceus/Lean.
//!
//! A read is movable only if it is the last use on every path *and* it is the only read of
//! that local in its statement-level unit of evaluation. The second rule keeps moves sound
//! with lazily emitted C expressions: no other pending expression can mention the local.

use crate::tir::*;
use std::collections::{HashMap, HashSet};

pub type Key = (u32, u32, u32, LocalId);

pub fn key(e: &TExpr, id: LocalId) -> Key {
    (e.span.file, e.span.line, e.span.col, id)
}

#[derive(Clone, Copy, PartialEq)]
enum Sink {
    No,
    Direct,
    Arg(usize),
}

struct Live<'a> {
    marking: bool,
    last: HashSet<Key>,
    notlast: HashSet<Key>,
    exit: HashSet<LocalId>,
    loops: Vec<(HashSet<LocalId>, HashSet<LocalId>)>,
    /// for a `match` on a local: whether the local is live at the start of each arm
    scrut_live: Vec<(Key, Vec<bool>)>,
    _p: std::marker::PhantomData<&'a ()>,
}

type Set = HashSet<LocalId>;

impl<'a> Live<'a> {
    fn read(&mut self, e: &TExpr, id: LocalId, live: &mut Set) {
        if self.marking {
            if live.contains(&id) {
                self.notlast.insert(key(e, id));
            } else {
                self.last.insert(key(e, id));
            }
        }
        live.insert(id);
    }

    fn place(&mut self, p: &TPlace, live: &mut Set) {
        for el in p.path.iter().rev() {
            if let PlaceElem::Index(i) = el {
                self.expr(i, live);
            }
        }
        live.insert(p.root);
    }

    fn args(&mut self, args: &[TArg], live: &mut Set) {
        for a in args.iter().rev() {
            if let Some(p) = &a.inout {
                self.place(p, live);
            }
        }
        for a in args.iter().rev() {
            if a.inout.is_none() {
                self.expr(&a.expr, live);
            }
        }
    }

    fn expr(&mut self, e: &TExpr, live: &mut Set) {
        match &e.kind {
            TExprKind::Local(id) => self.read(e, *id, live),
            TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => self.args(args, live),
            TExprKind::CallValue { callee, args } => {
                for a in args.iter().rev() {
                    self.expr(a, live);
                }
                self.expr(callee, live);
            }
            TExprKind::Lambda { captures, .. } => live.extend(captures.iter().copied()),
            TExprKind::Variant { args: xs, .. }
            | TExprKind::StructLit(xs)
            | TExprKind::Tuple(xs)
            | TExprKind::Array(xs) => {
                for x in xs.iter().rev() {
                    self.expr(x, live);
                }
            }
            TExprKind::Field(a, _)
            | TExprKind::TupleField(a, _)
            | TExprKind::Unary(_, a)
            | TExprKind::Assert(a, _)
            | TExprKind::ToDyn(a) => self.expr(a, live),
            TExprKind::Try(a, _) => {
                live.extend(self.exit.iter().copied());
                self.expr(a, live)
            }
            TExprKind::Index(a, b) => {
                self.expr(b, live);
                self.expr(a, live);
            }
            TExprKind::Binary(op, a, b) => {
                if matches!(op, crate::ast::BinOp::And | crate::ast::BinOp::Or) {
                    let mut l2 = live.clone();
                    self.expr(b, &mut l2);
                    live.extend(l2);
                } else {
                    self.expr(b, live);
                }
                self.expr(a, live);
            }
            TExprKind::Quant { lo, hi, body, .. } => {
                let mut l2 = live.clone();
                self.expr(body, &mut l2);
                live.extend(l2);
                self.expr(hi, live);
                self.expr(lo, live);
            }
            TExprKind::If(c, t, el) => {
                let mut lt = live.clone();
                self.block(t, &mut lt);
                if let Some(b) = el {
                    self.block(b, live);
                }
                live.extend(lt);
                self.expr(c, live);
            }
            TExprKind::Match(s, arms) => {
                let after = live.clone();
                let mut next: Set = HashSet::new();
                let scrut = match &s.kind {
                    TExprKind::Local(id) => Some(*id),
                    _ => None,
                };
                let mut arm_live = Vec::new();
                for a in arms.iter().rev() {
                    let mut lb = after.clone();
                    self.expr(&a.body, &mut lb);
                    if let Some(g) = &a.guard {
                        lb.extend(next.iter().copied());
                        self.expr(g, &mut lb);
                    }
                    if let Some(id) = scrut {
                        arm_live.push(lb.contains(&id));
                    }
                    // the pattern binds its variables: not live before the arm (inside a
                    // loop, a later iteration binds them anew)
                    let mut ids = Vec::new();
                    pat_binds(&a.pat, &mut ids);
                    for id in ids {
                        lb.remove(&id);
                    }
                    next.extend(lb);
                }
                *live = next;
                if let (Some(id), true) = (scrut, self.marking) {
                    arm_live.reverse();
                    self.scrut_live.push((key(s, id), arm_live));
                }
                self.expr(s, live);
            }
            TExprKind::Block(b) => self.block(b, live),
            TExprKind::Interp(parts) => {
                for p in parts.iter().rev() {
                    if let TPart::Expr(x) = p {
                        self.expr(x, live);
                    }
                }
            }
            _ => {}
        }
    }

    fn block(&mut self, b: &TBlock, live: &mut Set) {
        if let Some(t) = &b.tail {
            self.expr(t, live);
        }
        for s in b.stmts.iter().rev() {
            self.stmt(s, live);
        }
    }

    /// Live set at the head of a loop whose body is `body`, given what is live after it.
    fn looped(
        &mut self,
        after: &Set,
        var: Option<LocalId>,
        cond: Option<&TExpr>,
        body: &TBlock,
    ) -> Set {
        let marking = self.marking;
        self.marking = false;
        let mut h = after.clone();
        let step = |me: &mut Self, h: &Set| -> Set {
            me.loops.push((after.clone(), h.clone()));
            let mut lb = h.clone();
            me.block(body, &mut lb);
            me.loops.pop();
            if let Some(v) = var {
                lb.remove(&v);
            }
            lb.extend(after.iter().copied());
            if let Some(c) = cond {
                me.expr(c, &mut lb);
            }
            lb
        };
        loop {
            let mut n = step(self, &h);
            n.extend(h.iter().copied());
            if n == h {
                break;
            }
            h = n;
        }
        self.marking = marking;
        if marking {
            step(self, &h);
        }
        h
    }

    fn stmt(&mut self, s: &TStmt, live: &mut Set) {
        match s {
            TStmt::Let(id, e) => {
                live.remove(id);
                self.expr(e, live);
            }
            TStmt::Assign(p, e) => {
                if p.path.is_empty() {
                    live.remove(&p.root);
                } else {
                    self.place(p, live);
                }
                self.expr(e, live);
            }
            TStmt::Expr(e) => self.expr(e, live),
            TStmt::While(c, body) => {
                *live = self.looped(live, None, Some(c), body);
            }
            TStmt::ForRange {
                var,
                lo,
                hi,
                inv,
                body,
                ..
            } => {
                // invariants are read at the head of every iteration and after the loop,
                // like a `while` condition
                let cond = (!inv.is_empty()).then(|| TExpr {
                    ty: Ty::Unit,
                    span: inv[0].span,
                    kind: TExprKind::Block(TBlock {
                        stmts: inv.iter().cloned().map(TStmt::Expr).collect(),
                        tail: None,
                        ty: Ty::Unit,
                    }),
                });
                *live = self.looped(live, Some(*var), cond.as_ref(), body);
                self.expr(hi, live);
                self.expr(lo, live);
            }
            TStmt::ForArray { var, arr, body } => {
                *live = self.looped(live, Some(*var), None, body);
                self.expr(arr, live);
            }
            TStmt::Return(e, _) => {
                *live = self.exit.clone();
                if let Some(e) = e {
                    self.expr(e, live);
                }
            }
            TStmt::Break => *live = self.loops.last().map(|l| l.0.clone()).unwrap_or_default(),
            TStmt::Continue => *live = self.loops.last().map(|l| l.1.clone()).unwrap_or_default(),
        }
    }
}

/// Reads grouped by statement-level unit; also records the sink context of each read.
#[derive(Default)]
struct Units {
    sole: HashSet<Key>,
    seen: HashMap<Key, usize>,
    sinks: Vec<(Key, Sink, Option<String>)>,
    /// locals of scalar types (nothing to take out of a matched value)
    plain: HashSet<LocalId>,
}

impl Units {
    /// A `match` consumes its scrutinee only if an arm can use the reference: it binds a
    /// value that is not a scalar (taken out of a unique scrutinee) or builds a variant in
    /// tail position (which may reuse the scrutinee's cell). Otherwise the code generator
    /// reads the scrutinee borrowed, and a parameter matched like this stays borrowed.
    fn match_sink(&self, arms: &[TArm]) -> Sink {
        let uses = arms.iter().any(|a| {
            let mut ids = vec![];
            pat_binds(&a.pat, &mut ids);
            let mut tails = HashSet::new();
            crate::codegen::tail_variants(&a.body, &mut tails);
            a.guard.is_some() || ids.iter().any(|id| !self.plain.contains(id)) || !tails.is_empty()
        });
        if uses { Sink::Direct } else { Sink::No }
    }

    fn unit(&mut self, es: &[&TExpr], sink: Sink) {
        let mut reads: Vec<(Option<Key>, LocalId)> = vec![];
        for e in es {
            self.collect(e, sink, None, &mut reads);
        }
        let mut count: HashMap<LocalId, usize> = HashMap::new();
        for (_, id) in &reads {
            *count.entry(*id).or_default() += 1;
        }
        for (k, id) in reads {
            if let Some(k) = k {
                *self.seen.entry(k).or_default() += 1;
                if count[&id] == 1 {
                    self.sole.insert(k);
                }
            }
        }
    }

    fn collect(
        &mut self,
        e: &TExpr,
        sink: Sink,
        callee: Option<&str>,
        out: &mut Vec<(Option<Key>, LocalId)>,
    ) {
        let direct = |me: &mut Self, x: &TExpr, out: &mut Vec<(Option<Key>, LocalId)>| {
            me.collect(x, Sink::Direct, None, out)
        };
        let plain = |me: &mut Self, x: &TExpr, out: &mut Vec<(Option<Key>, LocalId)>| {
            me.collect(x, Sink::No, None, out)
        };
        match &e.kind {
            TExprKind::Local(id) => {
                let k = key(e, *id);
                out.push((Some(k), *id));
                if sink != Sink::No {
                    self.sinks.push((k, sink, callee.map(str::to_string)));
                }
            }
            TExprKind::Call { func, args, .. } => {
                for (i, a) in args.iter().enumerate() {
                    match &a.inout {
                        Some(p) => self.place(p, out),
                        None => self.collect(&a.expr, Sink::Arg(i), Some(func), out),
                    }
                }
            }
            TExprKind::Builtin { args, .. } => {
                for a in args {
                    match &a.inout {
                        Some(p) => self.place(p, out),
                        None => plain(self, &a.expr, out),
                    }
                }
            }
            TExprKind::CallValue { callee, args } => {
                plain(self, callee, out);
                args.iter().for_each(|a| plain(self, a, out));
            }
            TExprKind::Lambda { captures, .. } => out.extend(captures.iter().map(|c| (None, *c))),
            TExprKind::Variant { args: xs, .. }
            | TExprKind::StructLit(xs)
            | TExprKind::Tuple(xs)
            | TExprKind::Array(xs) => xs.iter().for_each(|x| direct(self, x, out)),
            TExprKind::Field(a, _)
            | TExprKind::TupleField(a, _)
            | TExprKind::Unary(_, a)
            | TExprKind::Assert(a, _)
            | TExprKind::ToDyn(a)
            | TExprKind::Try(a, _) => plain(self, a, out),
            TExprKind::Index(a, b) | TExprKind::Binary(_, a, b) => {
                plain(self, a, out);
                plain(self, b, out);
            }
            TExprKind::Quant { lo, hi, body, .. } => {
                plain(self, lo, out);
                plain(self, hi, out);
                plain(self, body, out);
            }
            TExprKind::If(c, t, el) => {
                plain(self, c, out);
                self.block_in(t, out);
                if let Some(b) = el {
                    self.block_in(b, out);
                }
            }
            TExprKind::Match(s, arms) => {
                let sk = self.match_sink(arms);
                self.collect(s, sk, None, out);
                for a in arms {
                    if let Some(g) = &a.guard {
                        plain(self, g, out);
                    }
                    direct(self, &a.body, out);
                }
            }
            TExprKind::Block(b) => self.block_in(b, out),
            TExprKind::Interp(parts) => {
                for p in parts {
                    if let TPart::Expr(x) = p {
                        plain(self, x, out);
                    }
                }
            }
            _ => {}
        }
    }

    fn place(&mut self, p: &TPlace, out: &mut Vec<(Option<Key>, LocalId)>) {
        out.push((None, p.root));
        for el in &p.path {
            if let PlaceElem::Index(i) = el {
                self.collect(i, Sink::No, None, out);
            }
        }
    }

    /// A block nested inside a unit: all of it belongs to that unit.
    fn block_in(&mut self, b: &TBlock, out: &mut Vec<(Option<Key>, LocalId)>) {
        for s in &b.stmts {
            match s {
                TStmt::Let(_, e) | TStmt::Return(Some(e), _) => {
                    self.collect(e, Sink::Direct, None, out)
                }
                TStmt::Assign(p, e) => {
                    self.collect(e, Sink::Direct, None, out);
                    self.place(p, out);
                }
                TStmt::Expr(e) => self.collect(e, Sink::No, None, out),
                TStmt::While(c, body) => {
                    self.collect(c, Sink::No, None, out);
                    self.block_in(body, out);
                }
                TStmt::ForRange { lo, hi, body, .. } => {
                    self.collect(lo, Sink::No, None, out);
                    self.collect(hi, Sink::No, None, out);
                    self.block_in(body, out);
                }
                TStmt::ForArray { arr, body, .. } => {
                    self.collect(arr, Sink::No, None, out);
                    self.block_in(body, out);
                }
                _ => {}
            }
        }
        if let Some(t) = &b.tail {
            self.collect(t, Sink::Direct, None, out);
        }
    }

    /// An expression in statement position: `if`, `match` and blocks start new units.
    fn stmt_pos(&mut self, e: &TExpr, sink: Sink) {
        match &e.kind {
            TExprKind::If(c, t, el) => {
                self.unit(&[c], Sink::No);
                self.block_pos(t);
                if let Some(b) = el {
                    self.block_pos(b);
                }
            }
            TExprKind::Match(s, arms) => {
                let sk = self.match_sink(arms);
                self.unit(&[s], sk);
                for a in arms {
                    if let Some(g) = &a.guard {
                        self.unit(&[g], Sink::No);
                    }
                    self.stmt_pos(&a.body, Sink::Direct);
                }
            }
            TExprKind::Block(b) => self.block_pos(b),
            _ => self.unit(&[e], sink),
        }
    }

    fn block_pos(&mut self, b: &TBlock) {
        for s in &b.stmts {
            match s {
                TStmt::Let(_, e) | TStmt::Return(Some(e), _) => self.stmt_pos(e, Sink::Direct),
                TStmt::Expr(e) => self.stmt_pos(e, Sink::No),
                TStmt::Assign(p, e) => {
                    self.stmt_pos(e, Sink::Direct);
                    let idx: Vec<&TExpr> = p
                        .path
                        .iter()
                        .filter_map(|el| {
                            if let PlaceElem::Index(i) = el {
                                Some(i)
                            } else {
                                None
                            }
                        })
                        .collect();
                    self.unit(&idx, Sink::No);
                }
                TStmt::While(c, body) => {
                    self.unit(&[c], Sink::No);
                    self.block_pos(body);
                }
                TStmt::ForRange { lo, hi, body, .. } => {
                    self.unit(&[lo, hi], Sink::No);
                    self.block_pos(body);
                }
                TStmt::ForArray { arr, body, .. } => {
                    self.unit(&[arr], Sink::No);
                    self.block_pos(body);
                }
                _ => {}
            }
        }
        if let Some(t) = &b.tail {
            self.stmt_pos(t, Sink::Direct);
        }
    }
}

fn locals_in(e: &TExpr, out: &mut Set) {
    let mut u = Units::default();
    let mut reads = vec![];
    u.collect(e, Sink::No, None, &mut reads);
    out.extend(reads.into_iter().map(|r| r.1));
}

pub struct FnMoves {
    pub movable: HashSet<Key>,
    /// a `match` on a local read that is not movable but is the only read in its unit:
    /// whether the local is live at the start of each arm (see `Codegen::gen_match`)
    pub restores: HashMap<Key, Vec<bool>>,
    /// movable reads in a sink: (read, consuming call and argument index if any)
    sinks: Vec<(Key, Option<(String, usize)>)>,
}

pub fn analyze(f: &TFn) -> FnMoves {
    let mut exit: Set = HashSet::new();
    for e in &f.ensures {
        locals_in(e, &mut exit);
    }
    let mut lv = Live {
        marking: true,
        last: HashSet::new(),
        notlast: HashSet::new(),
        exit: exit.clone(),
        loops: vec![],
        scrut_live: vec![],
        _p: Default::default(),
    };
    let mut live = exit;
    lv.block(&f.body, &mut live);
    let mut u = Units {
        plain: f
            .locals
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                matches!(
                    l.ty,
                    Ty::Int | Ty::IntN(_) | Ty::Float | Ty::Bool | Ty::Unit | Ty::Never
                )
            })
            .map(|(i, _)| i)
            .collect(),
        ..Default::default()
    };
    u.block_pos(&f.body);
    let movable: HashSet<Key> = lv
        .last
        .iter()
        .filter(|k| !lv.notlast.contains(*k) && u.sole.contains(*k) && u.seen.get(*k) == Some(&1))
        .copied()
        .collect();
    let sinks = u
        .sinks
        .into_iter()
        .filter(|(k, _, _)| movable.contains(k))
        .map(|(k, s, c)| {
            (
                k,
                if let Sink::Arg(i) = s {
                    c.map(|c| (c, i))
                } else {
                    None
                },
            )
        })
        .collect();
    // (a match analysed more than once: live in an arm if live in any analysis)
    let mut restores: HashMap<Key, Vec<bool>> = HashMap::new();
    for (k, v) in lv.scrut_live {
        if movable.contains(&k) || !u.sole.contains(&k) || u.seen.get(&k) != Some(&1) {
            continue;
        }
        let e = restores.entry(k).or_insert_with(|| vec![false; v.len()]);
        for (a, b) in e.iter_mut().zip(v) {
            *a |= b;
        }
    }
    FnMoves {
        movable,
        restores,
        sinks,
    }
}

/// Analyse every function; returns the moves per function and the parameters passed owned.
pub fn analyze_program(
    p: &Program,
    escaping: &HashSet<String>,
) -> (
    HashMap<String, HashSet<Key>>,
    HashMap<String, Vec<bool>>,
    HashMap<String, HashMap<Key, Vec<bool>>>,
) {
    let mut moves = HashMap::new();
    let mut restores = HashMap::new();
    let mut all: Vec<(String, FnMoves)> = vec![];
    for (name, f) in &p.fns {
        all.push((name.clone(), analyze(f)));
    }
    let eligible = |name: &str| {
        let f = &p.fns[name];
        // a lambda is only called through its function value, which carries the
        // ownership of its parameters (`PgFn.own`); a named function used as a value is
        // called through a wrapper that borrows, so it keeps borrowing everywhere
        f.test_name.is_none()
            && f.ensures.is_empty()
            && (f.is_lambda || !escaping.contains(name))
            && !p.trait_methods.contains(name)
    };
    let mut owned: HashMap<String, Vec<bool>> = HashMap::new();
    for (name, _) in &all {
        owned.insert(name.clone(), vec![false; p.fns[name].params.len()]);
    }
    loop {
        let mut changed = false;
        for (name, fm) in &all {
            if !eligible(name) {
                continue;
            }
            let f = &p.fns[name];
            for (i, &pid) in f.params.iter().enumerate() {
                // a function value's `own` mask has 32 bits
                if owned[name][i] || f.locals[pid].inout || (f.is_lambda && i >= 32) {
                    continue;
                }
                let consumed = fm.sinks.iter().any(|(k, c)| {
                    k.3 == pid
                        && match c {
                            None => true,
                            Some((g, j)) => owned
                                .get(g)
                                .and_then(|v| v.get(*j))
                                .copied()
                                .unwrap_or(false),
                        }
                });
                if consumed {
                    owned.get_mut(name).unwrap()[i] = true;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    for (name, fm) in all {
        restores.insert(name.clone(), fm.restores);
        moves.insert(name, fm.movable);
    }
    (moves, owned, restores)
}

/// The variables a pattern binds.
fn pat_binds(p: &TPat, out: &mut Vec<LocalId>) {
    match p {
        TPat::Bind(id) => out.push(*id),
        TPat::Tuple(ps) | TPat::Variant(_, ps) => ps.iter().for_each(|p| pat_binds(p, out)),
        TPat::Or(alts) => alts.iter().for_each(|p| pat_binds(p, out)),
        TPat::Slice(pre, rest, suf) => {
            pre.iter().chain(suf.iter()).for_each(|p| pat_binds(p, out));
            if let Some(Some(id)) = rest {
                out.push(*id);
            }
        }
        _ => {}
    }
}
