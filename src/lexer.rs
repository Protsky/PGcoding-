//! Lexer with Go-style automatic semicolon insertion.
//!
//! A newline ends a statement when the previous token can end one (identifier,
//! literal, `)`, `]`, `}`, `?`, `return`, `break`, `continue`) and we are not
//! inside `(...)` or `[...]`. A line that starts with `.` continues the previous one.

use crate::ast::Span;
use crate::diag::{Result, err};

#[derive(Debug, Clone, PartialEq)]
pub enum RawPart {
    Lit(String),
    Expr(String, Span),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Ident(String),
    Int(i64),
    Float(f64),
    Str(Vec<RawPart>),
    // keywords
    Fn,
    Let,
    Var,
    If,
    Else,
    While,
    For,
    In,
    Match,
    Return,
    Break,
    Continue,
    Struct,
    Enum,
    Type,
    Where,
    Const,
    Impl,
    Trait,
    Test,
    Import,
    As,
    Pub,
    Requires,
    Ensures,
    Invariant,
    Decreases,
    Lemma,
    Forall,
    Exists,
    Extern,
    Unsafe,
    Inout,
    True,
    False,
    // punctuation
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Semi,
    Dot,
    DotDot,
    DotDotEq,
    Arrow,
    FatArrow,
    Question,
    At,
    Amp,
    Pipe,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Eq,
    EqEq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    AndAnd,
    OrOr,
    Caret,
    Shl,
    Shr,
    Bang,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    Underscore,
    Eof,
}

impl Tok {
    pub fn describe(&self) -> String {
        match self {
            Tok::Ident(s) => format!("identifier `{}`", s),
            Tok::Int(i) => format!("integer `{}`", i),
            Tok::Float(f) => format!("float `{}`", f),
            Tok::Str(_) => "string literal".into(),
            Tok::Semi => "end of statement".into(),
            Tok::Eof => "end of file".into(),
            other => format!("`{}`", tok_text(other)),
        }
    }
}

pub fn tok_text(t: &Tok) -> &'static str {
    match t {
        Tok::Fn => "fn",
        Tok::Let => "let",
        Tok::Var => "var",
        Tok::If => "if",
        Tok::Else => "else",
        Tok::While => "while",
        Tok::For => "for",
        Tok::In => "in",
        Tok::Match => "match",
        Tok::Return => "return",
        Tok::Break => "break",
        Tok::Continue => "continue",
        Tok::Struct => "struct",
        Tok::Enum => "enum",
        Tok::Impl => "impl",
        Tok::Trait => "trait",
        Tok::Test => "test",
        Tok::Import => "import",
        Tok::As => "as",
        Tok::Pub => "pub",
        Tok::Requires => "requires",
        Tok::Ensures => "ensures",
        Tok::Invariant => "invariant",
        Tok::Decreases => "decreases",
        Tok::Lemma => "lemma",
        Tok::Forall => "forall",
        Tok::Exists => "exists",
        Tok::Extern => "extern",
        Tok::Unsafe => "unsafe",
        Tok::Inout => "inout",
        Tok::True => "true",
        Tok::False => "false",
        Tok::LParen => "(",
        Tok::RParen => ")",
        Tok::LBrace => "{",
        Tok::RBrace => "}",
        Tok::LBracket => "[",
        Tok::RBracket => "]",
        Tok::Comma => ",",
        Tok::Colon => ":",
        Tok::Semi => ";",
        Tok::Dot => ".",
        Tok::DotDot => "..",
        Tok::DotDotEq => "..=",
        Tok::Arrow => "->",
        Tok::FatArrow => "=>",
        Tok::Question => "?",
        Tok::Amp => "&",
        Tok::Pipe => "|",
        Tok::Plus => "+",
        Tok::Minus => "-",
        Tok::Star => "*",
        Tok::Slash => "/",
        Tok::Percent => "%",
        Tok::Eq => "=",
        Tok::EqEq => "==",
        Tok::Ne => "!=",
        Tok::Lt => "<",
        Tok::Le => "<=",
        Tok::Gt => ">",
        Tok::Ge => ">=",
        Tok::AndAnd => "&&",
        Tok::Caret => "^",
        Tok::Shl => "<<",
        Tok::Shr => ">>",
        Tok::OrOr => "||",
        Tok::Bang => "!",
        Tok::PlusEq => "+=",
        Tok::MinusEq => "-=",
        Tok::StarEq => "*=",
        Tok::SlashEq => "/=",
        Tok::PercentEq => "%=",
        Tok::Underscore => "_",
        _ => "?",
    }
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
    /// Doc comment (`/// ...`) lines immediately preceding this token.
    pub doc: String,
}

