//! Type checker: name resolution, bidirectional type inference with unification,
//! mutability and exclusivity rules, exhaustiveness, contracts, lambda lifting.

use crate::ast::*;
use crate::diag::{Diag, Fix, Result, err};
use crate::tir::*;
use std::collections::{HashMap, HashSet};

pub struct ModuleSrc {
    pub prefix: String,
    pub ast: Module,
    pub imports: HashMap<String, String>,
    /// the package the module belongs to ("" outside a project) and the capabilities it was granted
    pub package: String,
    pub allow: Vec<String>,
}

#[derive(Clone)]
struct ModCtx {
    prefix: String,
    imports: HashMap<String, String>,
}

#[derive(Clone, Debug)]
enum SigKind {
    User,
    Extern(String),
}

#[derive(Clone, Debug)]
struct FnSig {
    type_params: Vec<(String, Vec<String>)>,
    params: Vec<(String, Ty, bool)>,
    ret: Ty,
    public: bool,
    module: String,
    kind: SigKind,
}

struct Pending {
    qname: String,
    decl: FnDecl,
    module: usize,
    self_ty: Option<Ty>,
    /// a trait's default body copied into an impl: `trait.method`
    default_of: Option<String>,
}

struct TypeDef {
    public: bool,
    module: String,
    span: Span,
}

/// `type Name = T [where PRED]`
#[derive(Clone)]
struct AliasInfo {
    public: bool,
    module: usize,
    prefix: String,
    te: TypeExpr,
    ty: Option<Ty>,
    pred: Option<Expr>,
}

struct FnCtx {
    locals: Vec<Local>,
    scopes: Vec<HashMap<String, LocalId>>,
    type_params: Vec<(String, Vec<String>)>,
    ret: Ty,
    loops: Vec<bool>, // has break
    /// For lambdas: outer LocalId -> inner capture LocalId
    capture_map: Vec<(LocalId, LocalId)>,
    is_lambda: bool,
    name: String,
    lambda_count: usize,
    /// `decreases` of the function: the measure and the local holding its entry value
    decreases: Vec<(Expr, LocalId)>,
}

pub struct Checker {
    mods: Vec<ModCtx>,
    typedefs: HashMap<String, TypeDef>,
    structs: HashMap<String, StructInfo>,
    enums: HashMap<String, EnumInfo>,
    variants: HashMap<String, (String, usize)>,
    sigs: HashMap<String, FnSig>,
    methods: HashMap<(String, String), String>,
    /// hidden locals of desugared `for x in iter` loops
    iter_counter: u32,
    vars: Vec<Option<Ty>>,
    obligations: Vec<(Ty, String, Span)>,
    ctxs: Vec<FnCtx>,
    out_fns: Vec<TFn>,
    cur_mod: usize,
    errors: Vec<Diag>,
    /// errors reported in the current function so far without stopping its check
    recovered: usize,
    /// checking a `test` block (where `expect_panic` is allowed)
    in_test: bool,
    /// The next `if`/`match` checked is a statement: its branches' values are dropped,
    /// so they need not have one type.
    discard_next: bool,
    /// The next block checked has its value dropped (so does its tail `if`/`match`).
    block_discards: bool,
    /// names bound by statements that failed: later errors that mention them are not
    /// reported, since they would only repeat the first
    poisoned: HashSet<String>,
    file_names: Vec<String>,
    lambda_buf: Vec<TFn>,
    traits: HashMap<String, TraitInfo>,
    /// (trait key, type key) -> the impl's type parameters with their bounds
    trait_impls: HashMap<(String, String), Vec<(String, Vec<String>)>>,
    trait_methods: HashSet<String>,
    /// what `Self` means while resolving types (impl blocks)
    self_alias: Option<Ty>,
    /// `Self` of the next `call_sig`, for a static trait method called as `T.f(...)`.
    force_self: Option<Ty>,
    /// explicit type arguments of `Type[A, B].f()`, for the impl's type parameters
    force_targs: Option<Vec<Ty>>,
    /// qualified names of `lemma` functions
    lemma_fns: HashSet<String>,
    /// declaration site recorded for the next local
    decl_span: Span,
    /// while checking the 2nd+ alternative of an or-pattern: names bound by the first
    or_reuse: Option<HashMap<String, LocalId>>,
    /// names bound by the pattern being checked
    pat_binds: Vec<(String, LocalId)>,
    aliases: HashMap<String, AliasInfo>,
    /// struct fields declared with a refinement type: (struct, field) -> aliases
    field_refine: HashMap<(String, String), Vec<String>>,
    /// see `Program::field_uses`
    field_uses: Vec<(Span, String, usize)>,
    consts: HashMap<String, consts::ConstInfo>,
}

#[derive(Clone)]
struct TraitInfo {
    public: bool,
    module: usize,
    methods: Vec<(FnDecl, bool)>,
}

pub(crate) mod calls;
mod consts;
mod fuse;
mod patterns;

fn qual(prefix: &str, name: &str) -> String {
    format!("{}.{}", prefix, name)
}

pub fn opt_ty(t: Ty) -> Ty {
    Ty::Adt("std.Option".into(), vec![t])
}
pub fn res_ty(t: Ty, e: Ty) -> Ty {
    Ty::Adt("std.Result".into(), vec![t, e])
}

/// At most this many errors are reported from one function before its check stops.
const MAX_RECOVERED: usize = 20;

pub fn check_program(
    mods: Vec<ModuleSrc>,
    file_names: Vec<String>,
) -> std::result::Result<Program, Vec<Diag>> {
    let mut c = Checker {
        mods: mods
            .iter()
            .map(|m| ModCtx {
                prefix: m.prefix.clone(),
                imports: m.imports.clone(),
            })
            .collect(),
        typedefs: HashMap::new(),
        structs: HashMap::new(),
        enums: HashMap::new(),
        variants: HashMap::new(),
        sigs: HashMap::new(),
        methods: HashMap::new(),
        vars: Vec::new(),
        obligations: Vec::new(),
        ctxs: Vec::new(),
        out_fns: Vec::new(),
        cur_mod: 0,
        errors: Vec::new(),
        recovered: 0,
        in_test: false,
        discard_next: false,
        block_discards: false,
        poisoned: HashSet::new(),
        file_names,
        lambda_buf: Vec::new(),
        traits: HashMap::new(),
        trait_impls: HashMap::new(),
        trait_methods: HashSet::new(),
        iter_counter: 0,
        self_alias: None,
        force_self: None,
        force_targs: None,
        lemma_fns: HashSet::new(),
        decl_span: Span::default(),
        or_reuse: None,
        pat_binds: Vec::new(),
        aliases: HashMap::new(),
        field_refine: HashMap::new(),
        field_uses: vec![],
        consts: HashMap::new(),
    };
    let mut pending = Vec::new();
    let mut tests = Vec::new();
    if let Err(e) = c.collect(&mods, &mut pending, &mut tests) {
        c.errors.push(e);
        return Err(c.errors);
    }
    // errors of impls that leave every signature known (a missing method, a method the
    // trait does not have, a signature that differs from the trait's) are in `c.errors`
    // already; the bodies are still checked, so they are reported together
    // A trait's default bodies are checked once, as generic functions over
    // `Self: Trait + Show + Eq + Hash`, so they are checked without any impl, report an error
    // once, and can use only what the trait (and Show, Eq, Hash) provides. The copies made for each impl are then checked
    // again (for code generation); a body that failed here is not checked again.
    let mut defaults: Vec<(String, usize, FnDecl)> = c
        .traits
        .iter()
        .flat_map(|(q, ti)| {
            ti.methods
                .iter()
                .filter(|(_, has)| *has)
                .map(|(f, _)| (q.clone(), ti.module, f.clone()))
                .collect::<Vec<_>>()
        })
        .collect();
    defaults.sort_by(|a, b| (a.0.as_str(), a.2.span.line).cmp(&(b.0.as_str(), b.2.span.line)));
    let mut failed_defaults: HashSet<String> = HashSet::new();
    for (q, mi, f) in defaults {
        let qname = format!("{}.$default.{}", q, f.name);
        let self_ty = Ty::Param("Self".into());
        let tp = TypeParam {
            name: "Self".into(),
            // Show, Eq and Hash are derived for every type an impl can name
            bounds: vec![q.clone(), "Show".into(), "Eq".into(), "Hash".into()],
            span: f.span,
        };
        c.cur_mod = mi;
        c.self_alias = Some(self_ty.clone());
        let r = c.add_sig(
            &qname,
            &f,
            std::slice::from_ref(&tp),
            Some(&self_ty),
            mi,
            false,
        );
        c.self_alias = None;
        let mut decl = f.clone();
        decl.type_params = vec![tp];
        let p = Pending {
            qname: qname.clone(),
            decl,
            module: mi,
            self_ty: Some(self_ty),
            default_of: None,
        };
        let r = r.and_then(|_| c.check_fn(&p));
        // only a check: nothing calls it, and it is not part of the program
        c.out_fns.retain(|f| f.name != qname);
        c.sigs.remove(&qname);
        if let Err(e) = r {
            c.errors.push(e);
            failed_defaults.insert(format!("{}.{}", q, f.name));
        }
    }
    for p in &pending {
        if p.default_of
            .as_ref()
            .is_some_and(|d| failed_defaults.contains(d))
        {
            continue;
        }
        c.cur_mod = p.module;
        if let Err(e) = c.check_fn(p) {
            c.errors.push(e);
        }
    }
    let mut test_names = Vec::new();
    let mut bench_names = Vec::new();
    for (k, (mi, t)) in tests.iter().enumerate() {
        c.cur_mod = *mi;
        let tname = format!(
            "{}.__{}{}",
            c.mods[*mi].prefix,
            if t.bench { "bench" } else { "test" },
            k
        );
        // the only parameter a test may take is the program's `Io`
        let takes_io = match t.params.as_slice() {
            [] => false,
            [p] if !p.inout
                && matches!(&p.ty, Some(TypeExpr::Name(n, a, _)) if n == "Io" && a.is_empty()) =>
            {
                true
            }
            _ => {
                c.errors.push(
                    err(t.span, "E0331", "a test takes no parameters, or only `io: Io`")
                        .help("write `test \"name\" (io: Io) { ... }` to use files, the clock or the network in a test"),
                );
                continue;
            }
        };
        let decl = FnDecl {
            name: tname.clone(),
            public: false,
            type_params: vec![],
            params: t.params.clone(),
            ret: None,
            requires: vec![],
            ensures: vec![],
            decreases: vec![],
            lemma: false,
            body: t.body.clone(),
            span: t.span,
            doc: String::new(),
        };
        let p = Pending {
            qname: tname.clone(),
            decl,
            module: *mi,
            self_ty: None,
            default_of: None,
        };
        c.sigs.insert(
            tname.clone(),
            FnSig {
                type_params: vec![],
                params: if takes_io {
                    vec![(t.params[0].name.clone(), Ty::Io, false)]
                } else {
                    vec![]
                },
                ret: Ty::Unit,
                public: false,
                module: c.mods[*mi].prefix.clone(),
                kind: SigKind::User,
            },
        );
        c.in_test = true;
        let r = c.check_fn(&p);
        c.in_test = false;
        match r {
            Ok(()) => {
                if let Some(f) = c.out_fns.iter_mut().find(|f| f.name == tname) {
                    f.test_name = Some(t.name.clone());
                }
                if t.bench {
                    bench_names.push(tname);
                } else {
                    test_names.push(tname);
                }
            }
            Err(e) => c.errors.push(e),
        }
    }
    if !c.errors.is_empty() {
        // in source order: impl errors are found before the bodies
        c.errors
            .sort_by_key(|d| (d.span.file, d.span.line, d.span.col));
        return Err(c.errors);
    }
    let mut prog = Program {
        structs: c.structs.clone(),
        enums: c.enums.clone(),
        file_names: c.file_names.clone(),
        tests: test_names,
        benches: bench_names,
        trait_methods: c.trait_methods.clone(),
        lemmas: c.lemma_fns.clone(),
        methods: c.methods.clone(),
        field_uses: std::mem::take(&mut c.field_uses),
        trait_impls: c
            .trait_impls
            .iter()
            .map(|(k, tps)| (k.clone(), tps.iter().map(|(_, bs)| bs.clone()).collect()))
            .collect(),
        ..Default::default()
    };
    for (tq, t) in &c.traits {
        let ms = t
            .methods
            .iter()
            .filter_map(|(f, _)| {
                let s = c.sigs.get(&format!("{}.{}", tq, f.name))?;
                Some((
                    f.name.clone(),
                    s.params.iter().skip(1).map(|p| p.1.clone()).collect(),
                    s.ret.clone(),
                ))
            })
            .collect();
        prog.trait_sigs.insert(trait_key(tq), ms);
    }
    for (name, s) in &c.sigs {
        if let SigKind::Extern(sym) = &s.kind {
            prog.externs.insert(
                name.clone(),
                ExternInfo {
                    symbol: sym.clone(),
                    params: s.params.iter().map(|p| p.1.clone()).collect(),
                    inout: s.params.iter().map(|p| p.2).collect(),
                    ret: s.ret.clone(),
                },
            );
        }
    }
    if let Some(s) = c.sigs.get("main.main") {
        prog.main = Some("main.main".into());
        prog.main_takes_io = s.params.len() == 1;
        prog.main_returns_result = matches!(&s.ret, Ty::Adt(n, _) if n == "std.Result");
    }
    for f in c.out_fns.drain(..) {
        prog.fns.insert(f.name.clone(), f);
    }
    // static contract checking: violations are errors, proofs remove run-time checks
    let rep = crate::verify::verify(&prog);
    let mut errs = Vec::new();
    let in_lemma = |o: &crate::verify::Obligation| {
        (o.is_requires && prog.lemmas.contains(&o.func)) || prog.lemmas.contains(&o.site)
    };
    for o in &rep.obligations {
        if o.status != crate::verify::Status::Violated || in_lemma(o) {
            continue;
        }
        let (code, msg, help) = if o.invariant == Some("loop termination") {
            (
                "E0365",
                format!("this loop never decreases its measure: `{}`", o.text),
                "the measure must be non-negative at the start of every iteration and smaller at the next one",
            )
        } else if o.invariant == Some("termination") {
            (
                "E0365",
                format!(
                    "this recursive call never decreases its measure: `{}`",
                    o.text
                ),
                "the measure must be non-negative and smaller at every recursive call",
            )
        } else if o.invariant == Some("refinement") {
            (
                "E0364",
                format!("this value can never satisfy its type: {}", o.text),
                "the value is outside the refinement type's predicate; check the value or the type",
            )
        } else if let Some(phase) = o.invariant {
            (
                "E0362",
                format!(
                    "loop invariant does not hold {}: `{}`",
                    phase,
                    o.text.trim_start_matches("invariant ")
                ),
                if phase == "on entry" {
                    "the values before the loop can never satisfy it"
                } else {
                    "an iteration that starts with it holding always ends with it broken"
                },
            )
        } else if o.is_requires {
            (
                "E0360",
                format!(
                    "this call violates the precondition of `{}`: {}",
                    short(&o.func),
                    quote_code(&o.text)
                ),
                "the arguments here can never satisfy it; check the values or the contract",
            )
        } else {
            (
                "E0361",
                format!(
                    "`{}` breaks its postcondition here: {}",
                    short(&o.func),
                    quote_code(&o.text)
                ),
                "the value returned here can never satisfy it",
            )
        };
        errs.push(err(o.span, code, msg).help(help));
    }
    // a lemma is erased, so everything in it, and its preconditions at every call, must be
    // proved
    for o in &rep.obligations {
        if o.status == crate::verify::Status::Proved || !in_lemma(o) {
            continue;
        }
        let at_call = o.is_requires && prog.lemmas.contains(&o.func);
        let (msg, help) = if at_call {
            (
                format!(
                    "cannot prove the precondition of lemma `{}` here: `{}`",
                    short(&o.func),
                    o.text
                ),
                "a lemma call is erased, so its precondition cannot be checked at run time; establish it with `if`, `assert` or another lemma first",
            )
        } else {
            (
                format!(
                    "lemma `{}` is {}: `{}`",
                    short(&o.site),
                    if o.status == crate::verify::Status::Violated {
                        "false"
                    } else {
                        "not proved"
                    },
                    o.text
                ),
                "add intermediate facts: call other lemmas, split cases with `if`, or recurse with `decreases` for induction",
            )
        };
        errs.push(err(o.span, "E0366", msg).help(help));
    }
    if !errs.is_empty() {
        return Err(errs);
    }
    prog.requires_static = rep.requires_proved.clone();
    prog.ensures_static = rep.ensures_proved.clone();
    prog.invariants_static = rep.invariants_proved.clone();
    prog.ops_static = rep.ops_proved.clone();
    prog.ix_static = rep.ix_proved.clone();
    prog.len_static = rep.len_const.clone();
    prog.contracts = rep.obligations;
    Ok(prog)
}

impl Checker {
    fn m(&self) -> &ModCtx {
        &self.mods[self.cur_mod]
    }

    // ------------------------------------------------------------ name resolution

    fn visible(&self, qname: &str, public: bool, module: &str) -> bool {
        public || module == self.m().prefix || module == "std" || !qname.contains('.')
    }

    /// Resolve an item name (possibly `alias.name`) to its qualified name using `exists`.
    fn resolve_name(&self, name: &str, exists: &dyn Fn(&str) -> bool) -> Option<String> {
        if let Some((alias, rest)) = name.split_once('.') {
            let target = self.m().imports.get(alias)?;
            let q = qual(target, rest);
            return if exists(&q) { Some(q) } else { None };
        }
        let q = qual(&self.m().prefix, name);
        if exists(&q) {
            return Some(q);
        }
        let q = qual("std", name);
        if exists(&q) {
            return Some(q);
        }
        None
    }

    fn resolve_type_name(&self, name: &str, span: Span) -> Result<String> {
        // `Self { ... }` in an `impl`: the implementing type
        if name == "Self" {
            if let Some(Ty::Adt(q, _)) = &self.self_alias {
                return Ok(q.clone());
            }
        }
        let q = self
            .resolve_name(name, &|q| self.typedefs.contains_key(q))
            .ok_or_else(|| {
                let mut d = err(span, "E0200", format!("unknown type `{}`", name));
                if let Some(t) = type_alias(name) {
                    d = d.help(t);
                    if let Some(to) = type_rename(name) {
                        d = d.fix(Fix::Replace {
                            at: span,
                            from: name.to_string(),
                            to: to.to_string(),
                        });
                    }
                } else if let Some(s) = self.suggest(name, self.typedefs.keys()) {
                    d = d.help(format!("did you mean `{}`?", s));
                }
                d
            })?;
        let td = &self.typedefs[&q];
        if !self.visible(&q, td.public, &td.module) {
            return Err(err(
                span,
                "E0201",
                format!("type `{}` is private to its module", name),
            )
            .help("mark it `pub` in its module"));
        }
        Ok(q)
    }

