//! `pg fmt`: canonical formatting. One style, no options.
//!
//! Works on a token stream that keeps comments and line breaks, so it never
//! drops comments and never reflows lines: it normalizes indentation (4 spaces),
//! spacing around operators, blank lines and trailing whitespace.

use crate::ast::Span;
use crate::diag::{Result, err};

#[derive(Debug, Clone, PartialEq)]
enum K {
    Word,
    Str,
    Punct,
    Comment,
    Newline,
}

#[derive(Debug, Clone)]
struct T {
    k: K,
    s: String,
}

fn scan(src: &str, file: u32) -> Result<Vec<T>> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    let mut line = 1u32;
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            out.push(T {
                k: K::Newline,
                s: "\n".into(),
            });
            line += 1;
            i += 1;
        } else if c == b' ' || c == b'\t' || c == b'\r' {
            i += 1;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            let s = i;
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            out.push(T {
                k: K::Comment,
                s: src[s..i].trim_end().to_string(),
            });
        } else if c == b'/' && b.get(i + 1) == Some(&b'*') {
            let s = i;
            let mut depth = 0;
            while i < b.len() {
                if b[i] == b'/' && b.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if b[i] == b'\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
            out.push(T {
                k: K::Comment,
                s: src[s..i].to_string(),
            });
        } else if let Some(hashes) = crate::lexer::raw_string_at(b, i) {
            // r"..." / r#"..."#: kept as written
            let s = i;
            i += hashes + 2;
            let close: Vec<u8> = std::iter::once(b'"')
                .chain(std::iter::repeat_n(b'#', hashes))
                .collect();
            while i < b.len() && !b[i..].starts_with(&close) {
                if b[i] == b'\n' {
                    line += 1;
                }
                i += 1;
            }
            if i >= b.len() {
                let start = Span { file, line, col: 1 };
                return Err(err(start, "E0004", "unterminated raw string literal"));
            }
            i += close.len();
            out.push(T {
                k: K::Str,
                s: src[s..i].to_string(),
            });
        } else if c == b'"' {
            let s = i;
            let start = Span {
                file,
                line,
                col: src[src[..s].rfind('\n').map_or(0, |n| n + 1)..s]
                    .chars()
                    .count() as u32
                    + 1,
            };
            i += 1;
            let mut depth = 0;
            while i < b.len() {
                match b[i] {
                    b'\\' => i += 1,
                    b'{' => depth += 1,
                    // a lone `}` in a string is plain text
                    b'}' => depth = (depth - 1).max(0),
                    b'"' if depth == 0 => break,
                    b'"' => {
                        // nested string inside interpolation
                        i += 1;
                        while i < b.len() && b[i] != b'"' {
                            if b[i] == b'\\' {
                                i += 1;
                            }
                            i += 1;
                        }
                    }
                    // a string may span lines: its text is kept as it is
                    b'\n' => line += 1,
                    _ => {}
                }
                i += 1;
            }
            if i >= b.len() {
                return Err(err(start, "E0004", "unterminated string literal"));
            }
            i += 1;
            out.push(T {
                k: K::Str,
                s: src[s..i.min(b.len())].to_string(),
            });
        } else if c.is_ascii_alphanumeric() || c == b'_' {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            // floats like 1.5 and 1e9
            if b[s].is_ascii_digit() && i + 1 < b.len() && b[i] == b'.' && b[i + 1].is_ascii_digit()
            {
                i += 1;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
            }
            // a signed exponent: 1e-12, 2.5E+3
            if b[s].is_ascii_digit()
                && !(b[s] == b'0' && matches!(b.get(s + 1), Some(b'x' | b'b')))
                && matches!(b[i - 1], b'e' | b'E')
                && i + 1 < b.len()
                && matches!(b[i], b'+' | b'-')
                && b[i + 1].is_ascii_digit()
            {
                i += 1;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
            }
            out.push(T {
                k: K::Word,
                s: src[s..i].to_string(),
            });
        } else {
            const OPS: [&str; 24] = [
                "..=", "->", "=>", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=",
                "%=", "<<", ">>", "..", "+", "-", "*", "/", "%", "=", "<",
            ];
            let rest = &src[i..];
            let op = OPS.iter().find(|o| rest.starts_with(**o));
            let s = match op {
                Some(o) => o.to_string(),
                None => (c as char).to_string(),
            };
            if !c.is_ascii() {
                return Err(err(
                    Span { file, line, col: 1 },
                    "E0002",
                    "unexpected character",
                ));
            }
            i += s.len();
            out.push(T { k: K::Punct, s });
        }
    }
    Ok(out)
}

