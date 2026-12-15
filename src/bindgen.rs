//! `pg bindgen HEADER.h`: PG declarations for a C header.
//!
//! The header goes through the C preprocessor (`cc -E`), and the declarations that come
//! from it (not from the headers it includes) become `unsafe extern fn`s, plain structs
//! and constants. Types map to what can cross the boundary (see SPEC "Foreign
//! functions"): `int` is `Int32`, `int64_t` is `Int`, `double` is `Float`, `const char *`
//! is `Str`, a `const T *` followed by a 64-bit length is `[T]`, `T *` alone is
//! `inout T`, a function pointer followed by a `void *` is a callback, and structs of
//! such scalars cross by value. Anything else is listed as skipped, with the reason.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

#[derive(Clone, Debug, PartialEq)]
enum CType {
    Void,
    Bool,
    /// plain `char`: its signedness depends on the platform
    Char,
    Int {
        bits: u32,
        signed: bool,
    },
    Float(u32),
    Ptr {
        to: Box<CType>,
        to_const: bool,
    },
    Array(Box<CType>),
    Func {
        ret: Box<CType>,
        params: Vec<(Option<String>, CType)>,
        variadic: bool,
    },
    Struct(String),
    Union(String),
    Enum,
    Named(String),
    Unknown(String),
}

#[derive(Clone, Debug)]
enum Op {
    Ptr,
    Array,
    Func(Vec<(Option<String>, CType)>, bool),
}

#[derive(Default)]
struct StructDef {
    fields: Option<Vec<(String, CType)>>,
    /// a field the mapping cannot express (bit-field, array, ...)
    odd: Option<String>,
}

#[derive(Default)]
struct Decls {
    typedefs: HashMap<String, (CType, bool)>,
    structs: HashMap<String, StructDef>,
    /// in the order they appear in the target header
    fns: Vec<(String, CType, String)>,
    consts: Vec<(String, i64)>,
    skipped: Vec<(String, String)>,
    seen: HashSet<String>,
}

struct Tok {
    text: String,
    target: bool,
}

struct Parser<'a> {
    toks: &'a [Tok],
    i: usize,
    d: &'a mut Decls,
}

fn is_ident(s: &str) -> bool {
    s.chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
}

const QUALIFIERS: &[&str] = &[
    "const",
    "volatile",
    "restrict",
    "__restrict",
    "__restrict__",
    "_Atomic",
    "__const",
    "_Nonnull",
    "_Nullable",
    "__unaligned",
];
const STORAGE: &[&str] = &[
    "typedef",
    "extern",
    "static",
    "inline",
    "__inline",
    "__inline__",
    "_Noreturn",
    "register",
    "auto",
    "__extension__",
    "_Thread_local",
    "__thread",
];
const TYPE_WORDS: &[&str] = &[
    "void",
    "char",
    "short",
    "int",
    "long",
    "signed",
    "__signed__",
    "unsigned",
    "float",
    "double",
    "_Bool",
    "_Complex",
    "__int128",
    "_Float128",
    "_Float16",
    "_Float32",
    "_Float64",
    "__float128",
];

impl<'a> Parser<'a> {
    fn peek(&self) -> &str {
        self.toks.get(self.i).map(|t| t.text.as_str()).unwrap_or("")
    }
    fn peek_at(&self, k: usize) -> &str {
        self.toks
            .get(self.i + k)
            .map(|t| t.text.as_str())
            .unwrap_or("")
    }
    fn next(&mut self) -> String {
        let t = self.peek().to_string();
        self.i += 1;
        t
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.peek() == s {
            self.i += 1;
            true
        } else {
            false
        }
    }
    fn at_end(&self) -> bool {
        self.i >= self.toks.len()
    }
    /// Skips a balanced `(...)`, `[...]` or `{...}` starting at the current token.
    fn skip_group(&mut self) {
        let (open, close) = match self.peek() {
            "(" => ("(", ")"),
            "[" => ("[", "]"),
            "{" => ("{", "}"),
            _ => return,
        };
        let mut depth = 0;
        while !self.at_end() {
            let t = self.next();
            if t == open {
                depth += 1;
            } else if t == close {
                depth -= 1;
                if depth == 0 {
                    return;
                }
            }
        }
    }
    fn skip_attributes(&mut self) {
        loop {
            match self.peek() {
                "__attribute__" | "__attribute" | "__declspec" | "__asm__" | "__asm" | "asm"
                | "_Alignas" | "__nonnull" | "__wur" | "__THROW" => {
                    self.i += 1;
                    if self.peek() == "(" {
                        self.skip_group();
                    }
                }
                _ => return,
            }
        }
    }