    /// `Type` or `module.Type` written as an expression, when it names no variable.
    pub(crate) fn type_path(&mut self, e: &Expr) -> Option<String> {
        match &e.kind {
            ExprKind::Ident(t)
                if t.starts_with(|c: char| c.is_ascii_uppercase())
                    && self.lookup_var(t).is_none() =>
            {
                Some(t.clone())
            }
            ExprKind::Field { base, name }
                if name.starts_with(|c: char| c.is_ascii_uppercase()) =>
            {
                match &base.kind {
                    ExprKind::Ident(a)
                        if self.lookup_var(a).is_none() && self.m().imports.contains_key(a) =>
                    {
                        Some(format!("{}.{}", a, name))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn resolve_fn(&self, name: &str) -> Option<String> {
        self.resolve_name(name, &|q| self.sigs.contains_key(q))
    }

    fn resolve_variant(&self, name: &str) -> Option<String> {
        // type-qualified variant: `Tree.Leaf`, `geo.Shape.Circle`
        if let Some((head, v)) = name.rsplit_once('.') {
            let last = head.rsplit('.').next().unwrap_or(head);
            if last.starts_with(|c: char| c.is_ascii_uppercase()) {
                // `Self.Leaf` in an `impl`: a variant of the implementing type
                let tq = match (head, &self.self_alias) {
                    ("Self", Some(Ty::Adt(q, _))) => q.clone(),
                    _ => self.resolve_name(head, &|q| self.typedefs.contains_key(q))?,
                };
                let (pre, _) = tq.rsplit_once('.')?;
                let vq = qual(pre, v);
                return match self.variants.get(&vq) {
                    Some((e, _)) if *e == tq => Some(vq),
                    _ => None,
                };
            }
        }
        self.resolve_name(name, &|q| self.variants.contains_key(q))
    }

    fn suggest<'a>(&self, name: &str, cands: impl Iterator<Item = &'a String>) -> Option<String> {
        let mut best: Option<(usize, String)> = None;
        for c in cands {
            let short = c.rsplit('.').next().unwrap_or(c);
            let d = edit_distance(name, short);
            // one edit for short names, two from five characters (`null` is not `all`)
            if d <= 2 && d * 3 <= name.chars().count() + 1 && best.as_ref().is_none_or(|b| d < b.0)
            {
                best = Some((d, short.to_string()));
            }
        }
        best.map(|b| b.1)
    }

    /// Refinements are checked where a value is bound, passed, returned or stored in a field,
    /// so a refinement type inside another type (`[Nat]`, `Option[Nat]`, `(Nat, Int)`)
    /// would be a promise nothing keeps.
    fn not_nested_refinement(&self, te: &TypeExpr) -> Result<()> {
        if let Some(aq) = self.refinements(te).first() {
            let base = self.aliases[aq]
                .ty
                .as_ref()
                .map(|t| t.to_string())
                .unwrap_or_default();
            return Err(err(
                te.span(),
                "E0369",
                format!(
                    "refinement type `{}` cannot be part of another type",
                    short(aq)
                ),
            )
            .help(format!(
                "write `{}` here; a refinement is only checked as the whole type of a binding, parameter, result or struct field (a struct with a `{}` field can be the element instead)",
                base,
                short(aq)
            )));
        }
        Ok(())
    }

    fn resolve_ty(&self, te: &TypeExpr, tparams: &[String]) -> Result<Ty> {
        match te {
            TypeExpr::Dyn(name, span) => {
                let k = self.resolve_bound(name, *span)?;
                let tq = trait_qname(&k);
                if let Some(t) = self.traits.get(&tq) {
                    for (f, _) in &t.methods {
                        if f.params.first().is_none_or(|p| p.name != "self") {
                            return Err(err(
                                *span,
                                "E0220",
                                format!("trait `{}` cannot be used as `dyn {}`: `{}` has no `self`", name, name, f.name),
                            )
                            .help("a trait object only has methods; a function without `self` needs the concrete type, so use a generic `[T: Trait]` instead"));
                        }
                        let bad = f.params.first().is_some_and(|p| p.inout)
                            || f.params
                                .iter()
                                .skip(1)
                                .any(|p| p.ty.as_ref().is_some_and(mentions_self))
                            || f.ret.as_ref().is_some_and(mentions_self);
                        if bad {
                            return Err(err(
                                *span,
                                "E0220",
                                format!("trait `{}` cannot be used as `dyn {}`: method `{}` uses `Self` outside the receiver or takes `inout self`", name, name, f.name),
                            )
                            .help("a trait object only knows its methods, not the concrete type; use a generic `[T: Trait]` instead"));
                        }
                    }
                }
                Ok(Ty::Dyn(k))
            }
            TypeExpr::Array(inner, _) => {
                self.not_nested_refinement(inner)?;
                Ok(Ty::Array(Box::new(self.resolve_ty(inner, tparams)?)))
            }
            TypeExpr::Tuple(elems, _) => {
                for e in elems {
                    self.not_nested_refinement(e)?;
                }
                if elems.is_empty() {
                    Ok(Ty::Unit)
                } else {
                    Ok(Ty::Tuple(
                        elems
                            .iter()
                            .map(|e| self.resolve_ty(e, tparams))
                            .collect::<Result<_>>()?,
                    ))
                }
            }
            TypeExpr::Fn(ps, r, _) => {
                for p in ps.iter().chain(std::iter::once(&**r)) {
                    self.not_nested_refinement(p)?;
                }
                Ok(Ty::Fn(
                    ps.iter()
                        .map(|e| self.resolve_ty(e, tparams))
                        .collect::<Result<_>>()?,
                    Box::new(self.resolve_ty(r, tparams)?),
                ))
            }
            TypeExpr::Name(name, args, span) => {
                let prim = match name.as_str() {
                    n if IntW::from_name(n).is_some() => IntW::from_name(n).map(Ty::IntN),
                    "Int" => Some(Ty::Int),
                    "Float" => Some(Ty::Float),
                    "Bool" => Some(Ty::Bool),
                    "Str" => Some(Ty::Str),
                    "Io" => Some(Ty::Io),
                    "Never" => Some(Ty::Never),
                    _ => None,
                };
                if let Some(p) = prim {
                    if !args.is_empty() {
                        return Err(err(
                            *span,
                            "E0202",
                            format!("`{}` takes no type arguments", name),
                        ));
                    }
                    return Ok(p);
                }
                if tparams.iter().any(|t| t == name) {
                    return Ok(Ty::Param(name.clone()));
                }
                if name == "Self" {
                    if let Some(t) = &self.self_alias {
                        if !args.is_empty() {
                            return Err(err(*span, "E0202", "`Self` takes no type arguments"));
                        }
                        return Ok(t.clone());
                    }
                    return Err(err(
                        *span,
                        "E0200",
                        "`Self` is only available inside `trait` and `impl` blocks",
                    ));
                }
                if let Some(aq) = self.resolve_name(name, &|q| self.aliases.contains_key(q)) {
                    let a = &self.aliases[&aq];
                    if !self.visible(&aq, a.public, &a.prefix) {
                        return Err(err(
                            *span,
                            "E0201",
                            format!("type `{}` is private to its module", name),
                        )
                        .help("mark it `pub` in its module"));
                    }
                    if !args.is_empty() {
                        return Err(err(
                            *span,
                            "E0202",
                            format!("`{}` takes no type arguments", name),
                        ));
                    }
                    if let Some(t) = &a.ty {
                        return Ok(t.clone());
                    }
                }
                let q = self.resolve_type_name(name, *span)?;
                for a in args {
                    self.not_nested_refinement(a)?;
                }
                let arity = if let Some(s) = self.structs.get(&q) {
                    s.type_params.len()
                } else if let Some(e) = self.enums.get(&q) {
                    e.type_params.len()
                } else {
                    0
                };
                if args.len() != arity {
                    return Err(err(
                        *span,
                        "E0202",
                        format!(
                            "`{}` expects {} type argument(s), got {}",
                            name,
                            arity,
                            args.len()
                        ),
                    ));
                }
                Ok(Ty::Adt(
                    q,
                    args.iter()
                        .map(|a| self.resolve_ty(a, tparams))
                        .collect::<Result<_>>()?,
                ))
            }
        }
    }

    // ------------------------------------------------------------ collection

    /// Types that may cross the C boundary of an `extern fn`.
    /// How `?` may turn an error of type `from` into the function's `to`: by the one
    /// variant of the error enum `to` that holds a `from`, or, when `to` is `Str`, by
    /// `show()`. None when the types are the same or nothing applies.
    fn err_conv(&mut self, from: &Ty, to: &Ty) -> Option<ErrConv> {
        let from = self.zonk(from);
        let to = self.zonk(to);
        if from == to || matches!(from, Ty::Var(_)) || matches!(to, Ty::Var(_)) {
            return None;
        }
        if let Ty::Adt(n, args) = &to
            && let Some(e) = self.enums.get(n)
        {
            let subst: HashMap<String, Ty> = e
                .type_params
                .iter()
                .cloned()
                .zip(args.iter().cloned())
                .collect();
            let hits: Vec<String> = e
                .variants
                .iter()
                .filter(|(_, fs)| fs.len() == 1 && fs[0].subst(&subst) == from)
                .map(|(v, _)| v.clone())
                .collect();
            if hits.len() == 1 {
                return Some(ErrConv::Wrap(hits[0].clone()));
            }
        }
        if to == Ty::Str && !matches!(from, Ty::Fn(..) | Ty::Never) {
            return Some(ErrConv::Show);
        }
        None
    }

    fn ffi_ok(&self, t: &Ty, ret: bool) -> bool {
        match t {
            Ty::Int | Ty::IntN(_) | Ty::Float | Ty::Bool | Ty::Str => true,
            Ty::Unit => ret,
            Ty::Array(e) => !ret && matches!(**e, Ty::Int | Ty::IntN(_) | Ty::Float),
            // a callback: C gets a function pointer and a context pointer
            Ty::Fn(ps, r) => {
                !ret && ps
                    .iter()
                    .all(|p| matches!(p, Ty::Int | Ty::IntN(_) | Ty::Float | Ty::Bool))
                    && matches!(**r, Ty::Int | Ty::IntN(_) | Ty::Float | Ty::Bool | Ty::Unit)
            }
            Ty::Adt(n, _) if n == "std.CPtr" => true,
            Ty::Adt(n, args) if args.is_empty() => self.c_struct(n),
            _ => false,
        }
    }

    /// A struct whose fields are Int, Float, Bool or such structs: it has a plain C layout.
    fn c_struct(&self, n: &str) -> bool {
        match self.structs.get(n) {
            Some(si) if si.type_params.is_empty() && !si.fields.is_empty() => {
                si.fields.iter().all(|(_, ft)| match ft {
                    Ty::Int | Ty::IntN(_) | Ty::Float | Ty::Bool => true,
                    Ty::Adt(m, a) if a.is_empty() => self.c_struct(m),
                    _ => false,
                })
            }
            _ => false,
        }
    }

    fn collect(
        &mut self,
        mods: &[ModuleSrc],
        pending: &mut Vec<Pending>,
        tests: &mut Vec<(usize, TestDecl)>,
    ) -> Result<()> {
        // 1. type names
        for (mi, m) in mods.iter().enumerate() {
            for item in &m.ast.items {
                let (name, public, span, tps, is_struct) = match item {
                    Item::Struct(s) => (&s.name, s.public, s.span, &s.type_params, true),
                    Item::Enum(e) => (&e.name, e.public, e.span, &e.type_params, false),
                    _ => continue,
                };
                let q = qual(&m.prefix, name);
                if self.typedefs.contains_key(&q) {
                    return Err(err(
                        span,
                        "E0203",
                        format!("type `{}` is defined twice", name),
                    ));
                }
                self.typedefs.insert(
                    q.clone(),
                    TypeDef {
                        public: public || m.prefix == "std",
                        module: m.prefix.clone(),
                        span,
                    },
                );
                let tpn: Vec<String> = tps.iter().map(|t| t.name.clone()).collect();
                if is_struct {
                    self.structs.insert(
                        q.clone(),
                        StructInfo {
                            name: q,
                            type_params: tpn,
                            fields: vec![],
                        },
                    );
                } else {
                    self.enums.insert(
                        q.clone(),
                        EnumInfo {
                            name: q,
                            type_params: tpn,
                            variants: vec![],
                        },
                    );
                }
                let _ = mi;
            }
        }
        // 1a. type aliases and refinements, resolved in dependency order
        for (mi, m) in mods.iter().enumerate() {
            for item in &m.ast.items {
                if let Item::Alias(a) = item {
                    let q = qual(&m.prefix, &a.name);
                    if self.typedefs.contains_key(&q) || self.aliases.contains_key(&q) {
                        return Err(err(
                            a.span,
                            "E0203",
                            format!("type `{}` is defined twice", a.name),
                        ));
                    }
                    self.aliases.insert(
                        q,
                        AliasInfo {
                            public: a.public || m.prefix == "std",
                            module: mi,
                            prefix: m.prefix.clone(),
                            te: a.ty.clone(),
                            ty: None,
                            pred: a.pred.clone(),
                        },
                    );
                }
            }
        }
        let mut order: Vec<String> = self.aliases.keys().cloned().collect();
        order.sort();
        loop {
            let mut progress = false;
            for q in &order {
                if self.aliases[q].ty.is_some() {
                    continue;
                }
                let info = self.aliases[q].clone();
                self.cur_mod = info.module;
                let mut names = Vec::new();
                type_names(&info.te, &mut names);
                let waiting = names.iter().any(|n| {
                    self.resolve_name(n, &|x| self.aliases.contains_key(x))
                        .is_some_and(|d| self.aliases[&d].ty.is_none())
                });
                if waiting {
                    continue;
                }
                let t = self.resolve_ty(&info.te, &[])?;
                self.aliases.get_mut(q).unwrap().ty = Some(t);
                progress = true;
            }
            if !progress {
                break;
            }
        }
        if let Some((q, _)) = self.aliases.iter().find(|(_, a)| a.ty.is_none()) {
            return Err(err(
                self.aliases[q].te.span(),
                "E0207",
                format!("type alias `{}` refers to itself", short(q)),
            ));
        }
        // 1b. traits
        for (mi, m) in mods.iter().enumerate() {
            for item in &m.ast.items {
                if let Item::Trait(t) = item {
                    let q = qual(&m.prefix, &t.name);
                    if self.traits.contains_key(&q) || self.typedefs.contains_key(&q) {
                        return Err(err(
                            t.span,
                            "E0203",
                            format!("`{}` is defined twice", t.name),
                        ));
                    }
                    let mut seen = HashSet::new();
                    for (f, _) in &t.methods {
                        if !seen.insert(f.name.clone()) {
                            return Err(err(
                                f.span,
                                "E0208",
                                format!("method `{}` defined twice", f.name),
                            ));
                        }
                        if !f.type_params.is_empty() {
                            return Err(err(
                                f.span,
                                "E0215",
                                "trait methods cannot have their own type parameters in this version",
                            ));
                        }
                        if f.params.iter().skip(1).any(|p| p.name == "self") {
                            return Err(err(
                                f.span,
                                "E0215",
                                "`self` must be the first parameter of a trait method",
                            ));
                        }
                    }
                    self.traits.insert(
                        q,
                        TraitInfo {
                            public: t.public || m.prefix == "std",
                            module: mi,
                            methods: t.methods.clone(),
                        },
                    );
                }
            }
        }
        // 2. fields and variants
        for (mi, m) in mods.iter().enumerate() {
            self.cur_mod = mi;
            for item in &m.ast.items {
                match item {
                    Item::Struct(s) => {
                        let q = qual(&m.prefix, &s.name);
                        let tpn: Vec<String> =
                            s.type_params.iter().map(|t| t.name.clone()).collect();
                        let mut fields = Vec::new();
                        let mut seen = HashSet::new();
                        for (fname, te, fspan) in &s.fields {
                            if !seen.insert(fname.clone()) {
                                return Err(err(
                                    *fspan,
                                    "E0204",
                                    format!("duplicate field `{}`", fname),
                                ));
                            }
                            let ft = self.resolve_ty(te, &tpn)?;
                            let rs = self.refinements(te);
                            if !rs.is_empty() {
                                self.field_refine.insert((q.clone(), fname.clone()), rs);
                            }
                            if mentions_cap(&ft) && m.prefix != "std" {
                                return Err(err(*fspan, "E0350", format!("field `{}` holds a capability (`{}`)", fname, ft))
                                    .help("capabilities can only be passed as parameters, so that every function's signature shows its authority"));
                            }
                            fields.push((fname.clone(), ft));
                        }
                        self.structs.get_mut(&q).unwrap().fields = fields;
                    }
                    Item::Enum(e) => {
                        let q = qual(&m.prefix, &e.name);
                        let tpn: Vec<String> =
                            e.type_params.iter().map(|t| t.name.clone()).collect();
                        let mut vs = Vec::new();
                        for (i, v) in e.variants.iter().enumerate() {
                            let vq = qual(&m.prefix, &v.name);
                            if self.variants.contains_key(&vq) {
                                return Err(err(
                                    v.span,
                                    "E0205",
                                    format!(
                                        "variant `{}` is already defined in this module",
                                        v.name
                                    ),
                                )
                                .help("variant names are module-level names; rename one of them"));
                            }
                            self.variants.insert(vq, (q.clone(), i));
                            let fs = v
                                .fields
                                .iter()
                                .map(|t| self.resolve_ty(t, &tpn))
                                .collect::<Result<Vec<_>>>()?;
                            if fs.iter().any(mentions_cap) && m.prefix != "std" {
                                return Err(err(v.span, "E0350", format!("variant `{}` holds a capability", v.name))
                                    .help("capabilities can only be passed as parameters, so that every function's signature shows its authority"));
                            }
                            vs.push((v.name.clone(), fs));
                        }
                        self.enums.get_mut(&q).unwrap().variants = vs;
                    }
                    _ => {}
                }
            }
        }
        // 3. struct cycles (a struct cannot contain itself by value)
        for (q, _) in self.structs.clone() {
            let mut stack = vec![];
            if self.struct_cycle(&q, &mut stack) {
                let td = &self.typedefs[&q];
                return Err(err(
                    td.span,
                    "E0206",
                    format!(
                        "struct `{}` contains itself and would have infinite size",
                        short(&q)
                    ),
                )
                .help(
                    "use an enum (enums are heap-allocated) or an array to make the type recursive",
                ));
            }
        }
        // 3b. trait method signatures (before impls, which are checked against them)
        for (mi, m) in mods.iter().enumerate() {
            self.cur_mod = mi;
            for item in &m.ast.items {
                if let Item::Trait(t) = item {
                    let tq = qual(&m.prefix, &t.name);
                    let self_tp = TypeParam {
                        name: "Self".into(),
                        bounds: vec![tq.clone()],
                        span: t.span,
                    };
                    let public = t.public || m.prefix == "std";
                    for (f, _) in &t.methods {
                        let q = format!("{}.{}", tq, f.name);
                        self.add_sig(
                            &q,
                            f,
                            std::slice::from_ref(&self_tp),
                            Some(&Ty::Param("Self".into())),
                            mi,
                            public,
                        )?;
                        self.trait_methods.insert(q);
                    }
                }
            }
        }
        // 4. function signatures
        for (mi, m) in mods.iter().enumerate() {
            self.cur_mod = mi;
            for item in &m.ast.items {
                match item {
                    Item::Fn(f) => {
                        let q = qual(&m.prefix, &f.name);
                        self.add_sig(&q, f, &[], None, mi, f.public || m.prefix == "std")?;
                        if f.lemma {
                            if let Some(r) = &f.ret {
                                return Err(err(r.span(), "E0367", "a lemma returns nothing")
                                    .help("state what it proves with `ensures` clauses"));
                            }
                            if self.sigs[&q].params.iter().any(|p| mentions_cap(&p.1)) {
                                return Err(err(
                                    f.span,
                                    "E0367",
                                    "a lemma cannot take a capability",
                                )
                                .help(
                                    "a lemma is erased from the program, so it cannot have effects",
                                ));
                            }
                            self.lemma_fns.insert(q.clone());
                        }
                        pending.push(Pending {
                            qname: q,
                            decl: f.clone(),
                            module: mi,
                            self_ty: None,
                            default_of: None,
                        });
                    }
                    Item::Impl(im) if im.trait_name.is_some() => {
                        self.collect_trait_impl(im, mi, pending)?;
                    }
                    Item::Impl(im) => {
                        let tq = self.resolve_type_name(&im.type_name, im.span)?;
                        let arity = self
                            .structs
                            .get(&tq)
                            .map(|s| s.type_params.len())
                            .or_else(|| self.enums.get(&tq).map(|e| e.type_params.len()))
                            .unwrap_or(0);
                        if self.typedefs[&tq].module != m.prefix {
                            return Err(err(
                                im.span,
                                "E0207",
                                "methods can only be added in the module that defines the type",
                            ));
                        }
                        if im.type_params.len() != arity {
                            return Err(err(
                                im.span,
                                "E0202",
                                format!(
                                    "`impl {}` must name its {} type parameter(s)",
                                    im.type_name, arity
                                ),
                            ));
                        }
                        let self_ty = Ty::Adt(
                            tq.clone(),
                            im.type_params
                                .iter()
                                .map(|t| Ty::Param(t.name.clone()))
                                .collect(),
                        );
                        let im_tps = self.resolve_tparam_bounds(&im.type_params)?;
                        self.self_alias = Some(self_ty.clone());
                        for f in &im.fns {
                            let q = format!("{}.{}", tq, f.name);
                            if self.sigs.contains_key(&q) {
                                return Err(err(
                                    f.span,
                                    "E0208",
                                    format!("method `{}` defined twice", f.name),
                                ));
                            }
                            self.add_sig(
                                &q,
                                f,
                                &im_tps,
                                Some(&self_ty),
                                mi,
                                f.public || m.prefix == "std",
                            )?;
                            self.methods.insert((tq.clone(), f.name.clone()), q.clone());
                            let mut decl = f.clone();
                            let mut tps = im_tps.clone();
                            tps.extend(decl.type_params);
                            decl.type_params = tps;
                            pending.push(Pending {
                                qname: q,
                                decl,
                                module: mi,
                                self_ty: Some(self_ty.clone()),
                                default_of: None,
                            });
                        }
                        self.self_alias = None;
                    }
                    Item::Extern(e) => {
                        let q = qual(&m.prefix, &e.name);
                        let mut params = Vec::new();
                        for p in &e.params {
                            let t = self.resolve_ty(p.ty.as_ref().unwrap(), &[])?;
                            let ok = if p.inout {
                                matches!(&t, Ty::Int | Ty::Float | Ty::Bool)
                                    || matches!(&t, Ty::Adt(n, _) if n == "std.CPtr")
                                    || matches!(&t, Ty::Array(e) if matches!(**e, Ty::Int | Ty::IntN(_) | Ty::Float))
                            } else {
                                self.ffi_ok(&t, false)
                            };
                            if !ok {
                                return Err(err(
                                    p.span,
                                    "E0209",
                                    format!(
                                        "type `{}{}` cannot cross the C boundary",
                                        if p.inout { "inout " } else { "" },
                                        t
                                    ),
                                )
                                .help(if p.inout {
                                    "inout extern parameters may be Int, Float, Bool, CPtr, or an array of Int, Float or a fixed-width integer type ([UInt8] for a byte buffer)"
                                } else {
                                    "extern parameters may be Int, Float, Bool, Str, CPtr, [Int], [Float], a struct of Int, Float and Bool fields, or a function of those scalars"
                                }));
                            }
                            params.push((p.name.clone(), t, p.inout));
                        }
                        let ret = match &e.ret {
                            Some(t) => self.resolve_ty(t, &[])?,
                            None => Ty::Unit,
                        };
                        if !self.ffi_ok(&ret, true) {
                            return Err(err(
                                e.span,
                                "E0209",
                                format!("type `{}` cannot cross the C boundary", ret),
                            )
                            .help("extern functions may return Int, Float, Bool, (), Str, CPtr or a struct of Int, Float and Bool fields"));
                        }
                        self.sigs.insert(
                            q,
                            FnSig {
                                type_params: vec![],
                                params,
                                ret,
                                public: e.public,
                                module: m.prefix.clone(),
                                kind: SigKind::Extern(e.symbol.clone()),
                            },
                        );
                    }
                    // the tests of an imported std module are the library's, not the program's
                    Item::Test(_) if m.prefix.starts_with("std_") => {}
                    Item::Test(t) => tests.push((mi, t.clone())),
                    _ => {}
                }
            }
        }
        // main signature
        if let Some(s) = self.sigs.get("main.main") {
            let ok_params = s.params.is_empty() || (s.params.len() == 1 && s.params[0].1 == Ty::Io);
            let ok_ret = match &s.ret {
                Ty::Unit => true,
                Ty::Adt(n, a) if n == "std.Result" => a[0] == Ty::Unit,
                _ => false,
            };
            if !ok_params || !ok_ret {
                let span = mods[0]
                    .ast
                    .items
                    .iter()
                    .find_map(|i| match i {
                        Item::Fn(f) if f.name == "main" => Some(f.span),
                        _ => None,
                    })
                    .unwrap_or_default();
                return Err(err(
                    span,
                    "E0210",
                    "`main` must be `fn main()` or `fn main(io: Io)`, returning () or Result[(), E]",
                ));
            }
        }
        // 6. constants, evaluated now so that bodies see their values
        self.collect_consts(mods)?;
        Ok(())
    }

    fn struct_cycle(&self, q: &str, stack: &mut Vec<String>) -> bool {
        if stack.iter().any(|s| s == q) {
            return true;
        }
        stack.push(q.to_string());
        let mut found = false;
        if let Some(s) = self.structs.get(q) {
            for (_, t) in &s.fields {
                if self.ty_contains_struct_by_value(t, stack) {
                    found = true;
                    break;
                }
            }
        }
        stack.pop();
        found
    }

    fn ty_contains_struct_by_value(&self, t: &Ty, stack: &mut Vec<String>) -> bool {
        match t {
            Ty::Adt(n, _) if self.structs.contains_key(n) => self.struct_cycle(n, stack),
            Ty::Tuple(ts) => ts
                .iter()
                .any(|t| self.ty_contains_struct_by_value(t, stack)),
            _ => false,
        }
    }

    fn add_sig(
        &mut self,
        q: &str,
        f: &FnDecl,
        impl_tps: &[TypeParam],
        self_ty: Option<&Ty>,
        mi: usize,
        public: bool,
    ) -> Result<()> {
        if self.sigs.contains_key(q) {
            return Err(err(
                f.span,
                "E0208",
                format!("function `{}` is defined twice", f.name),
            ));
        }
        let mut tps: Vec<(String, Vec<String>)> = Vec::new();
        for t in impl_tps {
            let bs = t
                .bounds
                .iter()
                .map(|b| self.resolve_bound(b, t.span))
                .collect::<Result<Vec<_>>>()?;
            tps.push((t.name.clone(), bs));
        }
        for t in &f.type_params {
            if tps.iter().any(|(n, _)| n == &t.name) {
                return Err(err(
                    t.span,
                    "E0211",
                    format!("type parameter `{}` shadows an outer one", t.name),
                ));
            }
            let bs = t
                .bounds
                .iter()
                .map(|b| self.resolve_bound(b, t.span))
                .collect::<Result<Vec<_>>>()?;
            tps.push((t.name.clone(), bs));
        }
        let names: Vec<String> = tps.iter().map(|t| t.0.clone()).collect();
        let mut params = Vec::new();
        let mut seen = HashSet::new();
        for (i, p) in f.params.iter().enumerate() {
            if !seen.insert(p.name.clone()) {
                return Err(err(
                    p.span,
                    "E0213",
                    format!("duplicate parameter `{}`", p.name),
                ));
            }
            let t = match &p.ty {
                Some(t) => self.resolve_ty(t, &names)?,
                None => match self_ty {
                    Some(s) if i == 0 => s.clone(),
                    _ => {
                        return Err(err(
                            p.span,
                            "E0214",
                            "`self` without a type is only allowed in `impl` blocks",
                        ));
                    }
                },
            };
            params.push((p.name.clone(), t, p.inout));
        }
        let ret = match &f.ret {
            Some(t) => self.resolve_ty(t, &names)?,
            None => Ty::Unit,
        };
        self.sigs.insert(
            q.to_string(),
            FnSig {
                type_params: tps,
                params,
                ret,
                public,
                module: self.mods[mi].prefix.clone(),
                kind: SigKind::User,
            },
        );
        Ok(())
    }

    /// Resolve a bound written in source (`Ord`, `Shape`, `geo.Shape`) to its key.
    fn resolve_bound(&self, b: &str, span: Span) -> Result<String> {
        if BUILTIN_TRAITS.contains(&b) {
            return Ok(b.to_string());
        }
        if self.traits.contains_key(b) {
            return Ok(trait_key(b));
        }
        match self.resolve_name(b, &|q| self.traits.contains_key(q)) {
            Some(q) => {
                let t = &self.traits[&q];
                if !self.visible(&q, t.public, &self.mods[t.module].prefix) {
                    return Err(err(
                        span,
                        "E0201",
                        format!("trait `{}` is private to its module", b),
                    ));
                }
                Ok(trait_key(&q))
            }
            None => {
                let mut d = err(span, "E0212", format!("unknown trait `{}`", b));
                if let Some(s) = self.suggest(b, self.traits.keys()) {
                    d = d.help(format!("did you mean `{}`?", s));
                } else {
                    d = d.help(
                        "built-in traits: Eq, Ord, Show, Hash; others are declared with `trait`",
                    );
                }
                Err(d)
            }
        }
    }

    fn resolve_tparam_bounds(&self, tps: &[TypeParam]) -> Result<Vec<TypeParam>> {
        tps.iter()
            .map(|t| {
                Ok(TypeParam {
                    name: t.name.clone(),
                    bounds: t
                        .bounds
                        .iter()
                        .map(|b| self.resolve_bound(b, t.span))
                        .collect::<Result<_>>()?,
                    span: t.span,
                })
            })
            .collect()
    }

    /// `impl Trait for Type[params] { ... }`
    fn collect_trait_impl(
        &mut self,
        im: &ImplDecl,
        mi: usize,
        pending: &mut Vec<Pending>,
    ) -> Result<()> {
        let tname = im.trait_name.clone().unwrap();
        let tkey = self.resolve_bound(&tname, im.span)?;
        let trait_q = trait_qname(&tkey);
        let tinfo = self.traits[&trait_q].clone();
        let prim = match im.type_name.as_str() {
            n if IntW::from_name(n).is_some() => IntW::from_name(n).map(Ty::IntN),
            "Int" => Some(Ty::Int),
            "Float" => Some(Ty::Float),
            "Bool" => Some(Ty::Bool),
            "Str" => Some(Ty::Str),
            _ => None,
        };
        let here = self.mods[mi].prefix.clone();
        let im_tps = self.resolve_tparam_bounds(&im.type_params)?;
        let self_ty = match prim.clone() {
            Some(t) => {
                if !im.type_params.is_empty() {
                    return Err(err(
                        im.span,
                        "E0202",
                        format!("`{}` takes no type parameters", im.type_name),
                    ));
                }
                t
            }
            None => {
                let tq = self.resolve_type_name(&im.type_name, im.span)?;
                let arity = self
                    .structs
                    .get(&tq)
                    .map(|s| s.type_params.len())
                    .or_else(|| self.enums.get(&tq).map(|e| e.type_params.len()))
                    .unwrap_or(0);
                if im.type_params.len() != arity {
                    return Err(err(
                        im.span,
                        "E0202",
                        format!(
                            "`impl {} for {}` must name its {} type parameter(s)",
                            tname, im.type_name, arity
                        ),
                    ));
                }
                if self.typedefs[&tq].module != here && self.mods[tinfo.module].prefix != here {
                    return Err(err(
                        im.span,
                        "E0207",
                        "a trait can only be implemented in the module of the trait or of the type",
                    )
                    .help("this rule keeps implementations unique across the program"));
                }
                Ty::Adt(
                    tq,
                    im.type_params
                        .iter()
                        .map(|t| Ty::Param(t.name.clone()))
                        .collect(),
                )
            }
        };
        if prim.is_some() && self.mods[tinfo.module].prefix != here {
            return Err(err(
                im.span,
                "E0207",
                "a trait can only be implemented for a built-in type in the trait's module",
            ));
        }
        let tykey = ty_key(&self_ty).unwrap();
        if self
            .trait_impls
            .contains_key(&(tkey.clone(), tykey.clone()))
        {
            return Err(err(
                im.span,
                "E0218",
                format!("`{}` is already implemented for `{}`", tname, im.type_name),
            ));
        }
        if tkey == "Hash" && !self.trait_impls.contains_key(&("Eq".into(), tykey.clone())) {
            // fine: structural or derived equality is used
        }
        self.trait_impls.insert(
            (tkey.clone(), tykey.clone()),
            im_tps
                .iter()
                .map(|t| (t.name.clone(), t.bounds.clone()))
                .collect(),
        );
        let public = tinfo.public;
        // methods written in the impl
        self.self_alias = Some(self_ty.clone());
        for f in &im.fns {
            let Some((tdecl, _)) = tinfo.methods.iter().find(|(d, _)| d.name == f.name) else {
                // reported, and the rest of the program is still checked
                let mut d = err(
                    f.span,
                    "E0217",
                    format!("`{}` is not a method of trait `{}`", f.name, tname),
                );
                let names: Vec<String> = tinfo.methods.iter().map(|m| m.0.name.clone()).collect();
                if let Some(sg) = self.suggest(&f.name, names.iter()) {
                    d = d.help(format!("did you mean `{}`?", sg));
                } else {
                    d = d.help(format!(
                        "a method that is not part of `{}` goes in a separate `impl {} {{ ... }}`",
                        tname, im.type_name
                    ));
                }
                self.errors.push(d);
                continue;
            };
            let q = format!("{}.{}", tykey, f.name);
            if self.sigs.contains_key(&q) {
                self.self_alias = None;
                return Err(err(
                    f.span,
                    "E0208",
                    format!(
                        "method `{}` is defined twice for `{}`",
                        f.name, im.type_name
                    ),
                ));
            }
            self.add_sig(&q, f, &im_tps, Some(&self_ty), mi, public)?;
            // the signature must match the trait's, with Self = the implementing type
            let tsig = self.sigs[&format!("{}.{}", trait_q, f.name)].clone();
            let isig = self.sigs[&q].clone();
            let sub: HashMap<String, Ty> = [("Self".to_string(), self_ty.clone())]
                .into_iter()
                .collect();
            let same = tsig.params.len() == isig.params.len()
                && tsig.ret.subst(&sub) == isig.ret
                && tsig
                    .params
                    .iter()
                    .zip(isig.params.iter())
                    .all(|(a, b)| a.1.subst(&sub) == b.1 && a.2 == b.2);
            if !same {
                let _ = tdecl;
                self.errors.push(
                    err(
                        f.span,
                        "E0219",
                        format!(
                            "`{}` does not match its declaration in trait `{}`",
                            f.name, tname
                        ),
                    )
                    .help(format!(
                        "expected `{}`",
                        self.sig_text(&tsig, &f.name, &sub)
                    )),
                );
                // callers are checked against the trait's signature; the body is not
                // checked against either until the declaration is fixed
                let mut fixed = isig.clone();
                fixed.params = tsig
                    .params
                    .iter()
                    .map(|(n, t, io)| (n.clone(), t.subst(&sub), *io))
                    .collect();
                fixed.ret = tsig.ret.subst(&sub);
                self.sigs.insert(q.clone(), fixed);
                self.methods
                    .insert((tykey.clone(), f.name.clone()), q.clone());
                continue;
            }
            self.methods
                .insert((tykey.clone(), f.name.clone()), q.clone());
            let mut decl = f.clone();
            let mut tps = im_tps.clone();
            tps.extend(decl.type_params);
            decl.type_params = tps;
            pending.push(Pending {
                qname: q,
                decl,
                module: mi,
                self_ty: Some(self_ty.clone()),
                default_of: None,
            });
        }
        self.self_alias = None;
        // missing methods and default bodies
        for (tdecl, has_default) in &tinfo.methods {
            if im.fns.iter().any(|f| f.name == tdecl.name) {
                continue;
            }
            if !has_default {
                self.errors.push(
                    err(
                        im.span,
                        "E0216",
                        format!("missing method `{}` of trait `{}`", tdecl.name, tname),
                    )
                    .help(format!("add `fn {}(...)` to this impl", tdecl.name)),
                );
            }
            let q = format!("{}.{}", tykey, tdecl.name);
            if self.sigs.contains_key(&q) {
                return Err(err(
                    im.span,
                    "E0208",
                    format!(
                        "method `{}` is defined twice for `{}`",
                        tdecl.name, im.type_name
                    ),
                ));
            }
            // a default body is resolved in the trait's module
            let saved = self.cur_mod;
            self.cur_mod = tinfo.module;
            self.self_alias = Some(self_ty.clone());
            let r = self.add_sig(&q, tdecl, &im_tps, Some(&self_ty), tinfo.module, public);
            self.self_alias = None;
            self.cur_mod = saved;
            r?;
            self.methods
                .insert((tykey.clone(), tdecl.name.clone()), q.clone());
            if !has_default {
                // missing (reported above): callers are checked against the trait
                continue;
            }
            let mut decl = tdecl.clone();
            decl.type_params = im_tps.clone();
            pending.push(Pending {
                qname: q,
                decl,
                module: tinfo.module,
                self_ty: Some(self_ty.clone()),
                default_of: Some(format!("{}.{}", trait_q, tdecl.name)),
            });
        }
        Ok(())
    }

    fn sig_text(&self, s: &FnSig, name: &str, sub: &HashMap<String, Ty>) -> String {
        let ps: Vec<String> = s
            .params
            .iter()
            .map(|(n, t, io)| {
                let io = if *io { "inout " } else { "" };
                if n == "self" {
                    format!("{}self", io)
                } else {
                    format!("{}{}: {}", io, n, t.subst(sub))
                }
            })
            .collect();
        format!("fn {}({}) -> {}", name, ps.join(", "), s.ret.subst(sub))
    }

    /// Does a concrete type have `impl bound for t` (with the impl's own bounds satisfied)?
    fn has_impl(&self, t: &Ty, bound: &str) -> bool {
        let Some(k) = ty_key(t) else { return false };
        let Some(tps) = self.trait_impls.get(&(bound.to_string(), k)) else {
            return false;
        };
        let args = match t {
            Ty::Adt(_, a) => a.clone(),
            _ => vec![],
        };
        tps.iter()
            .zip(args.iter())
            .all(|((_, bs), a)| bs.iter().all(|b| self.satisfies(a, b)))
    }

    // ------------------------------------------------------------ unification

    fn fresh(&mut self) -> Ty {
        self.vars.push(None);
        Ty::Var((self.vars.len() - 1) as u32)
    }

    fn resolve(&self, t: &Ty) -> Ty {
        match t {
            Ty::Var(v) => match &self.vars[*v as usize] {
                Some(t2) => self.resolve(t2),
                None => t.clone(),
            },
            _ => t.clone(),
        }
    }

    fn zonk(&self, t: &Ty) -> Ty {
        match self.resolve(t) {
            Ty::Array(e) => Ty::Array(Box::new(self.zonk(&e))),
            Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| self.zonk(t)).collect()),
            Ty::Adt(n, a) => Ty::Adt(n, a.iter().map(|t| self.zonk(t)).collect()),
            Ty::Fn(p, r) => Ty::Fn(
                p.iter().map(|t| self.zonk(t)).collect(),
                Box::new(self.zonk(&r)),
            ),
            other => other,
        }
    }

    fn occurs(&self, v: u32, t: &Ty) -> bool {
        match self.resolve(t) {
            Ty::Var(w) => v == w,
            Ty::Array(e) => self.occurs(v, &e),
            Ty::Tuple(ts) => ts.iter().any(|t| self.occurs(v, t)),
            Ty::Adt(_, a) => a.iter().any(|t| self.occurs(v, t)),
            Ty::Fn(p, r) => p.iter().any(|t| self.occurs(v, t)) || self.occurs(v, &r),
            _ => false,
        }
    }

    fn unify(&mut self, a: &Ty, b: &Ty) -> bool {
        let a = self.resolve(a);
        let b = self.resolve(b);
        match (&a, &b) {
            (Ty::Never, _) | (_, Ty::Never) => true,
            (Ty::Var(x), Ty::Var(y)) if x == y => true,
            (Ty::Var(x), _) => {
                if self.occurs(*x, &b) {
                    return false;
                }
                self.vars[*x as usize] = Some(b.clone());
                true
            }
            (_, Ty::Var(y)) => {
                if self.occurs(*y, &a) {
                    return false;
                }
                self.vars[*y as usize] = Some(a.clone());
                true
            }
            (Ty::Array(x), Ty::Array(y)) => self.unify(x, y),
            (Ty::Tuple(xs), Ty::Tuple(ys)) => {
                xs.len() == ys.len() && xs.iter().zip(ys.iter()).all(|(x, y)| self.unify(x, y))
            }
            (Ty::Adt(n, xs), Ty::Adt(m, ys)) => {
                n == m
                    && xs.len() == ys.len()
                    && xs.iter().zip(ys.iter()).all(|(x, y)| self.unify(x, y))
            }
            (Ty::Fn(p1, r1), Ty::Fn(p2, r2)) => {
                p1.len() == p2.len()
                    && p1.iter().zip(p2.iter()).all(|(x, y)| self.unify(x, y))
                    && self.unify(r1, r2)
            }
            _ => a == b,
        }
    }

    fn expect_ty(&mut self, expected: &Ty, actual: &Ty, span: Span, what: &str) -> Result<()> {
        if self.unify(expected, actual) {
            Ok(())
        } else {
            let e = self.zonk(expected);
            let a = self.zonk(actual);
            let mut d = err(
                span,
                "E0300",
                format!("type mismatch in {}: expected `{}`, found `{}`", what, e, a),
            );
            if e == Ty::Float && a == Ty::Int {
                d = d
                    .help("PG never converts numbers implicitly; use `.to_float()` or write `1.0`")
                    .fix(Fix::FloatLiteral { at: span });
            } else if e == Ty::Int && a == Ty::Float {
                d = d.help("use `.to_int()` (truncates toward zero) or `.round()`");
            } else if let Some(v) = self.shadowing_variant(&a, &e) {
                // `enum Lookup { Found(Int), None }`: a bare `None` is now `Lookup.None`
                d = d.help(format!(
                    "`{v}` here is the variant of `{}`, which hides the prelude's `{v}` in this module: rename the variant, or write `{}.{v}`",
                    short(&a.to_string()),
                    if v == "Ok" || v == "Err" { "Result" } else { "Option" }
                ));
            } else if let Ty::Adt(n, args) = &e
                && n == "std.Option"
                && !matches!(&a, Ty::Adt(m, _) if m == "std.Option")
            {
                if what.starts_with("operand of") {
                    // `"5".parse_int() + 1`: the Option is the other operand
                    d = d.help("the other operand is an `Option`: take its value out first, with `.unwrap_or(default)`, with `?` in a function that returns an `Option`, or with `match`");
                } else if args.first().is_some_and(|t| self.zonk(t) == a) {
                    d = d.help("wrap the value with `Some(...)`");
                }
            } else if let Ty::Adt(n, args) = &a
                && n == "std.Option"
                && args.first().is_some_and(|t| self.zonk(t) == e)
            {
                d = d.help("this is an `Option`: take its value out first, with `.unwrap_or(default)`, with `?` in a function that returns an `Option`, or with `match`");
            }
            Err(d)
        }
    }

    /// The name of a variant of the user's enum `found` that is also a prelude variant of
    /// `expected` (`None`, `Some`, `Ok`, `Err`): written bare, it means the user's.
    fn shadowing_variant(&self, found: &Ty, expected: &Ty) -> Option<&'static str> {
        let (Ty::Adt(f, _), Ty::Adt(x, _)) = (found, expected) else {
            return None;
        };
        if f.starts_with("std.") || (x != "std.Option" && x != "std.Result") {
            return None;
        }
        let info = self.enums.get(f)?;
        ["None", "Some", "Ok", "Err"]
            .into_iter()
            .filter(|v| (x == "std.Option") == (*v == "None" || *v == "Some"))
            .find(|v| info.variants.iter().any(|(n, _)| n == v))
    }

    /// Does type `t` (after substitution) satisfy `bound`?
    fn satisfies(&self, t: &Ty, bound: &str) -> bool {
        let t = self.resolve(t);
        match &t {
            Ty::Param(p) => self
                .ctxs
                .last()
                .map(|c| {
                    c.type_params.iter().any(|(n, bs)| {
                        n == p
                            && bs.iter().any(|b| {
                                b == bound || (bound == "Eq" && (b == "Ord" || b == "Hash"))
                            })
                    })
                })
                .unwrap_or(false),
            Ty::Var(_) => true, // checked again after zonk
            Ty::Never => true,
            Ty::Dyn(k) => k == bound,
            _ => {
                if self.has_impl(&t, bound) || (bound == "Eq" && self.has_impl(&t, "Ord")) {
                    return true;
                }
                if bound == "Hash" && (self.has_impl(&t, "Eq") || self.has_impl(&t, "Ord")) {
                    // a derived hash would disagree with the custom equality
                    return false;
                }
                match bound {
                    "Ord" => match &t {
                        Ty::Int | Ty::IntN(_) | Ty::Float | Ty::Str | Ty::Bool | Ty::Unit => true,
                        Ty::Array(e) => self.satisfies(e, bound),
                        Ty::Tuple(ts) => ts.iter().all(|t| self.satisfies(t, bound)),
                        _ => false,
                    },
                    "Eq" | "Show" | "Hash" => self.structurally(&t, bound, &mut vec![]),
                    _ => false,
                }
            }
        }
    }

    fn structurally(&self, t: &Ty, bound: &str, seen: &mut Vec<String>) -> bool {
        match t {
            Ty::Fn(..) | Ty::Io => false,
            // keep `seen` through arrays and tuples: `enum Json { Array([Json]), ... }`
            Ty::Array(e) => self.structurally(e, bound, seen),
            Ty::Tuple(ts) => ts.iter().all(|t| self.structurally(t, bound, seen)),
            Ty::Adt(n, args) => {
                if seen.contains(n)
                    || self.has_impl(t, bound)
                    || (bound == "Eq" && self.has_impl(t, "Ord"))
                {
                    return true;
                }
                seen.push(n.clone());
                let ok = if let Some(s) = self.structs.get(n) {
                    let sub: HashMap<String, Ty> = s
                        .type_params
                        .iter()
                        .cloned()
                        .zip(args.iter().cloned())
                        .collect();
                    s.fields.iter().all(|(_, ft)| {
                        let ft = ft.subst(&sub);
                        match &ft {
                            Ty::Adt(..) | Ty::Array(_) | Ty::Tuple(_) => {
                                self.structurally(&ft, bound, seen)
                            }
                            _ => self.satisfies(&ft, bound),
                        }
                    })
                } else if let Some(e) = self.enums.get(n) {
                    let sub: HashMap<String, Ty> = e
                        .type_params
                        .iter()
                        .cloned()
                        .zip(args.iter().cloned())
                        .collect();
                    e.variants.iter().all(|(_, fs)| {
                        fs.iter().all(|ft| {
                            let ft = ft.subst(&sub);
                            match &ft {
                                Ty::Adt(..) | Ty::Array(_) | Ty::Tuple(_) => {
                                    self.structurally(&ft, bound, seen)
                                }
                                _ => self.satisfies(&ft, bound),
                            }
                        })
                    })
                } else {
                    true
                };
                seen.pop();
                ok
            }
            Ty::Param(_) | Ty::Var(_) | Ty::Dyn(_) => self.satisfies(t, bound),
            _ => true,
        }
    }

    fn require_bound(&mut self, t: &Ty, bound: &str, span: Span) -> Result<()> {
        let r = self.resolve(t);
        if let Ty::Var(_) = r {
            self.obligations.push((t.clone(), bound.to_string(), span));
            return Ok(());
        }
        if self.satisfies(&r, bound) {
            Ok(())
        } else {
            let z = self.zonk(&r);
            let mut d = err(
                span,
                "E0301",
                format!("type `{}` does not implement `{}`", z, short(bound)),
            );
            if let Ty::Param(p) = &z {
                d = d.help(format!("add the bound: `[{}: {}]`", p, bound));
            } else if bound == "Ord" {
                d = d.help(format!("implement it: `impl Ord for {} {{ fn cmp(self, other: Self) -> Int {{ ... }} }}`", z));
            } else if !BUILTIN_TRAITS.contains(&bound) {
                d = d.help(format!("add `impl {} for {} {{ ... }}`", short(bound), z));
            }
            Err(d)
        }
    }

    // ------------------------------------------------------------ function bodies

    fn ctx(&mut self) -> &mut FnCtx {
        self.ctxs.last_mut().unwrap()
    }

    /// The refinement aliases (with a `where` clause) that type expression `te` names,
    /// following aliases of aliases.
    fn refinements(&self, te: &TypeExpr) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = te.clone();
        let mut module = self.cur_mod;
        for _ in 0..64 {
            let TypeExpr::Name(n, args, _) = &cur else {
                break;
            };
            if !args.is_empty() {
                break;
            }
            let found = {
                let m = &self.mods[module];
                let q = match n.split_once('.') {
                    Some((imp, rest)) => m.imports.get(imp).map(|t| qual(t, rest)),
                    None => Some(qual(&m.prefix, n)),
                };
                q.filter(|q| self.aliases.contains_key(q))
            };
            let Some(aq) = found else {
                break;
            };
            let a = &self.aliases[&aq];
            if a.pred.is_some() {
                out.push(aq.clone());
            }
            module = a.module;
            cur = a.te.clone();
        }
        out
    }

