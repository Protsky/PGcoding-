//! Recursive-descent parser with Pratt expression parsing.

use crate::ast::*;
use crate::diag::{Diag, Fix, Result, err};
use crate::lexer::{Lexer, RawPart, Tok, Token};

pub struct Parser {
    toks: Vec<Token>,
    pos: usize,
    tmp_counter: usize,
    /// When false, `Name {` is not parsed as a struct literal (if/while/match/for heads).
    allow_struct: bool,
    /// spans of binary expressions written in parentheses
    parens: Vec<crate::ast::Span>,
}

pub fn parse_module(src: &str, file: u32) -> Result<Module> {
    let toks = Lexer::new(src, file).tokenize()?;
    let mut p = Parser {
        toks,
        pos: 0,
        tmp_counter: 0,
        parens: Vec::new(),
        allow_struct: true,
    };
    p.module()
}

fn is_upper(s: &str) -> bool {
    s.chars().next().is_some_and(|c| c.is_ascii_uppercase())
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos].tok
    }
    fn peek_at(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.toks.len() - 1);
        &self.toks[i].tok
    }
    fn span(&self) -> Span {
        self.toks[self.pos].span
    }
    fn bump(&mut self) -> Token {
        let t = self.toks[self.pos].clone();
        if self.pos < self.toks.len() - 1 {
            self.pos += 1;
        }
        t
    }
    fn at(&self, t: &Tok) -> bool {
        self.peek() == t
    }
    fn eat(&mut self, t: &Tok) -> bool {
        if self.at(t) {
            self.bump();
            true
        } else {
            false
        }
    }
    fn unexpected(&self, what: &str) -> Diag {
        if (self.at(&Tok::DotDot) || self.at(&Tok::DotDotEq)) && what != "pattern" {
            return err(
                self.span(),
                "E0316",
                "ranges are only allowed in `for` loops",
            )
            .help("use `range(a, b)` to build an array");
        }
        let d = err(
            self.span(),
            "E0100",
            format!("expected {}, found {}", what, self.peek().describe()),
        );
        if let Some(h) = self.habit(what) {
            return d.help(h);
        }
        if self.at(&Tok::Inout) {
            return match what {
                "type" => d
                    .help("`inout` goes before the parameter's name: `inout xs: [Int]`")
                    .fix(Fix::InoutParam { at: self.span() }),
                "expression" => d
                    .help("an `inout` argument is written `&x` at the call site")
                    .fix(Fix::InoutArg { at: self.span() }),
                _ => d,
            };
        }
        d
    }
    /// A hint for code written as in another language, at the token that stopped the parse.
    fn habit(&self, what: &str) -> Option<&'static str> {
        let prev = self.pos.checked_sub(1).map(|i| &self.toks[i].tok);
        match (self.peek(), what) {
            (Tok::Let, "expression") => Some(
                "`let` is a statement, not a value; in a condition write `if let PATTERN = value { ... }`",
            ),
            (Tok::LBrace, "end of statement") if matches!(prev, Some(Tok::Ident(n)) if n == "loop") => {
                Some("PG has no `loop`: write `while true { ... }`")
            }
            (Tok::As, "end of statement") => Some(
                "PG has no `as` casts: convert with a method, e.g. `n.to_float()`, `x.to_int()`, `n.to_str()`",
            ),
            (_, "end of statement") if matches!(prev, Some(Tok::Question)) => Some(
                "`?` passes on an error (`f()?`); there is no `c ? a : b`: write `if c { a } else { b }`",
            ),
            (Tok::Semi, "`]`") => Some("PG has no `[x; n]`: write `[x].repeat(n)`"),
            (Tok::Colon, "`}` closing interpolation") => Some(
                "interpolation takes no format specifier: format the value first, e.g. `{x.to_fixed(2)}`",
            ),
            _ => None,
        }
    }
    fn expect(&mut self, t: &Tok, what: &str) -> Result<Span> {
        if self.at(t) {
            Ok(self.bump().span)
        } else {
            Err(self.unexpected(what))
        }
    }
    fn ident(&mut self, what: &str) -> Result<(String, Span)> {
        match self.peek().clone() {
            Tok::Ident(s) => {
                let sp = self.bump().span;
                Ok((s, sp))
            }
            t => {
                let d = self.unexpected(what);
                let kw = crate::lexer::tok_text(&t);
                if !matches!(t, Tok::True | Tok::False)
                    && !kw.is_empty()
                    && kw.chars().all(|c| c.is_ascii_lowercase() || c == '_')
                {
                    return Err(d.help(format!(
                        "`{kw}` is a reserved word in PG and cannot be used as a name; choose another, e.g. `{kw}_`"
                    )));
                }
                Err(d)
            }
        }
    }
    fn skip_semis(&mut self) {
        while self.at(&Tok::Semi) {
            self.bump();
        }
    }
    /// Separator inside brace-delimited lists: `,` or a (possibly inserted) `;`.
    fn list_sep(&mut self) -> bool {
        let mut any = false;
        while self.at(&Tok::Comma) || self.at(&Tok::Semi) {
            self.bump();
            any = true;
        }
        any
    }

    // ---------------------------------------------------------------- items

    fn module(&mut self) -> Result<Module> {
        let mut items = Vec::new();
        self.skip_semis();
        while !self.at(&Tok::Eof) {
            items.extend(self.item()?);
            self.skip_semis();
        }
        Ok(Module { items })
    }

    /// `test "name" [(io: Io)] { ... }` (and `bench`, which shares the form)
    fn test_decl(&mut self) -> Result<Vec<Item>> {
        let span = self.bump().span;
        let name = match self.peek().clone() {
            Tok::Str(parts) if parts.len() == 1 => match &parts[0] {
                RawPart::Lit(s) => {
                    self.bump();
                    s.clone()
                }
                _ => return Err(self.unexpected("test name string")),
            },
            _ => return Err(self.unexpected("test name string")),
        };
        let params = if self.at(&Tok::LParen) {
            self.params(false)?
        } else {
            vec![]
        };
        let body = self.block()?;
        Ok(vec![Item::Test(TestDecl {
            name,
            params,
            bench: false,
            body,
            span,
        })])
    }

    fn item(&mut self) -> Result<Vec<Item>> {
        let doc = self.toks[self.pos].doc.clone();
        // `@derive(Name, ...)` before a struct or enum
        let mut derives = Vec::new();
        while self.at(&Tok::At) {
            let at = self.bump().span;
            let (kw, _) = self.ident("`derive`")?;
            if kw != "derive" {
                return Err(
                    crate::diag::err(at, "E0100", format!("unknown annotation `@{}`", kw))
                        .help("the only annotation is `@derive(...)`"),
                );
            }
            self.expect(&Tok::LParen, "`(`")?;
            while !self.at(&Tok::RParen) {
                derives.push(self.ident("a derivable trait")?);
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(&Tok::RParen, "`)`")?;
            self.skip_semis();
        }
        let public = self.eat(&Tok::Pub);
        if !derives.is_empty() {
            return match self.peek() {
                Tok::Struct => {
                    let mut s = self.struct_decl(public, doc)?;
                    s.derives = derives;
                    Ok(vec![Item::Struct(s)])
                }
                Tok::Enum => {
                    let mut e = self.enum_decl(public, doc)?;
                    e.derives = derives;
                    Ok(vec![Item::Enum(e)])
                }
                _ => Err(self.unexpected("`struct` or `enum` after `@derive(...)`")),
            };
        }
        match self.peek() {
            Tok::Fn | Tok::Lemma => Ok(vec![Item::Fn(self.fn_decl(public, doc, true)?)]),
            Tok::Struct => Ok(vec![Item::Struct(self.struct_decl(public, doc)?)]),
            Tok::Enum => Ok(vec![Item::Enum(self.enum_decl(public, doc)?)]),
            Tok::Type => Ok(vec![Item::Alias(self.alias_decl(public, doc)?)]),
            Tok::Const => {
                let span = self.bump().span;
                let (name, _) = self.ident("constant name")?;
                self.expect(&Tok::Colon, "`:` and the constant's type")?;
                let ty = self.type_expr()?;
                self.expect(&Tok::Eq, "`=`")?;
                let value = self.expr()?;
                Ok(vec![Item::Const(ConstDecl {
                    name,
                    public,
                    ty,
                    value,
                    span,
                    doc,
                })])
            }
            Tok::Impl => Ok(vec![Item::Impl(self.impl_decl()?)]),
            Tok::Trait => Ok(vec![Item::Trait(self.trait_decl(public, doc)?)]),
            // `bench "name" { ... }`: `bench` is a keyword only before a string
            Tok::Ident(b) if b == "bench" && matches!(self.peek_at(1), Tok::Str(_)) => {
                let mut v = self.test_decl()?;
                if let Some(Item::Test(t)) = v.first_mut() {
                    t.bench = true;
                }
                Ok(v)
            }
            Tok::Test => self.test_decl(),
            Tok::Import => {
                let span = self.bump().span;
                let mut path = vec![self.ident("module name")?.0];
                while self.eat(&Tok::Dot) {
                    // `import std.collections.{Heap}` / `.*`: PG imports modules only
                    if self.at(&Tok::LBrace) || self.at(&Tok::Star) {
                        let d = self.unexpected("module name");
                        let mut names = Vec::new();
                        if self.eat(&Tok::LBrace) {
                            while let Tok::Ident(n) = self.peek().clone() {
                                self.bump();
                                names.push(n);
                                if !self.eat(&Tok::Comma) {
                                    break;
                                }
                            }
                        }
                        let m = path.last().unwrap().clone();
                        let example = names.first().cloned().unwrap_or_else(|| "Name".into());
                        return Err(d.help(format!(
                            "PG has no selective or glob imports: `import {}` binds the module as `{m}`, and its items are used as `{m}.{example}` (`import {} as x` picks a shorter name)",
                            path.join("."),
                            path.join(".")
                        )));
                    }
                    path.push(self.ident("module name")?.0);
                }
                let alias = if self.eat(&Tok::As) {
                    self.ident("alias")?.0
                } else {
                    path.last().unwrap().clone()
                };
                Ok(vec![Item::Import(ImportDecl { path, alias, span })])
            }
            Tok::Unsafe => {
                let span = self.bump().span;
                self.expect(&Tok::Extern, "`extern` after `unsafe`")?;
                self.expect(&Tok::Fn, "`fn`")?;
                let (name, _) = self.ident("function name")?;
                let params = self.params(false)?;
                let ret = if self.eat(&Tok::Arrow) {
                    Some(self.type_expr()?)
                } else {
                    None
                };
                self.expect(&Tok::Eq, "`= \"c_symbol\"`")?;
                let symbol = match self.bump().tok {
                    Tok::Str(p) if p.len() == 1 => match &p[0] {
                        RawPart::Lit(s) => s.clone(),
                        _ => return Err(err(span, "E0101", "C symbol must be a plain string")),
                    },
                    _ => return Err(err(span, "E0101", "expected C symbol string")),
                };
                Ok(vec![Item::Extern(ExternDecl {
                    name,
                    public,
                    params,
                    ret,
                    symbol,
                    span,
                })])
            }
            Tok::Extern => Err(err(
                self.span(),
                "E0102",
                "foreign functions must be declared `unsafe extern fn`",
            )
            .help(
                "calling C can break every guarantee PG gives; the `unsafe` marks the audit point",
            )),
            _ => {
                Err(self
                    .unexpected("item (`fn`, `struct`, `enum`, `trait`, `impl`, `test`, `import`)"))
            }
        }
    }

    fn type_params(&mut self) -> Result<Vec<TypeParam>> {
        let mut tps = Vec::new();
        if self.eat(&Tok::LBracket) {
            loop {
                let (name, span) = self.ident("type parameter")?;
                let mut bounds = Vec::new();
                if self.eat(&Tok::Colon) {
                    bounds.push(self.path_name("bound (a trait such as Eq, Ord, Show, Hash)")?);
                    while self.eat(&Tok::Plus) {
                        bounds.push(self.path_name("bound")?);
                    }
                }
                tps.push(TypeParam { name, bounds, span });
                if !self.eat(&Tok::Comma) {
                    break;
                }
            }
            self.expect(&Tok::RBracket, "`]`")?;
        }
        Ok(tps)
    }

    /// `name` or `module.name`
    fn path_name(&mut self, what: &str) -> Result<String> {
        let mut n = self.ident(what)?.0;
        while self.at(&Tok::Dot) {
            self.bump();
            n = format!("{}.{}", n, self.ident(what)?.0);
        }
        Ok(n)
    }

    fn params(&mut self, allow_self: bool) -> Result<Vec<Param>> {
        self.params_ex(allow_self, false)
    }

    fn params_ex(&mut self, allow_self: bool, untyped: bool) -> Result<Vec<Param>> {
        self.expect(&Tok::LParen, "`(`")?;
        let mut ps = Vec::new();
        while !self.at(&Tok::RParen) {
            let span = self.span();
            let inout = self.eat(&Tok::Inout);
            let (name, _) = self.ident("parameter name")?;
            let ty = if (name == "self" && allow_self && ps.is_empty() || untyped)
                && !self.at(&Tok::Colon)
            {
                None
            } else {
                self.expect(&Tok::Colon, "`:` and parameter type")?;
                Some(self.type_expr()?)
            };
            ps.push(Param {
                name,
                ty,
                inout,
                span,
            });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RParen, "`)`")?;
        Ok(ps)
    }

    fn fn_decl(&mut self, public: bool, doc: String, allow_self: bool) -> Result<FnDecl> {
        Ok(self.fn_decl_ex(public, doc, allow_self, false)?.0)
    }

    /// With `body_optional`, a signature followed by a newline has no body (trait methods).
    fn fn_decl_ex(
        &mut self,
        public: bool,
        doc: String,
        allow_self: bool,
        body_optional: bool,
    ) -> Result<(FnDecl, bool)> {
        let lemma = self.at(&Tok::Lemma);
        let span = if lemma {
            self.bump().span
        } else {
            self.expect(&Tok::Fn, "`fn`")?
        };
        let (name, _) = self.ident("function name")?;
        let type_params = self.type_params()?;
        let params = self.params(allow_self)?;
        let ret = if self.eat(&Tok::Arrow) {
            Some(self.type_expr()?)
        } else {
            None
        };
        let mut requires = Vec::new();
        let mut ensures = Vec::new();
        let mut decreases = Vec::new();
        loop {
            // contracts may be on following lines
            if self.at(&Tok::Semi)
                && matches!(
                    self.peek_at(1),
                    Tok::Requires | Tok::Ensures | Tok::Decreases
                )
            {
                self.bump();
            }
            if self.eat(&Tok::Requires) {
                requires.push(self.expr_no_struct()?);
            } else if self.eat(&Tok::Ensures) {
                ensures.push(self.expr_no_struct()?);
            } else if self.at(&Tok::Decreases) {
                let sp = self.bump().span;
                if !decreases.is_empty() {
                    return Err(err(
                        sp,
                        "E0101",
                        "a function has at most one `decreases` clause",
                    ));
                }
                decreases.push(self.expr_no_struct()?);
                while self.eat(&Tok::Comma) {
                    decreases.push(self.expr_no_struct()?);
                }
            } else {
                break;
            }
        }
        let has_body = !body_optional || {
            let mut k = 0;
            while matches!(self.peek_at(k), Tok::Semi) {
                k += 1;
            }
            matches!(self.peek_at(k), Tok::LBrace)
        };
        let body = if has_body {
            self.skip_semis();
            self.block()?
        } else {
            Block {
                stmts: vec![],
                span,
            }
        };
        Ok((
            FnDecl {
                name,
                public,
                type_params,
                params,
                ret,
                requires,
                ensures,
                decreases,
                lemma,
                body,
                span,
                doc,
            },
            has_body,
        ))
    }

    fn trait_decl(&mut self, public: bool, doc: String) -> Result<TraitDecl> {
        let span = self.bump().span;
        let (name, _) = self.ident("trait name")?;
        self.expect(&Tok::LBrace, "`{`")?;
        let mut methods = Vec::new();
        self.skip_semis();
        while !self.at(&Tok::RBrace) {
            let mdoc = self.toks[self.pos].doc.clone();
            methods.push(self.fn_decl_ex(true, mdoc, true, true)?);
            self.skip_semis();
        }
        self.expect(&Tok::RBrace, "`}`")?;
        Ok(TraitDecl {
            name,
            public,
            methods,
            span,
            doc,
        })
    }

    fn alias_decl(&mut self, public: bool, doc: String) -> Result<AliasDecl> {
        let span = self.bump().span;
        let (name, _) = self.ident("type name")?;
        if self.at(&Tok::LBracket) {
            return Err(self.unexpected("`=` (type aliases take no type parameters)"));
        }
        self.expect(&Tok::Eq, "`=`")?;
        let ty = self.type_expr()?;
        let save = self.pos;
        self.skip_semis();
        let pred = if self.eat(&Tok::Where) {
            Some(self.expr()?)
        } else {
            self.pos = save;
            None
        };
        Ok(AliasDecl {
            name,
            public,
            ty,
            pred,
            span,
            doc,
        })
    }

    fn struct_decl(&mut self, public: bool, doc: String) -> Result<StructDecl> {
        let span = self.bump().span;
        let (name, _) = self.ident("struct name")?;
        let type_params = self.type_params()?;
        self.expect(&Tok::LBrace, "`{`")?;
        let mut fields = Vec::new();
        self.list_sep();
        while !self.at(&Tok::RBrace) {
            if self.at(&Tok::Pub) {
                return Err(err(self.span(), "E0100", "fields have no `pub` of their own")
                    .help("the fields of a `pub` struct are visible wherever the struct is: remove `pub`"));
            }
            let (fname, fspan) = self.ident("field name")?;
            self.expect(&Tok::Colon, "`:`")?;
            let ty = self.type_expr()?;
            fields.push((fname, ty, fspan));
            if !self.list_sep() {
                break;
            }
        }
        self.expect(&Tok::RBrace, "`}`")?;
        Ok(StructDecl {
            name,
            public,
            type_params,
            fields,
            span,
            doc,
            derives: vec![],
        })
    }

    fn enum_decl(&mut self, public: bool, doc: String) -> Result<EnumDecl> {
        let span = self.bump().span;
        let (name, _) = self.ident("enum name")?;
        let type_params = self.type_params()?;
        self.expect(&Tok::LBrace, "`{`")?;
        let mut variants = Vec::new();
        self.list_sep();
        while !self.at(&Tok::RBrace) {
            let (vname, vspan) = self.ident("variant name")?;
            let mut fields = Vec::new();
            if self.eat(&Tok::LParen) {
                while !self.at(&Tok::RParen) {
                    fields.push(self.type_expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RParen, "`)`")?;
            } else if self.at(&Tok::LBrace) {
                return Err(err(self.span(), "E0100", "enum variants have positional fields, not named ones")
                    .help(format!("write `{vname}(Float, Float)` and match it as `{vname}(x, y)`, or give the fields a struct: `{vname}({vname}Data)`")));
            }
            variants.push(Variant {
                name: vname,
                fields,
                span: vspan,
            });
            if !self.list_sep() {
                break;
            }
        }
        self.expect(&Tok::RBrace, "`}`")?;
        Ok(EnumDecl {
            name,
            public,
            type_params,
            variants,
            span,
            doc,
            derives: vec![],
        })
    }

    fn impl_decl(&mut self) -> Result<ImplDecl> {
        let span = self.bump().span;
        let first = self.path_name("type or trait name")?;
        let (trait_name, type_name) = if self.eat(&Tok::For) {
            (Some(first), self.path_name("type name")?)
        } else {
            (None, first)
        };
        let type_params = self.type_params()?;
        self.expect(&Tok::LBrace, "`{`")?;
        let mut fns = Vec::new();
        self.skip_semis();
        while !self.at(&Tok::RBrace) {
            let doc = self.toks[self.pos].doc.clone();
            let public = self.eat(&Tok::Pub);
            fns.push(self.fn_decl(public, doc, true)?);
            self.skip_semis();
        }
        self.expect(&Tok::RBrace, "`}`")?;
        Ok(ImplDecl {
            trait_name,
            type_name,
            type_params,
            fns,
            span,
        })
    }

    // ---------------------------------------------------------------- types

    pub fn type_expr(&mut self) -> Result<TypeExpr> {
        let span = self.span();
        match self.peek().clone() {
            Tok::LBracket => {
                self.bump();
                let inner = self.type_expr()?;
                self.expect(&Tok::RBracket, "`]`")?;
                Ok(TypeExpr::Array(Box::new(inner), span))
            }
            Tok::LParen => {
                self.bump();
                let mut elems = Vec::new();
                while !self.at(&Tok::RParen) {
                    elems.push(self.type_expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RParen, "`)`")?;
                if elems.len() == 1 {
                    return Ok(elems.pop().unwrap());
                }
                Ok(TypeExpr::Tuple(elems, span))
            }
            Tok::Fn => {
                self.bump();
                self.expect(&Tok::LParen, "`(`")?;
                let mut ps = Vec::new();
                while !self.at(&Tok::RParen) {
                    ps.push(self.type_expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RParen, "`)`")?;
                let ret = if self.eat(&Tok::Arrow) {
                    self.type_expr()?
                } else {
                    TypeExpr::Tuple(vec![], span)
                };
                Ok(TypeExpr::Fn(ps, Box::new(ret), span))
            }
            Tok::Ident(n) if n == "dyn" && matches!(self.peek_at(1), Tok::Ident(_)) => {
                self.bump();
                let name = self.path_name("trait name")?;
                Ok(TypeExpr::Dyn(name, span))
            }
            Tok::Ident(_) => {
                let (mut name, _) = self.ident("type")?;
                if self.at(&Tok::Dot) {
                    self.bump();
                    let (n2, _) = self.ident("type name")?;
                    name = format!("{}.{}", name, n2);
                }
                let mut args = Vec::new();
                if self.eat(&Tok::LBracket) {
                    loop {
                        args.push(self.type_expr()?);
                        if !self.eat(&Tok::Comma) {
                            break;
                        }
                    }
                    self.expect(&Tok::RBracket, "`]`")?;
                }
                Ok(TypeExpr::Name(name, args, span))
            }
            _ => Err(self.unexpected("type")),
        }
    }

    // ---------------------------------------------------------------- statements

    fn block(&mut self) -> Result<Block> {
        let span = self.expect(&Tok::LBrace, "`{`")?;
        let saved = self.allow_struct;
        self.allow_struct = true;
        let mut stmts = Vec::new();
        self.skip_semis();
        while !self.at(&Tok::RBrace) {
            if self.at(&Tok::Eof) {
                return Err(err(span, "E0103", "unclosed `{`"));
            }
            stmts.extend(self.stmt_multi()?);
            if !self.at(&Tok::RBrace) {
                if !self.at(&Tok::Semi) {
                    let mut d = self.unexpected("end of statement");
                    let prev = &self.toks[self.pos.saturating_sub(1)].tok;
                    if let Tok::Ident(f) = prev {
                        if matches!(
                            self.peek(),
                            Tok::Ident(_) | Tok::Int(_) | Tok::Float(_) | Tok::Str(_)
                        ) {
                            d = d.help(format!(
                                "a call needs parentheses: `{}(...)`, as in `assert(x == 1)`; \
                                 two statements on one line are separated by `;`",
                                f
                            ));
                        }
                    }
                    return Err(d);
                }
                self.skip_semis();
            }
        }
        self.bump();
        self.allow_struct = saved;
        Ok(Block { stmts, span })
    }

    /// Names in a destructuring pattern `(a, _, (b, c))`.
    fn tuple_names(&mut self) -> Result<Vec<TuplePat>> {
        self.expect(&Tok::LParen, "`(`")?;
        let mut names = Vec::new();
        while !self.at(&Tok::RParen) {
            let sp = self.span();
            if self.eat(&Tok::Underscore) {
                names.push(TuplePat::Name("_".to_string(), sp));
            } else if self.at(&Tok::LParen) {
                names.push(TuplePat::Nested(self.tuple_names()?, sp));
            } else {
                let (n, sp) = self.ident("name or `(` in tuple pattern")?;
                names.push(TuplePat::Name(n, sp));
            }
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RParen, "`)`")?;
        Ok(names)
    }

    fn destructure(&mut self, tmp: &str, names: &[TuplePat], mutable: bool) -> Vec<Stmt> {
        let mut out = Vec::new();
        for (i, p) in names.iter().enumerate() {
            let sp = match p {
                TuplePat::Name(n, _) if n == "_" => continue,
                TuplePat::Name(_, sp) | TuplePat::Nested(_, sp) => *sp,
            };
            let value = Expr {
                span: sp,
                kind: ExprKind::TupleField {
                    base: Box::new(Expr {
                        span: sp,
                        kind: ExprKind::Ident(tmp.to_string()),
                    }),
                    index: i,
                },
            };
            match p {
                TuplePat::Name(n, _) => out.push(Stmt::Let {
                    name: n.clone(),
                    mutable,
                    ty: None,
                    value,
                    span: sp,
                }),
                TuplePat::Nested(inner, _) => {
                    let t = format!("$t{}", self.tmp_counter);
                    self.tmp_counter += 1;
                    out.push(Stmt::Let {
                        name: t.clone(),
                        mutable: false,
                        ty: None,
                        value,
                        span: sp,
                    });
                    out.extend(self.destructure(&t, inner, mutable));
                }
            }
        }
        out
    }

    fn stmt_multi(&mut self) -> Result<Vec<Stmt>> {
        if matches!(self.peek(), Tok::Let | Tok::Var) && self.peek_at(1) == &Tok::LParen {
            let span = self.span();
            let mutable = self.bump().tok == Tok::Var;
            let names = self.tuple_names()?;
            self.expect(&Tok::Eq, "`=`")?;
            let value = self.expr()?;
            let tmp = format!("$t{}", self.tmp_counter);
            self.tmp_counter += 1;
            let mut out = vec![Stmt::Let {
                name: tmp.clone(),
                mutable: false,
                ty: None,
                value,
                span,
            }];
            out.extend(self.destructure(&tmp, &names, mutable));
            return Ok(out);
        }
        if self.at(&Tok::For) && self.peek_at(1) == &Tok::LParen {
            let span = self.bump().span;
            let names = self.tuple_names()?;
            self.expect(&Tok::In, "`in`")?;
            let saved = self.allow_struct;
            self.allow_struct = false;
            let iter = self.expr()?;
            self.allow_struct = saved;
            let invariants = self.invariants()?;
            let mut body = self.block()?;
            let tmp = format!("$t{}", self.tmp_counter);
            self.tmp_counter += 1;
            let mut stmts = self.destructure(&tmp, &names, false);
            stmts.extend(body.stmts);
            body.stmts = stmts;
            return Ok(vec![Stmt::For {
                var: tmp,
                iter,
                invariants,
                body,
                span,
            }]);
        }
        Ok(vec![self.stmt()?])
    }

    fn stmt(&mut self) -> Result<Stmt> {
        let span = self.span();
        match self.peek() {
            Tok::Let | Tok::Var => {
                let mutable = self.bump().tok == Tok::Var;
                let (name, _) = match self.peek() {
                    Tok::Underscore => {
                        self.bump();
                        ("_".to_string(), span)
                    }
                    _ => self.ident("variable name")?,
                };
                let ty = if self.eat(&Tok::Colon) {
                    Some(self.type_expr()?)
                } else {
                    None
                };
                self.expect(&Tok::Eq, "`=`")?;
                let value = self.expr()?;
                Ok(Stmt::Let {
                    name,
                    mutable,
                    ty,
                    value,
                    span,
                })
            }
            Tok::While => {
                self.bump();
                // `while let P = e { body }` is `while true { match e { P => { body; () }, _ => break } }`
                let head = if self.at(&Tok::Let) {
                    Some(self.let_head()?)
                } else {
                    None
                };
                let cond = match head {
                    Some(_) => Expr {
                        span,
                        kind: ExprKind::Bool(true),
                    },
                    None => self.expr_no_struct()?,
                };
                let mut invariants = self.invariants()?;
                let mut decreases = None;
                if self.at(&Tok::Semi) && matches!(self.peek_at(1), Tok::Decreases) {
                    self.bump();
                }
                if self.eat(&Tok::Decreases) {
                    decreases = Some(self.expr_no_struct()?);
                    invariants.extend(self.invariants()?);
                    self.skip_semis();
                }
                let mut body = self.block()?;
                if let Some((pat, scrut)) = head {
                    let bspan = body.span;
                    body.stmts.push(Stmt::Expr(Expr {
                        span: bspan,
                        kind: ExprKind::Unit,
                    }));
                    let m = Expr {
                        span,
                        kind: ExprKind::Match {
                            scrut: Box::new(scrut),
                            arms: vec![
                                Arm {
                                    span: pat.span(),
                                    pat,
                                    guard: None,
                                    body: Expr {
                                        span: bspan,
                                        kind: ExprKind::Block(body),
                                    },
                                },
                                Arm {
                                    pat: Pattern::Wild(span),
                                    guard: None,
                                    span,
                                    body: Expr {
                                        span,
                                        kind: ExprKind::Block(Block {
                                            stmts: vec![Stmt::Break(span)],
                                            span,
                                        }),
                                    },
                                },
                            ],
                            if_let: true,
                        },
                    };
                    body = Block {
                        stmts: vec![Stmt::Expr(m)],
                        span: bspan,
                    };
                }
                Ok(Stmt::While {
                    cond,
                    invariants,
                    decreases,
                    body,
                    span,
                })
            }
            Tok::For => {
                self.bump();
                let (var, _) = match self.peek() {
                    Tok::Underscore => {
                        self.bump();
                        ("_".to_string(), span)
                    }
                    _ => self.ident("loop variable")?,
                };
                self.expect(&Tok::In, "`in`")?;
                let saved = self.allow_struct;
                self.allow_struct = false;
                let lo = self.expr()?;
                let iter = if self.at(&Tok::DotDot) || self.at(&Tok::DotDotEq) {
                    let inclusive = self.bump().tok == Tok::DotDotEq;
                    let hi = self.expr()?;
                    Expr {
                        span: lo.span,
                        kind: ExprKind::Range {
                            lo: Box::new(lo),
                            hi: Box::new(hi),
                            inclusive,
                        },
                    }
                } else {
                    lo
                };
                self.allow_struct = saved;
                let invariants = self.invariants()?;
                let body = self.block()?;
                Ok(Stmt::For {
                    var,
                    iter,
                    invariants,
                    body,
                    span,
                })
            }
            Tok::Return => {
                self.bump();
                if self.at(&Tok::Semi) || self.at(&Tok::RBrace) {
                    Ok(Stmt::Return(None, span))
                } else {
                    Ok(Stmt::Return(Some(self.expr()?), span))
                }
            }
            Tok::Break => {
                self.bump();
                Ok(Stmt::Break(span))
            }
            Tok::Continue => {
                self.bump();
                Ok(Stmt::Continue(span))
            }
            _ => {
                let e = self.expr()?;
                let op = match self.peek() {
                    Tok::Eq => Some(None),
                    Tok::PlusEq => Some(Some(BinOp::Add)),
                    Tok::MinusEq => Some(Some(BinOp::Sub)),
                    Tok::StarEq => Some(Some(BinOp::Mul)),
                    Tok::SlashEq => Some(Some(BinOp::Div)),
                    Tok::PercentEq => Some(Some(BinOp::Rem)),
                    _ => None,
                };
                if let Some(op) = op {
                    let sp = self.bump().span;
                    let value = self.expr()?;
                    Ok(Stmt::Assign {
                        target: e,
                        op,
                        value,
                        span: sp,
                    })
                } else {
                    Ok(Stmt::Expr(e))
                }
            }
        }
    }

    // ---------------------------------------------------------------- expressions

    /// `invariant e` clauses of a loop, possibly on following lines.
    fn invariants(&mut self) -> Result<Vec<Expr>> {
        let mut out = Vec::new();
        loop {
            if self.at(&Tok::Semi) && matches!(self.peek_at(1), Tok::Invariant) {
                self.bump();
            }
            if !self.eat(&Tok::Invariant) {
                break;
            }
            out.push(self.expr_no_struct()?);
        }
        if !out.is_empty() {
            self.skip_semis();
        }
        Ok(out)
    }

    pub fn expr(&mut self) -> Result<Expr> {
        self.binary(0)
    }

    fn expr_no_struct(&mut self) -> Result<Expr> {
        let saved = self.allow_struct;
        self.allow_struct = false;
        let e = self.expr();
        self.allow_struct = saved;
        e
    }

    fn binop(&self) -> Option<(BinOp, u8)> {
        Some(match self.peek() {
            Tok::OrOr => (BinOp::Or, 1),
            Tok::AndAnd => (BinOp::And, 2),
            Tok::EqEq => (BinOp::Eq, 3),
            Tok::Ne => (BinOp::Ne, 3),
            Tok::Lt => (BinOp::Lt, 4),
            Tok::Le => (BinOp::Le, 4),
            Tok::Gt => (BinOp::Gt, 4),
            Tok::Ge => (BinOp::Ge, 4),
            Tok::Pipe => (BinOp::BitOr, 5),
            Tok::Caret => (BinOp::BitXor, 6),
            Tok::Amp => (BinOp::BitAnd, 7),
            Tok::Shl => (BinOp::Shl, 8),
            Tok::Shr => (BinOp::Shr, 8),
            Tok::Plus => (BinOp::Add, 9),
            Tok::Minus => (BinOp::Sub, 9),
            Tok::Star => (BinOp::Mul, 10),
            Tok::Slash => (BinOp::Div, 10),
            Tok::Percent => (BinOp::Rem, 10),
            _ => return None,
        })
    }

    fn binary(&mut self, min_prec: u8) -> Result<Expr> {
        let mut lhs = self.unary()?;
        while let Some((op, prec)) = self.binop() {
            if prec <= min_prec {
                break;
            }
            let span = self.bump().span;
            if op == BinOp::Mul && *self.peek() == Tok::Star {
                return Err(err(span, "E0100", "PG has no `**` operator").help(
                    "write `x.pow(n)`: `Int.pow` takes an `Int` exponent, `Float.pow` a `Float`",
                ));
            }
            let rhs = self.binary(prec)?;
            // comparisons do not chain: `a < b < c` is an error
            if (prec == 3 || prec == 4) && !self.parens.contains(&lhs.span) {
                if let ExprKind::Binary(op2, _, _) = &lhs.kind {
                    if matches!(
                        op2,
                        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge
                    ) {
                        return Err(err(span, "E0104", "comparison operators cannot be chained")
                            .help("use `a < b && b < c`"));
                    }
                }
            }
            lhs = Expr {
                span,
                kind: ExprKind::Binary(op, Box::new(lhs), Box::new(rhs)),
            };
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Result<Expr> {
        let span = self.span();
        match self.peek() {
            Tok::Minus => {
                self.bump();
                let e = self.unary()?;
                // fold negative literals so that i64::MIN is expressible
                match e.kind {
                    ExprKind::Int(i) => Ok(Expr {
                        span,
                        kind: ExprKind::Int(i.wrapping_neg()),
                    }),
                    ExprKind::Float(f) => Ok(Expr {
                        span,
                        kind: ExprKind::Float(-f),
                    }),
                    _ => Ok(Expr {
                        span,
                        kind: ExprKind::Unary(UnOp::Neg, Box::new(e)),
                    }),
                }
            }
            Tok::Bang => {
                self.bump();
                let e = self.unary()?;
                Ok(Expr {
                    span,
                    kind: ExprKind::Unary(UnOp::Not, Box::new(e)),
                })
            }
            _ => self.postfix(),
        }
    }

    fn call_args(&mut self) -> Result<Vec<Arg>> {
        self.expect(&Tok::LParen, "`(`")?;
        let saved = self.allow_struct;
        self.allow_struct = true;
        let mut args = Vec::new();
        while !self.at(&Tok::RParen) {
            let inout = self.eat(&Tok::Amp);
            let expr = self.expr()?;
            args.push(Arg { expr, inout });
            if !self.eat(&Tok::Comma) {
                break;
            }
        }
        self.expect(&Tok::RParen, "`)`")?;
        self.allow_struct = saved;
        Ok(args)
    }

    fn postfix(&mut self) -> Result<Expr> {
        let mut e = self.primary()?;
        loop {
            let span = self.span();
            let type_app = self.at(&Tok::LBracket) && self.type_app_ahead(&e);
            match self.peek() {
                Tok::LParen => {
                    let args = self.call_args()?;
                    e = Expr {
                        span: e.span,
                        kind: ExprKind::Call {
                            callee: Box::new(e),
                            args,
                        },
                    };
                }
                Tok::Dot => {
                    self.bump();
                    if let Tok::Int(i) = self.peek().clone() {
                        self.bump();
                        e = Expr {
                            span,
                            kind: ExprKind::TupleField {
                                base: Box::new(e),
                                index: i as usize,
                            },
                        };
                        continue;
                    }
                    if let Tok::Float(f) = self.peek().clone() {
                        // `t.0.1` lexes as `t` `.` `0.1`
                        let txt = format!("{}", f);
                        let parts: Vec<&str> = txt.split('.').collect();
                        self.bump();
                        for p in parts {
                            e = Expr {
                                span,
                                kind: ExprKind::TupleField {
                                    base: Box::new(e),
                                    index: p.parse().unwrap_or(0),
                                },
                            };
                        }
                        continue;
                    }
                    // contextual keywords are fine as names after `.` (`fs.exists(p)`)
                    let (name, nspan) = match self.peek() {
                        Tok::Exists | Tok::Forall | Tok::Invariant => {
                            let t = self.bump();
                            (crate::lexer::tok_text(&t.tok).to_string(), t.span)
                        }
                        _ => self.ident("field or method name")?,
                    };
                    if self.allow_struct && is_upper(&name) && self.at(&Tok::LBrace) {
                        if let ExprKind::Ident(m) = &e.kind {
                            let full = format!("{}.{}", m, name);
                            e = self.struct_lit(full, e.span)?;
                            continue;
                        }
                    }
                    if self.at(&Tok::LParen) {
                        let args = self.call_args()?;
                        e = Expr {
                            span: nspan,
                            kind: ExprKind::Method {
                                recv: Box::new(e),
                                name,
                                args,
                            },
                        };
                    } else {
                        e = Expr {
                            span: nspan,
                            kind: ExprKind::Field {
                                base: Box::new(e),
                                name,
                            },
                        };
                    }
                }
                Tok::LBracket if type_app => {
                    let ExprKind::Ident(name) = &e.kind else {
                        unreachable!()
                    };
                    let name = name.clone();
                    self.bump();
                    let mut args = vec![self.type_expr()?];
                    while self.eat(&Tok::Comma) {
                        args.push(self.type_expr()?);
                    }
                    self.expect(&Tok::RBracket, "`]`")?;
                    e = Expr {
                        span,
                        kind: ExprKind::TypeApp { name, args },
                    };
                }
                Tok::LBracket => {
                    self.bump();
                    let saved = self.allow_struct;
                    self.allow_struct = true;
                    let index = self.expr()?;
                    self.allow_struct = saved;
                    self.expect(&Tok::RBracket, "`]`")?;
                    e = Expr {
                        span,
                        kind: ExprKind::Index {
                            base: Box::new(e),
                            index: Box::new(index),
                        },
                    };
                }
                Tok::Question => {
                    self.bump();
                    e = Expr {
                        span,
                        kind: ExprKind::Try(Box::new(e)),
                    };
                }
                _ => return Ok(e),
            }
        }
    }

    fn primary(&mut self) -> Result<Expr> {
        let span = self.span();
        let t = self.peek().clone();
        let kind = match t {
            Tok::Int(i) => {
                self.bump();
                ExprKind::Int(i)
            }
            Tok::Float(f) => {
                self.bump();
                ExprKind::Float(f)
            }
            Tok::True => {
                self.bump();
                ExprKind::Bool(true)
            }
            Tok::False => {
                self.bump();
                ExprKind::Bool(false)
            }
            Tok::Str(parts) => {
                self.bump();
                let mut out = Vec::new();
                for p in parts {
                    match p {
                        RawPart::Lit(s) => out.push(StrPart::Lit(s)),
                        RawPart::Expr(src, sp) => {
                            let toks = Lexer::with_start(&src, sp).tokenize()?;
                            let mut sub = Parser {
                                toks,
                                pos: 0,
                                tmp_counter: 0,
                                parens: Vec::new(),
                                allow_struct: true,
                            };
                            let e = sub.expr()?;
                            sub.skip_semis();
                            if !sub.at(&Tok::Eof) {
                                return Err(sub.unexpected("`}` closing interpolation"));
                            }
                            out.push(StrPart::Expr(e));
                        }
                    }
                }
                ExprKind::Str(out)
            }
            Tok::Ident(name) => {
                self.bump();
                if self.allow_struct && is_upper(&name) && self.at(&Tok::LBrace) {
                    return self.struct_lit(name, span);
                }
                ExprKind::Ident(name)
            }
            Tok::LParen => {
                self.bump();
                let saved = self.allow_struct;
                self.allow_struct = true;
                if self.eat(&Tok::RParen) {
                    self.allow_struct = saved;
                    ExprKind::Unit
                } else {
                    let first = self.expr()?;
                    if self.at(&Tok::Comma) {
                        let mut elems = vec![first];
                        while self.eat(&Tok::Comma) {
                            if self.at(&Tok::RParen) {
                                break;
                            }
                            elems.push(self.expr()?);
                        }
                        self.expect(&Tok::RParen, "`)`")?;
                        self.allow_struct = saved;
                        ExprKind::Tuple(elems)
                    } else {
                        self.expect(&Tok::RParen, "`)`")?;
                        self.allow_struct = saved;
                        // `(a < b) == c` is not a chain
                        if matches!(first.kind, ExprKind::Binary(..)) {
                            self.parens.push(first.span);
                        }
                        return Ok(first);
                    }
                }
            }
            Tok::LBracket => {
                self.bump();
                let saved = self.allow_struct;
                self.allow_struct = true;
                let mut elems = Vec::new();
                while !self.at(&Tok::RBracket) {
                    elems.push(self.expr()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RBracket, "`]`")?;
                self.allow_struct = saved;
                ExprKind::Array(elems)
            }
            Tok::LBrace => ExprKind::Block(self.block()?),
            Tok::If => return self.if_expr(),
            Tok::Match => {
                self.bump();
                let scrut = self.expr_no_struct()?;
                self.expect(&Tok::LBrace, "`{`")?;
                let saved = self.allow_struct;
                self.allow_struct = true;
                let mut arms = Vec::new();
                self.list_sep();
                while !self.at(&Tok::RBrace) {
                    let aspan = self.span();
                    let pat = self.pattern()?;
                    let guard = if self.eat(&Tok::If) {
                        Some(self.expr()?)
                    } else {
                        None
                    };
                    self.expect(&Tok::FatArrow, "`=>`")?;
                    let body = self.arm_body()?;
                    arms.push(Arm {
                        pat,
                        guard,
                        body,
                        span: aspan,
                    });
                    if !self.list_sep() {
                        break;
                    }
                }
                self.expect(&Tok::RBrace, "`}` closing match")?;
                self.allow_struct = saved;
                ExprKind::Match {
                    scrut: Box::new(scrut),
                    arms,
                    if_let: false,
                }
            }
            Tok::Forall | Tok::Exists => {
                let all = self.bump().tok == Tok::Forall;
                if self.at(&Tok::LParen) {
                    let kw = if all { "forall" } else { "exists" };
                    return Err(self.unexpected("bound variable").help(format!(
                        "`{kw}` is a reserved word in PG (a contract quantifier: `{kw} i in 0..n: xs[i] > 0`), so no function can be named `{kw}`; a method call such as `fs.exists(path)` is fine"
                    )));
                }
                let (var, _) = self.ident("bound variable")?;
                self.expect(&Tok::In, "`in`")?;
                let lo = self.binary(0)?;
                if !(self.at(&Tok::DotDot) || self.at(&Tok::DotDotEq)) {
                    return Err(self
                        .unexpected("`..` or `..=`")
                        .help("quantifiers range over integers: `forall i in 0..n: xs[i] >= 0`"));
                }
                let inclusive = self.bump().tok == Tok::DotDotEq;
                let hi = self.binary(0)?;
                self.expect(&Tok::Colon, "`:`")?;
                let body = self.expr()?;
                ExprKind::Quant {
                    all,
                    var,
                    lo: Box::new(lo),
                    hi: Box::new(hi),
                    inclusive,
                    body: Box::new(body),
                }
            }
            Tok::Fn => {
                self.bump();
                if let Tok::Ident(n) = self.peek().clone() {
                    return Err(err(span, "E0100", "functions cannot be declared inside a block")
                        .help(format!("move `fn {n}` to the top level, or bind a lambda: `let {n} = fn(x: Int) -> Int {{ ... }}`")));
                }
                let params = self.params_ex(false, true)?;
                let ret = if self.eat(&Tok::Arrow) {
                    Some(self.type_expr()?)
                } else {
                    None
                };
                let body = self.block()?;
                ExprKind::Lambda { params, ret, body }
            }
            _ => return Err(self.unexpected("expression")),
        };
        Ok(Expr { kind, span })
    }

    /// Arm bodies may be `return`, `break`, `continue` as well as expressions.
    fn arm_body(&mut self) -> Result<Expr> {
        let span = self.span();
        match self.peek() {
            Tok::Return
            | Tok::Break
            | Tok::Continue
            | Tok::Let
            | Tok::Var
            | Tok::While
            | Tok::For => {
                // `stmt_multi`, as in a block: `for (k, v) in xs` and `let (a, b) = e`
                // become several statements (a bare `stmt` rejected the pattern)
                let stmts = self.stmt_multi()?;
                Ok(Expr {
                    span,
                    kind: ExprKind::Block(Block { stmts, span }),
                })
            }
            _ => match self.stmt()? {
                Stmt::Expr(e) => Ok(e),
                s => Ok(Expr {
                    span,
                    kind: ExprKind::Block(Block {
                        stmts: vec![s],
                        span,
                    }),
                }),
            },
        }
    }

    /// `let PAT = EXPR` after `if` / `while`: the pattern and the scrutinee.
    fn let_head(&mut self) -> Result<(Pattern, Expr)> {
        self.expect(&Tok::Let, "`let`")?;
        let pat = self.pattern()?;
        self.expect(&Tok::Eq, "`=`")?;
        let scrut = self.expr_no_struct()?;
        Ok((pat, scrut))
    }

    /// `if let P = e { A } else B` is `match e { P => { A }, _ => B }`, where a missing
    /// `else` is `()`.
    fn if_let(&mut self, span: Span) -> Result<Expr> {
        let (pat, scrut) = self.let_head()?;
        let then = self.block()?;
        if self.at(&Tok::Semi) && self.peek_at(1) == &Tok::Else {
            self.bump();
        }
        let else_ = if self.eat(&Tok::Else) {
            if self.at(&Tok::If) {
                self.if_expr()?
            } else {
                let b = self.block()?;
                Expr {
                    span: b.span,
                    kind: ExprKind::Block(b),
                }
            }
        } else {
            Expr {
                span,
                kind: ExprKind::Unit,
            }
        };
        let tspan = then.span;
        Ok(Expr {
            span,
            kind: ExprKind::Match {
                scrut: Box::new(scrut),
                arms: vec![
                    Arm {
                        span: pat.span(),
                        pat,
                        guard: None,
                        body: Expr {
                            span: tspan,
                            kind: ExprKind::Block(then),
                        },
                    },
                    Arm {
                        pat: Pattern::Wild(span),
                        guard: None,
                        span: else_.span,
                        body: else_,
                    },
                ],
                if_let: true,
            },
        })
    }

    /// Whether `[` after `e` opens type arguments, as in `Page[User].from_json(j)`: `e` is a
    /// capitalized name, the brackets hold types followed by `].name`, and they are not an
    /// index (a comma, or a single argument that is capitalized or a type form).
    fn type_app_ahead(&mut self, e: &Expr) -> bool {
        let ExprKind::Ident(n) = &e.kind else {
            return false;
        };
        if !n.starts_with(|c: char| c.is_ascii_uppercase()) {
            return false;
        }
        let start = self.pos;
        self.bump();
        let mut args = Vec::new();
        let ok = loop {
            match self.type_expr() {
                Ok(t) => args.push(t),
                Err(_) => break false,
            }
            if !self.eat(&Tok::Comma) {
                break self.eat(&Tok::RBracket) && self.at(&Tok::Dot);
            }
        };
        self.pos = start;
        ok && (args.len() > 1
            || match &args[0] {
                TypeExpr::Name(t, ..) => t.starts_with(|c: char| c.is_ascii_uppercase()),
                _ => true,
            })
    }

    fn if_expr(&mut self) -> Result<Expr> {
        let span = self.expect(&Tok::If, "`if`")?;
        if self.at(&Tok::Let) {
            return self.if_let(span);
        }
        let cond = self.expr_no_struct()?;
        let then = self.block()?;
        // allow `}` newline `else`
        if self.at(&Tok::Semi) && self.peek_at(1) == &Tok::Else {
            self.bump();
        }
        let else_ = if self.eat(&Tok::Else) {
            if self.at(&Tok::If) {
                Some(Box::new(self.if_expr()?))
            } else {
                let b = self.block()?;
                let sp = b.span;
                Some(Box::new(Expr {
                    span: sp,
                    kind: ExprKind::Block(b),
                }))
            }
        } else {
            None
        };
        Ok(Expr {
            span,
            kind: ExprKind::If {
                cond: Box::new(cond),
                then,
                else_,
            },
        })
    }

    fn struct_lit(&mut self, name: String, span: Span) -> Result<Expr> {
        self.expect(&Tok::LBrace, "`{`")?;
        let mut fields = Vec::new();
        let mut base = None;
        self.list_sep();
        while !self.at(&Tok::RBrace) {
            if self.eat(&Tok::DotDot) {
                base = Some(Box::new(self.expr()?));
                self.list_sep();
                break;
            }
            let (fname, fspan) = self.ident("field name")?;
            let value = if self.eat(&Tok::Colon) {
                self.expr()?
            } else {
                // shorthand `Point { x, y }`
                Expr {
                    span: fspan,
                    kind: ExprKind::Ident(fname.clone()),
                }
            };
            fields.push((fname, value, fspan));
            if !self.list_sep() {
                break;
            }
        }
        self.expect(&Tok::RBrace, "`}`")?;
        Ok(Expr {
            span,
            kind: ExprKind::StructLit { name, fields, base },
        })
    }

    fn pattern(&mut self) -> Result<Pattern> {
        let span = self.span();
        let first = self.pattern1()?;
        if !self.at(&Tok::Pipe) {
            return Ok(first);
        }
        let mut alts = vec![first];
        while self.eat(&Tok::Pipe) {
            alts.push(self.pattern1()?);
        }
        Ok(Pattern::Or(alts, span))
    }

    fn pattern1(&mut self) -> Result<Pattern> {
        let span = self.span();
        match self.peek().clone() {
            Tok::Underscore => {
                self.bump();
                Ok(Pattern::Wild(span))
            }
            Tok::Int(i) => {
                self.bump();
                Ok(Pattern::Int(i, span))
            }
            Tok::Minus => {
                self.bump();
                match self.bump().tok {
                    Tok::Int(i) => Ok(Pattern::Int(-i, span)),
                    _ => Err(err(span, "E0105", "expected integer after `-` in pattern")),
                }
            }
            Tok::True => {
                self.bump();
                Ok(Pattern::Bool(true, span))
            }
            Tok::False => {
                self.bump();
                Ok(Pattern::Bool(false, span))
            }
            Tok::Str(parts) => {
                self.bump();
                match parts.as_slice() {
                    [RawPart::Lit(s)] => Ok(Pattern::Str(s.clone(), span)),
                    _ => Err(err(span, "E0105", "string patterns cannot interpolate")),
                }
            }
            Tok::LParen => {
                self.bump();
                let mut ps = Vec::new();
                while !self.at(&Tok::RParen) {
                    ps.push(self.pattern()?);
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RParen, "`)`")?;
                // `(A | B)` is grouping
                if ps.len() == 1 && matches!(ps[0], Pattern::Or(..)) {
                    return Ok(ps.pop().unwrap());
                }
                Ok(Pattern::Tuple(ps, span))
            }
            Tok::LBracket => {
                self.bump();
                let mut pre = Vec::new();
                let mut suf = Vec::new();
                let mut rest: Option<Option<String>> = None;
                while !self.at(&Tok::RBracket) {
                    if self.at(&Tok::DotDot) {
                        let sp = self.bump().span;
                        if rest.is_some() {
                            return Err(err(
                                sp,
                                "E0105",
                                "only one `..` is allowed in a slice pattern",
                            ));
                        }
                        let name = match self.peek().clone() {
                            Tok::Ident(n) => {
                                self.bump();
                                Some(n)
                            }
                            _ => None,
                        };
                        rest = Some(name);
                    } else if rest.is_some() {
                        suf.push(self.pattern()?);
                    } else {
                        pre.push(self.pattern()?);
                    }
                    if !self.eat(&Tok::Comma) {
                        break;
                    }
                }
                self.expect(&Tok::RBracket, "`]`")?;
                Ok(Pattern::Slice(pre, rest, suf, span))
            }
            Tok::Ident(name) => {
                self.bump();
                let mut name = name;
                // qualified variant: `Tree.Leaf`, `geo.Shape.Circle`
                while self.at(&Tok::Dot) {
                    self.bump();
                    let (n, _) = self.ident("variant name")?;
                    name = format!("{}.{}", name, n);
                }
                let last = name.rsplit('.').next().unwrap_or(&name).to_string();
                if is_upper(&last) {
                    let mut args = Vec::new();
                    if self.eat(&Tok::LParen) {
                        while !self.at(&Tok::RParen) {
                            if args.is_empty()
                                && self.at(&Tok::DotDot)
                                && self.peek_at(1) == &Tok::RParen
                            {
                                // `Variant(..)`: any fields
                                let sp = self.bump().span;
                                args.push(Pattern::Bind("..".into(), sp));
                                break;
                            }
                            args.push(self.pattern()?);
                            if !self.eat(&Tok::Comma) {
                                break;
                            }
                        }
                        self.expect(&Tok::RParen, "`)`")?;
                    }
                    Ok(Pattern::Variant(name, args, span))
                } else {
                    Ok(Pattern::Bind(name, span))
                }
            }
            _ => Err(self.unexpected("pattern")),
        }
    }
}

/// One element of a destructuring tuple pattern.
enum TuplePat {
    Name(String, Span),
    Nested(Vec<TuplePat>, Span),
}