    /// Declaration specifiers: the base type, whether it is const, and whether this
    /// is a typedef / a static or inline (not linkable) declaration.
    fn specifiers(&mut self) -> (CType, bool, bool, bool) {
        let mut words: Vec<String> = vec![];
        let mut ty: Option<CType> = None;
        let (mut is_const, mut typedef, mut local) = (false, false, false);
        loop {
            self.skip_attributes();
            let t = self.peek().to_string();
            if QUALIFIERS.contains(&t.as_str()) {
                is_const |= t == "const" || t == "__const";
                self.i += 1;
            } else if STORAGE.contains(&t.as_str()) {
                typedef |= t == "typedef";
                local |= t == "static" || t.contains("inline");
                self.i += 1;
            } else if TYPE_WORDS.contains(&t.as_str()) {
                words.push(t);
                self.i += 1;
            } else if t == "struct" || t == "union" || t == "enum" {
                self.i += 1;
                self.skip_attributes();
                let name = if is_ident(self.peek()) && self.peek() != "{" {
                    Some(self.next())
                } else {
                    None
                };
                self.skip_attributes();
                let tag = name
                    .clone()
                    .unwrap_or_else(|| format!("<anonymous {}>", self.i));
                if self.peek() == "{" {
                    if t == "enum" {
                        self.enum_body();
                    } else {
                        self.struct_body(&tag, t == "union");
                    }
                }
                ty = Some(match t.as_str() {
                    "struct" => CType::Struct(tag),
                    "union" => CType::Union(tag),
                    _ => CType::Enum,
                });
            } else if ty.is_none()
                && words.is_empty()
                && is_ident(&t)
                && (self.d.typedefs.contains_key(&t) || t.starts_with("__builtin_"))
            {
                ty = Some(CType::Named(t));
                self.i += 1;
            } else {
                break;
            }
        }
        let base = ty.unwrap_or_else(|| words_type(&words));
        (base, is_const, typedef, local)
    }

    fn struct_body(&mut self, tag: &str, union: bool) {
        self.i += 1; // {
        let mut fields = vec![];
        let mut odd = if union {
            Some("a union".to_string())
        } else {
            None
        };
        while !self.at_end() && self.peek() != "}" {
            let (base, _, _, _) = self.specifiers();
            loop {
                let (name, ops) = self.declarator();
                let ty = apply(base.clone(), &ops);
                if self.eat(":") {
                    // bit-field
                    while !matches!(self.peek(), "," | ";" | "}" | "") {
                        self.i += 1;
                    }
                    odd.get_or_insert_with(|| "a bit-field".into());
                }
                self.skip_attributes();
                match name {
                    Some(n) => fields.push((n, ty)),
                    None => {
                        odd.get_or_insert_with(|| "an anonymous member".into());
                    }
                }
                if !self.eat(",") {
                    break;
                }
            }
            if !self.eat(";") {
                // something this parser does not follow: skip to the end of the member
                while !matches!(self.peek(), ";" | "}" | "") {
                    self.skip_group_or_one();
                }
                self.eat(";");
            }
        }
        self.eat("}");
        let def = self.d.structs.entry(tag.to_string()).or_default();
        def.fields = Some(fields);
        def.odd = odd;
    }

    fn skip_group_or_one(&mut self) {
        if matches!(self.peek(), "(" | "[" | "{") {
            self.skip_group();
        } else {
            self.i += 1;
        }
    }

    fn enum_body(&mut self) {
        let target = self.toks.get(self.i).is_some_and(|t| t.target);
        self.i += 1; // {
        let mut next: Option<i64> = Some(0);
        let mut known: HashMap<String, i64> = self.d.consts.iter().cloned().collect();
        while !self.at_end() && self.peek() != "}" {
            let name = self.next();
            self.skip_attributes();
            let mut value = next;
            if self.eat("=") {
                let start = self.i;
                let mut depth = 0;
                while !self.at_end() {
                    match self.peek() {
                        "(" => depth += 1,
                        ")" => depth -= 1,
                        "," | "}" if depth == 0 => break,
                        _ => {}
                    }
                    self.i += 1;
                }
                let expr: Vec<&str> = self.toks[start..self.i]
                    .iter()
                    .map(|t| t.text.as_str())
                    .collect();
                value = eval(&expr, &known);
            }
            if let Some(v) = value {
                known.insert(name.clone(), v);
                if target && is_ident(&name) {
                    self.d.consts.push((name.clone(), v));
                }
            } else if target {
                self.d
                    .skipped
                    .push((name.clone(), "its value is not a plain constant".into()));
            }
            next = value.and_then(|v| v.checked_add(1));
            if !self.eat(",") {
                break;
            }
        }
        self.eat("}");
    }