    /// `PRED` of refinement `aq` with `self` bound to local `id`, as a contract check.
    fn refinement_check(
        &mut self,
        aq: &str,
        id: LocalId,
        span: Span,
        subject: &str,
    ) -> Result<TExpr> {
        let a = self.aliases[aq].clone();
        let pred = a.pred.clone().unwrap();
        let saved = self.cur_mod;
        self.cur_mod = a.module;
        self.push_scope();
        self.ctx()
            .scopes
            .last_mut()
            .unwrap()
            .insert("self".into(), id);
        let r = self.check_expr(&pred, Some(&Ty::Bool));
        self.pop_scope();
        self.cur_mod = saved;
        let e = r?;
        self.expect_ty(&Ty::Bool, &e.ty, pred.span, "refinement predicate")?;
        let text = format!(
            "{} must be {} ({} where {})",
            subject,
            short(aq),
            a.ty.as_ref().map(|t| t.to_string()).unwrap_or_default(),
            calls::expr_text(&pred)
        );
        Ok(self.mk(TExprKind::Assert(Box::new(e), text), Ty::Unit, span))
    }

    /// `{ let $r = v; check PRED($r); $r }`
    fn refine_value(
        &mut self,
        rs: &[String],
        v: TExpr,
        ty: Ty,
        span: Span,
        subject: &str,
    ) -> Result<TExpr> {
        self.push_scope();
        self.decl_span = span;
        let id = self.new_local("$refined", ty.clone(), false);
        let mut stmts = vec![TStmt::Let(id, v)];
        for aq in rs {
            match self.refinement_check(aq, id, span, subject) {
                Ok(mut c) => {
                    // marks a check the verifier treats as an obligation
                    if let TExprKind::Assert(_, t) = &mut c.kind {
                        *t = format!("refine {}", t);
                    }
                    stmts.push(TStmt::Expr(c))
                }
                Err(e) => {
                    self.pop_scope();
                    return Err(e);
                }
            }
        }
        self.pop_scope();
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

    fn new_local(&mut self, name: &str, ty: Ty, mutable: bool) -> LocalId {
        let span = self.decl_span;
        let c = self.ctx();
        c.locals.push(Local {
            name: name.to_string(),
            ty,
            mutable,
            inout: false,
            is_param: false,
            is_capture: false,
            span,
        });
        let id = c.locals.len() - 1;
        c.scopes.last_mut().unwrap().insert(name.to_string(), id);
        id
    }

    fn push_scope(&mut self) {
        self.ctx().scopes.push(HashMap::new());
    }
    fn pop_scope(&mut self) {
        self.ctx().scopes.pop();
    }

    fn lookup_var(&mut self, name: &str) -> Option<LocalId> {
        let depth = self.ctxs.len();
        // find innermost level that has it
        let mut found: Option<(usize, LocalId)> = None;
        for lvl in (0..depth).rev() {
            let c = &self.ctxs[lvl];
            if let Some(id) = c.scopes.iter().rev().find_map(|s| s.get(name).copied()) {
                found = Some((lvl, id));
                break;
            }
            if !c.is_lambda {
                break;
            }
        }
        let (lvl, mut id) = found?;
        for l in lvl + 1..depth {
            let c = &mut self.ctxs[l];
            if let Some((_, inner)) = c.capture_map.iter().find(|(o, _)| *o == id) {
                id = *inner;
                continue;
            }
            let outer_local = self.ctxs[l - 1].locals[id].clone();
            let c = &mut self.ctxs[l];
            c.locals.push(Local {
                name: name.to_string(),
                ty: outer_local.ty.clone(),
                mutable: false,
                inout: false,
                is_param: false,
                is_capture: true,
                span: outer_local.span,
            });
            let inner = c.locals.len() - 1;
            c.capture_map.push((id, inner));
            c.scopes[0].insert(name.to_string(), inner);
            id = inner;
        }
        Some(id)
    }

    fn check_fn(&mut self, p: &Pending) -> Result<()> {
        self.recovered = 0;
        self.poisoned.clear();
        let r = self.check_fn_body(p);
        // a failure that only repeats an error already reported in this function
        match r {
            Err(d) if self.cascade(&d) => Ok(()),
            r => r,
        }
    }

    fn check_fn_body(&mut self, p: &Pending) -> Result<()> {
        let sig = self.sigs[&p.qname].clone();
        let f = &p.decl;
        self.self_alias = p.self_ty.clone();
        self.vars.clear();
        self.obligations.clear();
        self.lambda_buf.clear();
        self.ctxs.push(FnCtx {
            locals: vec![],
            scopes: vec![HashMap::new()],
            type_params: sig.type_params.clone(),
            ret: sig.ret.clone(),
            loops: vec![],
            capture_map: vec![],
            is_lambda: false,
            name: p.qname.clone(),
            lambda_count: 0,
            decreases: vec![],
        });
        let r = self.check_fn_inner(p, &sig, f);
        self.ctxs.pop();
        r
    }

    fn check_fn_inner(&mut self, p: &Pending, sig: &FnSig, f: &FnDecl) -> Result<()> {
        let _ = &p.self_ty;
        let mut params = Vec::new();
        for (i, (name, ty, inout)) in sig.params.iter().enumerate() {
            self.decl_span = f.params.get(i).map(|p| p.span).unwrap_or(f.span);
            let id = self.new_local(name, ty.clone(), *inout);
            let l = &mut self.ctx().locals[id];
            l.inout = *inout;
            l.is_param = true;
            params.push(id);
        }
        let mut requires = Vec::new();
        for r in &f.requires {
            let e = self.check_expr(r, Some(&Ty::Bool))?;
            self.expect_ty(&Ty::Bool, &e.ty, r.span, "`requires` clause")?;
            let text = format!("requires {}", calls::expr_text(r));
            requires.push(self.mk(TExprKind::Assert(Box::new(e), text), Ty::Unit, r.span));
        }
        // `decreases m`: the measure's value on entry, compared at every recursive call
        let mut dec_lets = Vec::new();
        for d in &f.decreases {
            let m = self.check_expr(d, Some(&Ty::Int))?;
            self.expect_ty(&Ty::Int, &m.ty, d.span, "`decreases` measure")?;
            self.decl_span = d.span;
            let id = self.new_local("$dec", Ty::Int, false);
            self.ctx().decreases.push((d.clone(), id));
            dec_lets.push(TStmt::Let(id, m));
        }
        // parameters of refinement types: implicit preconditions
        for (i, p) in f.params.iter().enumerate() {
            if let (Some(te), Some(&id)) = (&p.ty, params.get(i)) {
                for aq in self.refinements(te) {
                    let subject = format!("`{}`", p.name);
                    requires.push(self.refinement_check(&aq, id, p.span, &subject)?);
                }
            }
        }
        let ret_refine = f
            .ret
            .as_ref()
            .map(|te| self.refinements(te))
            .unwrap_or_default();
        let ret = sig.ret.clone();
        self.block_discards = ret == Ty::Unit;
        let mut body = self.check_block(&f.body, Some(&ret))?;
        body.stmts.splice(0..0, dec_lets);
        if ret != Ty::Unit {
            if (body.tail.is_none() && body.ty != Ty::Never) || self.resolve(&body.ty) == Ty::Unit {
                let sp = f.body.stmts.last().map(stmt_span).unwrap_or(f.body.span);
                return Err(err(
                    sp,
                    "E0302",
                    format!(
                        "function `{}` must return `{}` but its body can end without a value",
                        f.name, ret
                    ),
                )
                .help("end the body with an expression or a `return`"));
            }
            let sp = f.body.stmts.last().map(stmt_span).unwrap_or(f.body.span);
            self.expect_ty(&ret, &body.ty, sp, "function result")?;
        } else if let Some(t) = &body.tail {
            // the value of a function that returns nothing is dropped
            self.not_ignored(t)?;
        }
        let mut ensures = Vec::new();
        let mut result_local = None;
        if !f.ensures.is_empty() || !ret_refine.is_empty() {
            self.push_scope();
            self.decl_span = f.span;
            let id = self.new_local("result", ret.clone(), false);
            result_local = Some(id);
            for aq in &ret_refine {
                let sp = f.ret.as_ref().map(|t| t.span()).unwrap_or(f.span);
                ensures.push(self.refinement_check(aq, id, sp, "the result")?);
            }
            for e in &f.ensures {
                let te = self.check_expr(e, Some(&Ty::Bool))?;
                self.expect_ty(&Ty::Bool, &te.ty, e.span, "`ensures` clause")?;
                let text = format!("ensures {}", calls::expr_text(e));
                ensures.push(self.mk(TExprKind::Assert(Box::new(te), text), Ty::Unit, e.span));
            }
            self.pop_scope();
        }
        self.finish_obligations()?;
        let ctx = self.ctxs.last().unwrap();
        let mut locals = ctx.locals.clone();
        for l in locals.iter_mut() {
            l.ty = self.zonk(&l.ty);
        }
        let mut tf = TFn {
            name: p.qname.clone(),
            type_params: sig.type_params.iter().map(|t| t.0.clone()).collect(),
            params,
            ret,
            locals,
            body,
            requires,
            ensures,
            result_local,
            captures: vec![],
            is_lambda: false,
            test_name: None,
            span: f.span,
        };
        self.zonk_fn(&mut tf)?;
        self.out_fns.push(tf);
        for mut lf in std::mem::take(&mut self.lambda_buf) {
            for l in lf.locals.iter_mut() {
                l.ty = self.zonk(&l.ty);
            }
            lf.ret = self.zonk(&lf.ret);
            self.zonk_fn(&mut lf)?;
            self.out_fns.push(lf);
        }
        Ok(())
    }

    fn finish_obligations(&mut self) -> Result<()> {
        let obs = std::mem::take(&mut self.obligations);
        for (t, b, sp) in obs {
            let z = self.zonk(&t);
            if let Ty::Var(_) = z {
                continue;
            }
            self.require_bound(&z, &b, sp)?;
        }
        Ok(())
    }

    // ------------------------------------------------------------ zonking TIR

    fn zonk_fn(&self, f: &mut TFn) -> Result<()> {
        for l in f.locals.iter() {
            if contains_var(&l.ty) {
                let sp = if l.span.line > 0 { l.span } else { f.span };
                return Err(err(
                    sp,
                    "E0303",
                    format!("cannot infer the type of `{}`", l.name),
                )
                .help("add a type annotation, e.g. `let xs: [Int] = []`"));
            }
        }
        self.zonk_block(&mut f.body)?;
        for e in f.requires.iter_mut().chain(f.ensures.iter_mut()) {
            self.zonk_expr(e)?;
        }
        Ok(())
    }

    fn zonk_block(&self, b: &mut TBlock) -> Result<()> {
        b.ty = self.zonk(&b.ty);
        for s in b.stmts.iter_mut() {
            match s {
                TStmt::Let(_, e) | TStmt::Expr(e) => self.zonk_expr(e)?,
                TStmt::Assign(p, e) => {
                    self.zonk_place(p)?;
                    self.zonk_expr(e)?
                }
                TStmt::While(c, body) => {
                    self.zonk_expr(c)?;
                    self.zonk_block(body)?
                }
                TStmt::ForRange {
                    lo, hi, inv, body, ..
                } => {
                    self.zonk_expr(lo)?;
                    self.zonk_expr(hi)?;
                    for i in inv {
                        self.zonk_expr(i)?;
                    }
                    self.zonk_block(body)?
                }
                TStmt::ForArray { arr, body, .. } => {
                    self.zonk_expr(arr)?;
                    self.zonk_block(body)?
                }
                TStmt::Return(Some(e), _) => self.zonk_expr(e)?,
                _ => {}
            }
        }
        if let Some(t) = &mut b.tail {
            self.zonk_expr(t)?;
        }
        Ok(())
    }

    fn zonk_place(&self, p: &mut TPlace) -> Result<()> {
        p.ty = self.zonk(&p.ty);
        for el in p.path.iter_mut() {
            if let PlaceElem::Index(e) = el {
                self.zonk_expr(e)?;
            }
        }
        Ok(())
    }

    fn zonk_args(&self, args: &mut [TArg]) -> Result<()> {
        for a in args.iter_mut() {
            self.zonk_expr(&mut a.expr)?;
            if let Some(p) = &mut a.inout {
                self.zonk_place(p)?;
            }
        }
        Ok(())
    }

    fn zonk_expr(&self, e: &mut TExpr) -> Result<()> {
        e.ty = self.zonk(&e.ty);
        if contains_var(&e.ty) {
            return Err(err(
                e.span,
                "E0303",
                format!("cannot infer the type of this expression (`{}`)", e.ty),
            )
            .help("add a type annotation"));
        }
        match &mut e.kind {
            TExprKind::Call { targs, args, .. } => {
                for t in targs.iter_mut() {
                    *t = self.zonk(t);
                    if contains_var(t) {
                        return Err(err(
                            e.span,
                            "E0303",
                            "cannot infer the type arguments of this call",
                        )
                        .help("add a type annotation to the result"));
                    }
                }
                self.zonk_args(args)?;
            }
            TExprKind::Builtin { args, .. } => self.zonk_args(args)?,
            TExprKind::CallValue { callee, args } => {
                self.zonk_expr(callee)?;
                for a in args {
                    self.zonk_expr(a)?;
                }
            }
            TExprKind::FnRef { targs, .. } | TExprKind::Lambda { targs, .. } => {
                for t in targs.iter_mut() {
                    *t = self.zonk(t);
                    if contains_var(t) {
                        return Err(err(
                            e.span,
                            "E0303",
                            "cannot infer the type arguments of this function value",
                        ));
                    }
                }
            }
            TExprKind::Variant { args, .. }
            | TExprKind::StructLit(args)
            | TExprKind::Tuple(args)
            | TExprKind::Array(args) => {
                for a in args {
                    self.zonk_expr(a)?;
                }
            }
            TExprKind::Field(b, _)
            | TExprKind::TupleField(b, _)
            | TExprKind::Unary(_, b)
            | TExprKind::Try(b, _)
            | TExprKind::Assert(b, _)
            | TExprKind::ToDyn(b) => self.zonk_expr(b)?,
            TExprKind::Index(a, b) | TExprKind::Binary(_, a, b) => {
                self.zonk_expr(a)?;
                self.zonk_expr(b)?;
            }
            TExprKind::Quant { lo, hi, body, .. } => {
                self.zonk_expr(lo)?;
                self.zonk_expr(hi)?;
                self.zonk_expr(body)?;
            }
            TExprKind::If(c, t, el) => {
                self.zonk_expr(c)?;
                self.zonk_block(t)?;
                if let Some(el) = el {
                    self.zonk_block(el)?;
                }
            }
            TExprKind::Match(s, arms) => {
                self.zonk_expr(s)?;
                for a in arms {
                    if let Some(g) = &mut a.guard {
                        self.zonk_expr(g)?;
                    }
                    self.zonk_expr(&mut a.body)?;
                }
            }
            TExprKind::Block(b) => self.zonk_block(b)?,
            TExprKind::Interp(parts) => {
                for p in parts {
                    if let TPart::Expr(e) = p {
                        self.zonk_expr(e)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    // ------------------------------------------------------------ blocks & statements

    /// E0312 before the index is checked, for a map (indexed with methods, not `m[k]`).
    fn indexable(&self, t: &Ty, span: Span, write: bool) -> Result<()> {
        if let Ty::Adt(n, _) = self.resolve(t) {
            if n == "std.HashMap" || n == "std.Map" {
                let help = if write {
                    "a map is changed with `m.set(key, value)`"
                } else {
                    "a map is read with `m.get(key)` (an `Option`) or `m.get_or(key, default)`"
                };
                return Err(err(
                    span,
                    "E0312",
                    format!("cannot index into `{}`", self.zonk(t)),
                )
                .help(help));
            }
        }
        Ok(())
    }

    /// E0325 for a `Result` whose value is dropped, E0326 for a changed copy that is dropped
    /// (`xs.sort_by(f)` as a statement leaves `xs` as it was).
    fn not_ignored(&mut self, te: &TExpr) -> Result<()> {
        if matches!(self.resolve(&te.ty), Ty::Adt(ref n, _) if n == "std.Result") {
            return Err(err(te.span, "E0325", "this `Result` is ignored")
                .help("handle the error: `?` passes it on, `match` handles it, `.unwrap()` stops the program on it; `let _ = ...` ignores it on purpose"));
        }
        // a lazy iterator that nobody consumes runs nothing
        if matches!(self.resolve(&te.ty), Ty::Adt(ref n, _) if n == "std.Iter") {
            return Err(err(
                te.span,
                "E0326",
                "this `Iter` is dropped, so none of its steps run (iterators are lazy)",
            )
            .help("consume it: `.to_array()`, a `for` loop, `.each(f)` to run `f` on each element, or a fold such as `.count()`"));
        }
        // `xs.map(f)` for `f`'s effects alone (its results are `()`) is not a lost copy
        let effects_only = matches!(self.resolve(&te.ty), Ty::Array(ref t) if **t == Ty::Unit);
        if let Some(name) = copy_making(&te.kind).filter(|_| !effects_only) {
            // the variable the copy was made from, if any: `xs = xs.sorted()`
            let recv = match &te.kind {
                TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => {
                    args.first().map(|a| &a.expr)
                }
                TExprKind::Binary(_, a, _) => Some(&**a),
                _ => None,
            };
            let var = match recv.map(|r| (&r.kind, &r.ty)) {
                Some((TExprKind::Local(id), rt)) => Some((
                    self.ctx().locals[*id].name.clone(),
                    self.zonk(rt) == self.zonk(&te.ty),
                )),
                _ => None,
            };
            let help = match (name, var) {
                ("+", Some((v, _))) if matches!(te.ty, Ty::Array(_)) => format!(
                    "`+` makes a new value and leaves `{v}` as it was: assign it, `{v} = {v} + ...`, or append in place with `{v}.push(x)`"
                ),
                ("+", Some((v, _))) => format!(
                    "`+` makes a new value and leaves `{v}` as it was: assign it, `{v} = {v} + ...`"
                ),
                ("+", None) => "`+` makes a new value: use the result, e.g. `let r = ...`".into(),
                (_, Some((v, true))) => format!(
                    "`{name}` returns a new value and leaves `{v}` as it was: assign it, `{v} = {v}.{name}(...)`, or use it, `let r = {v}.{name}(...)`"
                ),
                (_, Some((v, false))) => format!(
                    "`{name}` returns a new value and leaves `{v}` as it was: use the result, e.g. `let r = {v}.{name}(...)`"
                ),
                (_, None) => format!(
                    "`{name}` returns a new value and changes nothing else: use the result, e.g. `let r = ...`"
                ),
            };
            return Err(err(
                te.span,
                "E0326",
                format!(
                    "the result of `{}` is dropped, and nothing else changes",
                    name
                ),
            )
            .help(help));
        }
        Ok(())
    }

    /// Whether error `d` may only follow from a statement that failed earlier in this
    /// function and was left out: a missing value or unreachable code (the statement could
    /// have been the value or the `break`), a type left unknown, or a failed binding's name.
    fn cascade(&self, d: &Diag) -> bool {
        self.recovered > 0
            && (matches!(d.code, "E0302" | "E0303" | "E0304")
                || self
                    .poisoned
                    .iter()
                    .any(|n| d.msg.contains(&format!("`{}`", n))))
    }

    /// Whether statement `s` uses a name bound by a statement that failed to check.
    fn mentions_poisoned(&self, s: &Stmt) -> bool {
        if self.poisoned.is_empty() {
            return false;
        }
        let text = format!("{:?}", s);
        self.poisoned
            .iter()
            .any(|n| text.contains(&format!("Ident(\"{}\")", n)))
    }

    /// A block whose value is dropped (a loop body, an `if` without `else`).
    fn check_discarded_block(&mut self, b: &Block) -> Result<TBlock> {
        self.block_discards = true;
        let tb = self.check_block(b, None)?;
        if let Some(t) = &tb.tail {
            self.not_ignored_report(t)?;
        }
        Ok(tb)
    }

    /// `not_ignored`, but the error is reported and checking goes on (so both branches of an
    /// `if` statement are checked).
    fn not_ignored_report(&mut self, te: &TExpr) -> Result<()> {
        match self.not_ignored(te) {
            Err(d) if self.recovered < MAX_RECOVERED => {
                self.recovered += 1;
                self.errors.push(d);
                Ok(())
            }
            r => r,
        }
    }

    fn check_block(&mut self, b: &Block, expected: Option<&Ty>) -> Result<TBlock> {
        self.push_scope();
        let r = self.check_block_inner(b, expected);
        self.pop_scope();
        r
    }

    fn check_block_inner(&mut self, b: &Block, expected: Option<&Ty>) -> Result<TBlock> {
        let discards = std::mem::take(&mut self.block_discards);
        let mut stmts = Vec::new();
        let mut tail = None;
        let mut diverges = false;
        let n = b.stmts.len();
        for (i, s) in b.stmts.iter().enumerate() {
            if diverges {
                return Err(err(stmt_span(s), "E0304", "unreachable code")
                    .help("remove the code after `return`, `break`, `continue` or `panic`"));
            }
            if i == n - 1 {
                if let Stmt::Expr(e) = s {
                    self.discard_next = discards;
                    let te = match self.check_expr(e, expected) {
                        Ok(te) => te,
                        // a follow-on error of a statement that failed earlier: already
                        // reported, so the block's value is left unknown
                        Err(d) if self.mentions_poisoned(s) || self.cascade(&d) => {
                            let t = self.fresh();
                            self.mk(TExprKind::Unit, t, stmt_span(s))
                        }
                        Err(d) => return Err(d),
                    };
                    if te.ty == Ty::Never {
                        diverges = true;
                    }
                    tail = Some(Box::new(te));
                    continue;
                }
            }
            let ts = match self.check_stmt(s) {
                Ok(ts) => ts,
                // report it and go on with the next statement, so one check shows every
                // independent error; a binding that failed gets a type nothing contradicts
                Err(d) if self.recovered < MAX_RECOVERED => {
                    if !self.mentions_poisoned(s) && !self.cascade(&d) {
                        self.recovered += 1;
                        self.errors.push(d);
                    }
                    if let Stmt::Let { name, mutable, .. } = s {
                        let t = self.fresh();
                        self.decl_span = stmt_span(s);
                        self.new_local(name, t, *mutable);
                        self.poisoned.insert(name.clone());
                    }
                    continue;
                }
                Err(d) => return Err(d),
            };
            diverges = stmt_diverges(&ts);
            stmts.push(ts);
        }
        let ty = match &tail {
            Some(t) => {
                if diverges {
                    Ty::Never
                } else {
                    t.ty.clone()
                }
            }
            None => {
                if diverges {
                    Ty::Never
                } else {
                    Ty::Unit
                }
            }
        };
        Ok(TBlock { stmts, tail, ty })
    }

    /// `for x in it` over a lazy `Iter[T]` (or a value with an `iter()` method):
    /// `{ var $it = it[.iter()]; while true { match $it.next() {
    ///     Some((x, $rest)) => { $it = $rest; body }, None => break } } }`
    /// `for (a, b) in xs` (the parser names the element `$tN`) over elements that are not
    /// tuples: one error at the loop instead of one per name.
    fn for_tuple_elems(&mut self, var: &str, elem: &Ty, coll: &Ty, span: Span) -> Result<()> {
        if !var.starts_with("$t") {
            return Ok(());
        }
        let e = self.zonk(elem);
        if matches!(e, Ty::Tuple(_) | Ty::Var(_)) {
            return Ok(());
        }
        Err(err(
            span,
            "E0306",
            format!(
                "cannot take the elements of `{}` apart: they are `{}`, not tuples",
                self.zonk(coll),
                e
            ),
        )
        .help("`.enumerate()` pairs each element with its index: `for (i, x) in xs.enumerate()`"))
    }

    fn for_iter(
        &mut self,
        var: &str,
        src: TExpr,
        is_iter: bool,
        body: &Block,
        span: Span,
    ) -> Result<TStmt> {
        self.iter_counter += 1;
        let k = self.iter_counter;
        let (src_name, it_name, rest_name) = (
            format!("$isrc{k}"),
            format!("$iter{k}"),
            format!("$irest{k}"),
        );
        let e = |kind: ExprKind| Expr { kind, span };
        let id = |n: &str| e(ExprKind::Ident(n.to_string()));
        self.push_scope();
        let sid = self.new_local(&src_name, src.ty.clone(), false);
        let init = if is_iter {
            id(&src_name)
        } else {
            e(ExprKind::Method {
                recv: Box::new(id(&src_name)),
                name: "iter".into(),
                args: vec![],
            })
        };
        let mut arm_body = vec![Stmt::Assign {
            target: id(&it_name),
            op: None,
            value: id(&rest_name),
            span,
        }];
        arm_body.extend(body.stmts.iter().cloned());
        // the body's value is discarded
        arm_body.push(Stmt::Expr(e(ExprKind::Unit)));
        let lp = Stmt::While {
            cond: e(ExprKind::Bool(true)),
            invariants: vec![],
            decreases: None,
            body: Block {
                stmts: vec![Stmt::Expr(e(ExprKind::Match {
                    if_let: false,
                    scrut: Box::new(e(ExprKind::Method {
                        recv: Box::new(id(&it_name)),
                        name: "next".into(),
                        args: vec![],
                    })),
                    arms: vec![
                        Arm {
                            pat: Pattern::Variant(
                                "Some".into(),
                                vec![Pattern::Tuple(
                                    vec![
                                        Pattern::Bind(var.to_string(), span),
                                        Pattern::Bind(rest_name.clone(), span),
                                    ],
                                    span,
                                )],
                                span,
                            ),
                            guard: None,
                            body: e(ExprKind::Block(Block {
                                stmts: arm_body,
                                span: body.span,
                            })),
                            span,
                        },
                        Arm {
                            pat: Pattern::Variant("None".into(), vec![], span),
                            guard: None,
                            body: e(ExprKind::Block(Block {
                                stmts: vec![Stmt::Break(span)],
                                span,
                            })),
                            span,
                        },
                    ],
                }))],
                span: body.span,
            },
            span,
        };
        let r = (|| {
            let decl = self.check_stmt(&Stmt::Let {
                name: it_name.clone(),
                mutable: true,
                ty: None,
                value: init,
                span,
            })?;
            if let TStmt::Let(iid, _) = &decl {
                let t = self.ctx().locals[*iid].ty.clone();
                if !matches!(self.zonk(&t), Ty::Adt(n, _) if n == "std.Iter") {
                    return Err(err(span, "E0306", "`iter()` must return an `Iter`"));
                }
            }
            let w = self.check_stmt(&lp)?;
            Ok(vec![TStmt::Let(sid, src), decl, w])
        })();
        self.pop_scope();
        let stmts = r?;
        Ok(TStmt::Expr(TExpr {
            kind: TExprKind::Block(TBlock {
                stmts,
                tail: None,
                ty: Ty::Unit,
            }),
            ty: Ty::Unit,
            span,
        }))
    }

    /// `target` with every index that `needs_index_hoist` replaced by a temporary, whose
    /// `let` is added to `lets` (outermost first, so indexes run left to right).
    fn hoist_indexes(&mut self, target: &Expr, lets: &mut Vec<Stmt>) -> Expr {
        let span = target.span;
        let kind = match &target.kind {
            ExprKind::Index { base, index } => {
                let base = Box::new(self.hoist_indexes(base, lets));
                let index = if pure_index(index) {
                    index.clone()
                } else {
                    self.iter_counter += 1;
                    let name = format!("$ix{}", self.iter_counter);
                    lets.push(Stmt::Let {
                        name: name.clone(),
                        mutable: false,
                        ty: None,
                        value: (**index).clone(),
                        span: index.span,
                    });
                    Box::new(Expr {
                        kind: ExprKind::Ident(name),
                        span: index.span,
                    })
                };
                ExprKind::Index { base, index }
            }
            ExprKind::Field { base, name } => ExprKind::Field {
                base: Box::new(self.hoist_indexes(base, lets)),
                name: name.clone(),
            },
            ExprKind::TupleField { base, index } => ExprKind::TupleField {
                base: Box::new(self.hoist_indexes(base, lets)),
                index: *index,
            },
            k => k.clone(),
        };
        Expr { kind, span }
    }

    fn check_stmt(&mut self, s: &Stmt) -> Result<TStmt> {
        match s {
            Stmt::Let {
                name,
                mutable,
                ty,
                value,
                span,
            } => {
                let declared = match ty {
                    Some(t) => Some(self.resolve_ty(t, &self.tparam_names())?),
                    None => None,
                };
                let refine = ty.as_ref().map(|t| self.refinements(t)).unwrap_or_default();
                if !refine.is_empty() && *mutable {
                    return Err(err(
                        *span,
                        "E0363",
                        "a `var` cannot have a refinement type",
                    )
                    .help("bind the checked value with `let`, or annotate the `var` with the underlying type")
                    .fix(crate::diag::Fix::Keyword {
                        at: *span,
                        from: "var",
                        to: "let",
                        name: name.clone(),
                    }));
                }
                let v = self.check_expr(value, declared.as_ref())?;
                let v = if refine.is_empty() {
                    v
                } else {
                    let t = declared.clone().unwrap();
                    self.expect_ty(&t, &v.ty, value.span, "`let` binding")?;
                    let subject = format!("`{}`", name);
                    self.refine_value(&refine, v, t, ty.as_ref().unwrap().span(), &subject)?
                };
                let t = match declared {
                    Some(d) => {
                        self.expect_ty(&d, &v.ty, value.span, "`let` binding")?;
                        d
                    }
                    None => v.ty.clone(),
                };
                if is_cap(&self.resolve(&t)) && *mutable {
                    return Err(err(
                        *span,
                        "E0305",
                        format!(
                            "the `{}` capability cannot be stored in a `var`",
                            self.zonk(&t)
                        ),
                    )
                    .fix(crate::diag::Fix::Keyword {
                        at: *span,
                        from: "var",
                        to: "let",
                        name: name.clone(),
                    }));
                }
                if name == "_" {
                    return Ok(TStmt::Expr(v));
                }
                if self.resolve(&t) == Ty::Never {
                    return Ok(TStmt::Expr(v));
                }
                self.decl_span = *span;
                let id = self.new_local(name, t, *mutable);
                Ok(TStmt::Let(id, v))
            }
            Stmt::Assign {
                target,
                op: Some(op),
                value,
                span,
            } if needs_index_hoist(target) => {
                // `xs[e] op= v` reads and writes the same element: an index that may have
                // effects is evaluated once, first, into a temporary
                let mut lets = Vec::new();
                let target = self.hoist_indexes(target, &mut lets);
                self.push_scope();
                let r = (|| {
                    let mut stmts = Vec::new();
                    for l in &lets {
                        stmts.push(self.check_stmt(l)?);
                    }
                    stmts.push(self.check_stmt(&Stmt::Assign {
                        target,
                        op: Some(*op),
                        value: value.clone(),
                        span: *span,
                    })?);
                    Ok(stmts)
                })();
                self.pop_scope();
                let stmts = r?;
                Ok(TStmt::Expr(self.mk(
                    TExprKind::Block(TBlock {
                        stmts,
                        tail: None,
                        ty: Ty::Unit,
                    }),
                    Ty::Unit,
                    *span,
                )))
            }
            Stmt::Assign {
                target,
                op,
                value,
                span,
            } => {
                let place = self.check_place(target, true)?;
                let v = match op {
                    None => {
                        let v = self.check_expr(value, Some(&place.ty))?;
                        self.expect_ty(&place.ty.clone(), &v.ty, value.span, "assignment")?;
                        v
                    }
                    Some(op) => {
                        let bin = Expr {
                            span: *span,
                            kind: ExprKind::Binary(
                                *op,
                                Box::new(target.clone()),
                                Box::new(value.clone()),
                            ),
                        };
                        let v = self.check_expr(&bin, Some(&place.ty))?;
                        self.expect_ty(
                            &place.ty.clone(),
                            &v.ty,
                            value.span,
                            "compound assignment",
                        )?;
                        v
                    }
                };
                // a refined field written directly is checked before the write; one changed
                // further in (an element of a refined array field) is checked after it
                let mut v = v;
                let mut after = Vec::new();
                for (p, rs, subject) in self.place_refinements(&place) {
                    if p.path.len() == place.path.len() {
                        v = self.refine_value(&rs, v, place.ty.clone(), value.span, &subject)?;
                    } else {
                        after.push((p, rs, subject));
                    }
                }
                if after.is_empty() {
                    return Ok(TStmt::Assign(place, v));
                }
                let mut stmts = vec![TStmt::Assign(place, v)];
                self.push_scope();
                let r = self.refine_stmts(&after, *span, &mut stmts);
                self.pop_scope();
                r?;
                Ok(TStmt::Expr(self.mk(
                    TExprKind::Block(TBlock {
                        stmts,
                        tail: None,
                        ty: Ty::Unit,
                    }),
                    Ty::Unit,
                    *span,
                )))
            }
            Stmt::Expr(e) => {
                self.discard_next = true;
                let te = self.check_expr(e, None)?;
                self.not_ignored(&te)?;
                if no_effect(&te) {
                    let help = if matches!(te.kind, TExprKind::Unary(UnOp::Neg, _)) {
                        "a line that starts with `-` begins a new statement; to continue the expression on the line above, end that line with the operator instead: `a + b -`"
                    } else {
                        "it computes a value and drops it; assign it (`x = ...`), return it, or remove the line"
                    };
                    return Err(err(te.span, "E0328", "this statement has no effect").help(help));
                }
                Ok(TStmt::Expr(te))
            }
            Stmt::While {
                cond,
                invariants,
                decreases,
                body,
                ..
            } => {
                let c = self.check_expr(cond, Some(&Ty::Bool))?;
                self.expect_ty(&Ty::Bool, &c.ty, cond.span, "`while` condition")?;
                // invariants are checked before every evaluation of the condition
                let inv = self.check_invariants(invariants)?;
                let c = if inv.is_empty() {
                    c
                } else {
                    let span = c.span;
                    TExpr {
                        ty: Ty::Bool,
                        span,
                        kind: TExprKind::Block(TBlock {
                            stmts: inv.into_iter().map(TStmt::Expr).collect(),
                            tail: Some(Box::new(c)),
                            ty: Ty::Bool,
                        }),
                    }
                };
                self.ctx().loops.push(false);
                let b = self.check_discarded_block(body);
                let has_break = self.ctx().loops.pop().unwrap();
                let mut b = b?;
                let in_lemma = self
                    .ctxs
                    .last()
                    .is_some_and(|c| self.lemma_fns.contains(&c.name));
                if decreases.is_none() && in_lemma {
                    return Err(err(cond.span, "E0367", "a `while` loop in a lemma needs a `decreases` clause")
                        .help("a proof must terminate: add `decreases m` with a measure that every iteration makes smaller"));
                }
                // `decreases m`: checked at the start of every iteration
                if let Some(d) = decreases {
                    let m = self.check_expr(d, Some(&Ty::Int))?;
                    self.expect_ty(&Ty::Int, &m.ty, d.span, "`decreases` measure")?;
                    let text = format!("loop decreases {}", calls::expr_text(d));
                    b.stmts.insert(
                        0,
                        TStmt::Expr(self.mk(
                            TExprKind::Assert(Box::new(m), text),
                            Ty::Unit,
                            d.span,
                        )),
                    );
                }
                // `while true` without break never finishes normally
                if matches!(c.kind, TExprKind::Bool(true)) && !has_break {
                    b.ty = Ty::Never;
                    return Ok(TStmt::Expr(TExpr {
                        ty: Ty::Never,
                        span: cond.span,
                        kind: TExprKind::Block(TBlock {
                            stmts: vec![TStmt::While(c, b)],
                            tail: None,
                            ty: Ty::Never,
                        }),
                    }));
                }
                b.ty = Ty::Unit;
                Ok(TStmt::While(c, b))
            }
            Stmt::For {
                var,
                iter,
                invariants,
                body,
                span,
            } => {
                self.decl_span = *span;
                if let ExprKind::Range { lo, hi, inclusive } = &iter.kind {
                    let l = self.check_expr(lo, Some(&Ty::Int))?;
                    self.expect_ty(&Ty::Int, &l.ty, lo.span, "range start")?;
                    let h = self.check_expr(hi, Some(&Ty::Int))?;
                    self.expect_ty(&Ty::Int, &h.ty, hi.span, "range end")?;
                    self.push_scope();
                    let v = self.new_local(var, Ty::Int, false);
                    let inv = self.check_invariants(invariants);
                    self.ctx().loops.push(false);
                    let b = self.check_discarded_block(body);
                    self.ctx().loops.pop();
                    self.pop_scope();
                    let inv = inv?;
                    let mut b = b?;
                    b.ty = Ty::Unit;
                    return Ok(TStmt::ForRange {
                        var: v,
                        lo: l,
                        hi: h,
                        inclusive: *inclusive,
                        inv,
                        body: b,
                    });
                }
                if let Some(i) = invariants.first() {
                    return Err(err(
                        i.span,
                        "E0317",
                        "loop invariants need a `while` loop or a range loop",
                    )
                    .help("iterate over indices: `for i in 0..xs.len() invariant ... { let x = xs[i] ... }`"));
                }
                if let Some(r) = self.try_fuse_for(var, iter, body, *span) {
                    return r;
                }
                let a = self.check_expr(iter, None)?;
                let at = self.zonk(&a.ty);
                let is_iter = matches!(&at, Ty::Adt(n, _) if n == "std.Iter");
                let has_iter = !matches!(at, Ty::Array(_))
                    && ty_key(&at)
                        .is_some_and(|k| self.methods.contains_key(&(k, "iter".to_string())));
                if is_iter {
                    if let Ty::Adt(_, args) = &at {
                        if let Some(e) = args.first() {
                            self.for_tuple_elems(var, e, &at, iter.span)?;
                        }
                    }
                }
                if is_iter || has_iter {
                    return self.for_iter(var, a, is_iter, body, *span);
                }
                let elem = match self.resolve(&a.ty) {
                    Ty::Array(e) => *e,
                    Ty::Var(_) => {
                        let e = self.fresh();
                        self.unify(&a.ty, &Ty::Array(Box::new(e.clone())));
                        e
                    }
                    t => {
                        let mut d = err(
                            iter.span,
                            "E0306",
                            format!("cannot iterate over `{}`", self.zonk(&t)),
                        );
                        if t == Ty::Str {
                            d = d.help("iterate over `s.chars()` or `s.lines()`");
                        } else if t == Ty::Int {
                            d = d.help("use a range: `for i in 0..n`");
                        }
                        return Err(d);
                    }
                };
                self.for_tuple_elems(var, &elem, &at, iter.span)?;
                self.push_scope();
                let v = self.new_local(var, elem, false);
                self.ctx().loops.push(false);
                let b = self.check_discarded_block(body);
                self.ctx().loops.pop();
                self.pop_scope();
                let mut b = b?;
                b.ty = Ty::Unit;
                Ok(TStmt::ForArray {
                    var: v,
                    arr: a,
                    body: b,
                })
            }
            Stmt::Return(e, span) => {
                let ret = self.ctx().ret.clone();
                match e {
                    Some(e) => {
                        let te = self.check_expr(e, Some(&ret))?;
                        self.expect_ty(&ret, &te.ty, e.span, "`return` value")?;
                        Ok(TStmt::Return(Some(te), *span))
                    }
                    None => {
                        if !self.unify(&ret, &Ty::Unit) {
                            return Err(err(
                                *span,
                                "E0307",
                                format!("this function must return a `{}`", ret),
                            ));
                        }
                        Ok(TStmt::Return(None, *span))
                    }
                }
            }
            Stmt::Break(span) | Stmt::Continue(span) => {
                let is_break = matches!(s, Stmt::Break(_));
                match self.ctx().loops.last_mut() {
                    Some(b) => {
                        if is_break {
                            *b = true;
                        }
                    }
                    None => {
                        return Err(err(
                            *span,
                            "E0308",
                            format!(
                                "`{}` outside of a loop",
                                if is_break { "break" } else { "continue" }
                            ),
                        ));
                    }
                }
                Ok(if is_break {
                    TStmt::Break
                } else {
                    TStmt::Continue
                })
            }
        }
    }

    fn tparam_names(&self) -> Vec<String> {
        self.ctxs
            .last()
            .map(|c| c.type_params.iter().map(|t| t.0.clone()).collect())
            .unwrap_or_default()
    }

    /// Check an expression that denotes a storage location.
    fn check_place(&mut self, e: &Expr, for_write: bool) -> Result<TPlace> {
        match &e.kind {
            ExprKind::Ident(name) => {
                let id = self
                    .lookup_var(name)
                    .ok_or_else(|| err(e.span, "E0309", format!("unknown variable `{}`", name)))?;
                let l = self.ctx().locals[id].clone();
                if for_write && !l.mutable {
                    let mut d = err(e.span, "E0310", format!("cannot modify `{}`", name));
                    d = if l.is_capture {
                        d.help("closures capture variables by value; captured copies are read-only")
                    } else if l.is_param {
                        d.help("parameters are read-only; declare it `inout` to modify the caller's value")
                    } else {
                        d.help(format!("declare it with `var {}` to make it mutable", name))
                            .fix(crate::diag::Fix::Keyword {
                                at: l.span,
                                from: "let",
                                to: "var",
                                name: name.clone(),
                            })
                    };
                    return Err(d);
                }
                Ok(TPlace {
                    root: id,
                    path: vec![],
                    ty: l.ty,
                    span: e.span,
                })
            }
            ExprKind::Field { base, name } => {
                let mut p = self.check_place(base, for_write)?;
                let bt = self.resolve(&p.ty);
                let (idx, ft) = self.field_of(&bt, name, e.span)?;
                p.path.push(PlaceElem::Field(idx));
                p.ty = ft;
                Ok(p)
            }
            ExprKind::TupleField { base, index } => {
                let mut p = self.check_place(base, for_write)?;
                match self.resolve(&p.ty) {
                    Ty::Tuple(ts) if *index < ts.len() => {
                        p.path.push(PlaceElem::TupleField(*index));
                        p.ty = ts[*index].clone();
                        Ok(p)
                    }
                    t => Err(err(
                        e.span,
                        "E0311",
                        format!("no field `{}` on `{}`", index, self.zonk(&t)),
                    )),
                }
            }
            ExprKind::Index { base, index } => {
                let mut p = self.check_place(base, for_write)?;
                self.indexable(&p.ty, e.span, true)?;
                let i = self.check_expr(index, Some(&Ty::Int))?;
                self.expect_ty(&Ty::Int, &i.ty, index.span, "index")?;
                match self.resolve(&p.ty) {
                    Ty::Array(el) => {
                        p.path.push(PlaceElem::Index(i));
                        p.ty = *el;
                        Ok(p)
                    }
                    Ty::Str => Err(err(
                        e.span,
                        "E0312",
                        "strings are immutable and cannot be indexed",
                    )
                    .help("build a new string, e.g. with `slice` and `+`")),
                    t => Err(err(
                        e.span,
                        "E0312",
                        format!("cannot index into `{}`", self.zonk(&t)),
                    )),
                }
            }
            _ => Err(err(
                e.span,
                "E0313",
                if for_write {
                    "this expression cannot be assigned to"
                } else {
                    "`&` needs a variable, field or element"
                },
            )),
        }
    }

    fn field_of(&mut self, bt: &Ty, name: &str, span: Span) -> Result<(usize, Ty)> {
        if let Ty::Adt(n, _) = bt {
            if (RESOURCE_TYPES.contains(&n.as_str()) || CAP_TYPES.contains(&n.as_str()))
                && self.m().prefix != "std"
            {
                return Err(err(
                    span,
                    "E0602",
                    format!(
                        "the fields of `{}` are private to the standard library",
                        short(n)
                    ),
                ));
            }
        }
        if let Ty::Adt(n, args) = bt {
            if let Some(s) = self.structs.get(n).cloned() {
                let sub: HashMap<String, Ty> = s
                    .type_params
                    .iter()
                    .cloned()
                    .zip(args.iter().cloned())
                    .collect();
                if let Some(i) = s.fields.iter().position(|(f, _)| f == name) {
                    self.field_uses.push((span, n.clone(), i));
                    return Ok((i, s.fields[i].1.subst(&sub)));
                }
                let mut d = err(
                    span,
                    "E0311",
                    format!("struct `{}` has no field `{}`", short(n), name),
                );
                let names: Vec<String> = s.fields.iter().map(|f| f.0.clone()).collect();
                if let Some(sg) = self.suggest(name, names.iter()) {
                    d = d.help(format!("did you mean `{}`?", sg));
                }
                return Err(d);
            }
        }
        let mut d = err(
            span,
            "E0311",
            format!("type `{}` has no field `{}`", self.zonk(bt), name),
        );
        // `xs.length`, `s.len`: a method read as a field
        let rt = self.resolve(bt);
        let names = calls::builtin_names(&rt);
        let to = if names.contains(&name) {
            Some(name)
        } else {
            match name {
                "length" | "size" | "count" if names.contains(&"len") => Some("len"),
                _ => None,
            }
        };
        if let Some(to) = to {
            d = d
                .help(format!("`{to}` is a method: call it with `.{to}()`"))
                .fix(Fix::Replace {
                    at: span,
                    from: name.to_string(),
                    to: format!("{to}()"),
                });
        }
        Err(d)
    }

    // ------------------------------------------------------------ expressions

    fn mk(&self, kind: TExprKind, ty: Ty, span: Span) -> TExpr {
        TExpr { kind, ty, span }
    }

    /// Checks an expression; a concrete value where a `dyn Trait` is expected is boxed.
    pub fn check_expr(&mut self, e: &Expr, expected: Option<&Ty>) -> Result<TExpr> {
        let te = self.check_expr_inner(e, expected)?;
        if let Some(ex) = expected {
            if let Ty::Dyn(k) = self.resolve(ex) {
                let t = self.resolve(&te.ty);
                if !matches!(t, Ty::Dyn(_) | Ty::Var(_) | Ty::Never) {
                    if !self.satisfies(&t, &k) {
                        return Err(err(
                            e.span,
                            "E0301",
                            format!(
                                "type `{}` does not implement `{}`, so it cannot be used as `dyn {}`",
                                self.zonk(&t),
                                short(&k),
                                short(&k)
                            ),
                        ));
                    }
                    return Ok(self.mk(TExprKind::ToDyn(Box::new(te)), Ty::Dyn(k), e.span));
                }
            }
        }
        Ok(te)
    }

    fn consts_has(&self, name: &str) -> bool {
        self.resolve_const(name).is_some()
    }

    /// how many type parameters the struct or enum `tq` has
    fn type_param_count(&self, tq: &str) -> usize {
        self.structs
            .get(tq)
            .map(|s| s.type_params.len())
            .or_else(|| self.enums.get(tq).map(|e| e.type_params.len()))
            .unwrap_or(0)
    }

    /// the names of the type parameters in scope
    fn cur_type_params(&self) -> Vec<String> {
        self.ctxs
            .last()
            .map(|c| c.type_params.iter().map(|(n, _)| n.clone()).collect())
            .unwrap_or_default()
    }

    fn check_expr_inner(&mut self, e: &Expr, expected: Option<&Ty>) -> Result<TExpr> {
        let span = e.span;
        let discard = std::mem::take(&mut self.discard_next);
        match &e.kind {
            ExprKind::Int(i) => {
                if let Some(t) = expected {
                    if let Ty::IntN(w) = self.resolve(t) {
                        let (lo, hi) = w.range();
                        if *i < lo || *i > hi {
                            return Err(err(
                                span,
                                "E0300",
                                format!("{} does not fit in `{}` ({}..={})", i, w.name(), lo, hi),
                            ));
                        }
                        return Ok(self.mk(TExprKind::Int(*i), Ty::IntN(w), span));
                    }
                    if self.resolve(t) == Ty::Float {
                        return Err(err(
                            span,
                            "E0300",
                            "expected a `Float`, found an integer literal",
                        )
                        .help(format!("write `{}.0`", i))
                        .fix(Fix::FloatLiteral { at: span }));
                    }
                }
                Ok(self.mk(TExprKind::Int(*i), Ty::Int, span))
            }
            ExprKind::Float(f) => Ok(self.mk(TExprKind::Float(*f), Ty::Float, span)),
            ExprKind::Bool(b) => Ok(self.mk(TExprKind::Bool(*b), Ty::Bool, span)),
            ExprKind::Unit => Ok(self.mk(TExprKind::Unit, Ty::Unit, span)),
            ExprKind::Str(parts) => {
                if parts.len() == 1 {
                    if let StrPart::Lit(s) = &parts[0] {
                        return Ok(self.mk(TExprKind::Str(s.clone()), Ty::Str, span));
                    }
                }
                let mut tps = Vec::new();
                for p in parts {
                    match p {
                        StrPart::Lit(s) => tps.push(TPart::Lit(s.clone())),
                        StrPart::Expr(e) => {
                            let te = self.check_expr(e, None)?;
                            self.require_bound(&te.ty, "Show", e.span)?;
                            tps.push(TPart::Expr(te));
                        }
                    }
                }
                Ok(self.mk(TExprKind::Interp(tps), Ty::Str, span))
            }
            ExprKind::Ident(name) => self.check_ident(name, span, expected),
            ExprKind::Call { callee, args } => self.check_call_expr(callee, args, span, expected),
            ExprKind::Method { recv, name, args } => {
                self.check_method(recv, name, args, span, expected)
            }
            ExprKind::Field { base, name } => {
                // module-qualified variant: `geo.Origin`
                if let ExprKind::Ident(alias) = &base.kind {
                    if self.lookup_var(alias).is_none() && self.m().imports.contains_key(alias) {
                        return self.check_ident(&format!("{}.{}", alias, name), span, expected);
                    }
                }
                // integer limits: `Int.MAX`, `UInt8.MIN`
                if let ExprKind::Ident(tn) = &base.kind {
                    let w = IntW::from_name(tn);
                    if (tn == "Int" || w.is_some())
                        && self.lookup_var(tn).is_none()
                        && !self.consts_has(tn)
                    {
                        let (lo, hi) = w.map(|w| w.range()).unwrap_or((i64::MIN, i64::MAX));
                        let ty = w.map(Ty::IntN).unwrap_or(Ty::Int);
                        return match name.as_str() {
                            "MIN" => Ok(self.mk(TExprKind::Int(lo), ty, span)),
                            "MAX" => Ok(self.mk(TExprKind::Int(hi), ty, span)),
                            _ => Err(err(
                                span,
                                "E0309",
                                format!("`{tn}` has no constant `{name}`"),
                            )
                            .help(format!("integer types have `{tn}.MIN` and `{tn}.MAX`"))),
                        };
                    }
                }
                // type-qualified variant: `Tree.Leaf`, `geo.Tree.Leaf`
                if let Some(path) = self.type_path(base) {
                    let full = format!("{}.{}", path, name);
                    if self.resolve_variant(&full).is_some() {
                        return self.check_ident(&full, span, expected);
                    }
                }
                let b = self.check_expr(base, None)?;
                let bt = self.resolve(&b.ty);
                let (idx, ft) = self.field_of(&bt, name, span)?;
                Ok(self.mk(TExprKind::Field(Box::new(b), idx), ft, span))
            }
            ExprKind::TupleField { base, index } => {
                let b = self.check_expr(base, None)?;
                match self.resolve(&b.ty) {
                    Ty::Tuple(ts) if *index < ts.len() => {
                        let t = ts[*index].clone();
                        Ok(self.mk(TExprKind::TupleField(Box::new(b), *index), t, span))
                    }
                    t => Err(err(
                        span,
                        "E0311",
                        format!("no field `{}` on `{}`", index, self.zonk(&t)),
                    )),
                }
            }
            ExprKind::Index { base, index } => {
                // `empty_iter[Int]()`: type arguments written at a call
                if let (ExprKind::Ident(f), ExprKind::Ident(t)) = (&base.kind, &index.kind)
                    && self.lookup_var(f).is_none()
                    && self.lookup_var(t).is_none()
                    && t.starts_with(|c: char| c.is_ascii_uppercase())
                    && let Some(fq) = self.resolve_fn(f)
                {
                    let sig = &self.sigs[&fq];
                    let ret = if sig.type_params.len() == 1 {
                        let sub: HashMap<String, Ty> =
                            [(sig.type_params[0].0.clone(), Ty::Param(t.clone()))].into();
                        short(&sig.ret.subst(&sub).to_string()).to_string()
                    } else {
                        "...".to_string()
                    };
                    return Err(err(
                        index.span,
                        "E0309",
                        format!("`{f}` is a function: its type arguments are not written at the call"),
                    )
                    .help(format!(
                        "they are inferred from the arguments and from where the result goes: write `{f}(...)` and annotate the binding, e.g. `let x: {ret} = {f}(...)`"
                    )));
                }
                let b = self.check_expr(base, None)?;
                self.indexable(&b.ty, span, false)?;
                let i = self.check_expr(index, Some(&Ty::Int))?;
                self.expect_ty(&Ty::Int, &i.ty, index.span, "index")?;
                match self.resolve(&b.ty) {
                    Ty::Array(el) => {
                        Ok(self.mk(TExprKind::Index(Box::new(b), Box::new(i)), *el, span))
                    }
                    Ty::Str => Err(err(span, "E0312", "strings cannot be indexed directly")
                        .help("use `s.byte_at(i)`, `s.slice(a, b)` or `s.chars()`")),
                    t => Err(err(
                        span,
                        "E0312",
                        format!("cannot index into `{}`", self.zonk(&t)),
                    )),
                }
            }
            ExprKind::Binary(op, l, r) => self.check_binary(*op, l, r, span, expected),
            ExprKind::Unary(op, x) => {
                let te = self.check_expr(x, expected)?;
                let t = self.resolve(&te.ty);
                match op {
                    UnOp::Neg
                        if matches!(t, Ty::Int | Ty::Float)
                            || matches!(t, Ty::IntN(w) if w.signed()) =>
                    {
                        Ok(self.mk(TExprKind::Unary(*op, Box::new(te)), t, span))
                    }
                    UnOp::Not if t == Ty::Bool => {
                        Ok(self.mk(TExprKind::Unary(*op, Box::new(te)), t, span))
                    }
                    _ if matches!(t, Ty::Var(_)) => Err(unknown_operand(span)),
                    _ => Err(err(
                        span,
                        "E0314",
                        format!("operator cannot be applied to `{}`", self.zonk(&t)),
                    )),
                }
            }
            ExprKind::If { cond, then, else_ } => {
                let c = self.check_expr(cond, Some(&Ty::Bool))?;
                self.expect_ty(&Ty::Bool, &c.ty, cond.span, "`if` condition")?;
                match else_ {
                    None => {
                        let t = self.check_discarded_block(then)?;
                        Ok(self.mk(TExprKind::If(Box::new(c), t, None), Ty::Unit, span))
                    }
                    Some(el) if discard => {
                        // a statement: each branch's value is dropped, as after `if` without `else`
                        let t = self.check_discarded_block(then)?;
                        let eb = match &el.kind {
                            ExprKind::Block(b) => self.check_discarded_block(b)?,
                            _ => {
                                self.discard_next = true;
                                let ee = self.check_expr(el, None)?;
                                self.not_ignored(&ee)?;
                                TBlock {
                                    stmts: vec![],
                                    ty: ee.ty.clone(),
                                    tail: Some(Box::new(ee)),
                                }
                            }
                        };
                        let ty = if t.ty == Ty::Never && eb.ty == Ty::Never {
                            Ty::Never
                        } else {
                            Ty::Unit
                        };
                        Ok(self.mk(TExprKind::If(Box::new(c), t, Some(eb)), ty, span))
                    }
                    Some(el) => {
                        let t = self.check_block(then, expected)?;
                        let exp2 = if t.ty != Ty::Never {
                            Some(t.ty.clone())
                        } else {
                            expected.cloned()
                        };
                        let eb = match &el.kind {
                            ExprKind::Block(b) => self.check_block(b, exp2.as_ref())?,
                            _ => {
                                let ee = self.check_expr(el, exp2.as_ref())?;
                                TBlock {
                                    stmts: vec![],
                                    ty: ee.ty.clone(),
                                    tail: Some(Box::new(ee)),
                                }
                            }
                        };
                        let ty = self.join(&t.ty, &eb.ty, el.span, "`if` branches")?;
                        Ok(self.mk(TExprKind::If(Box::new(c), t, Some(eb)), ty, span))
                    }
                }
            }
            ExprKind::Match {
                scrut,
                arms,
                if_let,
            } => self.check_match(scrut, arms, span, expected, discard, *if_let),
            ExprKind::TypeApp { name, args } => {
                // not before a static call: an index into a value with a capitalized name
                if let [TypeExpr::Name(i, a, isp)] = args.as_slice() {
                    if a.is_empty() && (self.lookup_var(name).is_some() || self.consts_has(name)) {
                        let ix = Expr {
                            span,
                            kind: ExprKind::Index {
                                base: Box::new(Expr {
                                    span,
                                    kind: ExprKind::Ident(name.clone()),
                                }),
                                index: Box::new(Expr {
                                    span: *isp,
                                    kind: ExprKind::Ident(i.clone()),
                                }),
                            },
                        };
                        self.discard_next = discard;
                        return self.check_expr_inner(&ix, expected);
                    }
                }
                Err(err(
                    span,
                    "E0100",
                    format!(
                        "type arguments `{}[...]` can only come before a static function call",
                        name
                    ),
                )
                .help(format!(
                    "for example `{}[...].new()`; or annotate the variable's type",
                    name
                )))
            }
            ExprKind::Block(b) => {
                self.block_discards = discard;
                let tb = self.check_block(b, expected)?;
                let t = tb.ty.clone();
                Ok(self.mk(TExprKind::Block(tb), t, span))
            }
            ExprKind::Array(elems) => {
                let el_ty = match expected.map(|t| self.resolve(t)) {
                    Some(Ty::Array(t)) => *t,
                    _ => self.fresh(),
                };
                let mut out = Vec::new();
                for x in elems {
                    let te = self.check_expr(x, Some(&el_ty))?;
                    self.expect_ty(&el_ty, &te.ty, x.span, "array element")?;
                    out.push(te);
                }
                Ok(self.mk(TExprKind::Array(out), Ty::Array(Box::new(el_ty)), span))
            }
            ExprKind::Tuple(elems) => {
                let exp: Option<Vec<Ty>> = match expected.map(|t| self.resolve(t)) {
                    Some(Ty::Tuple(ts)) if ts.len() == elems.len() => Some(ts),
                    _ => None,
                };
                let mut out = Vec::new();
                let mut tys = Vec::new();
                for (i, x) in elems.iter().enumerate() {
                    let te = self.check_expr(x, exp.as_ref().map(|v| &v[i]))?;
                    tys.push(te.ty.clone());
                    out.push(te);
                }
                Ok(self.mk(TExprKind::Tuple(out), Ty::Tuple(tys), span))
            }
            ExprKind::StructLit { name, fields, base } => {
                self.check_struct_lit(name, fields, base.as_deref(), span, expected)
            }
            ExprKind::Lambda { params, ret, body } => {
                self.check_lambda(params, ret, body, span, expected)
            }
            ExprKind::Try(inner) => {
                let te = self.check_expr(inner, None)?;
                let t = self.resolve(&te.ty);
                let r0 = self.ctx().ret.clone();
                let ret = self.resolve(&r0);
                match (&t, &ret) {
                    (Ty::Adt(n, a), Ty::Adt(m, b)) if n == "std.Option" && m == "std.Option" => {
                        let _ = b;
                        let out = a[0].clone();
                        Ok(self.mk(TExprKind::Try(Box::new(te), None), out, span))
                    }
                    (Ty::Adt(n, a), Ty::Adt(m, b)) if n == "std.Result" && m == "std.Result" => {
                        let (ea, eb) = (a[1].clone(), b[1].clone());
                        let conv = self.err_conv(&ea, &eb);
                        if conv.is_none() && !self.unify(&ea, &eb) {
                            return Err(err(
                                span,
                                "E0315",
                                format!(
                                    "`?` cannot convert error type `{}` into `{}`",
                                    self.zonk(&ea),
                                    self.zonk(&eb)
                                ),
                            )
                            .help("convert explicitly with `.map_err(...)` before `?`, or give the function's error enum a variant that holds this error"));
                        }
                        let out = a[0].clone();
                        Ok(self.mk(TExprKind::Try(Box::new(te), conv), out, span))
                    }
                    (Ty::Adt(n, _), _) if n == "std.Option" || n == "std.Result" => Err(err(
                        span,
                        "E0315",
                        format!("`?` needs the enclosing function to return `{}`", short(n)),
                    )
                    .help("handle the case with `match`, or change the return type")),
                    _ => Err(err(
                        span,
                        "E0315",
                        format!("`?` applies to Option or Result, not `{}`", self.zonk(&t)),
                    )),
                }
            }
            ExprKind::Quant {
                all,
                var,
                lo,
                hi,
                inclusive,
                body,
            } => {
                let l = self.check_expr(lo, Some(&Ty::Int))?;
                self.expect_ty(&Ty::Int, &l.ty, lo.span, "quantifier range start")?;
                let h = self.check_expr(hi, Some(&Ty::Int))?;
                self.expect_ty(&Ty::Int, &h.ty, hi.span, "quantifier range end")?;
                self.push_scope();
                self.decl_span = span;
                let v = self.new_local(var, Ty::Int, false);
                // the body is not inside the enclosing loops: no `break` / `continue` out of it
                let loops = std::mem::take(&mut self.ctx().loops);
                let b = self.check_expr(body, Some(&Ty::Bool));
                self.ctx().loops = loops;
                self.pop_scope();
                let b = b?;
                self.expect_ty(&Ty::Bool, &b.ty, body.span, "quantifier body")?;
                Ok(self.mk(
                    TExprKind::Quant {
                        all: *all,
                        var: v,
                        lo: Box::new(l),
                        hi: Box::new(h),
                        inclusive: *inclusive,
                        body: Box::new(b),
                    },
                    Ty::Bool,
                    span,
                ))
            }
            ExprKind::Range { .. } => {
                Err(err(span, "E0316", "ranges are only allowed in `for` loops")
                    .help("use `range(a, b)` to build an array"))
            }
        }
    }

    /// Type-check `invariant` clauses into asserts whose text starts with `invariant `.
    fn check_invariants(&mut self, invs: &[Expr]) -> Result<Vec<TExpr>> {
        let mut out = Vec::new();
        for i in invs {
            let e = self.check_expr(i, Some(&Ty::Bool))?;
            self.expect_ty(&Ty::Bool, &e.ty, i.span, "loop invariant")?;
            let text = format!("invariant {}", calls::expr_text(i));
            out.push(self.mk(TExprKind::Assert(Box::new(e), text), Ty::Unit, i.span));
        }
        Ok(out)
    }

    fn join(&mut self, a: &Ty, b: &Ty, span: Span, what: &str) -> Result<Ty> {
        let ra = self.resolve(a);
        let rb = self.resolve(b);
        if ra == Ty::Never {
            return Ok(rb);
        }
        if rb == Ty::Never {
            return Ok(ra);
        }
        self.expect_ty(&ra, &rb, span, what)?;
        Ok(ra)
    }

    fn check_ident(&mut self, name: &str, span: Span, expected: Option<&Ty>) -> Result<TExpr> {
        if !name.contains('.') {
            if let Some(id) = self.lookup_var(name) {
                let l = self.ctx().locals[id].clone();
                if l.is_capture && mentions_cap(&self.resolve(&l.ty)) {
                    return Err(err(span, "E0351", format!("a closure cannot capture the capability `{}`", name))
                        .help("pass it to the closure as a parameter instead (e.g. `par_map_io`), so its type shows the authority"));
                }
                return Ok(self.mk(TExprKind::Local(id), l.ty, span));
            }
        }
        if let Some(q) = self.resolve_const(name) {
            return self.check_const_use(&q, name, span);
        }
        if let Some(vq) = self.resolve_variant(name) {
            let (eq, idx) = self.variants[&vq].clone();
            let info = self.enums[&eq].clone();
            if !info.variants[idx].1.is_empty() {
                // a constructor used as a function value: `xs.map(Some)`
                let n = info.variants[idx].1.len();
                return self.eta_expand(name, n, span, expected);
            }
            let targs: Vec<Ty> = info.type_params.iter().map(|_| self.fresh()).collect();
            let ty = Ty::Adt(eq, targs);
            if let Some(ex) = expected {
                let _ = self.unify(ex, &ty);
            }
            return Ok(self.mk(
                TExprKind::Variant {
                    index: idx,
                    args: vec![],
                },
                ty,
                span,
            ));
        }
        if let Some(fq) = self.resolve_fn(name) {
            let sig = self.sigs[&fq].clone();
            if !self.visible(&fq, sig.public, &sig.module) {
                return Err(err(
                    span,
                    "E0201",
                    format!("function `{}` is private to its module", name),
                ));
            }
            if sig.params.iter().any(|p| p.2) {
                return Err(err(
                    span,
                    "E0318",
                    "functions with `inout` parameters cannot be used as values",
                ));
            }
            if let SigKind::Extern(_) = sig.kind {
                // a C function has no PG closure of its own: wrap it, `fn(a) { f(a) }`
                return self.eta_expand(name, sig.params.len(), span, expected);
            }
            let sub: HashMap<String, Ty> = sig
                .type_params
                .iter()
                .map(|(n, _)| (n.clone(), self.fresh()))
                .collect();
            let targs: Vec<Ty> = sig
                .type_params
                .iter()
                .map(|(n, _)| sub[n].clone())
                .collect();
            for (n, bs) in &sig.type_params {
                for b in bs {
                    self.require_bound(&sub[n].clone(), b, span)?;
                }
            }
            let ty = Ty::Fn(
                sig.params.iter().map(|p| p.1.subst(&sub)).collect(),
                Box::new(sig.ret.subst(&sub)),
            );
            if let Some(ex) = expected {
                let _ = self.unify(ex, &ty);
            }
            return Ok(self.mk(TExprKind::FnRef { func: fq, targs }, ty, span));
        }
        let mut d = err(span, "E0309", format!("unknown name `{}`", name));
        let mut cands: Vec<String> = self
            .ctxs
            .last()
            .map(|c| c.scopes.iter().flat_map(|s| s.keys().cloned()).collect())
            .unwrap_or_default();
        cands.extend(
            self.sigs
                .keys()
                .filter(|k| k.matches('.').count() == 1)
                .cloned(),
        );
        if let Some((h, to)) = foreign_name(name) {
            // `null`, `Math.max`, `True`: a name of another language, before any look-alike
            d = d.help(h);
            if let Some(to) = to {
                d = d.fix(Fix::Replace {
                    at: span,
                    from: name.to_string(),
                    to: to.to_string(),
                });
            }
        } else if let Some(t) = type_alias(name).filter(|_| name.starts_with(char::is_uppercase)) {
            // `Vec.new()`, `String.from(...)`: a type of another language
            d = d.help(match name {
                "Vec" | "List" | "Array" | "ArrayList" => {
                    "PG writes an array type `[T]`; an empty array is `[]`".to_string()
                }
                "String" => "PG calls this type `Str`; a string is a literal `\"...\"`".to_string(),
                _ => t.to_string(),
            });
        } else if let Some(s) = self.suggest(name, cands.iter()) {
            d = d.help(format!("did you mean `{}`?", s));
        } else if name == "print" || name == "println" {
            d = d
                .help("printing needs the Io capability: take `io: Io` and call `io.println(...)`");
        }
        Err(d)
    }

    fn check_binary(
        &mut self,
        op: BinOp,
        l: &Expr,
        r: &Expr,
        span: Span,
        expected: Option<&Ty>,
    ) -> Result<TExpr> {
        // the expected type flows into arithmetic operands, so literals take a fixed width
        let arith = !matches!(
            op,
            BinOp::And
                | BinOp::Or
                | BinOp::Eq
                | BinOp::Ne
                | BinOp::Lt
                | BinOp::Le
                | BinOp::Gt
                | BinOp::Ge
        );
        let lexp = if arith {
            expected
                .filter(|t| matches!(self.resolve(t), Ty::IntN(_)))
                .cloned()
        } else {
            None
        };
        // `1 + x` with `x: UInt8`: type the literal after the other operand
        let (lt, rt) = if lexp.is_none()
            && matches!(l.kind, ExprKind::Int(_))
            && !matches!(r.kind, ExprKind::Int(_))
        {
            let rt = self.check_expr(r, None)?;
            let lt = self.check_expr(l, Some(&rt.ty.clone()))?;
            (lt, rt)
        } else {
            let lt = self.check_expr(l, lexp.as_ref())?;
            let rt = self.check_expr(r, Some(&lt.ty.clone()))?;
            (lt, rt)
        };
        let a = self.resolve(&lt.ty);
        match op {
            BinOp::And | BinOp::Or => {
                self.expect_ty(&Ty::Bool, &lt.ty, l.span, "logical operand")?;
                self.expect_ty(&Ty::Bool, &rt.ty, r.span, "logical operand")?;
                Ok(self.mk(
                    TExprKind::Binary(op, Box::new(lt), Box::new(rt)),
                    Ty::Bool,
                    span,
                ))
            }
            BinOp::Eq | BinOp::Ne => {
                self.expect_ty(&lt.ty.clone(), &rt.ty, r.span, "comparison")?;
                self.require_bound(&lt.ty.clone(), "Eq", span)?;
                Ok(self.mk(
                    TExprKind::Binary(op, Box::new(lt), Box::new(rt)),
                    Ty::Bool,
                    span,
                ))
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                self.expect_ty(&lt.ty.clone(), &rt.ty, r.span, "comparison")?;
                self.require_bound(&lt.ty.clone(), "Ord", span)?;
                Ok(self.mk(
                    TExprKind::Binary(op, Box::new(lt), Box::new(rt)),
                    Ty::Bool,
                    span,
                ))
            }
            _ => {
                self.expect_ty(
                    &lt.ty.clone(),
                    &rt.ty,
                    r.span,
                    &format!("operand of `{}`", op.symbol()),
                )?;
                let a = if let Ty::Var(_) = a {
                    self.resolve(&rt.ty)
                } else {
                    a
                };
                let bits = matches!(
                    op,
                    BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr
                );
                let ok = match a {
                    Ty::Int | Ty::IntN(_) => true,
                    Ty::Float => !bits,
                    Ty::Str => op == BinOp::Add,
                    Ty::Array(_) => op == BinOp::Add,
                    _ => false,
                };
                if !ok && matches!(a, Ty::Var(_)) {
                    return Err(unknown_operand(span));
                }
                if !ok {
                    return Err(err(
                        span,
                        "E0314",
                        format!(
                            "operator `{}` cannot be applied to `{}`",
                            op.symbol(),
                            self.zonk(&a)
                        ),
                    ));
                }
                if a == Ty::Float && op == BinOp::Rem {
                    return Err(err(span, "E0314", "`%` is only defined for Int"));
                }
                Ok(self.mk(TExprKind::Binary(op, Box::new(lt), Box::new(rt)), a, span))
            }
        }
    }

    fn check_struct_lit(
        &mut self,
        name: &str,
        fields: &[(String, Expr, Span)],
        base: Option<&Expr>,
        span: Span,
        expected: Option<&Ty>,
    ) -> Result<TExpr> {
        // `Q { ... }` through `type Q = P` (or `P[Int]`) builds a `P`
        let alias = self
            .resolve_name(name, &|q| self.aliases.contains_key(q))
            .and_then(|aq| {
                let a = &self.aliases[&aq];
                match (&a.ty, &a.pred) {
                    (Some(t @ Ty::Adt(sq, _)), None)
                        if self.structs.contains_key(sq)
                            && self.visible(&aq, a.public, &a.prefix) =>
                    {
                        Some((sq.clone(), t.clone()))
                    }
                    _ => None,
                }
            });
        let q = match &alias {
            Some((sq, _)) => sq.clone(),
            None => self.resolve_type_name(name, span)?,
        };
        if (CAP_TYPES.contains(&q.as_str()) || RESOURCE_TYPES.contains(&q.as_str()))
            && self.m().prefix != "std"
        {
            return Err(err(
                span,
                "E0602",
                format!("`{}` cannot be created directly", name),
            )
            .help(
                "capabilities come from `Io` (`io.fs()`, `io.net()`, ...); connections from `Net`, files from `Fs` (`open`, `create`, ...)",
            ));
        }
        let s = self
            .structs
            .get(&q)
            .cloned()
            .ok_or_else(|| err(span, "E0319", format!("`{}` is not a struct", name)))?;
        let targs: Vec<Ty> = s.type_params.iter().map(|_| self.fresh()).collect();
        let ty = Ty::Adt(q.clone(), targs.clone());
        if let Some((_, at)) = &alias {
            let _ = self.unify(at, &ty);
        }
        if let Some(ex) = expected {
            let _ = self.unify(ex, &ty);
        }
        let sub: HashMap<String, Ty> = s.type_params.iter().cloned().zip(targs).collect();
        let mut vals: Vec<Option<TExpr>> = vec![None; s.fields.len()];
        // struct update: the base is evaluated first, into a hidden local
        let mut base_let = None;
        if let Some(b) = base {
            let tb = self.check_expr(b, Some(&ty))?;
            self.expect_ty(&ty, &tb.ty, b.span, "struct update base")?;
            self.decl_span = b.span;
            let id = self.new_local("$base", ty.clone(), false);
            base_let = Some((id, tb));
        }
        // field positions in the order written
        let mut order = Vec::new();
        for (fname, fe, fspan) in fields {
            let i = s
                .fields
                .iter()
                .position(|(n, _)| n == fname)
                .ok_or_else(|| {
                    err(
                        *fspan,
                        "E0311",
                        format!("struct `{}` has no field `{}`", name, fname),
                    )
                })?;
            self.field_uses.push((*fspan, q.clone(), i));
            if vals[i].is_some() {
                return Err(err(
                    *fspan,
                    "E0204",
                    format!("field `{}` given twice", fname),
                ));
            }
            let ft = s.fields[i].1.subst(&sub);
            let te = self.check_expr(fe, Some(&ft))?;
            self.expect_ty(&ft, &te.ty, fe.span, &format!("field `{}`", fname))?;
            let te = match self.field_refine.get(&(q.clone(), fname.clone())).cloned() {
                Some(rs) => {
                    let subject = format!("field `{}`", fname);
                    self.refine_value(&rs, te, ft, fe.span, &subject)?
                }
                None => te,
            };
            vals[i] = Some(te);
            order.push(i);
        }
        // fields are evaluated in the order written: when that is not the declaration
        // order, values that may have effects go to hidden locals first, in that order
        let mut field_lets = Vec::new();
        if order.windows(2).any(|w| w[0] > w[1]) {
            for &i in &order {
                let v = vals[i].take().unwrap();
                if matches!(
                    v.kind,
                    TExprKind::Int(_)
                        | TExprKind::Float(_)
                        | TExprKind::Bool(_)
                        | TExprKind::Str(_)
                        | TExprKind::Unit
                        | TExprKind::Local(_)
                        | TExprKind::FnRef { .. }
                ) {
                    vals[i] = Some(v);
                    continue;
                }
                self.decl_span = v.span;
                let id = self.new_local(&format!("$field{}", i), v.ty.clone(), false);
                vals[i] = Some(self.mk(TExprKind::Local(id), v.ty.clone(), v.span));
                field_lets.push(TStmt::Let(id, v));
            }
        }
        let missing: Vec<&str> = s
            .fields
            .iter()
            .zip(vals.iter())
            .filter(|(_, v)| v.is_none())
            .map(|((n, _), _)| n.as_str())
            .collect();
        if let Some((id, tb)) = base_let {
            for (i, v) in vals.iter_mut().enumerate() {
                if v.is_none() {
                    let ft = s.fields[i].1.subst(&sub);
                    let bl = self.mk(TExprKind::Local(id), ty.clone(), span);
                    *v = Some(self.mk(TExprKind::Field(Box::new(bl), i), ft, span));
                }
            }
            let lit = self.mk(
                TExprKind::StructLit(vals.into_iter().map(|v| v.unwrap()).collect()),
                ty.clone(),
                span,
            );
            let mut stmts = vec![TStmt::Let(id, tb)];
            stmts.extend(field_lets);
            let block = TBlock {
                stmts,
                tail: Some(Box::new(lit)),
                ty: ty.clone(),
            };
            return Ok(self.mk(TExprKind::Block(block), ty, span));
        }
        if !missing.is_empty() {
            return Err(err(span, "E0320", format!("missing field(s) in `{}`: {}", name, missing.join(", ")))
                .help("PG has no default values; every field must be given; `..base` copies the rest from another value"));
        }
        let lit = self.mk(
            TExprKind::StructLit(vals.into_iter().map(|v| v.unwrap()).collect()),
            ty.clone(),
            span,
        );
        if field_lets.is_empty() {
            return Ok(lit);
        }
        let block = TBlock {
            stmts: field_lets,
            tail: Some(Box::new(lit)),
            ty: ty.clone(),
        };
        Ok(self.mk(TExprKind::Block(block), ty, span))
    }

    /// `name` as a function value of `n` parameters: `fn($a0, ..) { name($a0, ..) }`
    fn eta_expand(
        &mut self,
        name: &str,
        n: usize,
        span: Span,
        expected: Option<&Ty>,
    ) -> Result<TExpr> {
        let params: Vec<Param> = (0..n)
            .map(|i| Param {
                name: format!("$a{}", i),
                ty: None,
                inout: false,
                span,
            })
            .collect();
        let args: Vec<Arg> = (0..n)
            .map(|i| Arg {
                expr: Expr {
                    span,
                    kind: ExprKind::Ident(format!("$a{}", i)),
                },
                inout: false,
            })
            .collect();
        let body = Block {
            stmts: vec![Stmt::Expr(Expr {
                span,
                kind: ExprKind::Call {
                    callee: Box::new(Expr {
                        span,
                        kind: ExprKind::Ident(name.to_string()),
                    }),
                    args,
                },
            })],
            span,
        };
        self.check_lambda(&params, &None, &body, span, expected)
    }

    fn check_lambda(
        &mut self,
        params: &[Param],
        ret: &Option<TypeExpr>,
        body: &Block,
        span: Span,
        expected: Option<&Ty>,
    ) -> Result<TExpr> {
        let exp_fn = match expected.map(|t| self.resolve(t)) {
            Some(Ty::Fn(ps, r)) if ps.len() == params.len() => Some((ps, *r)),
            _ => None,
        };
        let tpn = self.tparam_names();
        let mut ptys = Vec::new();
        for (i, p) in params.iter().enumerate() {
            if p.inout {
                return Err(err(
                    p.span,
                    "E0321",
                    "closures cannot take `inout` parameters",
                ));
            }
            let t = match &p.ty {
                Some(t) => self.resolve_ty(t, &tpn)?,
                None => match &exp_fn {
                    Some((ps, _)) => ps[i].clone(),
                    None => self.fresh(),
                },
            };
            ptys.push(t);
        }
        let ret_ty = match ret {
            Some(t) => self.resolve_ty(t, &tpn)?,
            None => match &exp_fn {
                Some((_, r)) => r.clone(),
                None => self.fresh(),
            },
        };
        let outer = self.ctxs.last().unwrap();
        let lname = format!("{}.lambda{}", outer.name, outer.lambda_count);
        let tparams = outer.type_params.clone();
        self.ctx().lambda_count += 1;
        self.ctxs.push(FnCtx {
            locals: vec![],
            scopes: vec![HashMap::new(), HashMap::new()],
            type_params: tparams.clone(),
            ret: ret_ty.clone(),
            loops: vec![],
            capture_map: vec![],
            is_lambda: true,
            name: lname.clone(),
            lambda_count: 0,
            decreases: vec![],
        });
        let r = (|| -> Result<(Vec<LocalId>, TBlock)> {
            let mut pids = Vec::new();
            for (p, t) in params.iter().zip(ptys.iter()) {
                self.decl_span = p.span;
                let id = self.new_local(&p.name, t.clone(), false);
                self.ctx().locals[id].is_param = true;
                pids.push(id);
            }
            let b = self.check_block(body, Some(&ret_ty))?;
            let mut rr = self.resolve(&ret_ty);
            // a body that ends in a statement returns `()` when nothing asks for more
            if matches!(rr, Ty::Var(_)) && b.tail.is_none() && b.ty != Ty::Never {
                self.unify(&ret_ty, &Ty::Unit);
                rr = self.resolve(&ret_ty);
            }
            if rr != Ty::Unit {
                if b.tail.is_none() && b.ty != Ty::Never {
                    return Err(err(
                        body.span,
                        "E0302",
                        "closure body must end with a value",
                    ));
                }
                self.expect_ty(&ret_ty, &b.ty, body.span, "closure result")?;
            }
            Ok((pids, b))
        })();
        let ctx = self.ctxs.pop().unwrap();
        let (pids, b) = r?;
        let captures_outer: Vec<LocalId> = ctx.capture_map.iter().map(|(o, _)| *o).collect();
        let captures_inner: Vec<LocalId> = ctx.capture_map.iter().map(|(_, i)| *i).collect();
        for &o in &captures_outer {
            if self.ctx().locals[o].inout {
                return Err(err(
                    span,
                    "E0322",
                    format!(
                        "closures cannot capture the `inout` parameter `{}`",
                        self.ctx().locals[o].name
                    ),
                )
                .help("copy it into a local first: `let v = param`"));
            }
        }
        let tf = TFn {
            name: lname.clone(),
            type_params: tparams.iter().map(|t| t.0.clone()).collect(),
            params: pids,
            ret: ret_ty.clone(),
            locals: ctx.locals,
            body: b,
            requires: vec![],
            ensures: vec![],
            result_local: None,
            captures: captures_inner,
            is_lambda: true,
            test_name: None,
            span,
        };
        // zonk later: lambda types may still be refined by the enclosing function
        self.pending_lambdas_push(tf);
        let ty = Ty::Fn(ptys, Box::new(ret_ty));
        let targs = tparams.iter().map(|t| Ty::Param(t.0.clone())).collect();
        Ok(self.mk(
            TExprKind::Lambda {
                func: lname,
                targs,
                captures: captures_outer,
            },
            ty,
            span,
        ))
    }

    fn pending_lambdas_push(&mut self, tf: TFn) {
        // Lambdas are finalised (zonked) together with the enclosing function.
        // We push them now; check_fn_inner zonks all functions produced for this ctx.
        self.lambda_buf.push(tf);
    }
}

/// `text` in backticks, unless it already quotes code itself (refinement checks read
/// "`cap` must be Capacity (...)").
fn quote_code(text: &str) -> String {
    if text.contains('`') {
        text.to_string()
    } else {
        format!("`{}`", text)
    }
}

fn short(q: &str) -> &str {
    let mut parts = q.splitn(2, '.');
    let first = parts.next().unwrap_or(q);
    parts.next().unwrap_or(first)
}

/// Names of the built-in methods of a type (for editor completion).
pub fn method_names(t: &Ty) -> &'static [&'static str] {
    calls::builtin_names(t)
}

pub fn expr_source(e: &Expr) -> String {
    calls::expr_text(e)
}

pub fn short_name(q: &str) -> String {
    short(q).to_string()
}

fn contains_var(t: &Ty) -> bool {
    match t {
        Ty::Var(_) => true,
        Ty::Array(e) => contains_var(e),
        Ty::Tuple(ts) => ts.iter().any(contains_var),
        Ty::Adt(_, a) => a.iter().any(contains_var),
        Ty::Fn(p, r) => p.iter().any(contains_var) || contains_var(r),
        _ => false,
    }
}

fn stmt_span(s: &Stmt) -> Span {
    match s {
        Stmt::Let { span, .. }
        | Stmt::Assign { span, .. }
        | Stmt::While { span, .. }
        | Stmt::For { span, .. }
        | Stmt::Return(_, span)
        | Stmt::Break(span)
        | Stmt::Continue(span) => *span,
        Stmt::Expr(e) => e.span,
    }
}

fn stmt_diverges(s: &TStmt) -> bool {
    match s {
        TStmt::Return(..) | TStmt::Break | TStmt::Continue => true,
        TStmt::Expr(e) | TStmt::Let(_, e) => e.ty == Ty::Never,
        TStmt::Assign(_, e) => e.ty == Ty::Never,
        _ => false,
    }
}

/// Edit distance where swapping two adjacent characters is one edit (`lenght` is one
/// edit from `length`).
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let c = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            d[i][j] = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + c);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                d[i][j] = d[i][j].min(d[i - 2][j - 2] + 1);
            }
        }
    }
    d[a.len()][b.len()]
}

