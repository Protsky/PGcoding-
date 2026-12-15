//! `const` items: evaluated at compile time, then used as literals.

use super::*;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum CVal {
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Array(Vec<CVal>),
    Tuple(Vec<CVal>),
    /// a struct literal: the struct's name as written, and its fields
    Struct(String, Vec<(String, CVal)>),
}

#[derive(Clone)]
pub(super) struct ConstInfo {
    pub public: bool,
    pub module: usize,
    pub prefix: String,
    pub te: TypeExpr,
    pub expr: Expr,
    pub span: Span,
    /// the value as a literal expression, once evaluated
    pub value: Option<(Expr, Ty)>,
}

/// Evaluation stops at a constant that is not evaluated yet.
enum Stop {
    Wait,
    Fail(Diag),
}

fn fail(span: Span, msg: impl Into<String>) -> Stop {
    Stop::Fail(
        err(span, "E0370", msg).help(
            "a constant may use literals, operators, arrays, tuples, struct literals, `if`, `.len()`, indexing, fields and other constants",
        ),
    )
}

impl Checker {
    /// Collects and evaluates every `const` item, in dependency order.
    pub(super) fn collect_consts(&mut self, mods: &[ModuleSrc]) -> Result<()> {
        for (mi, m) in mods.iter().enumerate() {
            for item in &m.ast.items {
                if let Item::Const(k) = item {
                    let q = qual(&m.prefix, &k.name);
                    if self.consts.contains_key(&q) || self.sigs.contains_key(&q) {
                        return Err(err(
                            k.span,
                            "E0203",
                            format!("`{}` is defined twice", k.name),
                        ));
                    }
                    self.consts.insert(
                        q,
                        ConstInfo {
                            public: k.public || m.prefix == "std",
                            module: mi,
                            prefix: m.prefix.clone(),
                            te: k.ty.clone(),
                            expr: k.value.clone(),
                            span: k.span,
                            value: None,
                        },
                    );
                }
            }
        }
        let mut order: Vec<String> = self.consts.keys().cloned().collect();
        order.sort();
        loop {
            let mut progress = false;
            for q in &order {
                if self.consts[q].value.is_some() {
                    continue;
                }
                let info = self.consts[q].clone();
                self.cur_mod = info.module;
                match self.const_eval(&info.expr) {
                    Ok(v) => {
                        let ty = self.resolve_ty(&info.te, &[])?;
                        self.const_fits(&v, &ty, info.expr.span)?;
                        let lit = to_expr(&v, info.expr.span);
                        self.consts.get_mut(q).unwrap().value = Some((lit, ty));
                        progress = true;
                    }
                    Err(Stop::Fail(d)) => return Err(d),
                    Err(Stop::Wait) => {}
                }
            }
            if !progress {
                break;
            }
        }
        if let Some((q, k)) = self.consts.iter().find(|(_, k)| k.value.is_none()) {
            return Err(err(
                k.span,
                "E0370",
                format!("constant `{}` depends on itself", short(q)),
            ));
        }
        Ok(())
    }

    /// The constant `name` refers to, if any (qualified name).
    pub(super) fn resolve_const(&self, name: &str) -> Option<String> {
        self.resolve_name(name, &|q| self.consts.contains_key(q))
    }

    /// A use of a constant: its literal value, typed as declared.
    pub(super) fn check_const_use(&mut self, q: &str, name: &str, span: Span) -> Result<TExpr> {
        let k = self.consts[q].clone();
        if !self.visible(q, k.public, &k.prefix) {
            return Err(err(
                span,
                "E0201",
                format!("constant `{}` is private to its module", name),
            )
            .help("mark it `pub` in its module"));
        }
        let (lit, ty) = k.value.expect("constants are evaluated before bodies");
        let lit = Expr { span, ..lit };
        // struct names in the value are those of the constant's module
        let here = std::mem::replace(&mut self.cur_mod, k.module);
        let e = self.check_expr(&lit, Some(&ty));
        self.cur_mod = here;
        let e = e?;
        self.expect_ty(&ty, &e.ty, span, "constant")?;
        Ok(e)
    }

