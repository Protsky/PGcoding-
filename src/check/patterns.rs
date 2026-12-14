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
    /// array pattern: prefix, and the suffix if it has a `..` (otherwise fixed length)
    Slice(Vec<P>, Option<Vec<P>>),
}

impl Checker {
    pub(super) fn check_match(
        &mut self,
        scrut: &Expr,
        arms: &[Arm],
        span: Span,
        expected: Option<&Ty>,
        discard: bool,
        if_let: bool,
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
                self.pat_binds.clear();
                self.or_reuse = None;
                let pat = self.check_pattern(&arm.pat, &st)?;
                let guard = match &arm.guard {
                    Some(g) => {
                        // the guard is tried with each combination of alternatives
                        let n = or_combinations(&pat);
                        if n > 16 {
                            return Err(err(
                                arm.pat.span(),
                                "E0348",
                                format!(
                                    "this guarded pattern has {} combinations of alternatives (at most 16)",
                                    if n == usize::MAX { "too many".to_string() } else { n.to_string() }
                                ),
                            )
                            .help("split it into several arms with the same guard"));
                        }
                        let tg = self.check_expr(g, Some(&Ty::Bool))?;
                        self.expect_ty(&Ty::Bool, &tg.ty, g.span, "match guard")?;
                        Some(tg)
                    }
                    None => None,
                };
                if discard {
                    // a statement: each arm's value is dropped, so the arms need not agree
                    self.discard_next = true;
                    let body = self.check_expr(&arm.body, None)?;
                    self.not_ignored(&body)?;
                    return Ok(TArm { pat, guard, body });
                }
                let body = self.check_expr(&arm.body, result_ty.as_ref())?;
                Ok(TArm { pat, guard, body })
            })();
            self.pop_scope();
            let ta = r?;
            if discard {
                if self.resolve(&ta.body.ty) != Ty::Never {
                    joined = Ty::Unit;
                }
                tarms.push(ta);
                continue;
            }
            let what = if if_let {
                "`if let` branches"
            } else {
                "match arms"
            };
            joined = self.join(&joined, &ta.body.ty.clone(), arm.body.span, what)?;
            if self.resolve(&joined) != Ty::Never && result_ty.is_none() {
                result_ty = Some(joined.clone());
            }
            tarms.push(ta);
        }
        // exhaustiveness & reachability
        let st_z = self.zonk(&st);
        let mut rows: Vec<Vec<P>> = Vec::new();
        for (arm, ta) in arms.iter().zip(tarms.iter()) {
            // each alternative of a top-level or-pattern is checked on its own
            let alts: Vec<(Vec<P>, Span)> = match (&ta.pat, &arm.pat) {
                (TPat::Or(tps), Pattern::Or(ps, _)) => tps
                    .iter()
                    .zip(ps.iter())
                    .map(|(t, p)| (to_ps(t), p.span()))
                    .collect(),
                _ => vec![(to_ps(&ta.pat), arm.pat.span())],
            };
            let n_alts = alts.len();
            let mut dead = 0;
            for (ps, asp) in alts {
                let mut useful_any = false;
                for p in ps {
                    let row = vec![p];
                    if self
                        .useful(&rows, &row, std::slice::from_ref(&st_z))
                        .is_some()
                    {
                        useful_any = true;
                        if ta.guard.is_none() {
                            rows.push(row);
                        }
                    }
                }
                if !useful_any {
                    dead += 1;
                    if n_alts > 1 && dead < n_alts {
                        return Err(err(
                            asp,
                            "E0341",
                            "this alternative is unreachable: earlier patterns already cover it",
                        )
                        .help("remove this alternative"));
                    }
                }
            }
            if dead == n_alts && if_let {
                // only the synthetic `_` arm can be dead: the pattern always matches
                return Err(err(
                    arms[0].pat.span(),
                    "E0341",
                    "this `let` pattern always matches, so `if let` / `while let` never takes the other path",
                )
                .help("bind it with a plain `let` (for `while let`, use `while true`)"));
            }
            if dead == n_alts {
                return Err(err(
                    arm.pat.span(),
                    "E0341",
                    "this pattern is unreachable: earlier arms already cover it",
                )
                .help("remove the arm or move it before the arms that cover it"));
            }
        }
        if let Some(w) = self.useful(&rows, &[P::Wild], std::slice::from_ref(&st_z)) {
            let missing = self.show_p(&w[0], &st_z);
            let mut d = err(
                span,
                "E0342",
                format!("`match` is not exhaustive: `{}` is not covered", missing),
            );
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
                if self.pat_binds.iter().any(|(n, _)| n == name) {
                    return Err(err(
                        *span,
                        "E0346",
                        format!("`{}` is bound more than once in this pattern", name),
                    ));
                }
                if let Some(m) = &self.or_reuse {
                    let Some(&id) = m.get(name) else {
                        return Err(err(
                            *span,
                            "E0345",
                            format!("`{}` is not bound in every alternative", name),
                        )
                        .help("each alternative of an or-pattern must bind the same names"));
                    };
                    let lt = self.ctx().locals[id].ty.clone();
                    self.expect_ty(&lt, ty, *span, &format!("`{}` in this alternative", name))?;
                    self.pat_binds.push((name.clone(), id));
                    return Ok(TPat::Bind(id));
                }
                self.decl_span = *span;
                let id = self.new_local(name, ty.clone(), false);
                self.pat_binds.push((name.clone(), id));
                Ok(TPat::Bind(id))
            }
            Pattern::Or(alts, _) => {
                let outer = std::mem::take(&mut self.pat_binds);
                let first = self.check_pattern(&alts[0], ty)?;
                let names: Vec<(String, LocalId)> = std::mem::take(&mut self.pat_binds);
                let saved = self.or_reuse.replace(names.iter().cloned().collect());
                let mut out = vec![first];
                for a in &alts[1..] {
                    let r = self.check_pattern(a, ty);
                    let got = std::mem::take(&mut self.pat_binds);
                    let tp = match r {
                        Ok(t) => t,
                        Err(e) => {
                            self.or_reuse = saved;
                            return Err(e);
                        }
                    };
                    if let Some((n, _)) =
                        names.iter().find(|(n, _)| !got.iter().any(|(g, _)| g == n))
                    {
                        self.or_reuse = saved;
                        return Err(err(
                            a.span(),
                            "E0345",
                            format!("`{}` is not bound in every alternative", n),
                        )
                        .help("each alternative of an or-pattern must bind the same names"));
                    }
                    out.push(tp);
                }
                self.or_reuse = saved;
                self.pat_binds = outer;
                self.pat_binds.extend(names);
                Ok(TPat::Or(out))
            }
            Pattern::Slice(pre, rest, suf, sp) => {
                let et = match self.resolve(ty) {
                    Ty::Array(e) => *e,
                    Ty::Var(_) => {
                        let e = self.fresh();
                        self.unify(ty, &Ty::Array(Box::new(e.clone())));
                        e
                    }
                    t => {
                        return Err(err(
                            *sp,
                            "E0343",
                            format!("slice pattern cannot match `{}`", self.zonk(&t)),
                        ));
                    }
                };
                let mut tpre = Vec::new();
                for p in pre {
                    tpre.push(self.check_pattern(p, &et)?);
                }
                let trest = match rest {
                    None => None,
                    Some(None) => Some(None),
                    Some(Some(name)) => {
                        if self.or_reuse.is_some() {
                            return Err(err(
                                *sp,
                                "E0347",
                                "a `..rest` binding cannot appear inside an or-pattern",
                            ));
                        }
                        if self.pat_binds.iter().any(|(n, _)| n == name) {
                            return Err(err(
                                *sp,
                                "E0346",
                                format!("`{}` is bound more than once in this pattern", name),
                            ));
                        }
                        self.decl_span = *sp;
                        let id = self.new_local(name, ty.clone(), false);
                        self.pat_binds.push((name.clone(), id));
                        Some(Some(id))
                    }
                };
                let mut tsuf = Vec::new();
                for p in suf {
                    tsuf.push(self.check_pattern(p, &et)?);
                }
                Ok(TPat::Slice(tpre, trest, tsuf))
            }
            Pattern::Int(i, sp) => {
                if let Ty::IntN(w) = self.resolve(ty) {
                    let (lo, hi) = w.range();
                    if *i < lo || *i > hi {
                        return Err(err(
                            *sp,
                            "E0300",
                            format!("{} does not fit in `{}`", i, w.name()),
                        ));
                    }
                    return Ok(TPat::Int(*i));
                }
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
            Pattern::Tuple(ps, sp) if ps.is_empty() => {
                // `()` matches the one value of the unit type, as in `Ok(()) => ...`.
                self.expect_ty(ty, &Ty::Unit, *sp, "pattern")?;
                Ok(TPat::Wild)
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
                            format!(
                                "tuple pattern with {} elements cannot match `{}`",
                                ps.len(),
                                self.zonk(&t)
                            ),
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
                            let names: Vec<String> =
                                e.variants.iter().map(|v| v.0.clone()).collect();
                            d = d.help(format!(
                                "`{}` has variants: {}",
                                short(&n),
                                names.join(", ")
                            ));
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
                        format!(
                            "variant `{}` of `{}` cannot match a value of type `{}`",
                            name,
                            short(&eq),
                            self.zonk(ty)
                        ),
                    ));
                }
                let fields = info.variants[idx].1.clone();
                let wild_all;
                let args = if matches!(args.as_slice(), [Pattern::Bind(n, _)] if n == "..") {
                    wild_all = vec![Pattern::Wild(*sp); fields.len()];
                    &wild_all
                } else {
                    args
                };
                if fields.len() != args.len() {
                    return Err(err(
                        *sp,
                        "E0317",
                        format!(
                            "variant `{}` has {} field(s), pattern gives {}",
                            name,
                            fields.len(),
                            args.len()
                        ),
                    ));
                }
                let sub: HashMap<String, Ty> =
                    info.type_params.iter().cloned().zip(targs).collect();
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
                let sub: HashMap<String, Ty> = e
                    .type_params
                    .iter()
                    .cloned()
                    .zip(args.iter().cloned())
                    .collect();
                Some(
                    e.variants
                        .iter()
                        .enumerate()
                        .map(|(i, (_, fs))| {
                            (Ctor::Variant(i), fs.iter().map(|f| f.subst(&sub)).collect())
                        })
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
        if let Ty::Array(et) = ty {
            if matches!(v[0], P::Slice(..)) || rows.iter().any(|r| matches!(r[0], P::Slice(..))) {
                return self.useful_arr(rows, v, tys, et);
            }
        }
        match &v[0] {
            P::Slice(..) => unreachable!(),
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

    /// Usefulness for array heads: lengths 0..L are distinct constructors, and every length
    /// >= L behaves the same (L exceeds every fixed length and every prefix+suffix).
    fn useful_arr(&self, rows: &[Vec<P>], v: &[P], tys: &[Ty], et: &Ty) -> Option<Vec<P>> {
        // L = max(longest prefix + longest suffix, longest fixed length + 1), so that in the
        // "length >= L" class no slot is both a prefix and a suffix position.
        let heads = rows.iter().map(|r| &r[0]).chain(std::iter::once(&v[0]));
        let (mut mp, mut ms, mut mf) = (0, 0, 0);
        for h in heads {
            match h {
                P::Slice(pre, None) => mf = mf.max(pre.len() + 1),
                P::Slice(pre, Some(suf)) => {
                    mp = mp.max(pre.len());
                    ms = ms.max(suf.len());
                }
                _ => {}
            }
        }
        let l = (mp + ms).max(mf);
        let mut cands: Vec<(usize, bool)> = (0..l).map(|n| (n, false)).collect();
        cands.push((l, true));
        for (n, min) in cands {
            let Some(head) = spec_arr(&v[0], n, min) else {
                continue;
            };
            let srows: Vec<Vec<P>> = rows
                .iter()
                .filter_map(|r| {
                    let mut h = spec_arr(&r[0], n, min)?;
                    h.extend_from_slice(&r[1..]);
                    Some(h)
                })
                .collect();
            let mut nv = head;
            nv.extend_from_slice(&v[1..]);
            let mut ntys = vec![et.clone(); n];
            ntys.extend_from_slice(&tys[1..]);
            if let Some(w) = self.useful(&srows, &nv, &ntys) {
                // a "length >= L" witness is shown as a length-L array, or `[_, .., _]` if all wild
                let all_wild = w[..n].iter().all(|p| matches!(p, P::Wild));
                let head = if min && all_wild {
                    P::Slice(w[..n].to_vec(), Some(vec![]))
                } else {
                    P::Slice(w[..n].to_vec(), None)
                };
                let mut out = vec![head];
                out.extend_from_slice(&w[n..]);
                return Some(out);
            }
        }
        None
    }

    fn show_p(&self, p: &P, ty: &Ty) -> String {
        match p {
            P::Wild => "_".into(),
            P::Slice(pre, rest) => {
                let et = match ty {
                    Ty::Array(e) => (**e).clone(),
                    _ => Ty::Unit,
                };
                let mut parts: Vec<String> = pre.iter().map(|p| self.show_p(p, &et)).collect();
                if let Some(suf) = rest {
                    parts.push("..".into());
                    parts.extend(suf.iter().map(|p| self.show_p(p, &et)));
                }
                format!("[{}]", parts.join(", "))
            }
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
                    Ty::Adt(n, _) => self
                        .enums
                        .get(n)
                        .map(|e| e.variants[*i].0.clone())
                        .unwrap_or_default(),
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

/// Expands or-patterns: one `P` per combination of alternatives.
fn to_ps(p: &TPat) -> Vec<P> {
    fn product(parts: &[Vec<P>]) -> Vec<Vec<P>> {
        let mut acc: Vec<Vec<P>> = vec![vec![]];
        for alts in parts {
            let mut next = Vec::new();
            for a in &acc {
                for x in alts {
                    let mut v = a.clone();
                    v.push(x.clone());
                    next.push(v);
                }
            }
            acc = next;
            if acc.len() > 4096 {
                break;
            }
        }
        acc
    }
    match p {
        TPat::Wild | TPat::Bind(_) => vec![P::Wild],
        TPat::Int(i) => vec![P::Lit(i.to_string())],
        TPat::Str(s) => vec![P::Lit(format!("{:?}", s))],
        TPat::Bool(true) => vec![P::Ctor(Ctor::True, vec![])],
        TPat::Bool(false) => vec![P::Ctor(Ctor::False, vec![])],
        TPat::Or(alts) => alts.iter().flat_map(to_ps).collect(),
        TPat::Variant(i, ps) => {
            let parts: Vec<Vec<P>> = ps.iter().map(to_ps).collect();
            product(&parts)
                .into_iter()
                .map(|v| P::Ctor(Ctor::Variant(*i), v))
                .collect()
        }
        TPat::Tuple(ps) => {
            let parts: Vec<Vec<P>> = ps.iter().map(to_ps).collect();
            product(&parts)
                .into_iter()
                .map(|v| P::Ctor(Ctor::Tuple, v))
                .collect()
        }
        TPat::Slice(pre, rest, suf) => {
            let mut parts: Vec<Vec<P>> = pre.iter().map(to_ps).collect();
            parts.extend(suf.iter().map(to_ps));
            let k = pre.len();
            product(&parts)
                .into_iter()
                .map(|v| {
                    let (a, b) = v.split_at(k);
                    P::Slice(a.to_vec(), rest.as_ref().map(|_| b.to_vec()))
                })
                .collect()
        }
    }
}

/// Specializes an array pattern head for "length is exactly `n`" (or, with `min`, "at least `n`").
fn spec_arr(head: &P, n: usize, min: bool) -> Option<Vec<P>> {
    match head {
        P::Slice(pre, None) => (!min && pre.len() == n).then(|| pre.clone()),
        P::Slice(pre, Some(suf)) => {
            let fixed = pre.len() + suf.len();
            if fixed > n {
                return None;
            }
            let mut v = pre.clone();
            v.extend(std::iter::repeat_n(P::Wild, n - fixed));
            v.extend(suf.iter().cloned());
            Some(v)
        }
        _ => Some(vec![P::Wild; n]),
    }
}

/// How many or-free patterns `p` stands for (saturating).
fn or_combinations(p: &TPat) -> usize {
    match p {
        TPat::Or(alts) => alts
            .iter()
            .map(or_combinations)
            .fold(0usize, |a, b| a.saturating_add(b)),
        TPat::Tuple(ps) | TPat::Variant(_, ps) => ps
            .iter()
            .map(or_combinations)
            .fold(1usize, |a, b| a.saturating_mul(b)),
        TPat::Slice(pre, _, suf) => pre
            .iter()
            .chain(suf.iter())
            .map(or_combinations)
            .fold(1usize, |a, b| a.saturating_mul(b)),
        _ => 1,
    }
}