/// What PG writes for a name of another language, and the replacement when it is a plain
/// rename.
fn foreign_name(name: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match name {
        "null" | "nil" | "NULL" | "undefined" | "nullptr" | "Nothing" => (
            "PG has no null: a missing value is `None`, and a value that may be missing has type `Option[T]` (`Some(x)` or `None`)",
            Some("None"),
        ),
        "True" | "TRUE" => ("PG writes booleans in lower case", Some("true")),
        "False" | "FALSE" => ("PG writes booleans in lower case", Some("false")),
        "Math" | "math" => (
            "PG has no `Math` object: `max(a, b)` and `min(a, b)` are prelude functions, the rest are methods (`x.abs()`, `x.sqrt()`, `x.pow(2.0)`, `y.atan2(x)`), and constants such as `math.PI` need `import std.math`",
            None,
        ),
        "this" => ("PG names the receiver `self`", Some("self")),
        _ => return None,
    })
}

/// Whether a type expression mentions `Self` (trait object safety).
fn mentions_self(t: &TypeExpr) -> bool {
    match t {
        TypeExpr::Name(n, args, _) => n == "Self" || args.iter().any(mentions_self),
        TypeExpr::Array(e, _) => mentions_self(e),
        TypeExpr::Tuple(ts, _) => ts.iter().any(mentions_self),
        TypeExpr::Fn(ps, r, _) => ps.iter().any(mentions_self) || mentions_self(r),
        TypeExpr::Dyn(..) => false,
    }
}