fn keyword(s: &str) -> Option<Tok> {
    Some(match s {
        "fn" => Tok::Fn,
        "let" => Tok::Let,
        "var" => Tok::Var,
        "if" => Tok::If,
        "else" => Tok::Else,
        "while" => Tok::While,
        "for" => Tok::For,
        "in" => Tok::In,
        "match" => Tok::Match,
        "return" => Tok::Return,
        "break" => Tok::Break,
        "continue" => Tok::Continue,
        "struct" => Tok::Struct,
        "type" => Tok::Type,
        "const" => Tok::Const,
        "where" => Tok::Where,
        "enum" => Tok::Enum,
        "impl" => Tok::Impl,
        "trait" => Tok::Trait,
        "test" => Tok::Test,
        "import" => Tok::Import,
        "as" => Tok::As,
        "pub" => Tok::Pub,
        "requires" => Tok::Requires,
        "ensures" => Tok::Ensures,
        "invariant" => Tok::Invariant,
        "decreases" => Tok::Decreases,
        "lemma" => Tok::Lemma,
        "forall" => Tok::Forall,
        "exists" => Tok::Exists,
        "extern" => Tok::Extern,
        "unsafe" => Tok::Unsafe,
        "inout" => Tok::Inout,
        "true" => Tok::True,
        "false" => Tok::False,
        "_" => Tok::Underscore,
        _ => return None,
    })
}

fn ends_statement(t: &Tok) -> bool {
    matches!(
        t,
        Tok::Ident(_)
            | Tok::Int(_)
            | Tok::Float(_)
            | Tok::Str(_)
            | Tok::True
            | Tok::False
            | Tok::RParen
            | Tok::RBracket
            | Tok::RBrace
            | Tok::Question
            | Tok::Return
            | Tok::Break
            | Tok::Continue
            | Tok::Underscore
    )
}

pub struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    line: u32,
    col: u32,
    file: u32,
}

impl<'a> Lexer<'a> {
    pub fn new(src: &'a str, file: u32) -> Self {
        Lexer {
            src: src.as_bytes(),
            pos: 0,
            line: 1,
            col: 1,
            file,
        }
    }

    pub fn with_start(src: &'a str, start: Span) -> Self {
        Lexer {
            src: src.as_bytes(),
            pos: 0,
            line: start.line,
            col: start.col,
            file: start.file,
        }
    }

    fn span(&self) -> Span {
        Span {
            file: self.file,
            line: self.line,
            col: self.col,
        }
    }

    fn peek(&self) -> u8 {
        *self.src.get(self.pos).unwrap_or(&0)
    }
    fn peek2(&self) -> u8 {
        *self.src.get(self.pos + 1).unwrap_or(&0)
    }

    fn bump(&mut self) -> u8 {
        let c = self.peek();
        self.pos += 1;
        if c == b'\n' {
            self.line += 1;
            self.col = 1;
        } else if (c & 0xC0) != 0x80 {
            // count columns in characters, not UTF-8 continuation bytes
            self.col += 1;
        }
        c
    }