    /// A (possibly abstract) declarator: the name and the type operations, in the order
    /// they apply to the base type.
    fn declarator(&mut self) -> (Option<String>, Vec<Op>) {
        let mut ptrs = 0;
        loop {
            self.skip_attributes();
            if self.eat("*") || self.eat("^") {
                ptrs += 1;
            } else if QUALIFIERS.contains(&self.peek()) {
                self.i += 1;
            } else {
                break;
            }
        }
        let mut name = None;
        let mut inner = vec![];
        if self.peek() == "(" && matches!(self.peek_at(1), "*" | "^" | "(" | "__attribute__") {
            self.i += 1;
            let (n, ops) = self.declarator();
            name = n;
            inner = ops;
            self.eat(")");
        } else if is_ident(self.peek())
            && !QUALIFIERS.contains(&self.peek())
            && !self.d.typedefs.contains_key(self.peek())
            && !TYPE_WORDS.contains(&self.peek())
        {
            name = Some(self.next());
        }
        let mut suffixes = vec![];
        loop {
            self.skip_attributes();
            if self.peek() == "[" {
                self.skip_group();
                suffixes.push(Op::Array);
            } else if self.peek() == "(" {
                self.i += 1;
                let (params, variadic) = self.params();
                suffixes.push(Op::Func(params, variadic));
            } else {
                break;
            }
        }
        let mut ops: Vec<Op> = (0..ptrs).map(|_| Op::Ptr).collect();
        ops.extend(suffixes.into_iter().rev());
        ops.extend(inner);
        (name, ops)
    }

    /// Parameters after `(`, up to and including `)`.
    fn params(&mut self) -> (Vec<(Option<String>, CType)>, bool) {
        let mut ps = vec![];
        let mut variadic = false;
        if self.eat(")") {
            return (ps, false);
        }
        loop {
            if self.eat("...") {
                variadic = true;
            } else {
                let (base, is_const, _, _) = self.specifiers();
                let (name, ops) = self.declarator();
                let ty = apply_const(base, is_const, &ops);
                ps.push((name, ty));
            }
            if !self.eat(",") {
                break;
            }
        }
        while !self.at_end() && !self.eat(")") {
            self.skip_group_or_one();
        }
        // `(void)` is no parameters
        if ps.len() == 1 && ps[0].0.is_none() && ps[0].1 == CType::Void {
            ps.clear();
        }
        (ps, variadic)
    }

    fn top_level(&mut self) {
        while !self.at_end() {
            let start = self.i;
            let target = self.toks[self.i].target;
            if self.eat(";") {
                continue;
            }
            let (base, is_const, typedef, local) = self.specifiers();
            if self.i == start {
                // not a declaration this parser knows: skip one token
                self.skip_group_or_one();
                continue;
            }
            let mut body = false;
            loop {
                let (name, ops) = self.declarator();
                self.skip_attributes();
                let ty = apply_const(base.clone(), is_const, &ops);
                if self.peek() == "{" {
                    // a function definition (static inline in a header): not linkable
                    self.skip_group();
                    if target && let Some(n) = &name {
                        self.d
                            .skipped
                            .push((n.clone(), "it is defined in the header (inline)".into()));
                    }
                    body = true;
                    break;
                }
                if self.eat("=") {
                    while !matches!(self.peek(), "," | ";" | "") {
                        self.skip_group_or_one();
                    }
                }
                if let Some(n) = name {
                    if typedef {
                        self.d.typedefs.insert(n, (ty, is_const));
                    } else if target && matches!(ty, CType::Func { .. }) && !local {
                        let proto: Vec<&str> = self.toks[start..self.i]
                            .iter()
                            .map(|t| t.text.as_str())
                            .collect();
                        if self.d.seen.insert(n.clone()) {
                            self.d.fns.push((n, ty, c_text(&proto)));
                        }
                    } else if target
                        && !local
                        && !n.starts_with("__")
                        && !matches!(ty, CType::Func { .. })
                    {
                        self.d
                            .skipped
                            .push((n, "a global variable (only functions can be bound)".into()));
                    }
                }
                if !self.eat(",") {
                    break;
                }
            }
            if !body && !self.eat(";") {
                while !self.at_end() && !self.eat(";") {
                    self.skip_group_or_one();
                }
            }
        }
    }
}

/// C tokens joined back into readable C, without storage classes and attributes.
fn c_text(toks: &[&str]) -> String {
    let word = |t: &str| {
        t.chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
    };
    let mut s = String::new();
    let mut prev = "";
    let mut k = 0;
    while k < toks.len() {
        let t = toks[k];
        if matches!(
            t,
            "__attribute__" | "__attribute" | "__asm__" | "__asm" | "__declspec"
        ) {
            // skip the balanced group that follows
            let mut depth = 0;
            k += 1;
            while k < toks.len() {
                match toks[k] {
                    "(" => depth += 1,
                    ")" => {
                        depth -= 1;
                        if depth == 0 {
                            k += 1;
                            break;
                        }
                    }
                    _ => {}
                }
                k += 1;
            }
            continue;
        }
        if matches!(
            t,
            "extern"
                | "__extension__"
                | "__restrict"
                | "__restrict__"
                | "restrict"
                | "__wur"
                | "__THROW"
                | ";"
        ) {
            k += 1;
            continue;
        }
        if !s.is_empty() && ((word(prev) && word(t)) || prev == "," || (t == "*" && word(prev))) {
            s.push(' ');
        }
        s.push_str(t);
        prev = t;
        k += 1;
    }
    s
}