/// Capability types: authority that may only be passed as parameters.
pub const CAP_TYPES: [&str; 7] = [
    "std.Fs",
    "std.Proc",
    "std.Net",
    "std.Clock",
    "std.Rand",
    "std.Env",
    "std.Console",
];
/// Unforgeable resources: only the standard library can create them or see inside.
pub const RESOURCE_TYPES: [&str; 4] = ["std.TcpConn", "std.TcpListener", "std.File", "std.Child"];

pub fn is_cap(t: &Ty) -> bool {
    match t {
        Ty::Io => true,
        Ty::Adt(n, _) => CAP_TYPES.contains(&n.as_str()),
        _ => false,
    }
}

/// Whether a capability appears anywhere inside a type.
fn mentions_cap(t: &Ty) -> bool {
    match t {
        Ty::Array(e) => mentions_cap(e),
        Ty::Tuple(ts) => ts.iter().any(mentions_cap),
        Ty::Adt(_, a) => is_cap(t) || a.iter().any(mentions_cap),
        // a function value holds no authority: closures cannot capture capabilities, so a
        // `fn(Io) -> T` needs one from its caller
        Ty::Fn(..) => false,
        _ => is_cap(t),
    }
}

/// Every type name mentioned in a type expression.
fn type_names(te: &TypeExpr, out: &mut Vec<String>) {
    match te {
        TypeExpr::Name(n, args, _) => {
            out.push(n.clone());
            for a in args {
                type_names(a, out);
            }
        }
        TypeExpr::Array(e, _) => type_names(e, out),
        TypeExpr::Fn(ps, r, _) => {
            for p in ps {
                type_names(p, out);
            }
            type_names(r, out);
        }
        TypeExpr::Tuple(es, _) => {
            for e in es {
                type_names(e, out);
            }
        }
        TypeExpr::Dyn(..) => {}
    }
}