    pub fn tokenize(mut self) -> Result<Vec<Token>> {
        let mut out: Vec<Token> = Vec::new();
        let mut stack: Vec<u8> = Vec::new(); // bracket stack: b'(', b'[', b'{'
        let mut doc = String::new();
        loop {
            // skip whitespace and comments, noting newlines
            let mut saw_newline = false;
            let nl_span = self.span();
            loop {
                let c = self.peek();
                if c == b'\n' {
                    saw_newline = true;
                    self.bump();
                } else if c == b' ' || c == b'\t' || c == b'\r' {
                    self.bump();
                } else if c == b'/' && self.peek2() == b'/' {
                    let is_doc = self.src.get(self.pos + 2) == Some(&b'/');
                    let start = self.pos + if is_doc { 3 } else { 2 };
                    while self.peek() != b'\n' && self.peek() != 0 {
                        self.bump();
                    }
                    if is_doc {
                        let text = String::from_utf8_lossy(&self.src[start..self.pos]);
                        doc.push_str(text.trim_start_matches(' '));
                        doc.push('\n');
                    }
                } else if c == b'/' && self.peek2() == b'*' {
                    let sp = self.span();
                    self.bump();
                    self.bump();
                    let mut depth = 1;
                    while depth > 0 {
                        if self.peek() == 0 {
                            return Err(err(sp, "E0001", "unterminated block comment"));
                        }
                        if self.peek() == b'/' && self.peek2() == b'*' {
                            depth += 1;
                            self.bump();
                        } else if self.peek() == b'*' && self.peek2() == b'/' {
                            depth -= 1;
                            self.bump();
                        }
                        if self.bump() == b'\n' {
                            saw_newline = true;
                        }
                    }
                } else {
                    break;
                }
            }
            let in_braces = matches!(stack.last(), None | Some(b'{'));
            if (saw_newline || self.peek() == 0) && in_braces {
                if let Some(last) = out.last() {
                    // a line starting with `.method`, `&&` or `||` continues the one before
                    // (no statement can start with them)
                    let (c1, c2) = (self.peek(), self.peek2());
                    let continues = (c1 == b'.' && c2 != b'.')
                        || (c1 == b'&' && c2 == b'&')
                        || (c1 == b'|' && c2 == b'|');
                    if ends_statement(&last.tok) && !continues {
                        out.push(Token {
                            tok: Tok::Semi,
                            span: nl_span,
                            doc: String::new(),
                        });
                    }
                }
            }
            let span = self.span();
            let c = self.peek();
            if c == 0 {
                out.push(Token {
                    tok: Tok::Eof,
                    span,
                    doc: String::new(),
                });
                return Ok(out);
            }
            let tok = if c == b'r' && raw_string_at(&self.src, self.pos).is_some() {
                self.raw_string(span)?
            } else if c.is_ascii_alphabetic() || c == b'_' {
                let start = self.pos;
                while self.peek().is_ascii_alphanumeric() || self.peek() == b'_' {
                    self.bump();
                }
                let s = std::str::from_utf8(&self.src[start..self.pos]).unwrap();
                keyword(s).unwrap_or_else(|| Tok::Ident(s.to_string()))
            } else if c.is_ascii_digit() {
                self.number(span)?
            } else if c == b'"' {
                self.string(span)?
            } else {
                self.bump();
                let two = |l: &mut Self, next: u8, a: Tok, b: Tok| {
                    if l.peek() == next {
                        l.bump();
                        a
                    } else {
                        b
                    }
                };
                match c {
                    b'(' => {
                        stack.push(b'(');
                        Tok::LParen
                    }
                    b'[' => {
                        stack.push(b'[');
                        Tok::LBracket
                    }
                    b'{' => {
                        stack.push(b'{');
                        Tok::LBrace
                    }
                    b')' | b']' | b'}' => {
                        stack.pop();
                        match c {
                            b')' => Tok::RParen,
                            b']' => Tok::RBracket,
                            _ => {
                                // a `}` also ends the last statement of a block
                                if let Some(last) = out.last() {
                                    if ends_statement(&last.tok) {
                                        out.push(Token {
                                            tok: Tok::Semi,
                                            span,
                                            doc: String::new(),
                                        });
                                    }
                                }
                                Tok::RBrace
                            }
                        }
                    }
                    b',' => Tok::Comma,
                    b':' if self.peek() == b':' => {
                        return Err(err(span, "E0100", "PG writes paths with `.`, not `::`")
                            .help("`Shape.Circle(1.0)`, `HashMap.new()`, `geo.area(s)`; an empty array is `[]`")
                            .fix(crate::diag::Fix::Replace {
                                at: span,
                                from: "::".into(),
                                to: ".".into(),
                            }));
                    }
                    b':' => Tok::Colon,
                    b';' => Tok::Semi,
                    b'?' => Tok::Question,
                    b'@' => Tok::At,
                    b'.' => {
                        if self.peek() == b'.' {
                            self.bump();
                            two(&mut self, b'=', Tok::DotDotEq, Tok::DotDot)
                        } else {
                            Tok::Dot
                        }
                    }
                    b'-' => {
                        if self.peek() == b'>' {
                            self.bump();
                            Tok::Arrow
                        } else {
                            two(&mut self, b'=', Tok::MinusEq, Tok::Minus)
                        }
                    }
                    b'=' => {
                        if self.peek() == b'>' {
                            self.bump();
                            Tok::FatArrow
                        } else {
                            two(&mut self, b'=', Tok::EqEq, Tok::Eq)
                        }
                    }
                    b'+' => two(&mut self, b'=', Tok::PlusEq, Tok::Plus),
                    b'*' => two(&mut self, b'=', Tok::StarEq, Tok::Star),
                    b'/' => two(&mut self, b'=', Tok::SlashEq, Tok::Slash),
                    b'%' => two(&mut self, b'=', Tok::PercentEq, Tok::Percent),
                    b'!' => two(&mut self, b'=', Tok::Ne, Tok::Bang),
                    b'<' if self.peek() == b'<' => {
                        self.bump();
                        Tok::Shl
                    }
                    b'>' if self.peek() == b'>' => {
                        self.bump();
                        Tok::Shr
                    }
                    b'^' => Tok::Caret,
                    b'<' => two(&mut self, b'=', Tok::Le, Tok::Lt),
                    b'>' => two(&mut self, b'=', Tok::Ge, Tok::Gt),
                    b'&' => two(&mut self, b'&', Tok::AndAnd, Tok::Amp),
                    b'|' => two(&mut self, b'|', Tok::OrOr, Tok::Pipe),
                    _ => {
                        let d = err(
                            span,
                            "E0002",
                            format!("unexpected character `{}`", c as char),
                        );
                        return Err(match c {
                            b'\'' if {
                                // `'outer:` or `break 'outer`: a loop label
                                let rest = &self.src[self.pos..];
                                let n = rest.iter().take_while(|b| b.is_ascii_alphanumeric() || **b == b'_').count();
                                n > 0 && rest.get(n) != Some(&b'\'')
                            } => d.help("PG has no loop labels: to leave nested loops, move them into a function and `return`, or test a `var done` flag"),
                            b'\'' => d.help("strings use double quotes, and there is no character type: write `\"a\"`"),
                            b'~' => d.help("PG has no `~` operator: bitwise NOT is `x ^ -1`"),
                            _ => d,
                        });
                    }
                }
            };
            out.push(Token {
                tok,
                span,
                doc: std::mem::take(&mut doc),
            });
        }
    }

