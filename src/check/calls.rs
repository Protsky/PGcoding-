//! Calls: free functions, methods (impl, builtin, UFCS), constructors, builtins.

use super::*;

struct BSig {
    recv_inout: bool,
    params: Vec<Ty>,
    ret: Ty,
    bounds: Vec<(Ty, &'static str)>,
}

impl Checker {
    pub(super) fn check_call_expr(
        &mut self,
        callee: &Expr,
        args: &[Arg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Result<TExpr> {
        if let ExprKind::Ident(name) = &callee.kind {
            if self.lookup_var(name).is_none() {
                return self.call_by_name(name, args, span, callee.span, expected);
            }
        }
        if let ExprKind::Field { base, name } = &callee.kind {
            if let ExprKind::Ident(alias) = &base.kind {
                if self.lookup_var(alias).is_none() && self.m().imports.contains_key(alias) {
                    return self.call_by_name(
                        &format!("{}.{}", alias, name),
                        args,
                        span,
                        callee.span,
                        expected,
                    );
                }
            }
        }
        self.call_value(callee, args, span)
    }

    fn call_value(&mut self, callee: &Expr, args: &[Arg], span: Span) -> Result<TExpr> {
        let c = self.check_expr(callee, None)?;
        let ct = self.resolve(&c.ty);
        let (ps, r) = match ct {
            Ty::Fn(ps, r) => (ps, *r),
            Ty::Var(_) => {
                let ps: Vec<Ty> = args.iter().map(|_| self.fresh()).collect();
                let r = self.fresh();
                self.unify(&c.ty, &Ty::Fn(ps.clone(), Box::new(r.clone())));
                (ps, r)
            }
            t => {
                return Err(err(
                    callee.span,
                    "E0330",
                    format!("`{}` is not a function", self.zonk(&t)),
                ));
            }
        };
        if ps.len() != args.len() {
            return Err(err(
                span,
                "E0331",
                format!(
                    "this function takes {} argument(s), {} given",
                    ps.len(),
                    args.len()
                ),
            ));
        }
        let mut targs = Vec::new();
        for (a, p) in args.iter().zip(ps.iter()) {
            if a.inout {
                return Err(err(
                    a.expr.span,
                    "E0332",
                    "function values cannot take `inout` arguments",
                ));
            }
            let te = self.check_expr(&a.expr, Some(p))?;
            self.expect_ty(p, &te.ty, a.expr.span, "argument")?;
            targs.push(te);
        }
        Ok(self.mk(
            TExprKind::CallValue {
                callee: Box::new(c),
                args: targs,
            },
            r,
            span,
        ))
    }

    fn call_by_name(
        &mut self,
        name: &str,
        args: &[Arg],
        span: Span,
        callee_span: Span,
        expected: Option<&Ty>,
    ) -> Result<TExpr> {
        if name == "expect_panic" && !self.in_test && self.lookup_var(name).is_none() {
            return Err(err(
                callee_span,
                "E0327",
                "`expect_panic` can only be used in a `test` block",
            )
            .help("a program handles failure with `Result`; a test checks that a panic happens with `expect_panic(fn() { ... })`"));
        }
        // builtin free functions
        match name {
            "panic" => {
                let a = self.plain_args(args, &[Ty::Str], span, "panic")?;
                return Ok(self.mk(
                    TExprKind::Builtin {
                        op: Builtin::Panic,
                        args: a,
                    },
                    Ty::Never,
                    span,
                ));
            }
            // the prelude's text of any value (no `Show` bound: functions show as `<fn>`),
            // for panic messages of generic code such as `Result.unwrap`
            "__show_any" => {
                let t = self.fresh();
                let mut a = self.plain_args(args, &[t], span, "__show_any")?;
                let x = a.remove(0).expr;
                return Ok(self.mk(TExprKind::Interp(vec![TPart::Expr(x)]), Ty::Str, span));
            }
            // `black_box(x)`: the optimizer must assume `x` is used (for benchmarks)
            "black_box" if self.lookup_var(name).is_none() && self.resolve_fn(name).is_none() => {
                let t = self.fresh();
                let a = self.plain_args(args, &[t.clone()], span, name)?;
                return Ok(self.mk(
                    TExprKind::Builtin {
                        op: Builtin::BlackBox,
                        args: a,
                    },
                    t,
                    span,
                ));
            }
            // the prelude's `checked_add` and the like, unless a local or another
            // function hides them: compiled inline, with no call and no frame
            "checked_add" | "checked_sub" | "checked_mul"
                if self.lookup_var(name).is_none()
                    && self.resolve_fn(name).as_deref() == Some(&*format!("std.{name}")) =>
            {
                let a = self.plain_args(args, &[Ty::Int, Ty::Int], span, name)?;
                let op = match name {
                    "checked_add" => Builtin::IntCheckedAdd,
                    "checked_sub" => Builtin::IntCheckedSub,
                    _ => Builtin::IntCheckedMul,
                };
                return Ok(self.mk(TExprKind::Builtin { op, args: a }, opt_ty(Ty::Int), span));
            }
            "todo" => {
                let a = self.plain_args(args, &[], span, "todo")?;
                return Ok(self.mk(
                    TExprKind::Builtin {
                        op: Builtin::Todo,
                        args: a,
                    },
                    Ty::Never,
                    span,
                ));
            }
            "__catch_panic" => {
                let f = Ty::Fn(vec![], Box::new(Ty::Unit));
                let a = self.plain_args(args, &[f], span, name)?;
                return Ok(self.mk(
                    TExprKind::Builtin {
                        op: Builtin::CatchPanic,
                        args: a,
                    },
                    opt_ty(Ty::Str),
                    span,
                ));
            }
            "chr" => {
                let a = self.plain_args(args, &[Ty::Int], span, "chr")?;
                return Ok(self.mk(
                    TExprKind::Builtin {
                        op: Builtin::StrFromChar,
                        args: a,
                    },
                    Ty::Str,
                    span,
                ));
            }
            "__par_map" | "__par_map_io" | "__threads_io" => {
                let io = name != "__par_map";
                let t = self.fresh();
                let u = self.fresh();
                let mut ps = vec![t.clone()];
                if io {
                    ps.insert(0, Ty::Io);
                }
                let mut tys = vec![Ty::Array(Box::new(t)), Ty::Fn(ps, Box::new(u.clone()))];
                if io {
                    tys.insert(0, Ty::Io);
                }
                let a = self.plain_args(args, &tys, span, "par_map")?;
                let op = if name == "__threads_io" {
                    Builtin::ThreadsIo
                } else if io {
                    Builtin::ParMapIo
                } else {
                    Builtin::ParMap
                };
                return Ok(self.mk(
                    TExprKind::Builtin { op, args: a },
                    Ty::Array(Box::new(u)),
                    span,
                ));
            }
            "__tasks_all" | "__tasks_race" => {
                let t = self.fresh();
                let f = Ty::Fn(vec![Ty::Io], Box::new(t.clone()));
                let tys = [Ty::Io, Ty::Array(Box::new(f))];
                let a = self.plain_args(args, &tys, span, name)?;
                let (op, rt) = if name == "__tasks_all" {
                    (Builtin::TasksAll, Ty::Array(Box::new(t)))
                } else {
                    (Builtin::TasksRace, t)
                };
                return Ok(self.mk(TExprKind::Builtin { op, args: a }, rt, span));
            }
            "__timeout" => {
                let t = self.fresh();
                let tys = [Ty::Io, Ty::Int, Ty::Fn(vec![Ty::Io], Box::new(t.clone()))];
                let a = self.plain_args(args, &tys, span, name)?;
                let rt = Ty::Adt("std.Option".into(), vec![t]);
                return Ok(self.mk(
                    TExprKind::Builtin {
                        op: Builtin::Timeout,
                        args: a,
                    },
                    rt,
                    span,
                ));
            }
            "__par2" => {
                let a1 = self.fresh();
                let b1 = self.fresh();
                let tys = [
                    Ty::Fn(vec![], Box::new(a1.clone())),
                    Ty::Fn(vec![], Box::new(b1.clone())),
                ];
                let a = self.plain_args(args, &tys, span, "par")?;
                return Ok(self.mk(
                    TExprKind::Builtin {
                        op: Builtin::Par2,
                        args: a,
                    },
                    Ty::Tuple(vec![a1, b1]),
                    span,
                ));
            }
            "assert" => {
                if args.len() != 1 || args[0].inout {
                    return Err(err(span, "E0331", "`assert` takes one Bool argument"));
                }
                let c = self.check_expr(&args[0].expr, Some(&Ty::Bool))?;
                self.expect_ty(&Ty::Bool, &c.ty, args[0].expr.span, "assertion")?;
                let text = expr_text(&args[0].expr);
                return Ok(self.mk(TExprKind::Assert(Box::new(c), text), Ty::Unit, span));
            }
            _ => {}
        }
        if let Some(vq) = self.resolve_variant(name) {
            return self.construct_variant(&vq, args, span, expected);
        }
        if let Some(fq) = self.resolve_fn(name) {
            return self.call_sig(&fq, None, args, span, expected);
        }
        // fall back to the generic unknown-name diagnostic
        match self.check_ident(name, callee_span, None) {
            Err(d) => Err(d),
            Ok(_) => Err(err(
                callee_span,
                "E0330",
                format!("`{}` cannot be called", name),
            )),
        }
    }

    fn plain_args(
        &mut self,
        args: &[Arg],
        tys: &[Ty],
        span: Span,
        what: &str,
    ) -> Result<Vec<TArg>> {
        if args.len() != tys.len() {
            return Err(err(
                span,
                "E0331",
                format!(
                    "`{}` takes {} argument(s), {} given",
                    what,
                    tys.len(),
                    args.len()
                ),
            ));
        }
        let mut out = Vec::new();
        for (a, t) in args.iter().zip(tys.iter()) {
            if a.inout {
                return Err(err(
                    a.expr.span,
                    "E0332",
                    format!("`{}` does not take `inout` arguments", what),
                ));
            }
            let te = self.check_expr(&a.expr, Some(t))?;
            self.expect_ty(t, &te.ty, a.expr.span, "argument")?;
            out.push(TArg {
                expr: te,
                inout: None,
            });
        }
        Ok(out)
    }

    fn construct_variant(
        &mut self,
        vq: &str,
        args: &[Arg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Result<TExpr> {
        let (eq, idx) = self.variants[vq].clone();
        let info = self.enums[&eq].clone();
        let fields = &info.variants[idx].1;
        if fields.len() != args.len() {
            return Err(err(
                span,
                "E0317",
                format!(
                    "variant `{}` takes {} argument(s), {} given",
                    info.variants[idx].0,
                    fields.len(),
                    args.len()
                ),
            ));
        }
        let targs: Vec<Ty> = info.type_params.iter().map(|_| self.fresh()).collect();
        let ty = Ty::Adt(eq.clone(), targs.clone());
        if let Some(ex) = expected {
            let _ = self.unify(ex, &ty);
        }
        let sub: HashMap<String, Ty> = info.type_params.iter().cloned().zip(targs).collect();
        let mut out = Vec::new();
        for (a, ft) in args.iter().zip(fields.iter()) {
            if a.inout {
                return Err(err(
                    a.expr.span,
                    "E0332",
                    "constructors do not take `inout` arguments",
                ));
            }
            let ft = ft.subst(&sub);
            let te = self.check_expr(&a.expr, Some(&ft))?;
            self.expect_ty(&ft, &te.ty, a.expr.span, "constructor argument")?;
            out.push(te);
        }
        Ok(self.mk(
            TExprKind::Variant {
                index: idx,
                args: out,
            },
            ty,
            span,
        ))
    }

    /// Rebuild a read expression from a place.
    pub(super) fn place_expr(&mut self, p: &TPlace) -> TExpr {
        let root_ty = self.ctx().locals[p.root].ty.clone();
        let mut e = self.mk(TExprKind::Local(p.root), root_ty, p.span);
        for el in &p.path {
            let bt = self.resolve(&e.ty);
            e = match el {
                PlaceElem::Field(i) => {
                    let ft = match &bt {
                        Ty::Adt(n, args) => {
                            let s = self.structs[n].clone();
                            let sub: HashMap<String, Ty> = s
                                .type_params
                                .iter()
                                .cloned()
                                .zip(args.iter().cloned())
                                .collect();
                            s.fields[*i].1.subst(&sub)
                        }
                        _ => unreachable!(),
                    };
                    self.mk(TExprKind::Field(Box::new(e), *i), ft, p.span)
                }
                PlaceElem::TupleField(i) => {
                    let t = match &bt {
                        Ty::Tuple(ts) => ts[*i].clone(),
                        _ => unreachable!(),
                    };
                    self.mk(TExprKind::TupleField(Box::new(e), *i), t, p.span)
                }
                PlaceElem::Index(ix) => {
                    let t = match &bt {
                        Ty::Array(t) => (**t).clone(),
                        _ => unreachable!(),
                    };
                    self.mk(
                        TExprKind::Index(Box::new(e), Box::new(ix.clone())),
                        t,
                        p.span,
                    )
                }
            };
        }
        e
    }

    /// The prefixes of place `p` that end in a struct field declared with a refinement type,
    /// with the refinements and a description: writing through `p` must keep each true.
    pub(super) fn place_refinements(&mut self, p: &TPlace) -> Vec<(TPlace, Vec<String>, String)> {
        let mut out = Vec::new();
        let mut ty = self.ctx().locals[p.root].ty.clone();
        for (k, el) in p.path.iter().enumerate() {
            let bt = self.resolve(&ty);
            ty = match (el, &bt) {
                (PlaceElem::Field(i), Ty::Adt(n, args)) => {
                    let Some(s) = self.structs.get(n).cloned() else {
                        break;
                    };
                    let sub: HashMap<String, Ty> = s
                        .type_params
                        .iter()
                        .cloned()
                        .zip(args.iter().cloned())
                        .collect();
                    let fname = s.fields[*i].0.clone();
                    let ft = s.fields[*i].1.subst(&sub);
                    if let Some(rs) = self.field_refine.get(&(n.clone(), fname.clone())).cloned() {
                        let prefix = TPlace {
                            root: p.root,
                            path: p.path[..=k].to_vec(),
                            ty: ft.clone(),
                            span: p.span,
                        };
                        out.push((prefix, rs, format!("field `{}`", fname)));
                    }
                    ft
                }
                (PlaceElem::TupleField(i), Ty::Tuple(ts)) => ts[*i].clone(),
                (PlaceElem::Index(_), Ty::Array(e)) => (**e).clone(),
                _ => break,
            };
        }
        out
    }

    /// `e`, followed by a check of every refined field it may have changed through an
    /// `inout` place: `{ let $r = e; check(field); ...; $r }`.
    pub(super) fn recheck_places(
        &mut self,
        e: TExpr,
        places: &[TPlace],
        span: Span,
    ) -> Result<TExpr> {
        let mut checks = Vec::new();
        for p in places {
            checks.extend(self.place_refinements(p));
        }
        if checks.is_empty() || e.ty == Ty::Never {
            return Ok(e);
        }
        let ty = e.ty.clone();
        self.push_scope();
        self.decl_span = span;
        let id = self.new_local("$changed", ty.clone(), false);
        let mut stmts = vec![TStmt::Let(id, e)];
        let r = self.refine_stmts(&checks, span, &mut stmts);
        self.pop_scope();
        r?;
        let tail = self.mk(TExprKind::Local(id), ty.clone(), span);
        Ok(self.mk(
            TExprKind::Block(TBlock {
                stmts,
                tail: Some(Box::new(tail)),
                ty: ty.clone(),
            }),
            ty,
            span,
        ))
    }

    /// Statements checking each refined place again after a write through it. An index on
    /// the way to the field is evaluated a second time, so it must be a variable or a literal.
    pub(super) fn refine_stmts(
        &mut self,
        checks: &[(TPlace, Vec<String>, String)],
        span: Span,
        stmts: &mut Vec<TStmt>,
    ) -> Result<()> {
        for (p, rs, subject) in checks {
            for el in &p.path {
                if let PlaceElem::Index(ix) = el {
                    if !matches!(ix.kind, TExprKind::Local(_) | TExprKind::Int(_)) {
                        return Err(err(
                            ix.span,
                            "E0368",
                            format!("this changes {} of a refinement type through a computed index", subject),
                        )
                        .help("bind the index to a `let` first, so the field can be checked again after the change"));
                    }
                }
            }
            let read = self.place_expr(p);
            let c = self.refine_value(rs, read, p.ty.clone(), span, subject)?;
            stmts.push(TStmt::Expr(c));
        }
        Ok(())
    }

    /// Convert an already-checked receiver expression into a mutable place.
    fn expr_to_place(&mut self, e: &TExpr) -> Result<TPlace> {
        match &e.kind {
            TExprKind::Local(id) => {
                let l = self.ctx().locals[*id].clone();
                if !l.mutable {
                    let mut d = err(
                        e.span,
                        "E0310",
                        format!("cannot call a mutating method on `{}`", l.name),
                    );
                    d = if l.is_param {
                        d.help("declare the parameter `inout` to modify the caller's value")
                    } else if l.is_capture {
                        d.help("captured variables are read-only copies")
                    } else {
                        d.help(format!("declare it with `var {}`", l.name)).fix(
                            crate::diag::Fix::Keyword {
                                at: l.span,
                                from: "let",
                                to: "var",
                                name: l.name.clone(),
                            },
                        )
                    };
                    return Err(d);
                }
                Ok(TPlace {
                    root: *id,
                    path: vec![],
                    ty: e.ty.clone(),
                    span: e.span,
                })
            }
            TExprKind::Field(b, i) => {
                let mut p = self.expr_to_place(b)?;
                p.path.push(PlaceElem::Field(*i));
                p.ty = e.ty.clone();
                Ok(p)
            }
            TExprKind::TupleField(b, i) => {
                let mut p = self.expr_to_place(b)?;
                p.path.push(PlaceElem::TupleField(*i));
                p.ty = e.ty.clone();
                Ok(p)
            }
            TExprKind::Index(b, ix) => {
                let mut p = self.expr_to_place(b)?;
                p.path.push(PlaceElem::Index((**ix).clone()));
                p.ty = e.ty.clone();
                Ok(p)
            }
            _ => Err(err(
                e.span,
                "E0313",
                "a mutating method needs a variable, field or element, not a temporary value",
            )
            .help("store the value in a `var` first")),
        }
    }

    fn check_exclusive(&mut self, args: &[TArg]) -> Result<()> {
        let mut roots: Vec<(LocalId, Span)> = Vec::new();
        for a in args {
            if let Some(p) = &a.inout {
                if let Some((_, _)) = roots.iter().find(|(r, _)| *r == p.root) {
                    return Err(err(
                        p.span,
                        "E0323",
                        "the same variable is passed as `inout` twice",
                    )
                    .help("an `inout` argument must be the only access to its variable during the call (law of exclusivity)"));
                }
                roots.push((p.root, p.span));
            }
        }
        // no other argument may modify an `inout` argument's variable: it would be
        // evaluated before the call and silently change what the call receives
        for (r, _) in &roots {
            for a in args {
                if let Some(sp) = writes_local(&a.expr, *r) {
                    let name = self.ctx().locals[*r].name.clone();
                    return Err(err(
                        sp,
                        "E0323",
                        format!("`{name}` is passed as `inout` and modified by another argument of the same call"),
                    )
                    .help(format!("compute the value into a `let` before the call, then pass `&{name}`")));
                }
                if let Some(p) = &a.inout {
                    for el in &p.path {
                        if let PlaceElem::Index(ix) = el {
                            if let Some(sp) = writes_local(ix, *r) {
                                let name = self.ctx().locals[*r].name.clone();
                                return Err(err(
                                    sp,
                                    "E0323",
                                    format!("`{name}` is passed as `inout` and modified by another argument of the same call"),
                                )
                                .help(format!("compute the index into a `let` before the call, then pass `&{name}[i]`")));
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn call_sig(
        &mut self,
        fq: &str,
        recv: Option<TExpr>,
        args: &[Arg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Result<TExpr> {
        let sig = self.sigs[fq].clone();
        if !self.visible(fq, sig.public, &sig.module) {
            return Err(err(
                span,
                "E0201",
                format!("function `{}` is private to its module", short(fq)),
            )
            .help("mark it `pub` in its module"));
        }
        let nrecv = recv.is_some() as usize;
        if sig.params.len() != args.len() + nrecv {
            return Err(err(
                span,
                "E0331",
                format!(
                    "`{}` takes {} argument(s), {} given",
                    short(fq),
                    sig.params.len() - nrecv,
                    args.len()
                ),
            ));
        }
        let sub: HashMap<String, Ty> = sig
            .type_params
            .iter()
            .map(|(n, _)| (n.clone(), self.fresh()))
            .collect();
        if let Some(st) = self.force_self.take() {
            if let Some(v) = sub.get("Self") {
                let v = v.clone();
                self.unify(&v, &st);
            }
        }
        // `Type[A, B].f()`: the impl's type parameters come first
        if let Some(tys) = self.force_targs.take() {
            for ((n, _), t) in sig.type_params.iter().zip(tys) {
                let v = sub[n].clone();
                self.unify(&v, &t);
            }
        }
        let targs: Vec<Ty> = sig
            .type_params
            .iter()
            .map(|(n, _)| sub[n].clone())
            .collect();
        let ret = sig.ret.subst(&sub);
        if let Some(ex) = expected {
            let snapshot = self.vars.clone();
            if !self.unify(ex, &ret) {
                self.vars = snapshot;
            }
        }
        let mut targ_list = Vec::new();
        if let Some(r) = recv {
            let (_, pt, inout) = &sig.params[0];
            let pt = pt.subst(&sub);
            if !self.unify(&pt, &r.ty) {
                let e = self.zonk(&pt);
                let a = self.zonk(&r.ty);
                let (es, as_) = (e.to_string(), a.to_string());
                let mut d = err(
                    r.span,
                    "E0300",
                    format!("method receiver: expected `{}`, found `{}`", es, as_),
                );
                if es.starts_with('[') && as_.starts_with("std.Iter[") {
                    d = d.help("this method takes an array, not an iterator: call it on the array itself (drop `.iter()`), or collect first with `.to_array()`");
                }
                return Err(d);
            }
            if *inout {
                let p = self.expr_to_place(&r)?;
                targ_list.push(TArg {
                    expr: r,
                    inout: Some(p),
                });
            } else {
                targ_list.push(TArg {
                    expr: r,
                    inout: None,
                });
            }
        }
        for (a, (pname, pt, inout)) in args.iter().zip(sig.params.iter().skip(nrecv)) {
            let pt = pt.subst(&sub);
            if *inout && !a.inout {
                let mut d = err(
                    a.expr.span,
                    "E0324",
                    format!(
                        "parameter `{}` is `inout`: pass `&{}`",
                        pname,
                        expr_text(&a.expr)
                    ),
                )
                .help("mutation is always visible at the call site");
                // a plain variable starts at its span; other expressions may not
                if matches!(a.expr.kind, ExprKind::Ident(_)) {
                    d = d.fix(crate::diag::Fix::Insert {
                        at: a.expr.span,
                        text: "&".into(),
                    });
                }
                return Err(d);
            }
            if !*inout && a.inout {
                return Err(err(
                    a.expr.span,
                    "E0324",
                    format!("parameter `{}` is not `inout`; remove the `&`", pname),
                ));
            }
            if *inout {
                let p = self.check_place(&a.expr, true)?;
                self.expect_ty(
                    &pt,
                    &p.ty.clone(),
                    a.expr.span,
                    &format!("argument `{}`", pname),
                )?;
                let e = self.place_expr(&p);
                targ_list.push(TArg {
                    expr: e,
                    inout: Some(p),
                });
            } else {
                let te = self.check_expr(&a.expr, Some(&pt))?;
                self.expect_ty(&pt, &te.ty, a.expr.span, &format!("argument `{}`", pname))?;
                targ_list.push(TArg {
                    expr: te,
                    inout: None,
                });
            }
        }
        self.check_exclusive(&targ_list)?;
        for (n, bs) in &sig.type_params {
            for b in bs {
                self.require_bound(&sub[n].clone(), b, span)?;
            }
        }
        if self.lemma_fns.contains(fq)
            && self
                .ctxs
                .last()
                .is_some_and(|c| c.name == fq && c.decreases.is_empty())
        {
            return Err(err(
                span,
                "E0367",
                format!("recursive lemma `{}` needs a `decreases` clause", short(fq)),
            )
            .help("without a measure, the recursive call would assume what the lemma is proving"));
        }
        let changed: Vec<TPlace> = targ_list.iter().filter_map(|a| a.inout.clone()).collect();
        if self
            .ctxs
            .last()
            .is_some_and(|c| c.name == fq && !c.decreases.is_empty())
        {
            let call = self.decreasing_call(fq, targs, targ_list, &sig, ret, span)?;
            return self.recheck_places(call, &changed, span);
        }
        let call = self.mk(
            TExprKind::Call {
                func: fq.to_string(),
                targs,
                args: targ_list,
            },
            ret,
            span,
        );
        self.recheck_places(call, &changed, span)
    }

    /// A recursive call of a function with `decreases m`: the arguments are bound to the
    /// parameter names, `m` is evaluated over them and must be below its value on entry,
    /// which must be non-negative (lexicographically for `decreases a, b`).
    fn decreasing_call(
        &mut self,
        fq: &str,
        targs: Vec<Ty>,
        args: Vec<TArg>,
        sig: &FnSig,
        ret: Ty,
        span: Span,
    ) -> Result<TExpr> {
        let measures = self.ctxs.last().unwrap().decreases.clone();
        let mut stmts = Vec::new();
        let mut new_args = Vec::new();
        self.push_scope();
        self.decl_span = span;
        for (i, a) in args.into_iter().enumerate() {
            let t = a.expr.ty.clone();
            let id = self.new_local(&sig.params[i].0, t.clone(), false);
            stmts.push(TStmt::Let(id, a.expr.clone()));
            if a.inout.is_some() {
                new_args.push(a);
            } else {
                let sp = a.expr.span;
                new_args.push(TArg {
                    expr: self.mk(TExprKind::Local(id), t, sp),
                    inout: None,
                });
            }
        }
        let mut news = Vec::new();
        for (d, _) in &measures {
            match self.check_expr(d, Some(&Ty::Int)) {
                Ok(m) => news.push(m),
                Err(e) => {
                    self.pop_scope();
                    return Err(e);
                }
            }
        }
        self.pop_scope();
        let mut mids = Vec::new();
        for m in news {
            let mid = self.new_local("$m", Ty::Int, false);
            stmts.push(TStmt::Let(mid, m));
            mids.push(mid);
        }
        // lexicographic: some component drops below a non-negative entry value, the earlier
        // ones staying equal
        let bin = |c: &mut Self, op, a: TExpr, b: TExpr| {
            c.mk(
                TExprKind::Binary(op, Box::new(a), Box::new(b)),
                Ty::Bool,
                span,
            )
        };
        let local = |c: &mut Self, id| c.mk(TExprKind::Local(id), Ty::Int, span);
        let mut cond: Option<TExpr> = None;
        for (k, (_, dec)) in measures.iter().enumerate().rev() {
            let zero = self.mk(TExprKind::Int(0), Ty::Int, span);
            let (e0, m2, e1) = (local(self, *dec), local(self, mids[k]), local(self, *dec));
            let ge = bin(self, BinOp::Le, zero, e0);
            let lt = bin(self, BinOp::Lt, m2, e1);
            let drop = bin(self, BinOp::And, ge, lt);
            cond = Some(match cond {
                None => drop,
                Some(rest) => {
                    let (m3, e2) = (local(self, mids[k]), local(self, *dec));
                    let same = bin(self, BinOp::Eq, m3, e2);
                    let keep = bin(self, BinOp::And, same, rest);
                    bin(self, BinOp::Or, drop, keep)
                }
            });
        }
        let cond = cond.unwrap();
        let texts: Vec<String> = measures.iter().map(|(d, _)| expr_text(d)).collect();
        let text = format!("decreases {}", texts.join(", "));
        stmts.push(TStmt::Expr(self.mk(
            TExprKind::Assert(Box::new(cond), text),
            Ty::Unit,
            span,
        )));
        let call = self.mk(
            TExprKind::Call {
                func: fq.to_string(),
                targs,
                args: new_args,
            },
            ret.clone(),
            span,
        );
        Ok(self.mk(
            TExprKind::Block(TBlock {
                stmts,
                tail: Some(Box::new(call)),
                ty: ret.clone(),
            }),
            ret,
            span,
        ))
    }

    pub(super) fn check_method(
        &mut self,
        recv: &Expr,
        name: &str,
        args: &[Arg],
        span: Span,
        expected: Option<&Ty>,
    ) -> Result<TExpr> {
        if let Some(r) = self.try_fuse_method(recv, name, args, span) {
            return r;
        }
        if let ExprKind::Ident(alias) = &recv.kind {
            if self.lookup_var(alias).is_none() && self.m().imports.contains_key(alias) {
                return self.call_by_name(
                    &format!("{}.{}", alias, name),
                    args,
                    span,
                    span,
                    expected,
                );
            }
        }
        // type-qualified variant constructor: `Tree.Node(l, v, r)`
        if let Some(path) = self.type_path(recv) {
            let full = format!("{}.{}", path, name);
            if self.resolve_variant(&full).is_some() {
                return self.call_by_name(&full, args, span, span, expected);
            }
        }
        // static trait method on a type parameter: `T.default()`
        if let ExprKind::Ident(tname) = &recv.kind {
            let bounds = self.ctxs.last().and_then(|c| {
                c.type_params
                    .iter()
                    .find(|(n, _)| n == tname)
                    .map(|(_, bs)| bs.clone())
            });
            if let (None, Some(bounds)) = (self.lookup_var(tname), bounds) {
                for b in &bounds {
                    let fq = format!("{}.{}", trait_qname(b), name);
                    if self.trait_methods.contains(&fq) {
                        self.force_self = Some(Ty::Param(tname.clone()));
                        let r = self.call_sig(&fq, None, args, span, expected);
                        self.force_self = None;
                        return r;
                    }
                }
                return Err(err(
                    span,
                    "E0333",
                    format!("no bound of `{}` has a function `{}`", tname, name),
                )
                .help(format!(
                    "bound `{}` by a trait that declares `fn {}(...)`",
                    tname, name
                )));
            }
        }
        // `Float.from_bits(n)`: the double whose IEEE 754 bits are `n`
        if let ExprKind::Ident(tname) = &recv.kind {
            if tname == "Float" && name == "from_bits" && self.lookup_var(tname).is_none() {
                let a = self.plain_args(args, &[Ty::Int], span, "Float.from_bits")?;
                return Ok(self.mk(
                    TExprKind::Builtin {
                        op: Builtin::FloatFromBits,
                        args: a,
                    },
                    Ty::Float,
                    span,
                ));
            }
        }
        // static method of a primitive type: `Int.default()`
        if let ExprKind::Ident(tname) = &recv.kind {
            let prim = matches!(tname.as_str(), "Int" | "Float" | "Bool" | "Str")
                || crate::tir::IntW::from_name(tname).is_some();
            if prim && self.lookup_var(tname).is_none() {
                if let Some(fq) = self
                    .methods
                    .get(&(tname.clone(), name.to_string()))
                    .cloned()
                {
                    return self.call_sig(&fq, None, args, span, expected);
                }
            }
        }
        // static method with explicit type arguments: `Page[User].from_json(j)`
        if let ExprKind::TypeApp {
            name: tname,
            args: targs,
        } = &recv.kind
        {
            let value = self.lookup_var(tname).is_some() || self.consts_has(tname);
            if !value {
                let Some(tq) = self.resolve_name(tname, &|q| self.typedefs.contains_key(q)) else {
                    return Err(err(span, "E0309", format!("unknown type `{}`", tname)));
                };
                let want = self.type_param_count(&tq);
                if targs.len() != want {
                    return Err(err(
                        span,
                        "E0202",
                        format!(
                            "type `{}` takes {} type argument(s), {} given",
                            tname,
                            want,
                            targs.len()
                        ),
                    ));
                }
                let tps = self.cur_type_params();
                let tys = targs
                    .iter()
                    .map(|t| self.resolve_ty(t, &tps))
                    .collect::<Result<Vec<_>>>()?;
                let Some(fq) = self.methods.get(&(tq.clone(), name.to_string())).cloned() else {
                    return Err(err(
                        span,
                        "E0333",
                        format!("type `{}` has no function `{}`", tname, name),
                    ));
                };
                self.force_targs = Some(tys);
                let r = self.call_sig(&fq, None, args, span, expected);
                self.force_targs = None;
                return r;
            }
        }
        // `Self.func(args)` in an `impl`: the implementing type, with its type arguments
        if let ExprKind::Ident(tname) = &recv.kind {
            if tname == "Self" && self.lookup_var(tname).is_none() {
                let alias = self.self_alias.clone();
                if let Some(tq) = alias.as_ref().and_then(crate::tir::ty_key) {
                    let targs = match alias {
                        Some(Ty::Adt(_, a)) => a,
                        _ => vec![],
                    };
                    let Some(fq) = self.methods.get(&(tq.clone(), name.to_string())).cloned()
                    else {
                        return Err(err(
                            span,
                            "E0333",
                            format!("type `{}` has no function `{}`", short(&tq), name),
                        ));
                    };
                    self.force_targs = Some(targs);
                    let r = self.call_sig(&fq, None, args, span, expected);
                    self.force_targs = None;
                    return r;
                }
            }
        }
        // static method: `Type.func(args)`
        if let ExprKind::Ident(tname) = &recv.kind {
            if self.lookup_var(tname).is_none() && !self.m().imports.contains_key(tname) {
                if let Some(tq) = self.resolve_name(tname, &|q| self.typedefs.contains_key(q)) {
                    if let Some(fq) = self.methods.get(&(tq.clone(), name.to_string())).cloned() {
                        return self.call_sig(&fq, None, args, span, expected);
                    }
                    return Err(err(
                        span,
                        "E0333",
                        format!("type `{}` has no function `{}`", tname, name),
                    ));
                }
            }
        }
        // module-qualified static method: `geo.Vec2.new(...)`
        if let ExprKind::Field { base, name: tname } = &recv.kind {
            if let ExprKind::Ident(alias) = &base.kind {
                if self.lookup_var(alias).is_none() {
                    if let Some(target) = self.m().imports.get(alias).cloned() {
                        let tq = format!("{}.{}", target, tname);
                        if self.typedefs.contains_key(&tq) {
                            if let Some(fq) = self.methods.get(&(tq, name.to_string())).cloned() {
                                return self.call_sig(&fq, None, args, span, expected);
                            }
                        }
                    }
                }
            }
        }
        // an array literal whose method gives back an array of the same type takes the
        // expected type: `let k: [UInt8] = [11].repeat(3)`
        let recv_expect = match expected {
            Some(t @ Ty::Array(_))
                if matches!(recv.kind, ExprKind::Array(_))
                    && matches!(
                        name,
                        "repeat" | "concat" | "slice" | "reversed" | "sorted" | "take" | "skip"
                    ) =>
            {
                Some(t.clone())
            }
            _ => None,
        };
        let r = self.check_expr(recv, recv_expect.as_ref())?;
        let rt = self.zonk(&r.ty);
        if let Some(k) = ty_key(&rt) {
            if let Some(fq) = self.methods.get(&(k, name.to_string())).cloned() {
                return self.call_sig(&fq, Some(r), args, span, expected);
            }
        }
        // a method of a trait object
        if let Ty::Dyn(k) = &rt {
            let fq = format!("{}.{}", trait_qname(k), name);
            if self.trait_methods.contains(&fq) {
                return self.call_sig(&fq, Some(r), args, span, expected);
            }
        }
        // a method of a trait the type parameter is bounded by
        if let Ty::Param(p) = &rt {
            let bounds: Vec<String> = self
                .ctxs
                .last()
                .and_then(|c| {
                    c.type_params
                        .iter()
                        .find(|(n, _)| n == p)
                        .map(|(_, bs)| bs.clone())
                })
                .unwrap_or_default();
            let mut keys = bounds.clone();
            if bounds.iter().any(|b| b == "Ord" || b == "Hash") {
                keys.push("Eq".into());
            }
            for b in keys {
                let fq = format!("{}.{}", trait_qname(&b), name);
                if self.trait_methods.contains(&fq) {
                    return self.call_sig(&fq, Some(r), args, span, expected);
                }
            }
        }
        if let Ty::Adt(n, _) = &rt {
            // a struct field holding a function: `s.f(x)`
            if let Some(s) = self.structs.get(n).cloned() {
                if s.fields.iter().any(|(f, _)| f == name) {
                    let fe = Expr {
                        span,
                        kind: ExprKind::Field {
                            base: Box::new(recv.clone()),
                            name: name.to_string(),
                        },
                    };
                    return self.call_value(&fe, args, span);
                }
            }
        }
        if let Some(op) = builtin_for(&rt, name) {
            return self.check_builtin(op, r, &rt, args, span);
        }
        // methods of the built-in traits, derived for every type that satisfies them
        let derived = match name {
            "eq" => Some("Eq"),
            "cmp" => Some("Ord"),
            "show" => Some("Show"),
            "hash" => Some("Hash"),
            _ => None,
        };
        if let Some(b) = derived {
            if !matches!(rt, Ty::Var(_)) && self.satisfies(&rt, b) {
                let fq = format!("std.{}.{}", b, name);
                return self.call_sig(&fq, Some(r), args, span, expected);
            }
        }
        // methods of `Str` written in the prelude as `__str_NAME(s: Str, ...)`
        if rt == Ty::Str {
            let fq = format!("std.__str_{name}");
            if self.sigs.contains_key(&fq) {
                return self.call_sig(&fq, Some(r), args, span, expected);
            }
        }
        if let Some(mut fq) = self.resolve_fn(name) {
            // a function of the program whose first parameter cannot take the receiver
            // leaves method syntax to the prelude's function of that name (`xs.get(i)`
            // next to the program's own `fn get(k: Str)`)
            let std_fq = format!("std.{name}");
            if !fq.starts_with("std.") && self.sigs.contains_key(&std_fq) {
                let mine = self.sigs[&fq]
                    .params
                    .first()
                    .map(|p| receiver_may_fit(&p.1, &rt));
                let theirs = self.sigs[&std_fq]
                    .params
                    .first()
                    .map(|p| receiver_may_fit(&p.1, &rt));
                if mine != Some(true) && theirs == Some(true) {
                    fq = std_fq;
                }
            }
            let sig = self.sigs[&fq].clone();
            if !sig.params.is_empty() {
                return self.call_sig(&fq, Some(r), args, span, expected);
            }
        }
        let mut d = err(
            span,
            "E0333",
            format!("no method `{}` on type `{}`", name, self.zonk(&rt)),
        );
        let mut cands: Vec<String> = builtin_names(&rt).iter().map(|s| s.to_string()).collect();
        if let Some(k) = ty_key(&rt) {
            cands.extend(
                self.methods
                    .keys()
                    .filter(|(t, _)| *t == k)
                    .map(|(_, m)| m.clone()),
            );
        }
        // a free function of the prelude can be called as a method too (`xs.sort_by_key(f)`)
        cands.extend(
            self.sigs
                .iter()
                .filter(|(fq, sig)| {
                    fq.strip_prefix("std.")
                        .is_some_and(|n| !n.contains('.') && !n.starts_with("__"))
                        && sig
                            .params
                            .first()
                            .is_some_and(|p| receiver_may_fit(&p.1, &rt))
                })
                .map(|(fq, _)| fq[4..].to_string()),
        );
        cands.sort();
        let has = |m: &str| {
            cands.iter().any(|c| c == m)
                || builtin_for(&rt, m).is_some()
                || self.resolve_fn(m).is_some()
        };
        if matches!(rt, Ty::Str) && matches!(name, "to_string" | "toString" | "to_str" | "str") {
            d = d.help("the receiver is already a `Str`: use it as it is (strings are values, so there is nothing to copy)");
        } else if let Some(h) = method_alias(name, has) {
            d = d.help(h);
        } else if let Some(s) = self.suggest(name, cands.iter()) {
            d = d.help(format!("did you mean `{}`?", s));
        } else if matches!(rt, Ty::Var(_)) {
            d = d.help("the type of the receiver is not known yet; add a type annotation");
        }
        Err(d)
    }

    fn check_builtin(
        &mut self,
        op: Builtin,
        r: TExpr,
        rt: &Ty,
        args: &[Arg],
        span: Span,
    ) -> Result<TExpr> {
        let sig = self.builtin_sig(op, rt);
        if sig.params.len() != args.len() {
            return Err(err(
                span,
                "E0331",
                format!(
                    "this method takes {} argument(s), {} given",
                    sig.params.len(),
                    args.len()
                ),
            ));
        }
        let mut out = Vec::new();
        if sig.recv_inout {
            let p = self.expr_to_place(&r)?;
            out.push(TArg {
                expr: r,
                inout: Some(p),
            });
        } else {
            out.push(TArg {
                expr: r,
                inout: None,
            });
        }
        for (a, pt) in args.iter().zip(sig.params.iter()) {
            if a.inout {
                return Err(err(
                    a.expr.span,
                    "E0332",
                    "this argument is not `inout`; remove the `&`",
                ));
            }
            let te = self.check_expr(&a.expr, Some(pt))?;
            self.expect_ty(pt, &te.ty, a.expr.span, "argument")?;
            out.push(TArg {
                expr: te,
                inout: None,
            });
        }
        for (t, b) in &sig.bounds {
            self.require_bound(t, b, span)?;
        }
        self.check_exclusive(&out)?;
        let changed: Vec<TPlace> = out.iter().filter_map(|a| a.inout.clone()).collect();
        if op == Builtin::ArrConcat && changed.is_empty() && out.len() == 2 {
            // `xs.concat(ys)` is `xs + ys`: the same code, which appends in place when
            // the left array is not shared (`buf = buf.concat(part)` in a loop is linear)
            let r = out.pop().unwrap().expr;
            let l = out.pop().unwrap().expr;
            return Ok(self.mk(
                TExprKind::Binary(crate::ast::BinOp::Add, Box::new(l), Box::new(r)),
                sig.ret,
                span,
            ));
        }
        let e = self.mk(TExprKind::Builtin { op, args: out }, sig.ret, span);
        self.recheck_places(e, &changed, span)
    }

    fn builtin_sig(&mut self, op: Builtin, rt: &Ty) -> BSig {
        use Builtin::*;
        let elem = match rt {
            Ty::Array(t) => (**t).clone(),
            _ => Ty::Unit,
        };
        let s = |recv_inout: bool, params: Vec<Ty>, ret: Ty| BSig {
            recv_inout,
            params,
            ret,
            bounds: vec![],
        };
        match op {
            Print | Println | Eprintln => {
                let t = self.fresh();
                BSig {
                    recv_inout: false,
                    params: vec![t.clone()],
                    ret: Ty::Unit,
                    bounds: vec![(t, "Show")],
                }
            }
            ReadLine => s(false, vec![], opt_ty(Ty::Str)),
            IoWatchStop => s(false, vec![], Ty::Unit),
            IoStopRequested => s(false, vec![], Ty::Bool),
            ReadFile => s(false, vec![Ty::Str], res_ty(Ty::Str, Ty::Str)),
            WriteFile => s(false, vec![Ty::Str, Ty::Str], res_ty(Ty::Unit, Ty::Str)),
            FsReadBytes => s(
                false,
                vec![Ty::Str],
                res_ty(Ty::Array(Box::new(Ty::IntN(IntW::U8))), Ty::Str),
            ),
            FsWriteBytes => s(
                false,
                vec![Ty::Str, Ty::Array(Box::new(Ty::IntN(IntW::U8)))],
                res_ty(Ty::Unit, Ty::Str),
            ),
            Args => s(false, vec![], Ty::Array(Box::new(Ty::Str))),
            Exit => s(false, vec![Ty::Int], Ty::Never),
            ClockMs | ClockNs | ClockUnixMs => s(false, vec![], Ty::Int),
            RandomInt => s(false, vec![Ty::Int, Ty::Int], Ty::Int),
            Cancelled => s(false, vec![], Ty::Bool),
            CapFs => s(false, vec![], std_ty("Fs")),
            CapNet => s(false, vec![], std_ty("Net")),
            CapClock => s(false, vec![], std_ty("Clock")),
            CapRand => s(false, vec![], std_ty("Rand")),
            CapEnv => s(false, vec![], std_ty("Env")),
            CapConsole => s(false, vec![], std_ty("Console")),
            CapProc => s(false, vec![], std_ty("Proc")),
            BlackBox => {
                let t = self.fresh();
                s(false, vec![t.clone()], t)
            }
            IntCheckedAdd | IntCheckedSub | IntCheckedMul => {
                s(false, vec![Ty::Int, Ty::Int], opt_ty(Ty::Int))
            }
            CatchPanic => s(
                false,
                vec![Ty::Fn(vec![], Box::new(Ty::Unit))],
                opt_ty(Ty::Str),
            ),
            ProcRun => s(
                false,
                vec![Ty::Str, Ty::Array(Box::new(Ty::Str))],
                res_ty(std_ty("ProcOutput"), Ty::Str),
            ),
            ProcRunInput => s(
                false,
                vec![Ty::Str, Ty::Array(Box::new(Ty::Str)), Ty::Str],
                res_ty(std_ty("ProcOutput"), Ty::Str),
            ),
            ProcExec => s(
                false,
                vec![
                    Ty::Str,
                    Ty::Array(Box::new(Ty::Str)),
                    Ty::Array(Box::new(Ty::IntN(IntW::U8))),
                    Ty::Str,
                    Ty::Array(Box::new(Ty::Str)),
                    Ty::Int,
                    Ty::Int,
                ],
                res_ty(std_ty("ProcResult"), Ty::Str),
            ),
            ProcSpawn => s(
                false,
                vec![
                    Ty::Str,
                    Ty::Array(Box::new(Ty::Str)),
                    Ty::Array(Box::new(Ty::IntN(IntW::U8))),
                    Ty::Str,
                    Ty::Array(Box::new(Ty::Str)),
                    Ty::Int,
                    Ty::Int,
                ],
                res_ty(Ty::Int, Ty::Str),
            ),
            ChildWait => s(false, vec![Ty::Int], res_ty(std_ty("ProcResult"), Ty::Str)),
            FsAppend => s(false, vec![Ty::Str, Ty::Str], res_ty(Ty::Unit, Ty::Str)),
            FsExists | FsIsDir => s(false, vec![Ty::Str], Ty::Bool),
            CPtrIsNull => s(false, vec![], Ty::Bool),
            CPtrAddr => s(false, vec![], Ty::Int),
            FsRemove => s(false, vec![Ty::Str], res_ty(Ty::Unit, Ty::Str)),
            FsListDir => s(
                false,
                vec![Ty::Str],
                res_ty(Ty::Array(Box::new(Ty::Str)), Ty::Str),
            ),
            FsSys => s(
                false,
                vec![Ty::Int, Ty::Str, Ty::Str, Ty::Int],
                res_ty(Ty::Array(Box::new(Ty::Int)), Ty::Str),
            ),
            FsReadLink => s(false, vec![Ty::Str], res_ty(Ty::Str, Ty::Str)),
            NetPoll => s(
                false,
                vec![
                    Ty::Array(Box::new(Ty::Int)),
                    Ty::Array(Box::new(Ty::Int)),
                    Ty::Int,
                ],
                res_ty(Ty::Array(Box::new(Ty::Int)), Ty::Str),
            ),
            TcpWriteSome => s(
                false,
                vec![Ty::Array(Box::new(Ty::IntN(IntW::U8)))],
                res_ty(Ty::Int, Ty::Str),
            ),
            FsOpen => s(
                false,
                vec![Ty::Str, Ty::Int],
                res_ty(std_ty("File"), Ty::Str),
            ),
            FileRead => s(
                false,
                vec![Ty::Int, Ty::Int],
                res_ty(Ty::Array(Box::new(Ty::IntN(IntW::U8))), Ty::Str),
            ),
            FileWrite => s(
                false,
                vec![Ty::Array(Box::new(Ty::IntN(IntW::U8))), Ty::Int],
                res_ty(Ty::Unit, Ty::Str),
            ),
            FileCtl | TcpCtl | ChildCtl => {
                s(false, vec![Ty::Int, Ty::Int], res_ty(Ty::Int, Ty::Str))
            }
            FsReadRange => s(
                false,
                vec![Ty::Str, Ty::Int, Ty::Int],
                res_ty(Ty::Array(Box::new(Ty::IntN(IntW::U8))), Ty::Str),
            ),
            ClockSleep => s(false, vec![Ty::Int], Ty::Unit),
            RandFloat => s(false, vec![], Ty::Float),
            EnvVar => s(false, vec![Ty::Str], opt_ty(Ty::Str)),
            TcpConnect => s(
                false,
                vec![Ty::Str, Ty::Int],
                res_ty(std_ty("TcpConn"), Ty::Str),
            ),
            TcpListen => s(false, vec![Ty::Int], res_ty(std_ty("TcpListener"), Ty::Str)),
            TcpListenOn => s(
                false,
                vec![Ty::Str, Ty::Int],
                res_ty(std_ty("TcpListener"), Ty::Str),
            ),
            TcpPeer => s(false, vec![], Ty::Str),
            TcpAccept => s(false, vec![], res_ty(std_ty("TcpConn"), Ty::Str)),
            TcpAcceptNow => s(false, vec![], res_ty(Ty::Int, Ty::Str)),
            TcpPort => s(false, vec![], Ty::Int),
            TcpRead => s(false, vec![Ty::Int], res_ty(Ty::Str, Ty::Str)),
            TcpWrite => s(false, vec![Ty::Str], res_ty(Ty::Unit, Ty::Str)),
            TcpReadBytes => s(
                false,
                vec![Ty::Int],
                res_ty(Ty::Array(Box::new(Ty::IntN(IntW::U8))), Ty::Str),
            ),
            TcpWriteBytes => s(
                false,
                vec![Ty::Array(Box::new(Ty::IntN(IntW::U8)))],
                res_ty(Ty::Unit, Ty::Str),
            ),
            TcpClose => s(false, vec![], Ty::Unit),
            ArrLen => s(false, vec![], Ty::Int),
            ArrPush => s(true, vec![elem.clone()], Ty::Unit),
            ArrPop => s(true, vec![], opt_ty(elem.clone())),
            ArrInsert => s(true, vec![Ty::Int, elem.clone()], Ty::Unit),
            ArrRemove => s(true, vec![Ty::Int], elem.clone()),
            ArrClear => s(true, vec![], Ty::Unit),
            ArrTruncate => s(true, vec![Ty::Int], Ty::Unit),
            ArrSlice => s(false, vec![Ty::Int, Ty::Int], rt.clone()),
            ArrConcat => s(false, vec![rt.clone()], rt.clone()),
            ArrContains => BSig {
                recv_inout: false,
                params: vec![elem.clone()],
                ret: Ty::Bool,
                bounds: vec![(elem.clone(), "Eq")],
            },
            ArrReverse => s(true, vec![], Ty::Unit),
            ArrSort => BSig {
                recv_inout: true,
                params: vec![],
                ret: Ty::Unit,
                bounds: vec![(elem.clone(), "Ord")],
            },
            ArrJoin => s(false, vec![Ty::Str], Ty::Str),
            ArrRepeat => s(false, vec![Ty::Int], rt.clone()),
            StrLen => s(false, vec![], Ty::Int),
            StrSlice => s(false, vec![Ty::Int, Ty::Int], Ty::Str),
            StrSplit => s(false, vec![Ty::Str], Ty::Array(Box::new(Ty::Str))),
            StrTrim | StrUpper | StrLower => s(false, vec![], Ty::Str),
            StrContains | StrStartsWith | StrEndsWith => s(false, vec![Ty::Str], Ty::Bool),
            StrFind => s(false, vec![Ty::Str], opt_ty(Ty::Int)),
            StrParseInt => s(false, vec![], opt_ty(Ty::Int)),
            StrParseFloat => s(false, vec![], opt_ty(Ty::Float)),
            StrByteAt => s(false, vec![Ty::Int], Ty::Int),
            StrChars | StrLines => s(false, vec![], Ty::Array(Box::new(Ty::Str))),
            StrCodePoints => s(false, vec![], Ty::Array(Box::new(Ty::Int))),
            StrReplace => s(false, vec![Ty::Str, Ty::Str], Ty::Str),
            StrRepeat => s(false, vec![Ty::Int], Ty::Str),
            StrFromChar => s(false, vec![Ty::Int], Ty::Str),
            IntToFloat => s(false, vec![], Ty::Float),
            IntAbs => s(false, vec![], Ty::Int),
            IntToW(w) => s(false, vec![], Ty::IntN(w)),
            WToInt => s(false, vec![], Ty::Int),
            WToFloat => s(false, vec![], Ty::Float),
            IntWrapAdd | IntWrapSub | IntWrapMul | IntWrapShl | IntLogicalShr | IntRotl
            | IntRotr => s(false, vec![Ty::Int], Ty::Int),
            WWrapAdd | WWrapSub | WWrapMul => s(false, vec![rt.clone()], rt.clone()),
            WRotl | WRotr => s(false, vec![Ty::Int], rt.clone()),
            IntCountOnes | IntLeadingZeros | IntTrailingZeros => s(false, vec![], Ty::Int),
            FloatToBits => s(false, vec![], Ty::Int),
            FloatFromBits => s(false, vec![Ty::Int], Ty::Float),
            StrBytes => s(false, vec![], Ty::Array(Box::new(Ty::IntN(IntW::U8)))),
            BytesUtf8 => s(false, vec![], opt_ty(Ty::Str)),
            BytesUtf8Lossy => s(false, vec![], Ty::Str),
            FloatToInt => s(false, vec![], Ty::Int),
            FloatSqrt | FloatFloor | FloatCeil | FloatRound | FloatSin | FloatCos | FloatLn
            | FloatAbs => s(false, vec![], Ty::Float),
            FloatPow => s(false, vec![Ty::Float], Ty::Float),
            FloatMath(_) => s(false, vec![], Ty::Float),
            FloatMath2(_) => s(false, vec![Ty::Float], Ty::Float),
            FloatToFixed => s(false, vec![Ty::Int], Ty::Str),
            FloatIsNan | FloatIsInf | FloatIsFinite => s(false, vec![], Ty::Bool),
            Show => BSig {
                recv_inout: false,
                params: vec![],
                ret: Ty::Str,
                bounds: vec![(rt.clone(), "Show")],
            },
            Panic | Todo | ParMap | ParMapIo | ThreadsIo | Par2 | TasksAll | TasksRace
            | Timeout => {
                unreachable!()
            }
        }
    }
}

fn builtin_for(rt: &Ty, name: &str) -> Option<Builtin> {
    use Builtin::*;
    if name == "to_str" && !matches!(rt, Ty::Var(_)) {
        return Some(Show);
    }
    Some(match rt {
        Ty::Io => match name {
            "print" => Print,
            "println" => Println,
            "eprintln" => Eprintln,
            "read_line" => ReadLine,
            "watch_stop" => IoWatchStop,
            "stop_requested" => IoStopRequested,
            "read_file" => ReadFile,
            "write_file" => WriteFile,
            "args" => Args,
            "exit" => Exit,
            "clock_ms" => ClockMs,
            "random_int" => RandomInt,
            "cancelled" => Cancelled,
            "fs" => CapFs,
            "net" => CapNet,
            "clock" => CapClock,
            "rand" => CapRand,
            "env" => CapEnv,
            "console" => CapConsole,
            "proc" => CapProc,
            _ => return None,
        },
        Ty::Adt(n, _) if n.starts_with("std.") => match (&n[4..], name) {
            ("Fs", "read_file") => ReadFile,
            ("Fs", "write_file") => WriteFile,
            ("Fs", "read_bytes") => FsReadBytes,
            ("Fs", "write_bytes") => FsWriteBytes,
            ("Fs", "append_file") => FsAppend,
            ("Fs", "exists") => FsExists,
            ("Fs", "is_dir") => FsIsDir,
            ("CPtr", "is_null") => CPtrIsNull,
            ("CPtr", "addr") => CPtrAddr,
            ("Fs", "remove_file") => FsRemove,
            ("Fs", "list_dir") => FsListDir,
            ("Fs", "__sys") => FsSys,
            ("Fs", "read_link") => FsReadLink,
            ("Fs", "read_range") => FsReadRange,
            ("Clock", "now_ms") => ClockMs,
            ("Clock", "now_ns") => ClockNs,
            ("Clock", "unix_ms") => ClockUnixMs,
            ("Clock", "sleep_ms") => ClockSleep,
            ("Rand", "int") => RandomInt,
            ("Rand", "float") => RandFloat,
            ("Env", "args") => Args,
            ("Env", "get") => EnvVar,
            ("Console", "print") => Print,
            ("Console", "println") => Println,
            ("Console", "eprintln") => Eprintln,
            ("Console", "read_line") => ReadLine,
            ("Proc", "run") => ProcRun,
            ("Proc", "run_input") => ProcRunInput,
            ("Proc", "__exec") => ProcExec,
            ("Proc", "__spawn") => ProcSpawn,
            ("Child", "__wait") => ChildWait,
            ("Child", "__ctl") => ChildCtl,
            ("Net", "tcp_connect") => TcpConnect,
            ("Net", "tcp_listen") => TcpListen,
            ("Net", "tcp_listen_on") => TcpListenOn,
            ("TcpConn", "peer") => TcpPeer,
            ("TcpConn", "__ctl") => TcpCtl,
            ("Net", "__poll") => NetPoll,
            ("Fs", "__open") => FsOpen,
            ("File", "__read") => FileRead,
            ("File", "__write") => FileWrite,
            ("File", "__ctl") => FileCtl,
            ("TcpListener", "accept") => TcpAccept,
            ("TcpListener", "__accept_now") => TcpAcceptNow,
            ("TcpListener", "port") => TcpPort,
            ("TcpListener", "close") => TcpClose,
            ("TcpConn", "read") => TcpRead,
            ("TcpConn", "write") => TcpWrite,
            ("TcpConn", "read_bytes") => TcpReadBytes,
            ("TcpConn", "write_bytes") => TcpWriteBytes,
            ("TcpConn", "write_some") => TcpWriteSome,
            ("TcpConn", "close") => TcpClose,
            _ => return None,
        },
        Ty::Array(t) => match name {
            "len" => ArrLen,
            "push" => ArrPush,
            "pop" => ArrPop,
            "insert" => ArrInsert,
            "remove" => ArrRemove,
            "clear" => ArrClear,
            "truncate" => ArrTruncate,
            "slice" => ArrSlice,
            "concat" => ArrConcat,
            "contains" => ArrContains,
            "reverse" => ArrReverse,
            "sort" => ArrSort,
            "repeat" => ArrRepeat,
            "join" if **t == Ty::Str => ArrJoin,
            "utf8" if **t == Ty::IntN(IntW::U8) => BytesUtf8,
            "utf8_lossy" if **t == Ty::IntN(IntW::U8) => BytesUtf8Lossy,
            _ => return None,
        },
        Ty::Str => match name {
            "len" => StrLen,
            "slice" => StrSlice,
            "split" => StrSplit,
            "trim" => StrTrim,
            "contains" => StrContains,
            "starts_with" => StrStartsWith,
            "ends_with" => StrEndsWith,
            "find" => StrFind,
            "to_upper" => StrUpper,
            "to_lower" => StrLower,
            "parse_int" => StrParseInt,
            "parse_float" => StrParseFloat,
            "byte_at" => StrByteAt,
            "chars" => StrChars,
            "code_points" => StrCodePoints,
            "replace" => StrReplace,
            "repeat" => StrRepeat,
            "lines" => StrLines,
            "bytes" => StrBytes,
            _ => return None,
        },
        Ty::IntN(_) => match name {
            "to_int" => WToInt,
            "to_float" => WToFloat,
            "wrapping_add" => WWrapAdd,
            "wrapping_sub" => WWrapSub,
            "wrapping_mul" => WWrapMul,
            "rotate_left" => WRotl,
            "rotate_right" => WRotr,
            _ => return None,
        },
        Ty::Int => match name {
            "to_float" => IntToFloat,
            "abs" => IntAbs,
            "wrapping_add" => IntWrapAdd,
            "wrapping_sub" => IntWrapSub,
            "wrapping_mul" => IntWrapMul,
            "wrapping_shl" => IntWrapShl,
            "logical_shr" => IntLogicalShr,
            "count_ones" => IntCountOnes,
            "leading_zeros" => IntLeadingZeros,
            "trailing_zeros" => IntTrailingZeros,
            "rotate_left" => IntRotl,
            "rotate_right" => IntRotr,
            n if n.starts_with("to_")
                && IntW::ALL.iter().any(|w| w.name().to_lowercase() == n[3..]) =>
            {
                IntToW(
                    *IntW::ALL
                        .iter()
                        .find(|w| w.name().to_lowercase() == n[3..])
                        .unwrap(),
                )
            }
            _ => return None,
        },
        Ty::Float => match name {
            "to_int" => FloatToInt,
            "sqrt" => FloatSqrt,
            "floor" => FloatFloor,
            "ceil" => FloatCeil,
            "round" => FloatRound,
            "pow" => FloatPow,
            "sin" => FloatSin,
            "cos" => FloatCos,
            "ln" => FloatLn,
            "is_nan" => FloatIsNan,
            "to_bits" => FloatToBits,
            "is_inf" => FloatIsInf,
            "is_finite" => FloatIsFinite,
            "abs" => FloatAbs,
            "tan" => FloatMath("tan"),
            "asin" => FloatMath("asin"),
            "acos" => FloatMath("acos"),
            "atan" => FloatMath("atan"),
            "sinh" => FloatMath("sinh"),
            "cosh" => FloatMath("cosh"),
            "tanh" => FloatMath("tanh"),
            "exp" => FloatMath("exp"),
            "log2" => FloatMath("log2"),
            "log10" => FloatMath("log10"),
            "cbrt" => FloatMath("cbrt"),
            "trunc" => FloatMath("trunc"),
            "atan2" => FloatMath2("atan2"),
            "hypot" => FloatMath2("hypot"),
            "to_fixed" => FloatToFixed,
            _ => return None,
        },
        _ => return None,
    })
}

pub(super) fn builtin_names(rt: &Ty) -> &'static [&'static str] {
    match rt {
        Ty::Io => &[
            "print",
            "println",
            "eprintln",
            "read_line",
            "watch_stop",
            "stop_requested",
            "read_file",
            "write_file",
            "args",
            "exit",
            "clock_ms",
            "random_int",
            "cancelled",
            "fs",
            "net",
            "clock",
            "rand",
            "env",
            "console",
            "proc",
        ],
        Ty::Adt(n, _) => match n.as_str() {
            "std.Fs" => &[
                "read_file",
                "write_file",
                "read_bytes",
                "write_bytes",
                "append_file",
                "exists",
                "is_dir",
                "remove_file",
                "list_dir",
                "read_link",
                "read_range",
                "create_dir",
                "create_dir_all",
                "remove_dir",
                "rename",
                "stat",
                "lstat",
                "symlink",
                "set_mode",
                "sync",
                "truncate",
                "open",
                "create",
                "append_to",
                "open_rw",
            ],
            "std.Clock" => &["now_ms", "now_ns", "unix_ms", "sleep_ms"],
            "std.Rand" => &["int", "float"],
            "std.Env" => &["args", "get"],
            "std.Console" => &["print", "println", "eprintln", "read_line"],
            "std.Net" => &["tcp_connect", "tcp_listen", "tcp_listen_on", "poll"],
            "std.Proc" => &["run", "run_input", "exec", "spawn"],
            "std.TcpListener" => &["accept", "accept_now", "port", "close"],
            "std.TcpConn" => &[
                "read",
                "write",
                "read_bytes",
                "write_bytes",
                "write_some",
                "close",
                "peer",
            ],
            "std.File" => &[
                "read",
                "read_at",
                "read_all",
                "write",
                "write_str",
                "write_at",
                "seek",
                "seek_end",
                "position",
                "size",
                "sync",
                "truncate",
                "close",
            ],
            _ => &["to_str"],
        },
        Ty::Array(_) => &[
            "len", "push", "pop", "insert", "remove", "clear", "truncate", "slice", "concat",
            "contains", "reverse", "sort", "repeat", "join",
        ],
        Ty::Str => &[
            "len",
            "slice",
            "split",
            "trim",
            "contains",
            "starts_with",
            "ends_with",
            "find",
            "to_upper",
            "to_lower",
            "parse_int",
            "parse_float",
            "byte_at",
            "chars",
            "code_points",
            "replace",
            "repeat",
            "lines",
        ],
        Ty::Int => &[
            "to_float",
            "abs",
            "to_str",
            "wrapping_add",
            "wrapping_sub",
            "wrapping_mul",
            "wrapping_shl",
            "logical_shr",
            "count_ones",
            "leading_zeros",
            "trailing_zeros",
            "rotate_left",
            "rotate_right",
        ],
        Ty::Float => &[
            "to_int",
            "sqrt",
            "floor",
            "ceil",
            "round",
            "trunc",
            "pow",
            "sin",
            "cos",
            "tan",
            "asin",
            "acos",
            "atan",
            "atan2",
            "sinh",
            "cosh",
            "tanh",
            "exp",
            "ln",
            "log2",
            "log10",
            "cbrt",
            "hypot",
            "to_fixed",
            "is_nan",
            "is_inf",
            "is_finite",
            "abs",
            "to_str",
            "to_bits",
        ],
        Ty::IntN(_) => &[
            "to_int",
            "to_float",
            "to_str",
            "wrapping_add",
            "wrapping_sub",
            "wrapping_mul",
            "rotate_left",
            "rotate_right",
        ],
        _ => &["to_str"],
    }
}

/// Reconstruct approximate source text of an expression (for assert messages and hints).
pub fn expr_text(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Int(i) => i.to_string(),
        ExprKind::Float(f) => format!("{:?}", f),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Unit => "()".into(),
        ExprKind::Str(parts) => {
            let mut s = String::from("\"");
            for p in parts {
                match p {
                    StrPart::Lit(l) => s.push_str(
                        &l.replace('\\', "\\\\")
                            .replace('"', "\\\"")
                            .replace('\n', "\\n")
                            .replace('{', "\\{")
                            .replace('}', "\\}"),
                    ),
                    StrPart::Expr(e) => {
                        s.push('{');
                        s.push_str(&expr_text(e));
                        s.push('}');
                    }
                }
            }
            s.push('"');
            s
        }
        ExprKind::Ident(n) => n.clone(),
        ExprKind::Call { callee, args } => format!("{}({})", expr_text(callee), args_text(args)),
        ExprKind::Method { recv, name, args } => {
            format!("{}.{}({})", expr_text(recv), name, args_text(args))
        }
        ExprKind::Field { base, name } => format!("{}.{}", expr_text(base), name),
        ExprKind::TupleField { base, index } => format!("{}.{}", expr_text(base), index),
        ExprKind::Index { base, index } => format!("{}[{}]", expr_text(base), expr_text(index)),
        ExprKind::Binary(op, l, r) => {
            let side = |x: &Expr, right: bool| match &x.kind {
                ExprKind::Binary(o, _, _)
                    if prec(*o) < prec(*op) || (right && prec(*o) == prec(*op)) =>
                {
                    format!("({})", expr_text(x))
                }
                ExprKind::Quant { .. } => format!("({})", expr_text(x)),
                _ => expr_text(x),
            };
            format!("{} {} {}", side(l, false), op.symbol(), side(r, true))
        }
        ExprKind::Unary(UnOp::Neg, x) => format!("-{}", expr_text(x)),
        ExprKind::Unary(UnOp::Not, x) => format!("!{}", expr_text(x)),
        ExprKind::Array(xs) => format!(
            "[{}]",
            xs.iter().map(expr_text).collect::<Vec<_>>().join(", ")
        ),
        ExprKind::Tuple(xs) => format!(
            "({})",
            xs.iter().map(expr_text).collect::<Vec<_>>().join(", ")
        ),
        ExprKind::Try(x) => format!("{}?", expr_text(x)),
        ExprKind::Quant {
            all,
            var,
            lo,
            hi,
            inclusive,
            body,
        } => format!(
            "{} {} in {}{}{}: {}",
            if *all { "forall" } else { "exists" },
            var,
            expr_text(lo),
            if *inclusive { "..=" } else { ".." },
            expr_text(hi),
            expr_text(body)
        ),
        _ => "...".into(),
    }
}

fn prec(op: BinOp) -> u8 {
    match op {
        BinOp::Or => 1,
        BinOp::And => 2,
        BinOp::Eq | BinOp::Ne => 3,
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => 4,
        BinOp::BitOr => 5,
        BinOp::BitXor => 6,
        BinOp::BitAnd => 7,
        BinOp::Shl | BinOp::Shr => 8,
        BinOp::Add | BinOp::Sub => 9,
        BinOp::Mul | BinOp::Div | BinOp::Rem => 10,
    }
}

fn args_text(args: &[Arg]) -> String {
    args.iter()
        .map(|a| format!("{}{}", if a.inout { "&" } else { "" }, expr_text(&a.expr)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn std_ty(n: &str) -> Ty {
    Ty::Adt(format!("std.{}", n), vec![])
}

/// The PG name for a method that other languages call `name`, if the receiver has it.
/// Rust and C spellings of number conversions (`to_u8`, `as_i32`, `to_f64`, `into_usize`)
/// map to PG's (`to_uint8`, `to_int32`, `to_float`, `to_int`).
fn conversion_alias(name: &str) -> Option<&'static str> {
    let t = ["to_", "as_", "into_", "to"]
        .iter()
        .find_map(|p| name.strip_prefix(p))?;
    Some(match t.to_ascii_lowercase().as_str() {
        "u8" | "byte" | "ubyte" => "to_uint8",
        "u16" | "ushort" => "to_uint16",
        "u32" | "uint" => "to_uint32",
        "i8" | "sbyte" | "char" => "to_int8",
        "i16" | "short" => "to_int16",
        "i32" => "to_int32",
        "i64" | "isize" | "usize" | "long" | "integer" | "number" => "to_int",
        "f64" | "f32" | "double" | "real" => "to_float",
        _ => return None,
    })
}

fn method_alias(name: &str, has: impl Fn(&str) -> bool) -> Option<String> {
    if let Some(to) = conversion_alias(name) {
        return has(to).then(|| format!("PG calls this `{}`", to));
    }
    let (to, note) = match name {
        "collect" | "to_vec" | "to_list" | "into_iter" => ("to_array", ""),
        "sort_with" | "sorted_by" | "sort_unstable_by" => (
            "sort_by",
            " (it returns the sorted array: `ys = xs.sort_by(fn(a: T, b: T) -> Int { a.cmp(b) })`)",
        ),
        "split_whitespace" | "split_ascii_whitespace" => ("words", ""),
        "is_alphabetic" | "isalpha" | "is_letter" | "is_ascii_alphabetic" => ("is_alpha", ""),
        "is_numeric" | "isdigit" | "is_ascii_digit" => ("is_digit", ""),
        "is_alphanumeric" | "isalnum" | "is_ascii_alphanumeric" => ("is_alnum", ""),
        "is_whitespace" | "isspace" | "is_ascii_whitespace" => ("is_space", ""),
        "limit" | "first_n" => ("take", ""),
        "drop" => ("skip", ""),
        "padStart" | "rjust" | "pad_start" => ("pad_left", ""),
        "padEnd" | "ljust" | "pad_end" => ("pad_right", ""),
        "size" | "length" | "count" => ("len", ""),
        "append" | "push_back" | "add" => ("push", ""),
        "to_string" | "toString" => ("to_str", ""),
        "toUpperCase" | "upper" | "to_uppercase" => ("to_upper", ""),
        "toLowerCase" | "lower" | "to_lowercase" => ("to_lower", ""),
        "strip" => ("trim", ""),
        "indexOf" | "index" => ("find", ""),
        "has" | "includes" | "contains_key" => ("contains", ""),
        "put" | "insert" => ("set", ""),
        "entry" | "or_insert" | "and_modify" | "setdefault" | "compute" | "merge" => {
            ("update", ": `m.update(k, default, fn(v) { ... })`")
        }
        _ => return None,
    };
    // sets add with `insert`
    let to = if to == "push" && !has("push") && has("insert") {
        "insert"
    } else {
        to
    };
    has(to).then(|| format!("PG calls this `{}`{}", to, note))
}

/// The span of a write to local `r` inside `e`: a nested call that takes it `inout`
/// (`xs.pop()`) or an assignment to it in a block.
fn writes_local(e: &TExpr, r: LocalId) -> Option<Span> {
    let mut found = None;
    let mut found_st = None;
    crate::tir::walk_expr(
        e,
        &mut |x: &TExpr| {
            if let TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } = &x.kind {
                if found.is_none()
                    && args
                        .iter()
                        .any(|a| a.inout.as_ref().is_some_and(|p| p.root == r))
                {
                    found = Some(x.span);
                }
            }
        },
        &mut |st: &TStmt| {
            if let TStmt::Assign(p, v) = st {
                if found_st.is_none() && p.root == r {
                    found_st = Some(v.span);
                }
            }
        },
    );
    found.or(found_st)
}

/// Whether a parameter of type `p` (with type parameters left open) could take a receiver
/// of type `r`; `true` when unsure.
fn receiver_may_fit(p: &Ty, r: &Ty) -> bool {
    match (p, r) {
        (Ty::Param(_) | Ty::Var(_) | Ty::Dyn(_), _) | (_, Ty::Var(_) | Ty::Never) => true,
        (Ty::Array(a), Ty::Array(b)) => receiver_may_fit(a, b),
        (Ty::Adt(n, a), Ty::Adt(m, b)) => {
            n == m && a.len() == b.len() && a.iter().zip(b).all(|(x, y)| receiver_may_fit(x, y))
        }
        (Ty::Tuple(a), Ty::Tuple(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| receiver_may_fit(x, y))
        }
        (Ty::Fn(..), Ty::Fn(..)) => true,
        _ => p == r,
    }
}