/// An arithmetic operand whose type is not known yet: in practice a lambda parameter
/// without an annotation, used where nothing else fixes its type.
fn unknown_operand(span: Span) -> Diag {
    err(
        span,
        "E0314",
        "the type of this operand is not known here",
    )
    .help("annotate the lambda's parameter (`fn(x: Int) { ... }`): its type comes from where the lambda is passed, not from later calls")
}

/// The PG type to write for `name` when it is a plain rename (no type arguments change).
fn type_rename(name: &str) -> Option<&'static str> {
    Some(match name {
        "String" | "string" | "str" | "char" | "Char" => "Str",
        "int" | "i64" | "isize" | "long" | "Integer" | "integer" => "Int",
        "i32" => "Int32",
        "float" | "f64" | "double" | "Double" | "number" => "Float",
        "bool" | "boolean" | "Boolean" => "Bool",
        "Dict" | "dict" | "HashTable" | "Dictionary" => "HashMap",
        "HashSet" | "set" | "BTreeSet" => "Set",
        "BTreeMap" | "TreeMap" | "SortedMap" => "Map",
        _ => return None,
    })
}

/// What PG calls a type that other languages call `name`.
fn type_alias(name: &str) -> Option<&'static str> {
    Some(match name {
        "String" | "string" | "str" | "char" | "Char" => "PG calls this type `Str`",
        "int" | "i64" | "i32" | "isize" | "usize" | "u64" | "long" | "Integer" | "integer" => {
            "PG calls this type `Int` (fixed widths: `Int32`, `UInt8`, ...)"
        }
        "float" | "f64" | "f32" | "double" | "Double" | "number" => "PG calls this type `Float`",
        "bool" | "boolean" | "Boolean" => "PG calls this type `Bool`",
        "Vec" | "List" | "list" | "Array" | "ArrayList" | "slice" => {
            "PG writes an array type `[T]`, e.g. `[Int]`"
        }
        "Dict" | "dict" | "HashTable" | "Dictionary" => "PG calls this type `HashMap`",
        "HashSet" | "set" | "BTreeSet" => "PG calls this type `Set`",
        "BTreeMap" | "TreeMap" | "SortedMap" => "PG calls this type `Map` (ordered by key)",
        "void" | "unit" => "PG writes the unit type `()`",
        _ => return None,
    })
}