const KEYWORDS_SPACE_PAREN: [&str; 14] = [
    "if",
    "while",
    "for",
    "match",
    "return",
    "in",
    "else",
    "requires",
    "ensures",
    "decreases",
    "invariant",
    "let",
    "var",
    "as",
];

fn is_open(s: &str) -> bool {
    matches!(s, "(" | "[" | "{")
}
fn is_close(s: &str) -> bool {
    matches!(s, ")" | "]" | "}")
}

fn binary_op(s: &str) -> bool {
    matches!(
        s,
        "+" | "-"
            | "*"
            | "/"
            | "%"
            | "=="
            | "!="
            | "<"
            | "<="
            | ">"
            | ">="
            | "&&"
            | "||"
            | "="
            | "+="
            | "-="
            | "*="
            | "/="
            | "%="
            | "->"
            | "=>"
            | "|"
            | "^"
            | "<<"
            | ">>"
    )
}

/// Is the token at `prev` such that a following `-`, `!` or `&` is unary?
fn unary_context(prev: Option<&T>) -> bool {
    match prev {
        None => true,
        Some(p) => match p.k {
            K::Punct => !is_close(&p.s) && p.s != "?",
            K::Word => matches!(
                p.s.as_str(),
                "return"
                    | "in"
                    | "if"
                    | "while"
                    | "match"
                    | "requires"
                    | "ensures"
                    | "decreases"
                    | "invariant"
                    | "else"
            ),
            K::Newline | K::Comment => true,
            K::Str => false,
        },
    }
}

fn space_between(prev: &T, cur: &T, prev2: Option<&T>) -> bool {
    let (p, c) = (prev.s.as_str(), cur.s.as_str());
    if cur.k == K::Comment {
        return true;
    }
    if c == "," || c == ";" || c == "?" || c == "." || p == "." || c == ")" || c == "]" {
        return false;
    }
    if p == "(" || p == "[" || p == "@" {
        return false;
    }
    if c == ":" {
        return false;
    }
    if p == ":" || p == "," || p == ";" {
        return true;
    }
    if p == ".." || p == "..=" || c == ".." || c == "..=" {
        return false;
    }
    // unary operators bind to their operand
    if matches!(p, "-" | "!" | "&") && unary_context(prev2) {
        return false;
    }
    if c == "(" {
        return match prev.k {
            K::Word => KEYWORDS_SPACE_PAREN.contains(&p),
            K::Punct => !is_close(p) && p != "?" && !(p == "&" && unary_context(prev2)),
            // `test "name" (io: Io)`
            K::Str => prev2.is_some_and(|t| t.k == K::Word && t.s == "test"),
            _ => false,
        };
    }
    if c == "[" {
        return match prev.k {
            K::Word => KEYWORDS_SPACE_PAREN.contains(&p),
            K::Punct => !is_close(p) && p != "?",
            K::Str => false,
            _ => false,
        };
    }
    if c == "{" {
        return !(p == "(" || p == "[");
    }
    if c == "}" {
        return p != "{";
    }
    if p == "{" {
        return true;
    }
    if binary_op(c) || binary_op(p) {
        return true;
    }
    if matches!(c, "-" | "!" | "&") {
        return true;
    }
    true
}