fn words_type(w: &[String]) -> CType {
    let has = |x: &str| w.iter().any(|a| a == x);
    let longs = w.iter().filter(|a| *a == "long").count();
    let signed = !has("unsigned");
    if w.is_empty() {
        return CType::Int {
            bits: 32,
            signed: true,
        }; // implicit int
    }
    if has("_Complex")
        || has("__int128")
        || w.iter()
            .any(|a| a.starts_with("_Float") || a == "__float128")
    {
        return CType::Unknown(w.join(" "));
    }
    if has("void") {
        return CType::Void;
    }
    if has("_Bool") {
        return CType::Bool;
    }
    if has("float") {
        return CType::Float(32);
    }
    if has("double") {
        return if longs > 0 {
            CType::Unknown("long double".into())
        } else {
            CType::Float(64)
        };
    }
    if has("char") {
        return if has("signed") || has("__signed__") || has("unsigned") {
            CType::Int { bits: 8, signed }
        } else {
            CType::Char
        };
    }
    if has("short") {
        return CType::Int { bits: 16, signed };
    }
    match longs {
        0 => CType::Int { bits: 32, signed },
        // `long` is 32 bits on Windows
        1 => CType::Int {
            bits: if cfg!(windows) { 32 } else { 64 },
            signed,
        },
        _ => CType::Int { bits: 64, signed },
    }
}

fn apply(base: CType, ops: &[Op]) -> CType {
    apply_const(base, false, ops)
}

fn apply_const(base: CType, is_const: bool, ops: &[Op]) -> CType {
    let mut t = base;
    let mut pointee_const = is_const;
    for op in ops {
        t = match op {
            Op::Ptr => CType::Ptr {
                to: Box::new(t),
                to_const: pointee_const,
            },
            Op::Array => CType::Array(Box::new(t)),
            Op::Func(ps, v) => CType::Func {
                ret: Box::new(t),
                params: ps.clone(),
                variadic: *v,
            },
        };
        pointee_const = false;
    }
    t
}

/// A small constant-expression evaluator for enumerator values.
fn eval(toks: &[&str], known: &HashMap<String, i64>) -> Option<i64> {
    fn lit(s: &str) -> Option<i64> {
        let s = s.trim_end_matches(['u', 'U', 'l', 'L']);
        if let Some(h) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
            i64::from_str_radix(h, 16)
                .ok()
                .or_else(|| u64::from_str_radix(h, 16).ok().map(|v| v as i64))
        } else if s.len() > 1 && s.starts_with('0') && s.chars().all(|c| c.is_ascii_digit()) {
            i64::from_str_radix(&s[1..], 8).ok()
        } else if s.starts_with('\'') && s.ends_with('\'') && s.len() == 3 {
            Some(s.as_bytes()[1] as i64)
        } else {
            s.parse().ok()
        }
    }
    struct E<'a> {
        t: &'a [&'a str],
        i: usize,
        k: &'a HashMap<String, i64>,
    }
    impl E<'_> {
        fn bin(&mut self, level: usize) -> Option<i64> {
            const LEVELS: &[&[&str]] = &[
                &["|"],
                &["^"],
                &["&"],
                &["<<", ">>"],
                &["+", "-"],
                &["*", "/", "%"],
            ];
            if level == LEVELS.len() {
                return self.unary();
            }
            let mut v = self.bin(level + 1)?;
            while let Some(op) = self.t.get(self.i).filter(|o| LEVELS[level].contains(*o)) {
                let op = *op;
                self.i += 1;
                let r = self.bin(level + 1)?;
                v = match op {
                    "|" => v | r,
                    "^" => v ^ r,
                    "&" => v & r,
                    "<<" => v.checked_shl(r as u32)?,
                    ">>" => v.checked_shr(r as u32)?,
                    "+" => v.checked_add(r)?,
                    "-" => v.checked_sub(r)?,
                    "*" => v.checked_mul(r)?,
                    "/" => v.checked_div(r)?,
                    _ => v.checked_rem(r)?,
                };
            }
            Some(v)
        }
        fn unary(&mut self) -> Option<i64> {
            let t = *self.t.get(self.i)?;
            self.i += 1;
            match t {
                "-" => self.unary().map(|v| -v),
                "+" => self.unary(),
                "~" => self.unary().map(|v| !v),
                "(" => {
                    // a cast such as `(int)` is skipped
                    if self.t.get(self.i + 1) == Some(&")")
                        && TYPE_WORDS.contains(self.t.get(self.i)?)
                    {
                        self.i += 2;
                        return self.unary();
                    }
                    let v = self.bin(0)?;
                    (self.t.get(self.i) == Some(&")")).then(|| self.i += 1)?;
                    Some(v)
                }
                _ => lit(t).or_else(|| self.k.get(t).copied()),
            }
        }
    }
    let mut e = E {
        t: toks,
        i: 0,
        k: known,
    };
    let v = e.bin(0)?;
    (e.i == toks.len()).then_some(v)
}

