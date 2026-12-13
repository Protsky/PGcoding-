//! Pattern checking, `match` typing, exhaustiveness and reachability
//! (usefulness algorithm after Maranget, "Warnings for pattern matching", 2007).

use super::*;

#[derive(Clone, Debug, PartialEq)]
enum Ctor {
    Variant(usize),
    True,
    False,
    Tuple,
}

#[derive(Clone, Debug)]
enum P {
    Wild,
    Ctor(Ctor, Vec<P>),
    Lit(String),
}

impl Checker {
    pub(super) fn check_match(
        &mut self,
        scrut: &Expr,
        arms: &[Arm],
        span: Span,
        expected: Option<&Ty>,
    ) -> Result<TExpr> {
        let s = self.check_expr(scrut, None)?;
        let st = s.ty.clone();
        if arms.is_empty() {
            return Err(err(span, "E0340", "`match` needs at least one arm"));
        }
        let mut tarms = Vec::new();
        let mut result_ty: Option<Ty> = expected.cloned();
        let mut joined: Ty = Ty::Never;
        for arm in arms {
            self.push_scope();
            let r = (|| -> Result<TArm> {
                let pat = self.check_pattern(&arm.pat, &st)?;
                let guard = match &arm.guard {
                    Some(g) => {
                        let tg = self.check_expr(g, Some(&Ty::Bool))?;
                        self.expect_ty(&Ty::Bool, &tg.ty, g.span, "match guard")?;
                        Some(tg)
                    }
                    None => None,
                };
                let body = self.check_expr(&arm.body, result_ty.as_ref())?;
                Ok(TArm { pat, guard, body })
            })();
            self.pop_scope();
            let ta = r?;
            joined = self.join(&joined, &ta.body.ty.clone(), arm.body.span, "match arms")?;
            if self.resolve(&joined) != Ty::Never && result_ty.is_none() {
                result_ty = Some(joined.clone());
            }
            tarms.push(ta);
        }
        // exhaustiveness & reachability
        let st_z = self.zonk(&st);
        let mut rows: Vec<Vec<P>> = Vec::new();
        for (arm, ta) in arms.iter().zip(tarms.iter()) {
            let row = vec![to_p(&ta.pat)];
            if self.useful(&rows, &row, std::slice::from_ref(&st_z)).is_none() {
                return Err(err(arm.pat.span(), "E0341", "this pattern is unreachable: earlier arms already cover it")
                    .help("remove the arm or move it before the arms that cover it"));
            }
            if ta.guard.is_none() {
                rows.push(row);
            }
        }
        if let Some(w) = self.useful(&rows, &[P::Wild], std::slice::from_ref(&st_z)) {
            let missing = self.show_p(&w[0], &st_z);
            let mut d = err(span, "E0342", format!("`match` is not exhaustive: `{}` is not covered", missing));
            d = d.help(if tarms.iter().any(|a| a.guard.is_some()) {
                "arms with `if` guards do not count toward exhaustiveness; add an arm without a guard".to_string()
            } else {
                format!("add an arm for `{}` (or a `_` arm)", missing)
            });
            return Err(d);
        }
        Ok(self.mk(TExprKind::Match(Box::new(s), tarms), joined, span))
    }