pub fn format(src: &str, file: u32) -> Result<String> {
    let toks = scan(src, file)?;
    // split into lines
    let mut lines: Vec<Vec<T>> = vec![vec![]];
    for t in toks {
        if t.k == K::Newline {
            lines.push(vec![]);
        } else {
            lines.last_mut().unwrap().push(t);
        }
    }
    let mut out = String::new();
    let mut stack: Vec<usize> = Vec::new(); // line index where each open bracket was opened
    let mut kinds: Vec<bool> = Vec::new(); // whether each open bracket is a `{`
    let mut blank_pending = false;
    let mut last_was_open = true; // suppress blank lines at the start of a block
    let mut line_indent: Vec<usize> = vec![0; lines.len()];
    let mut continued: Vec<bool> = vec![false; lines.len()];
    let ends_open: Vec<bool> = lines
        .iter()
        .map(|l| {
            l.last()
                .is_some_and(|t| t.k == K::Punct && matches!(t.s.as_str(), "(" | "["))
        })
        .collect();
    for (li, line) in lines.iter().enumerate() {
        if line.is_empty() {
            blank_pending = true;
            continue;
        }
        // closers at the start of the line dedent the line itself
        let mut k = 0;
        let mut tmp = stack.clone();
        while k < line.len() && line[k].k == K::Punct && is_close(&line[k].s) {
            tmp.pop();
            k += 1;
        }
        let mut distinct: Vec<usize> = tmp.clone();
        distinct.dedup();
        let mut indent = distinct.len();
        // and no deeper than one level inside the line that opened the innermost bracket,
        // which may itself have been pulled back (`}, fn(x: Int) -> Int {` in an array of
        // closures)
        if let Some(&top) = tmp.last() {
            if top < li {
                indent = if continued[top] && ends_open[top] {
                    // the opener is a continuation that ends with `(` or `[` (`.concat(` in a
                    // method chain), indented one level more than its brackets account for (a
                    // block opened by `if a &&` / `    b {` stays one level in from the `if`)
                    line_indent[top] + 1
                } else {
                    indent.min(line_indent[top] + 1)
                };
            }
        }
        // a line that starts by closing a bracket goes no deeper than the line that opened it
        // (`}, fn(x: Int) -> Int { x * 2 })` after a block argument in the middle of a call)
        if k > 0 {
            if let Some(&opener) = stack.get(tmp.len()) {
                indent = if continued[opener] && ends_open[opener] {
                    line_indent[opener]
                } else {
                    indent.min(line_indent[opener])
                };
            }
        }
        let first = &line[0];
        // a line that continues an expression: after a line ending in a binary operator,
        // or starting with `&&` / `||`
        let prev_li = (0..li).rev().find(|&i| !lines[i].is_empty());
        let prev_line = prev_li.map(|i| &lines[i]);
        // `|` and `&` end a line inside an expression (`let v = a | b << 8 |`) but also
        // a pattern alternative (`A |` in a match arm) or, for `&`, nothing PG writes; so
        // they continue only a line that is an expression: a `let`, `var`, `return` or
        // assignment, or a line that is itself a continuation
        let expr_line = prev_li.is_some_and(|i| {
            let l = &lines[i];
            continued[i]
                || l.first().is_some_and(|t| {
                    t.k == K::Word && matches!(t.s.as_str(), "let" | "var" | "return")
                })
                || l.iter().any(|t| {
                    t.k == K::Punct
                        && matches!(t.s.as_str(), "=" | "+=" | "-=" | "*=" | "/=" | "%=")
                })
        });
        let after_op = prev_line.and_then(|l| l.last()).is_some_and(|t| {
            t.k == K::Punct
                && ((binary_op(&t.s) && t.s != "|")
                    || (matches!(t.s.as_str(), "|" | "&") && expr_line))
        });
        // (inside parentheses or brackets the bracket already indents the line)
        let in_block = kinds.last().is_none_or(|b| *b);
        if (first.k == K::Word && matches!(first.s.as_str(), "requires" | "ensures" | "decreases"))
            || (first.k == K::Punct && first.s == ".")
            || (in_block && first.k == K::Punct && matches!(first.s.as_str(), "&&" | "||"))
            || (in_block && after_op && k == 0)
        {
            indent += 1; // contracts, method chains and other continuations
            continued[li] = true;
        }
        line_indent[li] = indent;
        let starts_with_close = k > 0;
        if blank_pending && !last_was_open && !starts_with_close {
            out.push('\n');
        }
        blank_pending = false;
        let mut s = "    ".repeat(indent);
        let mut prev: Option<&T> = None;
        let mut prev2: Option<&T> = None;
        for t in line {
            if let Some(p) = prev {
                if space_between(p, t, prev2) {
                    s.push(' ');
                }
            }
            s.push_str(&t.s);
            if t.k == K::Punct {
                if is_open(&t.s) {
                    stack.push(li);
                    kinds.push(t.s == "{");
                } else if is_close(&t.s) {
                    stack.pop();
                    kinds.pop();
                }
            }
            prev2 = prev;
            prev = Some(t);
        }
        out.push_str(s.trim_end());
        out.push('\n');
        let last = line.last().unwrap();
        last_was_open = last.k == K::Punct && is_open(&last.s);
    }
    while out.ends_with("\n\n") {
        out.pop();
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    Ok(out)
}