/// Splits preprocessed C into tokens, marking those that come from the target files.
fn tokenize(src: &str, targets: &[PathBuf]) -> Vec<Tok> {
    let mut toks = vec![];
    let mut target = false;
    for line in src.lines() {
        let l = line.trim_start();
        if let Some(rest) = l.strip_prefix('#') {
            // `# 12 "file.h" 1` line markers
            if let Some(q) = rest.find('"') {
                let f = &rest[q + 1..];
                let f = &f[..f.find('"').unwrap_or(f.len())];
                let p = std::fs::canonicalize(f).unwrap_or_else(|_| PathBuf::from(f));
                target = targets.contains(&p);
            }
            continue;
        }
        let b = l.as_bytes();
        let mut i = 0;
        while i < b.len() {
            let c = b[i];
            if c.is_ascii_whitespace() {
                i += 1;
                continue;
            }
            let start = i;
            if c.is_ascii_alphabetic() || c == b'_' {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
            } else if c.is_ascii_digit() {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'.') {
                    i += 1;
                }
            } else if c == b'"' || c == b'\'' {
                i += 1;
                while i < b.len() && b[i] != c {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
            } else if l[i..].starts_with("...") {
                i += 3;
            } else if [
                "<<", ">>", "->", "&&", "||", "==", "!=", "<=", ">=", "++", "--",
            ]
            .iter()
            .any(|p| l[i..].starts_with(p))
            {
                i += 2;
            } else {
                i += 1;
            }
            toks.push(Tok {
                text: l[start..i].to_string(),
                target,
            });
        }
    }
    toks
}

/// `#define NAME number` lines of the target headers.
fn macro_consts(text: &str) -> Vec<(String, i64)> {
    let mut out = vec![];
    let known = HashMap::new();
    for line in text.lines() {
        let l = line.trim_start();
        let Some(rest) = l.strip_prefix('#') else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(def) = rest.strip_prefix("define") else {
            continue;
        };
        let def = def.trim();
        let name_end = def
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(def.len());
        let (name, value) = def.split_at(name_end);
        if name.is_empty() || value.starts_with('(') {
            continue; // function-like macro
        }
        let value = value
            .split("//")
            .next()
            .unwrap_or("")
            .split("/*")
            .next()
            .unwrap_or("")
            .trim();
        if value.is_empty() {
            continue;
        }
        let toks: Vec<String> = tokenize(value, &[]).into_iter().map(|t| t.text).collect();
        let refs: Vec<&str> = toks.iter().map(|s| s.as_str()).collect();
        if let Some(v) = eval(&refs, &known) {
            out.push((name.to_string(), v));
        }
    }
    out
}

const PG_KEYWORDS: &[&str] = &[
    "fn",
    "let",
    "var",
    "if",
    "else",
    "while",
    "for",
    "in",
    "match",
    "return",
    "break",
    "continue",
    "struct",
    "type",
    "const",
    "where",
    "enum",
    "impl",
    "trait",
    "test",
    "import",
    "as",
    "pub",
    "requires",
    "ensures",
    "invariant",
    "forall",
    "exists",
    "extern",
    "unsafe",
    "inout",
    "true",
    "false",
    "result",
    "self",
    "_",
];

fn pg_ident(s: &str) -> String {
    if PG_KEYWORDS.contains(&s) {
        format!("{}_", s)
    } else {
        s.to_string()
    }
}

fn type_name(c: &str) -> String {
    let base = c.strip_suffix("_t").unwrap_or(c).trim_start_matches('_');
    let mut out = String::new();
    let mut up = true;
    for ch in base.chars() {
        if ch == '_' {
            up = true;
        } else if up {
            out.extend(ch.to_uppercase());
            up = false;
        } else {
            out.push(ch);
        }
    }
    if out.is_empty() {
        "CStruct".into()
    } else {
        out
    }
}

struct Emit<'a> {
    d: &'a Decls,
    /// generating for WebAssembly, where argument widths must match exactly
    wasm: bool,
    structs: Vec<String>,
    struct_names: HashMap<String, String>,
}

