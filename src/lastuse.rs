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
struct Units<'a> {
    sole: HashSet<Key>,
    seen: HashMap<Key, usize>,
    sinks: Vec<(Key, Sink, Option<String>)>,
    /// the program, to tell boxed (recursive) enums
    p: Option<&'a Program>,
}

impl Units<'_> {
    /// A `match` consumes its scrutinee only if an arm has a guard or builds a value of the
    /// scrutinee's type in tail position (which can reuse the matched cell). Otherwise the
    /// scrutinee is read where it is: a match that only reads scalars borrows it, and so
    /// does one on a borrowed parameter, whose bindings then borrow its fields (see
    /// `Codegen::gen_match`). A parameter matched like this stays borrowed.
    fn match_sink(&self, s: &TExpr, arms: &[TArm]) -> Sink {
        // a recursive enum's cell can also be reused by a constructor anywhere in the arm
        // (as in Lean's borrow inference: a parameter whose cell is reused is owned)
        let rec = self.p.is_some_and(|p| recursive_enum(p, &s.ty));
        let uses = arms.iter().any(|a| {
            a.guard.is_some() || tail_builds(&a.body, &s.ty) || (rec && builds(&a.body, &s.ty))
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
                let sk = self.match_sink(s, arms);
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
                let sk = self.match_sink(s, arms);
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
    /// matches on a parameter: (the scrutinee read, the parameter, the managed bindings)
    param_matches: Vec<(Key, LocalId, Vec<LocalId>)>,
}

/// Matches whose scrutinee is a parameter, with the bindings of their patterns that may
/// hold heap values. When such a match is the parameter's last use and a binding is then
/// consumed (`Some(p0) => { var p = p0; p.a[i] = 1 }`), owning the parameter lets the
/// match hand its fields over to the bindings instead of sharing them, so the binding is
/// unique and the write needs no copy.
fn param_matches(f: &TFn) -> Vec<(Key, LocalId, Vec<LocalId>)> {
    fn heapy(t: &Ty) -> bool {
        !matches!(
            t,
            Ty::Int | Ty::IntN(_) | Ty::Float | Ty::Bool | Ty::Unit | Ty::Never
        )
    }
    fn ex(f: &TFn, e: &TExpr, out: &mut Vec<(Key, LocalId, Vec<LocalId>)>) {
        match &e.kind {
            TExprKind::Match(sc, arms) => {
                if let TExprKind::Local(id) = sc.kind {
                    if f.params.contains(&id) {
                        let mut binds = vec![];
                        for a in arms {
                            pat_binds(&a.pat, &mut binds);
                        }
                        binds.retain(|b| heapy(&f.locals[*b].ty));
                        if !binds.is_empty() {
                            out.push((key(sc, id), id, binds));
                        }
                    }
                }
                ex(f, sc, out);
                for a in arms {
                    if let Some(g) = &a.guard {
                        ex(f, g, out);
                    }
                    ex(f, &a.body, out);
                }
            }
            TExprKind::If(c, t, el) => {
                ex(f, c, out);
                blk(f, t, out);
                if let Some(b) = el {
                    blk(f, b, out);
                }
            }
            TExprKind::Block(b) => blk(f, b, out),
            TExprKind::Unary(_, a) => ex(f, a, out),
            TExprKind::Binary(_, a, b) => {
                ex(f, a, out);
                ex(f, b, out);
            }
            _ => {}
        }
    }
    fn blk(f: &TFn, b: &TBlock, out: &mut Vec<(Key, LocalId, Vec<LocalId>)>) {
        for s in &b.stmts {
            match s {
                TStmt::Let(_, e) | TStmt::Expr(e) | TStmt::Assign(_, e) => ex(f, e, out),
                TStmt::Return(Some(e), _) => ex(f, e, out),
                TStmt::While(c, body) => {
                    ex(f, c, out);
                    blk(f, body, out);
                }
                TStmt::ForRange { body, .. } | TStmt::ForArray { body, .. } => blk(f, body, out),
                _ => {}
            }
        }
        if let Some(t) = &b.tail {
            ex(f, t, out);
        }
    }
    let mut out = vec![];
    blk(f, &f.body, &mut out);
    out
}

pub fn analyze(p: &Program, f: &TFn) -> FnMoves {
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
        p: Some(p),
        ..Units::default()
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
        param_matches: param_matches(f),
    }
}

/// Borrowed cursors of a function: locals of a (boxed) enum type that only ever hold a
/// borrowed parameter, another cursor, or a payload bound by matching one of these, and
/// that are only read to be matched on, to be copied into a cursor, or to be passed to a
/// borrowed parameter. Such a local walks inside a value the caller keeps alive and that
/// nothing in the function can change (values are immutable; a borrowed parameter is
/// never written), so it needs no reference count of its own: no retain when it is set,
/// no release when it is overwritten or goes out of scope. This is the borrowed
/// projection of Lean 4 ("Counting Immutable Beans", Ullrich and de Moura, IFL 2019)
/// carried through loop variables, as in `while let Cons(_, rest) = cur { cur = rest }`.
///
/// Returns the cursors and the reads that only copy a value into one (these do not
/// consume the variable read, so a parameter read that way can stay borrowed).
pub fn cursors(
    p: &Program,
    name: &str,
    f: &TFn,
    owned: &HashMap<String, Vec<bool>>,
) -> (HashSet<LocalId>, HashSet<Key>) {
    let is_enum = |t: &Ty| matches!(t, Ty::Adt(n, _) if p.enums.contains_key(n));
    let own = owned.get(name);
    let roots: HashSet<LocalId> = f
        .params
        .iter()
        .enumerate()
        .filter(|&(i, &pid)| {
            let l = &f.locals[pid];
            !l.inout
                && !l.mutable
                && !l.is_capture
                && !own.and_then(|o| o.get(i)).copied().unwrap_or(false)
        })
        .map(|(_, &pid)| pid)
        .collect();
    // definitions `v = w` (whole variable, from a variable) and anything else that sets v
    let mut defs: Vec<(LocalId, LocalId, Key)> = vec![];
    let mut bad_def: HashSet<LocalId> = HashSet::new();
    let mut has_def: HashSet<LocalId> = HashSet::new();
    // reads that are allowed for a cursor, and what each needs
    enum Use {
        Scrut,
        Copy(LocalId),
        Arg(String, usize),
    }
    let uses: std::cell::RefCell<HashMap<Key, Use>> = Default::default();
    // pattern variables bound from a match on a variable
    let mut binds: HashMap<LocalId, LocalId> = HashMap::new();
    let mut all_reads: Vec<(Key, LocalId)> = vec![];
    let placed: std::cell::RefCell<HashSet<LocalId>> = Default::default();
    {
        let mut on_stmt = |st: &TStmt| match st {
            TStmt::Let(v, e) | TStmt::Assign(TPlace { root: v, .. }, e) => {
                let whole = match st {
                    TStmt::Assign(pl, _) => pl.path.is_empty(),
                    _ => true,
                };
                if !whole {
                    placed.borrow_mut().insert(*v);
                    return;
                }
                has_def.insert(*v);
                match &e.kind {
                    TExprKind::Local(w) => {
                        defs.push((*v, *w, key(e, *w)));
                        uses.borrow_mut().insert(key(e, *w), Use::Copy(*v));
                    }
                    _ => {
                        bad_def.insert(*v);
                    }
                }
            }
            _ => {}
        };
        let mut on_expr = |e: &TExpr| match &e.kind {
            TExprKind::Local(w) => all_reads.push((key(e, *w), *w)),
            TExprKind::Match(sc, arms) => {
                if let TExprKind::Local(w) = &sc.kind {
                    uses.borrow_mut().insert(key(sc, *w), Use::Scrut);
                    for a in arms {
                        let mut bs = vec![];
                        pat_binds(&a.pat, &mut bs);
                        for b in bs {
                            binds.insert(b, *w);
                        }
                    }
                }
            }
            TExprKind::Call { func, args, .. } => {
                for (j, a) in args.iter().enumerate() {
                    if let Some(pl) = &a.inout {
                        placed.borrow_mut().insert(pl.root);
                    } else if let TExprKind::Local(w) = &a.expr.kind {
                        uses.borrow_mut()
                            .insert(key(&a.expr, *w), Use::Arg(func.clone(), j));
                    }
                }
            }
            TExprKind::Builtin { args, .. } => {
                for a in args {
                    if let Some(pl) = &a.inout {
                        placed.borrow_mut().insert(pl.root);
                    }
                }
            }
            TExprKind::Lambda { captures, .. } => {
                placed.borrow_mut().extend(captures.iter().copied())
            }
            _ => {}
        };
        walk_block(&f.body, &mut on_expr, &mut on_stmt);
    }
    let uses = uses.into_inner();
    let placed = placed.into_inner();
    let mut cur: HashSet<LocalId> = has_def
        .iter()
        .copied()
        .filter(|v| {
            let l = &f.locals[*v];
            !l.is_param
                && !l.is_capture
                && !l.inout
                && is_enum(&l.ty)
                && !bad_def.contains(v)
                && !placed.contains(v)
                && !binds.contains_key(v)
        })
        .collect();
    loop {
        let before = cur.len();
        let borrowed = |w: LocalId, cur: &HashSet<LocalId>| {
            roots.contains(&w)
                || cur.contains(&w)
                || binds
                    .get(&w)
                    .is_some_and(|s| roots.contains(s) || cur.contains(s))
        };
        let mut drop: HashSet<LocalId> = HashSet::new();
        for (v, w, _) in &defs {
            if cur.contains(v) && !borrowed(*w, &cur) {
                drop.insert(*v);
            }
        }
        for (k, w) in &all_reads {
            if !cur.contains(w) {
                continue;
            }
            let ok = match uses.get(k) {
                Some(Use::Scrut) => true,
                Some(Use::Copy(t)) => cur.contains(t),
                Some(Use::Arg(g, j)) => {
                    p.fns.get(g).is_some_and(|gf| {
                        gf.params.get(*j).is_some_and(|&pid| !gf.locals[pid].inout)
                    }) && !owned
                        .get(g)
                        .and_then(|o| o.get(*j))
                        .copied()
                        .unwrap_or(true)
                }
                None => false,
            };
            if !ok {
                drop.insert(*w);
            }
        }
        cur.retain(|v| !drop.contains(v));
        if cur.len() == before {
            break;
        }
    }
    let transfers = defs
        .iter()
        .filter(|(v, _, _)| cur.contains(v))
        .map(|(_, _, k)| *k)
        .collect();
    (cur, transfers)
}

/// Analyse every function; returns the moves per function and the parameters passed owned.
pub fn analyze_program(
    p: &Program,
    escaping: &HashSet<String>,
) -> (
    HashMap<String, HashSet<Key>>,
    HashMap<String, Vec<bool>>,
    HashMap<String, HashMap<Key, Vec<bool>>>,
    HashMap<String, HashSet<LocalId>>,
) {
    let mut moves = HashMap::new();
    let mut restores = HashMap::new();
    let mut all: Vec<(String, FnMoves)> = vec![];
    for (name, f) in &p.fns {
        all.push((name.clone(), analyze(p, f)));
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
    let mut curs: HashMap<String, (HashSet<LocalId>, HashSet<Key>)> = HashMap::new();
    loop {
        let mut changed = false;
        for (name, _) in &all {
            let f = &p.fns[name];
            curs.insert(name.clone(), cursors(p, name, f, &owned));
        }
        for (name, fm) in &all {
            if !eligible(name) {
                continue;
            }
            let transfers = &curs[name].1;
            let f = &p.fns[name];
            for (i, &pid) in f.params.iter().enumerate() {
                // a function value's `own` mask has 32 bits
                if owned[name][i] || f.locals[pid].inout || (f.is_lambda && i >= 32) {
                    continue;
                }
                let sunk = |k: &Key, c: &Option<(String, usize)>| {
                    !transfers.contains(k)
                        && match c {
                            None => true,
                            Some((g, j)) => owned
                                .get(g)
                                .and_then(|v| v.get(*j))
                                .copied()
                                .unwrap_or(false),
                        }
                };
                let consumed = fm.sinks.iter().any(|(k, c)| k.3 == pid && sunk(k, c))
                    || fm.param_matches.iter().any(|(mk, m, binds)| {
                        *m == pid
                            && fm.movable.contains(mk)
                            && fm
                                .sinks
                                .iter()
                                .any(|(k, c)| binds.contains(&k.3) && sunk(k, c))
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
    // the final cursors, for the final ownership of every parameter
    let mut cursors_of = HashMap::new();
    for (name, f) in &p.fns {
        cursors_of.insert(name.clone(), cursors(p, name, f, &owned).0);
    }
    (moves, owned, restores, cursors_of)
}

/// `e` builds a variant of type `ty` in tail position.
/// Whether `e` builds a value of type `ty` with a payload anywhere.
fn builds(e: &TExpr, ty: &Ty) -> bool {
    let mut found = false;
    walk_expr(
        e,
        &mut |x: &TExpr| {
            if let TExprKind::Variant { args, .. } = &x.kind
                && !args.is_empty()
                && &x.ty == ty
            {
                found = true;
            }
        },
        &mut |_| {},
    );
    found
}

fn tail_builds(e: &TExpr, ty: &Ty) -> bool {
    match &e.kind {
        TExprKind::Variant { args, .. } => !args.is_empty() && &e.ty == ty,
        TExprKind::If(_, t, Some(el)) => {
            t.tail.as_ref().is_some_and(|x| tail_builds(x, ty))
                || el.tail.as_ref().is_some_and(|x| tail_builds(x, ty))
        }
        TExprKind::Block(b) => b.tail.as_ref().is_some_and(|x| tail_builds(x, ty)),
        TExprKind::Match(_, arms) => arms.iter().any(|a| tail_builds(&a.body, ty)),
        _ => false,
    }
}

/// The variables a pattern binds.
pub(crate) fn pat_binds(p: &TPat, out: &mut Vec<LocalId>) {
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