    fn const_eval(&self, e: &Expr) -> std::result::Result<CVal, Stop> {
        let sp = e.span;
        Ok(match &e.kind {
            ExprKind::Int(n) => CVal::Int(*n),
            ExprKind::Float(f) => CVal::Float(*f),
            ExprKind::Bool(b) => CVal::Bool(*b),
            ExprKind::Str(parts) => {
                let mut s = String::new();
                for p in parts {
                    match p {
                        StrPart::Lit(l) => s.push_str(l),
                        StrPart::Expr(x) => match self.const_eval(x)? {
                            CVal::Int(n) => s.push_str(&n.to_string()),
                            CVal::Bool(b) => s.push_str(if b { "true" } else { "false" }),
                            CVal::Str(t) => s.push_str(&t),
                            _ => {
                                return Err(fail(
                                    x.span,
                                    "only `Int`, `Bool` and `Str` constants can be interpolated in a constant",
                                ));
                            }
                        },
                    }
                }
                CVal::Str(s)
            }
            ExprKind::Ident(n) => self.const_ref(n, sp)?,
            ExprKind::Field { base, name } => match &base.kind {
                ExprKind::Ident(m) if self.m().imports.contains_key(m) => {
                    self.const_ref(&format!("{}.{}", m, name), sp)?
                }
                _ => match self.const_eval(base)? {
                    CVal::Struct(_, fs) => match fs.iter().find(|(f, _)| f == name) {
                        Some((_, v)) => v.clone(),
                        None => {
                            return Err(fail(sp, format!("no field `{}` in this constant", name)));
                        }
                    },
                    _ => return Err(fail(sp, "field access is not a constant expression")),
                },
            },
            ExprKind::StructLit {
                name,
                fields,
                base: None,
            } => CVal::Struct(
                name.clone(),
                fields
                    .iter()
                    .map(|(f, x, _)| Ok((f.clone(), self.const_eval(x)?)))
                    .collect::<std::result::Result<_, Stop>>()?,
            ),
            ExprKind::Array(xs) => CVal::Array(
                xs.iter()
                    .map(|x| self.const_eval(x))
                    .collect::<std::result::Result<_, _>>()?,
            ),
            ExprKind::Tuple(xs) => CVal::Tuple(
                xs.iter()
                    .map(|x| self.const_eval(x))
                    .collect::<std::result::Result<_, _>>()?,
            ),
            ExprKind::Unary(op, x) => match (op, self.const_eval(x)?) {
                (UnOp::Neg, CVal::Int(n)) => CVal::Int(
                    n.checked_neg()
                        .ok_or_else(|| fail(sp, "integer overflow in a constant"))?,
                ),
                (UnOp::Neg, CVal::Float(f)) => CVal::Float(-f),
                (UnOp::Not, CVal::Bool(b)) => CVal::Bool(!b),
                _ => return Err(fail(sp, "operator does not apply to this constant")),
            },
            ExprKind::Binary(op, a, b) => {
                let x = self.const_eval(a)?;
                // short-circuit like the program would
                if let (BinOp::And | BinOp::Or, CVal::Bool(l)) = (op, &x) {
                    if (*op == BinOp::And && !l) || (*op == BinOp::Or && *l) {
                        return Ok(CVal::Bool(*l));
                    }
                }
                let y = self.const_eval(b)?;
                binary(*op, x, y, sp)?
            }
            ExprKind::Index { base, index } => {
                match (self.const_eval(base)?, self.const_eval(index)?) {
                    (CVal::Array(xs), CVal::Int(i)) => xs
                        .get(usize::try_from(i).unwrap_or(usize::MAX))
                        .cloned()
                        .ok_or_else(|| {
                            fail(sp, format!("index {} out of bounds in a constant", i))
                        })?,
                    _ => return Err(fail(sp, "indexing needs an array and an `Int`")),
                }
            }
            ExprKind::TupleField { base, index } => match self.const_eval(base)? {
                CVal::Tuple(xs) if *index < xs.len() => xs[*index].clone(),
                _ => return Err(fail(sp, "no such tuple field")),
            },
            ExprKind::Method { recv, name, args } if name == "len" && args.is_empty() => {
                match self.const_eval(recv)? {
                    CVal::Str(s) => CVal::Int(s.len() as i64),
                    CVal::Array(xs) => CVal::Int(xs.len() as i64),
                    _ => return Err(fail(sp, "`len` needs a string or an array")),
                }
            }
            ExprKind::If { cond, then, else_ } => match self.const_eval(cond)? {
                CVal::Bool(c) => {
                    if c {
                        self.const_block(then, sp)?
                    } else {
                        match else_ {
                            Some(e) => self.const_eval(e)?,
                            None => return Err(fail(sp, "a constant `if` needs an `else`")),
                        }
                    }
                }
                _ => return Err(fail(cond.span, "condition is not a `Bool`")),
            },
            ExprKind::Block(b) => self.const_block(b, sp)?,
            _ => return Err(fail(sp, "this is not a constant expression")),
        })
    }