impl Emit<'_> {
    /// Follows typedefs; a typedef of an anonymous struct names it.
    fn resolve(&self, t: &CType) -> CType {
        let mut t = t.clone();
        let mut name: Option<String> = None;
        for _ in 0..32 {
            match &t {
                CType::Named(n) => {
                    // well-known typedefs keep their meaning even when the system defines
                    // them through compiler built-ins
                    if let Some(k) = known_typedef(n) {
                        return k;
                    }
                    match self.d.typedefs.get(n) {
                        Some((u, _)) => {
                            name.get_or_insert(n.clone());
                            t = u.clone();
                        }
                        None => return CType::Unknown(n.clone()),
                    }
                }
                CType::Struct(tag) if tag.starts_with("<anonymous") => {
                    if let Some(n) = &name {
                        return CType::Struct(format!("{}\u{0}{}", tag, n));
                    }
                    return t;
                }
                _ => return t,
            }
        }
        t
    }

    fn scalar(&self, t: &CType) -> Result<String, String> {
        match self.resolve(t) {
            CType::Bool => Ok("Bool".into()),
            CType::Char => Ok("Int8".into()),
            CType::Enum => Ok("Int32".into()),
            // PG has no unsigned 64-bit type: `size_t` and `uint64_t` are Int (same bits)
            CType::Int { bits: 64, .. } => Ok("Int".into()),
            CType::Int { bits, signed } => {
                Ok(format!("{}Int{}", if signed { "" } else { "U" }, bits))
            }
            CType::Float(64) => Ok("Float".into()),
            CType::Float(_) => Err("`float` has no PG type (only `double` crosses)".into()),
            other => Err(format!("`{}` is not a number", show(&other))),
        }
    }

    fn struct_ty(&mut self, tag: &str, depth: usize) -> Result<String, String> {
        let (tag, alias) = match tag.split_once('\u{0}') {
            Some((t, a)) => (t.to_string(), Some(a.to_string())),
            None => (tag.to_string(), None),
        };
        if let Some(n) = self.struct_names.get(&tag) {
            return Ok(n.clone());
        }
        let shown = alias.clone().unwrap_or(tag.clone());
        let def = self.d.structs.get(&tag).ok_or(format!(
            "struct `{}` is opaque (its fields are not in the header)",
            shown
        ))?;
        let fields = def
            .fields
            .as_ref()
            .ok_or(format!("struct `{}` is opaque", shown))?;
        if let Some(o) = &def.odd {
            return Err(format!("struct `{}` has {}", shown, o));
        }
        if depth > 8 {
            return Err("structs nest too deeply".into());
        }
        let mut lines = vec![];
        for (f, ft) in fields {
            let t = match self.resolve(ft) {
                CType::Struct(s) => self.struct_ty(&s, depth + 1)?,
                other => self
                    .scalar(&other)
                    .map_err(|e| format!("field `{}.{}`: {}", shown, f, e))?,
            };
            lines.push(format!("    {}: {},", pg_ident(f), t));
        }
        if lines.is_empty() {
            return Err(format!("struct `{}` has no fields", shown));
        }
        let mut name = type_name(&shown);
        while self.struct_names.values().any(|v| *v == name) {
            name.push('_');
        }
        self.struct_names.insert(tag, name.clone());
        self.structs.push(format!(
            "/// C `{}`\npub struct {} {{\n{}\n}}\n",
            shown,
            name,
            lines.join("\n")
        ));
        Ok(name)
    }

    /// A value parameter or result of type t (not a pointer pair).
    fn value(&mut self, t: &CType, ret: bool) -> Result<Option<String>, String> {
        match self.resolve(t) {
            CType::Void if ret => Ok(None),
            CType::Struct(s) => self.struct_ty(&s, 0).map(Some),
            CType::Union(_) => Err("unions cannot cross".into()),
            CType::Ptr { to, to_const } if matches!(self.resolve(&to), CType::Char) => {
                if to_const || ret {
                    Ok(Some("Str".into()))
                } else {
                    Err("`char *` may be written by C: only `const char *` is Str".into())
                }
            }
            // any other pointer is an opaque handle
            CType::Ptr { .. } => Ok(Some("CPtr".into())),
            other => self.scalar(&other).map(Some),
        }
    }

    /// A length after a pointer. PG passes array lengths as `int64_t`; a 32-bit length
    /// takes the low half of the same register on the 64-bit ABIs (not on WebAssembly).
    fn is_len(&self, t: &CType) -> bool {
        matches!(self.resolve(t), CType::Int { bits: 64, .. })
            || !self.wasm && matches!(self.resolve(t), CType::Int { bits: 32, .. })
    }

    fn function(&mut self, name: &str, t: &CType) -> Result<String, String> {
        let CType::Func {
            ret,
            params,
            variadic,
        } = t
        else {
            unreachable!()
        };
        if *variadic {
            return Err("variadic functions cannot be bound".into());
        }
        let mut out = vec![];
        let mut k = 0;
        while k < params.len() {
            let (pname, pt) = &params[k];
            let pname = pg_ident(pname.as_deref().unwrap_or(&format!("a{}", k)));
            let next = params.get(k + 1).map(|p| &p.1);
            match self.resolve(pt) {
                // callback: R (*f)(void *, A...) followed by void *ctx
                CType::Ptr { to, .. } if matches!(self.resolve(&to), CType::Func { .. }) => {
                    let CType::Func {
                        ret: fr,
                        params: fps,
                        variadic: fv,
                    } = self.resolve(&to)
                    else {
                        unreachable!()
                    };
                    let ctx_first = fps.first().is_some_and(|p| self.is_void_ptr(&p.1));
                    let ctx_next = next.is_some_and(|n| self.is_void_ptr(n));
                    if fv || !ctx_first || !ctx_next {
                        return Err(format!(
                            "parameter `{}`: a callback must take a `void *` context first and be followed by that `void *`",
                            pname
                        ));
                    }
                    let mut args = vec![];
                    for (_, a) in &fps[1..] {
                        args.push(
                            self.scalar(a)
                                .map_err(|e| format!("callback `{}`: {}", pname, e))?,
                        );
                    }
                    let r = match self.resolve(&fr) {
                        CType::Void => String::new(),
                        other => format!(
                            " -> {}",
                            self.scalar(&other)
                                .map_err(|e| format!("callback `{}`: {}", pname, e))?
                        ),
                    };
                    out.push(format!("{}: fn({}){}", pname, args.join(", "), r));
                    k += 2;
                }
                // array: T *p followed by a 64-bit length
                CType::Ptr { to, to_const }
                    if !matches!(self.resolve(&to), CType::Char | CType::Void)
                        && self.scalar(&to).is_ok()
                        && next.is_some_and(|n| self.is_len(n)) =>
                {
                    let e = self.scalar(&to)?;
                    if to_const {
                        out.push(format!("{}: [{}]", pname, e));
                    } else if e == "Float" || e.starts_with("Int") || e.starts_with("UInt") {
                        // Int, Float and the fixed-width integers (`uint8_t *buf` + length:
                        // a byte buffer C fills)
                        out.push(format!("inout {}: [{}]", pname, e));
                    } else {
                        return Err(format!(
                            "parameter `{}`: C may write to it; only arrays of Int, Float or a fixed-width integer type can be inout",
                            pname
                        ));
                    }
                    k += 2;
                }
                // a single variable C may change
                CType::Ptr {
                    to,
                    to_const: false,
                } if matches!(self.scalar(&to).as_deref(), Ok("Int" | "Float" | "Bool")) => {
                    out.push(format!("inout {}: {}", pname, self.scalar(&to)?));
                    k += 1;
                }
                // `T **`: C hands back a pointer through it
                CType::Ptr {
                    to,
                    to_const: false,
                } if matches!(self.resolve(&to), CType::Ptr { .. }) => {
                    out.push(format!("inout {}: CPtr", pname));
                    k += 1;
                }
                other => {
                    let t = self
                        .value(&other, false)
                        .map_err(|e| format!("parameter `{}`: {}", pname, e))?;
                    out.push(format!("{}: {}", pname, t.unwrap_or_default()));
                    k += 1;
                }
            }
        }
        let r = match self
            .value(ret, true)
            .map_err(|e| format!("result: {}", e))?
        {
            Some(r) => format!(" -> {}", r),
            None => String::new(),
        };
        Ok(format!(
            "pub unsafe extern fn {}({}){} = \"{}\"",
            pg_ident(name),
            out.join(", "),
            r,
            name
        ))
    }

    fn is_void_ptr(&self, t: &CType) -> bool {
        matches!(self.resolve(t), CType::Ptr { to, .. } if self.resolve(&to) == CType::Void)
    }
}