    fn number(&mut self, span: Span) -> Result<Tok> {
        let start = self.pos;
        if self.peek() == b'0' && (self.peek2() == b'x' || self.peek2() == b'b') {
            let radix = if self.peek2() == b'x' { 16 } else { 2 };
            self.bump();
            self.bump();
            let s = self.pos;
            while self.peek().is_ascii_hexdigit() || self.peek() == b'_' {
                self.bump();
            }
            let txt: String = std::str::from_utf8(&self.src[s..self.pos])
                .unwrap()
                .replace('_', "");
            // A hex or binary literal is a 64-bit pattern: up to 64 bits are accepted and
            // read as two's complement, so `0xFFFFFFFFFFFFFFFF == -1` (hash and generator
            // constants are written as they are published). Decimal literals stay in range.
            let what = if radix == 16 { "hex" } else { "binary" };
            if txt.is_empty() {
                return Err(err(
                    span,
                    "E0003",
                    format!("this {what} literal has no digits"),
                ));
            }
            return match u64::from_str_radix(&txt, radix) {
                Ok(v) => Ok(Tok::Int(v as i64)),
                Err(e) if *e.kind() == std::num::IntErrorKind::PosOverflow => Err(err(
                    span,
                    "E0003",
                    format!("this {what} literal has more than 64 bits"),
                )),
                Err(_) => Err(err(span, "E0003", format!("invalid {what} literal")).help(
                    if radix == 2 {
                        "binary digits are 0 and 1"
                    } else {
                        "hex digits are 0-9 and a-f"
                    },
                )),
            };
        }
        while self.peek().is_ascii_digit() || self.peek() == b'_' {
            self.bump();
        }
        let mut is_float = false;
        if self.peek() == b'.' && self.peek2().is_ascii_digit() {
            is_float = true;
            self.bump();
            while self.peek().is_ascii_digit() || self.peek() == b'_' {
                self.bump();
            }
        }
        if self.peek() == b'e' || self.peek() == b'E' {
            let save = (self.pos, self.line, self.col);
            self.bump();
            if self.peek() == b'+' || self.peek() == b'-' {
                self.bump();
            }
            if self.peek().is_ascii_digit() {
                is_float = true;
                while self.peek().is_ascii_digit() {
                    self.bump();
                }
            } else {
                (self.pos, self.line, self.col) = save;
            }
        }
        let txt: String = std::str::from_utf8(&self.src[start..self.pos])
            .unwrap()
            .replace('_', "");
        if is_float {
            txt.parse::<f64>()
                .map(Tok::Float)
                .map_err(|_| err(span, "E0003", "invalid float literal"))
        } else {
            txt.parse::<i64>()
                .map(Tok::Int)
                .map_err(|_| err(span, "E0003", "integer literal does not fit in 64 bits"))
        }
    }