    fn const_block(&self, b: &Block, sp: Span) -> std::result::Result<CVal, Stop> {
        match b.stmts.as_slice() {
            [Stmt::Expr(e)] => self.const_eval(e),
            _ => Err(fail(
                sp,
                "a block in a constant must be a single expression",
            )),
        }
    }

    fn const_ref(&self, name: &str, sp: Span) -> std::result::Result<CVal, Stop> {
        let Some(q) = self.resolve_const(name) else {
            return Err(fail(sp, format!("`{}` is not a constant", name)));
        };
        let k = &self.consts[&q];
        if !self.visible(&q, k.public, &k.prefix) {
            return Err(Stop::Fail(err(
                sp,
                "E0201",
                format!("constant `{}` is private to its module", name),
            )));
        }
        match &k.value {
            Some((lit, _)) => self.const_eval(lit),
            None => Err(Stop::Wait),
        }
    }

    /// Checks a value against the declared type of its constant.
    fn const_fits(&self, v: &CVal, t: &Ty, sp: Span) -> Result<()> {
        let ok = match (v, t) {
            (CVal::Int(_), Ty::Int) | (CVal::Float(_), Ty::Float) => true,
            (CVal::Bool(_), Ty::Bool) | (CVal::Str(_), Ty::Str) => true,
            (CVal::Int(n), Ty::IntN(w)) => {
                let (lo, hi) = w.range();
                if *n < lo || *n > hi {
                    return Err(err(
                        sp,
                        "E0300",
                        format!("{} does not fit in `{}`", n, w.name()),
                    ));
                }
                true
            }
            (CVal::Array(xs), Ty::Array(e)) => {
                for x in xs {
                    self.const_fits(x, e, sp)?;
                }
                true
            }
            (CVal::Tuple(xs), Ty::Tuple(ts)) if xs.len() == ts.len() => {
                for (x, t) in xs.iter().zip(ts) {
                    self.const_fits(x, t, sp)?;
                }
                true
            }
            (CVal::Struct(name, fs), Ty::Adt(q, targs)) if targs.is_empty() => {
                let Some(s) = self.structs.get(q) else {
                    return Err(err(sp, "E0300", format!("`{}` is not a struct", t)));
                };
                if self.resolve_type_name(name, sp).ok().as_deref() != Some(q.as_str()) {
                    return Err(err(
                        sp,
                        "E0300",
                        format!("constant value is a `{}`, not a `{}`", name, t),
                    ));
                }
                for (f, fty) in &s.fields {
                    match fs.iter().filter(|(g, _)| g == f).count() {
                        1 => {}
                        0 => {
                            return Err(err(
                                sp,
                                "E0310",
                                format!("missing field `{}` in `{}`", f, name),
                            ));
                        }
                        _ => return Err(err(sp, "E0310", format!("field `{}` given twice", f))),
                    }
                    let v = &fs.iter().find(|(g, _)| g == f).unwrap().1;
                    self.const_fits(v, fty, sp)?;
                }
                if let Some((g, _)) = fs
                    .iter()
                    .find(|(g, _)| !s.fields.iter().any(|(f, _)| f == g))
                {
                    return Err(err(sp, "E0310", format!("`{}` has no field `{}`", name, g)));
                }
                true
            }
            _ => false,
        };
        if ok {
            Ok(())
        } else {
            Err(err(
                sp,
                "E0300",
                format!("constant value does not have the declared type `{}`", t),
            ))
        }
    }
}