fn known_typedef(n: &str) -> Option<CType> {
    let int = |bits, signed| Some(CType::Int { bits, signed });
    match n {
        "int8_t" => int(8, true),
        "int16_t" => int(16, true),
        "int32_t" => int(32, true),
        "int64_t" | "ssize_t" | "ptrdiff_t" | "intptr_t" | "intmax_t" | "off_t" => int(64, true),
        "uint8_t" => int(8, false),
        "uint16_t" => int(16, false),
        "uint32_t" => int(32, false),
        "uint64_t" | "size_t" | "uintptr_t" | "uintmax_t" => int(64, false),
        "bool" => Some(CType::Bool),
        _ => None,
    }
}

fn show(t: &CType) -> String {
    match t {
        CType::Void => "void".into(),
        CType::Bool => "bool".into(),
        CType::Char => "char".into(),
        CType::Int { bits, signed } => format!("{}int{}_t", if *signed { "" } else { "u" }, bits),
        CType::Float(32) => "float".into(),
        CType::Float(_) => "double".into(),
        CType::Ptr { to, to_const } => {
            format!("{}{} *", if *to_const { "const " } else { "" }, show(to))
        }
        CType::Array(t) => format!("{}[]", show(t)),
        CType::Func { .. } => "a function".into(),
        CType::Struct(s) | CType::Union(s) => s.split('\u{0}').last().unwrap_or(s).to_string(),
        CType::Enum => "enum".into(),
        CType::Named(n) | CType::Unknown(n) => n.clone(),
    }
}

