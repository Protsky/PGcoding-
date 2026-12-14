//! Iterator fusion: `xs.iter().map(f).filter(g).fold(init, h)` over an array, and
//! `for x in xs.iter().map(f) { ... }`, become one loop over the array.
//!
//! An `Iter` is a persistent value (`next` returns the element and the rest), so every
//! step of every stage allocates a closure and a tuple. When the whole chain is written
//! in one expression, from `.iter()` on an array to a consumer, nothing can observe the
//! intermediate iterators, and the loop below does the same work in the same order:
//! the array first, then the stage functions and the consumer's arguments left to
//! right (each evaluated once, as in the call chain), then per element the stages in
//! order, stopping where the consumer stops (`any`, `all`, `find`, `break`).

use super::*;

/// One adaptor of a chain, with its function argument.
enum Stage {
    Map,
    Filter,
    FilterMap,
    /// pairs each element with a counter, which is a local of the loop
    Enumerate,
}

/// Where a chain starts.
enum Source<'a> {
    /// `X.iter()`
    Array(&'a Expr),
    /// `range_iter(lo, hi)`
    Range(&'a Expr, &'a Expr),
}

/// What consumes the chain.
enum Sink<'a> {
    /// `fold(init, f)`, `count()`, `sum_by(f)`, `to_array()`, `each(f)`, `any(p)`,
    /// `all(p)`, `find(p)`
    Method(&'a str, &'a [Arg]),
    /// `for var in chain { body }`
    For(&'a str, &'a Block),
}

fn ident(n: &str, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Ident(n.to_string()),
        span,
    }
}

fn call(f: &str, args: Vec<Expr>, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Call {
            callee: Box::new(ident(f, span)),
            args: args
                .into_iter()
                .map(|expr| Arg { expr, inout: false })
                .collect(),
        },
        span,
    }
}

fn assign(target: &str, value: Expr, span: Span) -> Stmt {
    Stmt::Assign {
        target: ident(target, span),
        op: None,
        value,
        span,
    }
}

fn block(stmts: Vec<Stmt>, span: Span) -> Block {
    Block { stmts, span }
}

fn if_then(cond: Expr, then: Vec<Stmt>, span: Span) -> Stmt {
    Stmt::Expr(Expr {
        kind: ExprKind::If {
            cond: Box::new(cond),
            then: block(then, span),
            else_: None,
        },
        span,
    })
}