    pub(super) fn check_pattern(&mut self, p: &Pattern, ty: &Ty) -> Result<TPat> {
        match p {
            Pattern::Wild(_) => Ok(TPat::Wild),
            Pattern::Bind(name, span) => {
                self.decl_span = *span;
                let id = self.new_local(name, ty.clone(), false);
                Ok(TPat::Bind(id))
            }
            Pattern::Int(i, sp) => {
                self.expect_ty(ty, &Ty::Int, *sp, "pattern")?;
                Ok(TPat::Int(*i))
            }
            Pattern::Str(s, sp) => {
                self.expect_ty(ty, &Ty::Str, *sp, "pattern")?;
                Ok(TPat::Str(s.clone()))
            }
            Pattern::Bool(b, sp) => {
                self.expect_ty(ty, &Ty::Bool, *sp, "pattern")?;
                Ok(TPat::Bool(*b))
            }
            Pattern::Tuple(ps, sp) => {
                let elems: Vec<Ty> = match self.resolve(ty) {
                    Ty::Tuple(ts) if ts.len() == ps.len() => ts,
                    Ty::Var(_) => {
                        let ts: Vec<Ty> = ps.iter().map(|_| self.fresh()).collect();
                        self.unify(ty, &Ty::Tuple(ts.clone()));
                        ts
                    }
                    t => {
                        return Err(err(
                            *sp,
                            "E0343",
                            format!("tuple pattern with {} elements cannot match `{}`", ps.len(), self.zonk(&t)),
                        ));
                    }
                };
                let mut out = Vec::new();
                for (p, t) in ps.iter().zip(elems.iter()) {
                    out.push(self.check_pattern(p, t)?);
                }
                Ok(TPat::Tuple(out))
            }
            Pattern::Variant(name, args, sp) => {
                let vq = self.resolve_variant(name).ok_or_else(|| {
                    let mut d = err(*sp, "E0344", format!("unknown variant `{}`", name));
                    if let Ty::Adt(n, _) = self.resolve(ty) {
                        if let Some(e) = self.enums.get(&n) {
                            let names: Vec<String> = e.variants.iter().map(|v| v.0.clone()).collect();
                            d = d.help(format!("`{}` has variants: {}", short(&n), names.join(", ")));
                        }
                    }
                    d
                })?;
                let (eq, idx) = self.variants[&vq].clone();
                let info = self.enums[&eq].clone();
                let targs: Vec<Ty> = info.type_params.iter().map(|_| self.fresh()).collect();
                let vt = Ty::Adt(eq.clone(), targs.clone());
                if !self.unify(ty, &vt) {
                    return Err(err(
                        *sp,
                        "E0300",
                        format!("variant `{}` of `{}` cannot match a value of type `{}`", name, short(&eq), self.zonk(ty)),
                    ));
                }
                let fields = info.variants[idx].1.clone();
                if fields.len() != args.len() {
                    return Err(err(
                        *sp,
                        "E0317",
                        format!("variant `{}` has {} field(s), pattern gives {}", name, fields.len(), args.len()),
                    ));
                }
                let sub: HashMap<String, Ty> = info.type_params.iter().cloned().zip(targs).collect();
                let mut out = Vec::new();
                for (p, ft) in args.iter().zip(fields.iter()) {
                    out.push(self.check_pattern(p, &ft.subst(&sub))?);
                }
                Ok(TPat::Variant(idx, out))
            }
        }
    }

    // ---------------------------------------------------------------- usefulness

    fn ctors_of(&self, ty: &Ty) -> Option<Vec<(Ctor, Vec<Ty>)>> {
        match ty {
            Ty::Bool => Some(vec![(Ctor::True, vec![]), (Ctor::False, vec![])]),
            Ty::Tuple(ts) => Some(vec![(Ctor::Tuple, ts.clone())]),
            Ty::Adt(n, args) => {
                let e = self.enums.get(n)?;
                let sub: HashMap<String, Ty> = e.type_params.iter().cloned().zip(args.iter().cloned()).collect();
                Some(
                    e.variants
                        .iter()
                        .enumerate()
                        .map(|(i, (_, fs))| (Ctor::Variant(i), fs.iter().map(|f| f.subst(&sub)).collect()))
                        .collect(),
                )
            }
            _ => None,
        }
    }

    fn field_tys(&self, ty: &Ty, c: &Ctor) -> Vec<Ty> {
        self.ctors_of(ty)
            .and_then(|cs| cs.into_iter().find(|(k, _)| k == c).map(|(_, f)| f))
            .unwrap_or_default()
    }