/// The name of a function or method that only returns a changed copy of its input (so a
/// call whose result is dropped does nothing).
fn copy_making(k: &TExprKind) -> Option<&'static str> {
    use crate::tir::Builtin::*;
    match k {
        TExprKind::Call { func, .. } => Some(match func.as_str() {
            "std.sort_by_key" => "sort_by_key",
            "std.sort_by" => "sort_by",
            "std.sorted" => "sorted",
            "std.reversed" => "reversed",
            "std.take" => "take",
            "std.skip" => "skip",
            "std.map" => "map",
            "std.filter" => "filter",
            "std.pad_left" => "pad_left",
            "std.pad_right" => "pad_right",
            "std.pad_left_with" => "pad_left_with",
            "std.pad_right_with" => "pad_right_with",
            "std.enumerate" => "enumerate",
            "std.zip" => "zip",
            "std.words" => "words",
            _ => return None,
        }),
        TExprKind::Binary(crate::ast::BinOp::Add, a, _)
            if matches!(a.ty, Ty::Array(_) | Ty::Str) =>
        {
            Some("+")
        }
        TExprKind::Builtin { op, .. } => Some(match op {
            ArrSlice | StrSlice => "slice",
            ArrConcat => "concat",
            ArrRepeat | StrRepeat => "repeat",
            StrTrim => "trim",
            StrUpper => "to_upper",
            StrLower => "to_lower",
            StrReplace => "replace",
            StrSplit => "split",
            StrChars => "chars",
            StrCodePoints => "code_points",
            StrLines => "lines",
            StrBytes => "bytes",
            _ => return None,
        }),
        _ => None,
    }
}

