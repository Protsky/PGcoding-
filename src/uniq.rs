//! Uniqueness hoisting for array writes in loops.
//!
//! Every `a[i] = v` (and `a[i].f += v`, ...) first makes the array unique: if another
//! reference shares it, the array is copied (copy-on-write). Inside a loop that check
//! runs on every write, and because it may call the copying code, the C compiler must
//! assume memory changed and reload everything after it.
//!
//! A loop may instead make `a` unique once, before it starts, when nothing in the loop
//! can make `a` shared again. A reference count only grows when someone obtains `a` as
//! a whole value, so it is enough that every use of `a` in the loop is one of:
//!
//! - an element read `a[i]` (possibly followed by field projections), which reads or
//!   copies an element, never the array;
//! - an element write through the place `a[i]...`, including `inout a[i]` arguments,
//!   which hand out the element's address, not the array;
//! - `a.len()`;
//! - `a.push(x)` and `a.pop()`, which keep the array unique themselves.
//!
//! Any other appearance (`let c = a`, `f(a)`, `f(inout a)`, `a = b`, a closure capture,
//! `for x in a`, `match a`, ...) leaves the per-write check in place. Closures capture by
//! value and cannot mutate captures, so code outside the function cannot reach `a`'s slot.
use crate::tir::*;
use std::collections::HashSet;

/// What a loop is made of, for the analysis: the expressions evaluated by the loop
/// (condition, bounds, invariants, iterated array) and its body.
pub struct Loop<'a> {
    pub exprs: Vec<&'a TExpr>,
    pub body: &'a TBlock,
}

/// Locals among `candidates` that `lp` writes through an element place and that it can
/// make unique once, before it starts.
pub fn hoistable(lp: &Loop, candidates: &[LocalId]) -> Vec<LocalId> {
    let mut written = HashSet::new();
    block_writes(lp.body, &mut written);
    candidates
        .iter()
        .copied()
        .filter(|id| written.contains(id))
        .filter(|&id| {
            let mut ok = true;
            for e in &lp.exprs {
                expr_ok(e, id, &mut ok);
            }
            block_ok(lp.body, id, &mut ok);
            ok
        })
        .collect()
}

/// Number of element writes in `b`, in branches and loops included (a write in a loop
/// counts twice: it may run many times).
pub fn writes(b: &TBlock) -> usize {
    fn blk(b: &TBlock, n: &mut usize) {
        for s in &b.stmts {
            match s {
                TStmt::Assign(p, e) => {
                    if matches!(p.path.first(), Some(PlaceElem::Index(_))) {
                        *n += 1;
                    }
                    ex(e, n);
                }
                TStmt::While(_, body)
                | TStmt::ForRange { body, .. }
                | TStmt::ForArray { body, .. } => {
                    let mut k = 0;
                    blk(body, &mut k);
                    *n += 2 * k;
                }
                TStmt::Let(_, e) | TStmt::Expr(e) => ex(e, n),
                _ => {}
            }
        }
        if let Some(t) = &b.tail {
            ex(t, n);
        }
    }
    fn ex(e: &TExpr, n: &mut usize) {
        match &e.kind {
            TExprKind::If(_, t, f) => {
                blk(t, n);
                if let Some(f) = f {
                    blk(f, n);
                }
            }
            TExprKind::Match(_, arms) => {
                for a in arms {
                    ex(&a.body, n);
                }
            }
            TExprKind::Block(b) => blk(b, n),
            _ => {}
        }
    }
    let mut n = 0;
    blk(b, &mut n);
    n
}

fn block_writes(b: &TBlock, out: &mut HashSet<LocalId>) {
    // element writes anywhere in the body: assignments and `inout` element arguments, in
    // branches and nested loops too (closures cannot write captured variables)
    let found = std::cell::RefCell::new(HashSet::new());
    let elem = |p: &TPlace| matches!(p.path.first(), Some(PlaceElem::Index(_)));
    walk_block(
        b,
        &mut |e| {
            if let TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } = &e.kind {
                for a in args {
                    if let Some(p) = &a.inout
                        && elem(p)
                    {
                        found.borrow_mut().insert(p.root);
                    }
                }
            }
        },
        &mut |s| {
            if let TStmt::Assign(p, _) = s
                && elem(p)
            {
                found.borrow_mut().insert(p.root);
            }
        },
    );
    out.extend(found.into_inner());
}

fn block_ok(b: &TBlock, id: LocalId, ok: &mut bool) {
    for s in &b.stmts {
        stmt_ok(s, id, ok);
    }
    if let Some(t) = &b.tail {
        expr_ok(t, id, ok);
    }
}