    /// Returns a witness vector if `v` matches some value not matched by any row.
    fn useful(&self, rows: &[Vec<P>], v: &[P], tys: &[Ty]) -> Option<Vec<P>> {
        if v.is_empty() {
            return if rows.is_empty() { Some(vec![]) } else { None };
        }
        let ty = &tys[0];
        match &v[0] {
            P::Ctor(c, ps) => {
                let ftys = self.field_tys(ty, c);
                let arity = ps.len();
                let srows = specialize(rows, c, arity);
                let mut nv = ps.clone();
                nv.extend_from_slice(&v[1..]);
                let mut ntys = ftys;
                ntys.resize(arity, Ty::Unit);
                ntys.extend_from_slice(&tys[1..]);
                let w = self.useful(&srows, &nv, &ntys)?;
                let mut out = vec![P::Ctor(c.clone(), w[..arity].to_vec())];
                out.extend_from_slice(&w[arity..]);
                Some(out)
            }
            P::Lit(l) => {
                let srows: Vec<Vec<P>> = rows
                    .iter()
                    .filter_map(|r| match &r[0] {
                        P::Lit(l2) if l2 == l => Some(r[1..].to_vec()),
                        P::Wild => Some(r[1..].to_vec()),
                        _ => None,
                    })
                    .collect();
                let w = self.useful(&srows, &v[1..], &tys[1..])?;
                let mut out = vec![P::Lit(l.clone())];
                out.extend(w);
                Some(out)
            }
            P::Wild => {
                let used: Vec<Ctor> = rows
                    .iter()
                    .filter_map(|r| match &r[0] {
                        P::Ctor(c, _) => Some(c.clone()),
                        _ => None,
                    })
                    .collect();
                let all = self.ctors_of(ty);
                if let Some(all) = &all {
                    if !all.is_empty() && all.iter().all(|(c, _)| used.contains(c)) {
                        for (c, ftys) in all {
                            let arity = ftys.len();
                            let srows = specialize(rows, c, arity);
                            let mut nv = vec![P::Wild; arity];
                            nv.extend_from_slice(&v[1..]);
                            let mut ntys = ftys.clone();
                            ntys.extend_from_slice(&tys[1..]);
                            if let Some(w) = self.useful(&srows, &nv, &ntys) {
                                let mut out = vec![P::Ctor(c.clone(), w[..arity].to_vec())];
                                out.extend_from_slice(&w[arity..]);
                                return Some(out);
                            }
                        }
                        return None;
                    }
                }
                let drows: Vec<Vec<P>> = rows
                    .iter()
                    .filter(|r| matches!(r[0], P::Wild))
                    .map(|r| r[1..].to_vec())
                    .collect();
                let w = self.useful(&drows, &v[1..], &tys[1..])?;
                let head = match &all {
                    Some(all) if !all.is_empty() => {
                        let (c, f) = all.iter().find(|(c, _)| !used.contains(c)).unwrap();
                        P::Ctor(c.clone(), vec![P::Wild; f.len()])
                    }
                    _ => P::Wild,
                };
                let mut out = vec![head];
                out.extend(w);
                Some(out)
            }
        }
    }

    fn show_p(&self, p: &P, ty: &Ty) -> String {
        match p {
            P::Wild => "_".into(),
            P::Lit(l) => l.clone(),
            P::Ctor(Ctor::True, _) => "true".into(),
            P::Ctor(Ctor::False, _) => "false".into(),
            P::Ctor(Ctor::Tuple, ps) => {
                let ts = self.field_tys(ty, &Ctor::Tuple);
                let parts: Vec<String> = ps
                    .iter()
                    .enumerate()
                    .map(|(i, p)| self.show_p(p, ts.get(i).unwrap_or(&Ty::Unit)))
                    .collect();
                format!("({})", parts.join(", "))
            }
            P::Ctor(c @ Ctor::Variant(i), ps) => {
                let name = match ty {
                    Ty::Adt(n, _) => self.enums.get(n).map(|e| e.variants[*i].0.clone()).unwrap_or_default(),
                    _ => "?".into(),
                };
                if ps.is_empty() {
                    name
                } else {
                    let ts = self.field_tys(ty, c);
                    let parts: Vec<String> = ps
                        .iter()
                        .enumerate()
                        .map(|(k, p)| self.show_p(p, ts.get(k).unwrap_or(&Ty::Unit)))
                        .collect();
                    format!("{}({})", name, parts.join(", "))
                }
            }
        }
    }
}

fn specialize(rows: &[Vec<P>], c: &Ctor, arity: usize) -> Vec<Vec<P>> {
    rows.iter()
        .filter_map(|r| match &r[0] {
            P::Ctor(c2, ps) if c2 == c => {
                let mut n = ps.clone();
                n.extend_from_slice(&r[1..]);
                Some(n)
            }
            P::Wild => {
                let mut n = vec![P::Wild; arity];
                n.extend_from_slice(&r[1..]);
                Some(n)
            }
            _ => None,
        })
        .collect()
}

fn to_p(p: &TPat) -> P {
    match p {
        TPat::Wild | TPat::Bind(_) => P::Wild,
        TPat::Int(i) => P::Lit(i.to_string()),
        TPat::Str(s) => P::Lit(format!("{:?}", s)),
        TPat::Bool(true) => P::Ctor(Ctor::True, vec![]),
        TPat::Bool(false) => P::Ctor(Ctor::False, vec![]),
        TPat::Variant(i, ps) => P::Ctor(Ctor::Variant(*i), ps.iter().map(to_p).collect()),
        TPat::Tuple(ps) => P::Ctor(Ctor::Tuple, ps.iter().map(to_p).collect()),
    }
}