pub fn run(args: &[String]) -> ExitCode {
    let mut header: Option<String> = None;
    let mut also: Vec<String> = vec![];
    let mut cflags: Vec<String> = vec![];
    let mut out: Option<String> = None;
    let mut wasm = false;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        match a.as_str() {
            "-o" => {
                i += 1;
                out = args.get(i).cloned();
            }
            "--wasm" => wasm = true,
            "--also" => {
                i += 1;
                also.extend(args.get(i).cloned());
            }
            _ if a.starts_with("-I") || a.starts_with("-D") || a.starts_with("-U") => {
                cflags.push(a.clone())
            }
            _ if header.is_none() && !a.starts_with('-') => header = Some(a.clone()),
            _ => {
                eprintln!(
                    "usage: pg bindgen HEADER.h [-o OUT.pg] [-IDIR] [-DNAME[=V]] [--also OTHER.h] [--wasm]"
                );
                return ExitCode::from(2);
            }
        }
        i += 1;
    }
    let Some(header) = header else {
        eprintln!(
            "usage: pg bindgen HEADER.h [-o OUT.pg] [-IDIR] [-DNAME[=V]] [--also OTHER.h] [--wasm]"
        );
        return ExitCode::from(2);
    };
    match generate(&header, &also, &cflags, wasm) {
        Ok(text) => {
            match out {
                Some(o) => {
                    if let Err(e) = std::fs::write(&o, &text) {
                        eprintln!("error: cannot write {}: {}", o, e);
                        return ExitCode::from(1);
                    }
                }
                None => print!("{}", text),
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {}", e);
            ExitCode::from(1)
        }
    }
}

pub fn generate(
    header: &str,
    also: &[String],
    cflags: &[String],
    wasm: bool,
) -> Result<String, String> {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let mut targets = vec![];
    for h in std::iter::once(&header.to_string()).chain(also.iter()) {
        targets.push(std::fs::canonicalize(h).map_err(|e| format!("cannot read {}: {}", h, e))?);
    }
    let pre = Command::new(&cc)
        .args(["-E", "-std=gnu11", "-x", "c"])
        .args(cflags)
        .arg(header)
        .output()
        .map_err(|e| format!("cannot run the C preprocessor `{}`: {}", cc, e))?;
    if !pre.status.success() {
        return Err(format!(
            "the C preprocessor failed:\n{}",
            String::from_utf8_lossy(&pre.stderr).trim_end()
        ));
    }
    let src = String::from_utf8_lossy(&pre.stdout);
    let toks = tokenize(&src, &targets);
    let mut d = Decls::default();
    Parser {
        toks: &toks,
        i: 0,
        d: &mut d,
    }
    .top_level();
    let mut consts = d.consts.clone();
    for t in &targets {
        let text = std::fs::read_to_string(t).unwrap_or_default();
        for (n, v) in macro_consts(&text) {
            if !consts.iter().any(|(m, _)| *m == n) {
                consts.push((n, v));
            }
        }
    }
    let mut e = Emit {
        d: &d,
        wasm,
        structs: vec![],
        struct_names: HashMap::new(),
    };
    let mut fns = vec![];
    let mut skipped = d.skipped.clone();
    for (name, ty, proto) in &d.fns {
        if name.starts_with("__") {
            continue; // the C library's internals
        }
        match e.function(name, ty) {
            Ok(f) => fns.push(format!("/// `{}`\n{}\n", proto, f)),
            Err(why) => skipped.push((name.clone(), why)),
        }
    }
    let file = Path::new(header)
        .file_name()
        .map(|f| f.to_string_lossy().to_string())
        .unwrap_or_default();
    let mut s = String::new();
    let _ = writeln!(s, "// Generated by `pg bindgen {}`.", file);
    let _ = writeln!(
        s,
        "// These are unsafe declarations: check them against the C library before use."
    );
    let _ = writeln!(
        s,
        "// Link the library with `--link`, e.g. `pg run --link -lNAME main.pg`."
    );
    if cfg!(windows) {
        let _ = writeln!(s, "// Generated on Windows, where C `long` is 32 bits.");
    }
    s.push('\n');
    for (n, v) in &consts {
        if is_ident(n) && !n.starts_with("__") {
            let _ = writeln!(s, "pub const {}: Int = {}", pg_ident(n), v);
        }
    }
    if !consts.is_empty() {
        s.push('\n');
    }
    for st in &e.structs {
        s.push_str(st);
        s.push('\n');
    }
    for f in &fns {
        s.push_str(f);
        s.push('\n');
    }
    if !skipped.is_empty() {
        let _ = writeln!(s, "// Not bound:");
        for (n, why) in &skipped {
            let _ = writeln!(s, "//   {}: {}", n, why);
        }
    }
    Ok(s.trim_end().to_string() + "\n")
}