    /// `\u{X..}` after the `u`: 1 to 6 hex digits naming a Unicode scalar value.
    fn unicode_escape(&mut self, esc_span: Span) -> Result<char> {
        let bad = |msg: &str| {
            err(esc_span, "E0005", msg.to_string())
                .help("write a code point as `\\u{` 1 to 6 hex digits `}`, e.g. `\\u{e9}` or `\\u{1F600}`")
        };
        if self.peek() != b'{' {
            return Err(bad("`\\u` must be followed by `{hex digits}`"));
        }
        self.bump();
        let mut v: u32 = 0;
        let mut n = 0;
        while self.peek().is_ascii_hexdigit() {
            let d = (self.bump() as char).to_digit(16).unwrap();
            n += 1;
            if n <= 6 {
                v = v * 16 + d;
            }
        }
        if self.peek() != b'}' {
            let c = self.peek();
            if c == 0 || c == b'"' || c == b'\n' {
                return Err(bad("unterminated `\\u{...}` escape"));
            }
            let ch = String::from_utf8_lossy(&self.src[self.pos..])
                .chars()
                .next()
                .unwrap_or('?');
            return Err(bad(&format!(
                "`{ch}` is not a hex digit (`\\u{{...}}` takes 0-9 and a-f)"
            )));
        }
        self.bump();
        if n == 0 || n > 6 {
            return Err(bad("`\\u{...}` takes 1 to 6 hex digits"));
        }
        match char::from_u32(v) {
            Some(c) => Ok(c),
            None => Err(bad(&format!(
                "`\\u{{{v:X}}}` is not a Unicode scalar value (surrogates and values above 10FFFF are not characters)"
            ))),
        }
    }

    /// `r"..."` or `r#"..."#` (any number of `#`): no escapes and no interpolation; the
    /// text ends at the first `"` followed by as many `#` as the opening had.
    fn raw_string(&mut self, span: Span) -> Result<Tok> {
        let hashes = raw_string_at(&self.src, self.pos).unwrap();
        for _ in 0..hashes + 2 {
            self.bump(); // r, the hashes, the quote
        }
        let start = self.pos;
        let mut close = vec![b'"'];
        close.extend(std::iter::repeat_n(b'#', hashes));
        loop {
            if self.pos >= self.src.len() {
                let close = String::from_utf8_lossy(&close).to_string();
                return Err(err(span, "E0004", "unterminated raw string literal")
                    .help(format!("a raw string ends at `{close}`")));
            }
            if self.src[self.pos..].starts_with(&close) {
                let text = String::from_utf8_lossy(&self.src[start..self.pos]).to_string();
                for _ in 0..hashes + 1 {
                    self.bump();
                }
                return Ok(Tok::Str(vec![RawPart::Lit(text)]));
            }
            self.bump();
        }
    }