impl Checker {
    /// The source and the stages of `recv` when it is `X.iter()` or `range_iter(lo, hi)`
    /// followed by `map`/`filter`/`filter_map` calls with one plain argument each, and
    /// `enumerate()` calls.
    fn fusable_chain<'a>(
        &mut self,
        recv: &'a Expr,
    ) -> Option<(Source<'a>, Vec<(Stage, Option<&'a Expr>)>)> {
        let mut stages = Vec::new();
        let mut cur = recv;
        loop {
            if let ExprKind::Call { callee, args } = &cur.kind {
                // the prelude's `range_iter`, not a local or a function of the program
                let ExprKind::Ident(f) = &callee.kind else {
                    return None;
                };
                if f != "range_iter"
                    || args.len() != 2
                    || args.iter().any(|a| a.inout)
                    || self.lookup_var(f).is_some()
                    || self.resolve_fn(f).as_deref() != Some("std.range_iter")
                {
                    return None;
                }
                stages.reverse();
                return Some((Source::Range(&args[0].expr, &args[1].expr), stages));
            }
            let ExprKind::Method { recv, name, args } = &cur.kind else {
                return None;
            };
            if name == "iter" && args.is_empty() {
                // a module, a type or a synthetic source (the fallback below) is not fused
                if let ExprKind::Ident(n) = &recv.kind {
                    if n.starts_with("$fsrc") {
                        return None;
                    }
                }
                if matches!(recv.kind, ExprKind::TypeApp { .. })
                    || !self.chain_source_is_value(recv)
                {
                    return None;
                }
                stages.reverse();
                return Some((Source::Array(recv), stages));
            }
            if name == "enumerate" && args.is_empty() {
                stages.push((Stage::Enumerate, None));
                cur = recv;
                continue;
            }
            let stage = match name.as_str() {
                "map" => Stage::Map,
                "filter" => Stage::Filter,
                "filter_map" => Stage::FilterMap,
                _ => return None,
            };
            if args.len() != 1 || args[0].inout {
                return None;
            }
            stages.push((stage, Some(&args[0].expr)));
            cur = recv;
        }
    }

    /// Whether `X` in `X.iter()` names a value (not a module or a type).
    fn chain_source_is_value(&mut self, x: &Expr) -> bool {
        match &x.kind {
            ExprKind::Ident(n) => self.lookup_var(n).is_some() || self.consts_has(n),
            ExprKind::Field { base, .. } => match &base.kind {
                ExprKind::Ident(a) => {
                    self.lookup_var(a).is_some() || !self.m().imports.contains_key(a)
                }
                _ => true,
            },
            _ => true,
        }
    }

    /// `recv.name(args)` as one loop, or `None` when it is not a fusable chain (then
    /// nothing has been checked).
    pub(super) fn try_fuse_method(
        &mut self,
        recv: &Expr,
        name: &str,
        args: &[Arg],
        span: Span,
    ) -> Option<Result<TExpr>> {
        let arity = match name {
            "count" | "to_array" => 0,
            "sum_by" | "each" | "any" | "all" | "find" => 1,
            "fold" => 2,
            _ => return None,
        };
        if args.len() != arity || args.iter().any(|a| a.inout) {
            return None;
        }
        let (x, stages) = self.fusable_chain(recv)?;
        Some(self.fuse(x, stages, Sink::Method(name, args), recv, span))
    }

    /// `for var in iter { body }` as one loop over the array, or `None` when `iter` is
    /// not a fusable chain.
    pub(super) fn try_fuse_for(
        &mut self,
        var: &str,
        iter: &Expr,
        body: &Block,
        span: Span,
    ) -> Option<Result<TStmt>> {
        let (x, stages) = self.fusable_chain(iter)?;
        let r = self.fuse(x, stages, Sink::For(var, body), iter, span);
        Some(r.map(TStmt::Expr))
    }

    fn fuse(
        &mut self,
        x: Source,
        stages: Vec<(Stage, Option<&Expr>)>,
        sink: Sink,
        chain: &Expr,
        span: Span,
    ) -> Result<TExpr> {
        self.iter_counter += 1;
        let k = self.iter_counter;
        self.push_scope();
        let r = self.fuse_in_scope(k, x, stages, sink, chain, span);
        self.pop_scope();
        r
    }

    fn fuse_in_scope(
        &mut self,
        k: u32,
        x: Source,
        stages: Vec<(Stage, Option<&Expr>)>,
        sink: Sink,
        chain: &Expr,
        span: Span,
    ) -> Result<TExpr> {
        let src_name = format!("$fsrc{k}");
        let hi_name = format!("$fhi{k}");
        let mut stmts = vec![];
        let elem = match x {
            Source::Range(lo, hi) => {
                for (e, n, what) in [(lo, &src_name, "lo"), (hi, &hi_name, "hi")] {
                    let te = self.check_expr(e, Some(&Ty::Int))?;
                    self.expect_ty(&Ty::Int, &te.ty, e.span, &format!("argument `{what}`"))?;
                    let id = self.new_local(n, Ty::Int, false);
                    stmts.push(TStmt::Let(id, te));
                }
                Some(Ty::Int)
            }
            Source::Array(x) => {
                let src = self.check_expr(x, None)?;
                let src_ty = self.zonk(&src.ty);
                let sid = self.new_local(&src_name, src_ty.clone(), false);
                stmts.push(TStmt::Let(sid, src));
                match &src_ty {
                    Ty::Array(e) => Some((**e).clone()),
                    _ => None,
                }
            }
        };
        let range = hi_name.clone();
        let is_range = matches!(x, Source::Range(..));
        // `.iter()` must be the prelude's array iterator, and every stage the prelude's
        let prelude = self.resolve_fn("iter").as_deref() == Some("std.iter")
            && [
                "map",
                "filter",
                "filter_map",
                "enumerate",
                "fold",
                "count",
                "sum_by",
                "to_array",
                "each",
                "any",
                "all",
                "find",
            ]
            .iter()
            .all(|m| {
                self.methods.get(&("std.Iter".to_string(), m.to_string()))
                    == Some(&format!("std.Iter.{m}"))
            });
        let Some(mut cur) = elem.filter(|_| prelude) else {
            // not an array: the chain as written, on the value already computed
            let fallback = replace_source(chain, &src_name);
            return match sink {
                Sink::Method(name, args) => {
                    let t = self.check_method(&fallback, name, args, span, None)?;
                    let ty = t.ty.clone();
                    Ok(self.mk(
                        TExprKind::Block(TBlock {
                            stmts,
                            tail: Some(Box::new(t)),
                            ty: ty.clone(),
                        }),
                        ty,
                        span,
                    ))
                }
                Sink::For(var, body) => {
                    let s = self.check_stmt(&Stmt::For {
                        var: var.to_string(),
                        iter: fallback,
                        invariants: vec![],
                        body: body.clone(),
                        span,
                    })?;
                    stmts.push(s);
                    Ok(self.mk(
                        TExprKind::Block(TBlock {
                            stmts,
                            tail: None,
                            ty: Ty::Unit,
                        }),
                        Ty::Unit,
                        span,
                    ))
                }
            };
        };
        // the stage functions, in order, each checked as the argument of its call
        let mut names = Vec::new();
        for (i, (stage, f)) in stages.iter().enumerate() {
            let n = format!("$fst{k}_{i}");
            let Some(f) = f else {
                // `enumerate`: the counter
                let zero = self.check_expr(
                    &Expr {
                        kind: ExprKind::Int(0),
                        span,
                    },
                    Some(&Ty::Int),
                )?;
                let id = self.new_local(&n, Ty::Int, true);
                stmts.push(TStmt::Let(id, zero));
                names.push(n);
                cur = Ty::Tuple(vec![Ty::Int, cur]);
                continue;
            };
            let out = match stage {
                Stage::Map => self.fresh(),
                Stage::Filter => Ty::Bool,
                Stage::FilterMap => opt_ty(self.fresh()),
                Stage::Enumerate => unreachable!(),
            };
            let ft = Ty::Fn(vec![cur.clone()], Box::new(out.clone()));
            let te = self.check_expr(f, Some(&ft))?;
            let what = if matches!(stage, Stage::Filter) {
                "keep"
            } else {
                "f"
            };
            self.expect_ty(&ft, &te.ty, f.span, &format!("argument `{what}`"))?;
            let id = self.new_local(&n, ft, false);
            stmts.push(TStmt::Let(id, te));
            names.push(n);
            cur = match stage {
                Stage::Map => self.zonk(&out),
                Stage::Filter => cur,
                Stage::FilterMap => match self.zonk(&out) {
                    Ty::Adt(_, a) => a[0].clone(),
                    _ => unreachable!(),
                },
                Stage::Enumerate => unreachable!(),
            };
        }
        // the consumer's arguments, and its result variable
        let acc = format!("$facc{k}");
        let fun = format!("$fsink{k}");
        let mut bind = |this: &mut Self, n: &str, t: Ty, e: TExpr, mutable: bool| {
            let id = this.new_local(n, t, mutable);
            stmts.push(TStmt::Let(id, e));
        };
        let v = |i: usize| format!("$fv{k}_{i}");
        // the statements run for each element that reaches the consumer, as `$fv`
        let last = v(stages.len());
        let (terminal, result_ty): (Vec<Stmt>, Ty) = match sink {
            Sink::Method(name, args) => {
                let pname = if matches!(name, "any" | "all" | "find") {
                    "pred"
                } else {
                    "f"
                };
                let arg_fn = |this: &mut Self, a: &Arg, params: Vec<Ty>, ret: Ty| {
                    let ft = Ty::Fn(params, Box::new(ret));
                    let te = this.check_expr(&a.expr, Some(&ft))?;
                    this.expect_ty(&ft, &te.ty, a.expr.span, &format!("argument `{pname}`"))?;
                    Ok::<_, Diag>((ft, te))
                };
                let lit = |this: &mut Self, e: ExprKind, t: &Ty| {
                    let te = this.check_expr(&Expr { kind: e, span }, Some(t))?;
                    this.expect_ty(t, &te.ty, span, "value")?;
                    Ok::<_, Diag>(te)
                };
                match name {
                    "fold" => {
                        let a = self.fresh();
                        let init = self.check_expr(&args[0].expr, Some(&a))?;
                        self.expect_ty(&a, &init.ty, args[0].expr.span, "argument `init`")?;
                        let (ft, f) =
                            arg_fn(self, &args[1], vec![a.clone(), cur.clone()], a.clone())?;
                        let a = self.zonk(&a);
                        bind(self, &acc, a.clone(), init, true);
                        bind(self, &fun, ft, f, false);
                        let step = call(&fun, vec![ident(&acc, span), ident(&last, span)], span);
                        (vec![assign(&acc, step, span)], a)
                    }
                    "count" | "sum_by" => {
                        let zero = lit(self, ExprKind::Int(0), &Ty::Int)?;
                        bind(self, &acc, Ty::Int, zero, true);
                        let add = if name == "count" {
                            Expr {
                                kind: ExprKind::Int(1),
                                span,
                            }
                        } else {
                            let (ft, f) = arg_fn(self, &args[0], vec![cur.clone()], Ty::Int)?;
                            bind(self, &fun, ft, f, false);
                            call(&fun, vec![ident(&last, span)], span)
                        };
                        let s = Stmt::Assign {
                            target: ident(&acc, span),
                            op: Some(BinOp::Add),
                            value: add,
                            span,
                        };
                        (vec![s], Ty::Int)
                    }
                    "to_array" => {
                        let t = Ty::Array(Box::new(cur.clone()));
                        let empty = lit(self, ExprKind::Array(vec![]), &t)?;
                        bind(self, &acc, t.clone(), empty, true);
                        let push = Expr {
                            kind: ExprKind::Method {
                                recv: Box::new(ident(&acc, span)),
                                name: "push".into(),
                                args: vec![Arg {
                                    expr: ident(&last, span),
                                    inout: false,
                                }],
                            },
                            span,
                        };
                        (vec![Stmt::Expr(push)], t)
                    }
                    "each" => {
                        let (ft, f) = arg_fn(self, &args[0], vec![cur.clone()], Ty::Unit)?;
                        bind(self, &fun, ft, f, false);
                        let c = call(&fun, vec![ident(&last, span)], span);
                        (vec![Stmt::Expr(c)], Ty::Unit)
                    }
                    "any" | "all" | "find" => {
                        let (ft, f) = arg_fn(self, &args[0], vec![cur.clone()], Ty::Bool)?;
                        let none = Expr {
                            kind: ExprKind::Field {
                                base: Box::new(ident("Option", span)),
                                name: "None".into(),
                            },
                            span,
                        };
                        let (t, init, hit) = match name {
                            "any" => (Ty::Bool, ExprKind::Bool(false), ExprKind::Bool(true)),
                            "all" => (Ty::Bool, ExprKind::Bool(true), ExprKind::Bool(false)),
                            _ => (opt_ty(cur.clone()), none.kind, ExprKind::Unit),
                        };
                        let init = lit(self, init, &t)?;
                        bind(self, &acc, t.clone(), init, true);
                        bind(self, &fun, ft, f, false);
                        let test = call(&fun, vec![ident(&last, span)], span);
                        let (cond, value) = match name {
                            "any" => (test, Expr { kind: hit, span }),
                            "all" => (
                                Expr {
                                    kind: ExprKind::Unary(UnOp::Not, Box::new(test)),
                                    span,
                                },
                                Expr { kind: hit, span },
                            ),
                            _ => (
                                test,
                                Expr {
                                    kind: ExprKind::Method {
                                        recv: Box::new(ident("Option", span)),
                                        name: "Some".into(),
                                        args: vec![Arg {
                                            expr: ident(&last, span),
                                            inout: false,
                                        }],
                                    },
                                    span,
                                },
                            ),
                        };
                        (
                            vec![if_then(
                                cond,
                                vec![assign(&acc, value, span), Stmt::Break(span)],
                                span,
                            )],
                            t,
                        )
                    }
                    _ => unreachable!(),
                }
            }
            Sink::For(var, body) => {
                let mut s = Vec::new();
                if var != "_" {
                    s.push(Stmt::Let {
                        name: var.to_string(),
                        mutable: false,
                        ty: None,
                        value: ident(&last, span),
                        span,
                    });
                }
                s.extend(body.stmts.iter().cloned());
                // the body's value is discarded
                s.push(Stmt::Expr(Expr {
                    kind: ExprKind::Unit,
                    span,
                }));
                (s, Ty::Unit)
            }
        };
        // the stages, innermost last, around the terminal statements
        let mut inner = terminal;
        for (i, (stage, _)) in stages.iter().enumerate().rev() {
            let (x, y) = (v(i), v(i + 1));
            let f = &names[i];
            inner = match stage {
                Stage::Map => {
                    let mut s = vec![Stmt::Let {
                        name: y,
                        mutable: false,
                        ty: None,
                        value: call(f, vec![ident(&x, span)], span),
                        span,
                    }];
                    s.extend(inner);
                    s
                }
                Stage::Enumerate => {
                    let pair = Expr {
                        kind: ExprKind::Tuple(vec![ident(f, span), ident(&x, span)]),
                        span,
                    };
                    let mut s = vec![
                        Stmt::Let {
                            name: y,
                            mutable: false,
                            ty: None,
                            value: pair,
                            span,
                        },
                        Stmt::Assign {
                            target: ident(f, span),
                            op: Some(BinOp::Add),
                            value: Expr {
                                kind: ExprKind::Int(1),
                                span,
                            },
                            span,
                        },
                    ];
                    s.extend(inner);
                    s
                }
                Stage::Filter => {
                    let mut s = vec![Stmt::Let {
                        name: y.clone(),
                        mutable: false,
                        ty: None,
                        value: ident(&x, span),
                        span,
                    }];
                    s.extend(inner);
                    vec![if_then(call(f, vec![ident(&x, span)], span), s, span)]
                }
                Stage::FilterMap => {
                    let arm = |pat: Pattern, stmts: Vec<Stmt>| Arm {
                        pat,
                        guard: None,
                        body: Expr {
                            kind: ExprKind::Block(block(stmts, span)),
                            span,
                        },
                        span,
                    };
                    vec![Stmt::Expr(Expr {
                        kind: ExprKind::Match {
                            scrut: Box::new(call(f, vec![ident(&x, span)], span)),
                            arms: vec![
                                arm(
                                    Pattern::Variant(
                                        "Option.Some".into(),
                                        vec![Pattern::Bind(y, span)],
                                        span,
                                    ),
                                    inner,
                                ),
                                arm(Pattern::Variant("Option.None".into(), vec![], span), vec![]),
                            ],
                            if_let: false,
                        },
                        span,
                    })]
                }
            };
        }
        let iter = if is_range {
            Expr {
                kind: ExprKind::Range {
                    lo: Box::new(ident(&src_name, span)),
                    hi: Box::new(ident(&range, span)),
                    inclusive: false,
                },
                span,
            }
        } else {
            ident(&src_name, span)
        };
        let lp = Stmt::For {
            var: v(0),
            iter,
            invariants: vec![],
            body: block(inner, span),
            span,
        };
        stmts.push(self.check_stmt(&lp)?);
        let tail = match result_ty {
            Ty::Unit => None,
            _ => Some(Box::new(self.check_expr(&ident(&acc, span), None)?)),
        };
        Ok(self.mk(
            TExprKind::Block(TBlock {
                stmts,
                tail,
                ty: result_ty.clone(),
            }),
            result_ty,
            span,
        ))
    }
}

/// `chain` with the receiver of its `.iter()` call replaced by the variable `src`.
fn replace_source(chain: &Expr, src: &str) -> Expr {
    let ExprKind::Method { recv, name, args } = &chain.kind else {
        return chain.clone();
    };
    let recv = if name == "iter" && args.is_empty() {
        Box::new(ident(src, recv.span))
    } else {
        Box::new(replace_source(recv, src))
    };
    Expr {
        kind: ExprKind::Method {
            recv,
            name: name.clone(),
            args: args.clone(),
        },
        span: chain.span,
    }
}