fn stmt_ok(s: &TStmt, id: LocalId, ok: &mut bool) {
    match s {
        TStmt::Let(_, e) | TStmt::Expr(e) => expr_ok(e, id, ok),
        TStmt::Assign(p, e) => {
            place_ok(p, id, ok);
            expr_ok(e, id, ok);
        }
        TStmt::While(c, body) => {
            expr_ok(c, id, ok);
            block_ok(body, id, ok);
        }
        TStmt::ForRange {
            lo, hi, inv, body, ..
        } => {
            expr_ok(lo, id, ok);
            expr_ok(hi, id, ok);
            for e in inv {
                expr_ok(e, id, ok);
            }
            block_ok(body, id, ok);
        }
        TStmt::ForArray { arr, body, .. } => {
            expr_ok(arr, id, ok);
            block_ok(body, id, ok);
        }
        TStmt::Return(e, _) => {
            if let Some(e) = e {
                expr_ok(e, id, ok);
            }
        }
        TStmt::Break | TStmt::Continue => {}
    }
}

/// A place rooted at `id` is fine when it goes through an element first; the index
/// expressions inside any place are checked as ordinary expressions.
fn place_ok(p: &TPlace, id: LocalId, ok: &mut bool) {
    if p.root == id && !matches!(p.path.first(), Some(PlaceElem::Index(_))) {
        *ok = false;
    }
    for el in &p.path {
        if let PlaceElem::Index(ix) = el {
            expr_ok(ix, id, ok);
        }
    }
}

fn is_local(e: &TExpr, id: LocalId) -> bool {
    matches!(e.kind, TExprKind::Local(l) if l == id)
}

fn args_ok(args: &[TArg], id: LocalId, ok: &mut bool) {
    for a in args {
        match &a.inout {
            Some(p) => place_ok(p, id, ok),
            None => expr_ok(&a.expr, id, ok),
        }
    }
}

fn expr_ok(e: &TExpr, id: LocalId, ok: &mut bool) {
    if !*ok {
        return;
    }
    match &e.kind {
        TExprKind::Local(l) => {
            if *l == id {
                *ok = false;
            }
        }
        TExprKind::Index(base, ix) => {
            if !is_local(base, id) {
                expr_ok(base, id, ok);
            }
            expr_ok(ix, id, ok);
        }
        TExprKind::Builtin { op, args } => {
            let whole = |a: &TArg| match &a.inout {
                Some(p) => p.root == id && p.path.is_empty(),
                None => is_local(&a.expr, id),
            };
            match op {
                Builtin::ArrLen | Builtin::ArrPush | Builtin::ArrPop
                    if args.first().is_some_and(whole) =>
                {
                    args_ok(&args[1..], id, ok)
                }
                _ => args_ok(args, id, ok),
            }
        }
        TExprKind::Call { args, .. } => args_ok(args, id, ok),
        TExprKind::CallValue { callee, args } => {
            expr_ok(callee, id, ok);
            for a in args {
                expr_ok(a, id, ok);
            }
        }
        TExprKind::Lambda { captures, .. } => {
            if captures.contains(&id) {
                *ok = false;
            }
        }
        TExprKind::Quant { lo, hi, body, .. } => {
            expr_ok(lo, id, ok);
            expr_ok(hi, id, ok);
            expr_ok(body, id, ok);
        }
        TExprKind::Variant { args, .. }
        | TExprKind::StructLit(args)
        | TExprKind::Tuple(args)
        | TExprKind::Array(args) => {
            for a in args {
                expr_ok(a, id, ok);
            }
        }
        TExprKind::Field(b, _)
        | TExprKind::TupleField(b, _)
        | TExprKind::ToDyn(b)
        | TExprKind::Unary(_, b)
        | TExprKind::Try(b, _)
        | TExprKind::Assert(b, _) => expr_ok(b, id, ok),
        TExprKind::Binary(_, l, r) => {
            expr_ok(l, id, ok);
            expr_ok(r, id, ok);
        }
        TExprKind::If(c, t, f) => {
            expr_ok(c, id, ok);
            block_ok(t, id, ok);
            if let Some(f) = f {
                block_ok(f, id, ok);
            }
        }
        TExprKind::Match(s, arms) => {
            expr_ok(s, id, ok);
            for a in arms {
                if let Some(g) = &a.guard {
                    expr_ok(g, id, ok);
                }
                expr_ok(&a.body, id, ok);
            }
        }
        TExprKind::Block(b) => block_ok(b, id, ok),
        TExprKind::Interp(parts) => {
            for p in parts {
                if let TPart::Expr(e) = p {
                    expr_ok(e, id, ok);
                }
            }
        }
        TExprKind::Int(_)
        | TExprKind::Float(_)
        | TExprKind::Bool(_)
        | TExprKind::Str(_)
        | TExprKind::Unit
        | TExprKind::FnRef { .. } => {}
    }
}