    fn string(&mut self, span: Span) -> Result<Tok> {
        self.bump(); // opening quote
        let mut parts = Vec::new();
        let mut cur: Vec<u8> = Vec::new();
        loop {
            let c = self.peek();
            match c {
                0 => return Err(err(span, "E0004", "unterminated string literal")),
                b'"' => {
                    self.bump();
                    break;
                }
                b'\\' => {
                    let esc_span = self.span();
                    self.bump();
                    let e = self.bump();
                    match e {
                        b'n' => cur.push(b'\n'),
                        b't' => cur.push(b'\t'),
                        b'r' => cur.push(b'\r'),
                        b'0' => cur.push(0),
                        b'\\' => cur.push(b'\\'),
                        b'"' => cur.push(b'"'),
                        b'{' => cur.push(b'{'),
                        b'}' => cur.push(b'}'),
                        b'u' => {
                            let c = self.unicode_escape(esc_span)?;
                            let mut buf = [0u8; 4];
                            cur.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => {
                            return Err(err(
                                esc_span,
                                "E0005",
                                format!("unknown escape `\\{}`", e as char),
                            )
                            .help("valid escapes: \\n \\t \\r \\0 \\\\ \\\" \\{ \\} \\u{1F600}"));
                        }
                    }
                }
                b'{' => {
                    let brace_span = self.span();
                    self.bump();
                    if self.peek() == b'{' {
                        return Err(err(
                            brace_span,
                            "E0004",
                            "`{{` is not an escape in PG strings: `{` starts an interpolation",
                        )
                        .help("write a literal brace as `\\{` (and `\\}`): `\"\\{x\\}\"`")
                        .fix(crate::diag::Fix::DoubleBrace { at: brace_span }));
                    }
                    let inner_span = self.span();
                    let start = self.pos;
                    let mut depth = 1;
                    loop {
                        match self.peek() {
                            0 | b'\n' => {
                                return Err(err(
                                    span,
                                    "E0004",
                                    "unterminated `{` in string interpolation",
                                )
                                .help("`{` in a string starts an interpolation; write a literal brace as `\\{`"));
                            }
                            b'{' => depth += 1,
                            b'}' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            b'"' => {
                                // nested string literal inside the interpolation
                                self.bump();
                                loop {
                                    match self.peek() {
                                        0 | b'\n' => {
                                            return Err(err(
                                                span,
                                                "E0004",
                                                "unterminated string in interpolation",
                                            )
                                            .help("`{` in a string starts an interpolation, so the `\"` after it opened a nested string; write a literal brace as `\\{`"));
                                        }
                                        b'\\' => {
                                            self.bump();
                                        }
                                        b'"' => break,
                                        _ => {}
                                    }
                                    self.bump();
                                }
                            }
                            _ => {}
                        }
                        self.bump();
                    }
                    let text = String::from_utf8_lossy(&self.src[start..self.pos]).to_string();
                    if text.trim().is_empty() {
                        return Err(err(brace_span, "E0004", "empty interpolation `{}`")
                            .help("put an expression inside the braces, or write literal braces as `\\{\\}`"));
                    }
                    if only_string_literal(text.trim()) {
                        return Err(err(
                            brace_span,
                            "E0004",
                            "this interpolation holds nothing but a string literal",
                        )
                        .help("`{` in a string starts an interpolation, so `[\"{\", \"}\"]` is one string, `\", \"`; write a literal brace as `\\{` (and `\\}`)"));
                    }
                    self.bump(); // closing }
                    if !cur.is_empty() {
                        parts.push(RawPart::Lit(
                            String::from_utf8_lossy(&std::mem::take(&mut cur)).to_string(),
                        ));
                    }
                    parts.push(RawPart::Expr(text, inner_span));
                }
                _ => {
                    cur.push(self.bump());
                }
            }
        }
        if !cur.is_empty() || parts.is_empty() {
            parts.push(RawPart::Lit(String::from_utf8_lossy(&cur).to_string()));
        }
        Ok(Tok::Str(parts))
    }
}

/// If a raw string literal starts at `i` (`r"` or `r#...#"`), the number of `#`.
pub fn raw_string_at(b: &[u8], i: usize) -> Option<usize> {
    if b.get(i) != Some(&b'r') {
        return None;
    }
    // `r"` right after an identifier character is part of something else (`bar"`)
    if i > 0 && (b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_') {
        return None;
    }
    let mut j = i + 1;
    while b.get(j) == Some(&b'#') {
        j += 1;
    }
    (b.get(j) == Some(&b'"')).then_some(j - i - 1)
}

/// Whether `t` is exactly one string literal (`"..."`): the text between `{` and `}`
/// when a literal brace was meant, as in `["{", "}"]`.
fn only_string_literal(t: &str) -> bool {
    let b = t.as_bytes();
    if b.len() < 2 || b[0] != b'"' {
        return false;
    }
    let mut i = 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return i == b.len() - 1,
            _ => i += 1,
        }
    }
    false
}