fn binary(op: BinOp, x: CVal, y: CVal, sp: Span) -> std::result::Result<CVal, Stop> {
    use CVal::*;
    let ovf = || fail(sp, "integer overflow in a constant");
    Ok(match (op, x, y) {
        (BinOp::Add, Int(a), Int(b)) => Int(a.checked_add(b).ok_or_else(ovf)?),
        (BinOp::Sub, Int(a), Int(b)) => Int(a.checked_sub(b).ok_or_else(ovf)?),
        (BinOp::Mul, Int(a), Int(b)) => Int(a.checked_mul(b).ok_or_else(ovf)?),
        (BinOp::Div, Int(_), Int(0)) => return Err(fail(sp, "division by zero in a constant")),
        (BinOp::Div, Int(a), Int(b)) => Int(a.checked_div(b).ok_or_else(ovf)?),
        (BinOp::Rem, Int(_), Int(0)) => return Err(fail(sp, "remainder by zero in a constant")),
        (BinOp::Rem, Int(a), Int(b)) => Int(if b == -1 { 0 } else { a % b }),
        (BinOp::BitAnd, Int(a), Int(b)) => Int(a & b),
        (BinOp::BitOr, Int(a), Int(b)) => Int(a | b),
        (BinOp::BitXor, Int(a), Int(b)) => Int(a ^ b),
        (BinOp::Shl, Int(a), Int(b)) => {
            if !(0..64).contains(&b) || (a << b) >> b != a {
                return Err(ovf());
            }
            Int(a << b)
        }
        (BinOp::Shr, Int(a), Int(b)) => {
            if !(0..64).contains(&b) {
                return Err(ovf());
            }
            Int(a >> b)
        }
        (BinOp::Add, Float(a), Float(b)) => Float(a + b),
        (BinOp::Sub, Float(a), Float(b)) => Float(a - b),
        (BinOp::Mul, Float(a), Float(b)) => Float(a * b),
        (BinOp::Div, Float(a), Float(b)) => Float(a / b),
        (BinOp::Add, Str(a), Str(b)) => Str(a + &b),
        (BinOp::And, Bool(a), Bool(b)) => Bool(a && b),
        (BinOp::Or, Bool(a), Bool(b)) => Bool(a || b),
        (BinOp::Eq, a, b) => Bool(a == b),
        (BinOp::Ne, a, b) => Bool(a != b),
        (op @ (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge), a, b) => {
            let ord = match (&a, &b) {
                (Int(x), Int(y)) => x.partial_cmp(y),
                (Float(x), Float(y)) => x.partial_cmp(y),
                (Str(x), Str(y)) => x.partial_cmp(y),
                _ => None,
            };
            let Some(o) = ord else {
                return Err(fail(sp, "these constants cannot be compared"));
            };
            Bool(match op {
                BinOp::Lt => o.is_lt(),
                BinOp::Le => o.is_le(),
                BinOp::Gt => o.is_gt(),
                _ => o.is_ge(),
            })
        }
        _ => return Err(fail(sp, "operator does not apply to these constants")),
    })
}

/// A literal expression for a constant value.
fn to_expr(v: &CVal, span: Span) -> Expr {
    let kind = match v {
        CVal::Int(n) if *n < 0 => ExprKind::Unary(
            UnOp::Neg,
            Box::new(Expr {
                kind: ExprKind::Int(n.wrapping_neg()),
                span,
            }),
        ),
        CVal::Int(n) => ExprKind::Int(*n),
        CVal::Float(f) if *f < 0.0 => ExprKind::Unary(
            UnOp::Neg,
            Box::new(Expr {
                kind: ExprKind::Float(-f),
                span,
            }),
        ),
        CVal::Float(f) => ExprKind::Float(*f),
        CVal::Bool(b) => ExprKind::Bool(*b),
        CVal::Str(s) => ExprKind::Str(vec![StrPart::Lit(s.clone())]),
        CVal::Array(xs) => ExprKind::Array(xs.iter().map(|x| to_expr(x, span)).collect()),
        CVal::Tuple(xs) => ExprKind::Tuple(xs.iter().map(|x| to_expr(x, span)).collect()),
        CVal::Struct(name, fs) => ExprKind::StructLit {
            name: name.clone(),
            fields: fs
                .iter()
                .map(|(f, v)| (f.clone(), to_expr(v, span), span))
                .collect(),
            base: None,
        },
    };
    Expr { kind, span }
}