/// An index expression that can be evaluated twice with the same result and no effect:
/// names, literals and arithmetic on them.
fn pure_index(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Ident(_) | ExprKind::Bool(_) => true,
        ExprKind::Field { base, .. } | ExprKind::TupleField { base, .. } => pure_index(base),
        ExprKind::Unary(_, x) => pure_index(x),
        ExprKind::Binary(_, a, b) => pure_index(a) && pure_index(b),
        _ => false,
    }
}

/// Whether the place `target` of a compound assignment has an index that is not
/// `pure_index` (it would be evaluated twice: to read and to write).
fn needs_index_hoist(target: &Expr) -> bool {
    match &target.kind {
        ExprKind::Index { base, index } => !pure_index(index) || needs_index_hoist(base),
        ExprKind::Field { base, .. } | ExprKind::TupleField { base, .. } => needs_index_hoist(base),
        _ => false,
    }
}

/// A statement that computes a value without any effect: literals and variables
/// combined by operators.
fn no_effect(e: &TExpr) -> bool {
    match &e.kind {
        TExprKind::Int(_) | TExprKind::Float(_) | TExprKind::Bool(_) | TExprKind::Str(_) => true,
        TExprKind::Local(_) => true,
        TExprKind::Unary(_, x) | TExprKind::Field(x, _) | TExprKind::TupleField(x, _) => {
            no_effect(x)
        }
        TExprKind::Binary(_, a, b) => no_effect(a) && no_effect(b),
        _ => false,
    }
}
