//! Diagnostics: human-readable (with source excerpt and caret) or JSON for tools and agents.

use crate::ast::Span;

#[derive(Debug, Clone)]
pub struct Diag {
    pub span: Span,
    pub code: &'static str,
    pub msg: String,
    pub help: Option<String>,
    /// a mechanical fix, resolved against the source text by `SourceMap::fixes`
    pub fix: Option<Box<Fix>>,
}

/// What would fix a diagnostic. `SourceMap::fixes` turns it into exact text edits after
/// checking that the source says what the fix expects; otherwise no fix is offered.
#[derive(Debug, Clone)]
pub enum Fix {
    /// change the keyword `from` to `to` in `from name` on the line of `at`
    Keyword {
        at: Span,
        from: &'static str,
        to: &'static str,
        name: String,
    },
    /// insert `text` at `at`
    Insert { at: Span, text: String },
    /// an integer literal at `at` that should be a `Float` literal: append `.0`, but only
    /// when the literal is the whole expression (a delimiter or the line's end on each side)
    FloatLiteral { at: Span },
    /// `inout` written at the call site, at `at`: `f(inout x)` becomes `f(&x)`
    InoutArg { at: Span },
    /// `inout` written after a parameter's colon, at `at`: `xs: inout [T]` becomes
    /// `inout xs: [T]`
    InoutParam { at: Span },
    /// `from` at `at` becomes `to` (only if the source there says `from`, as a whole word
    /// when `from` ends with a word character)
    Replace { at: Span, from: String, to: String },
    /// `{{` in a string literal, at `at`: becomes `\{`, and the next `}}` on the line `\}`
    DoubleBrace { at: Span },
}

/// One text edit: replace from (`line`, `col`) up to (`end_line`, `end_col`) (exclusive) by
/// `text`. Lines and columns start at 1; columns count characters.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub text: String,
}

/// A fix for one diagnostic: a title and its edits, all in the diagnostic's file.
#[derive(Debug, Clone)]
pub struct FixEdits {
    pub title: String,
    pub edits: Vec<Edit>,
}

pub type Result<T> = std::result::Result<T, Diag>;

pub fn err(span: Span, code: &'static str, msg: impl Into<String>) -> Diag {
    Diag {
        span,
        code,
        msg: msg.into(),
        help: None,
        fix: None,
    }
}

impl Diag {
    pub fn help(mut self, h: impl Into<String>) -> Diag {
        self.help = Some(h.into());
        self
    }
    pub fn fix(mut self, f: Fix) -> Diag {
        self.fix = Some(Box::new(f));
        self
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The fixes of `d` as edits of `src` (the text of `d`'s file).
pub fn fixes(d: &Diag, src: &str) -> Vec<FixEdits> {
    let line_of = |l: u32| -> Vec<char> {
        src.lines()
            .nth(l.saturating_sub(1) as usize)
            .unwrap_or("")
            .chars()
            .collect()
    };
    let mut out = Vec::new();
    // "did you mean `x`?": replace the name at the diagnostic
    if let Some(sugg) = d
        .help
        .as_deref()
        .and_then(|h| h.strip_prefix("did you mean `"))
        .and_then(|r| r.strip_suffix("`?"))
    {
        let line = line_of(d.span.line);
        let a = d.span.col.saturating_sub(1) as usize;
        let mut b = a;
        while b < line.len() && is_word(line[b]) {
            b += 1;
        }
        let ok = sugg.chars().all(is_word) && !sugg.is_empty();
        if b > a && ok && line[a..b].iter().collect::<String>() != sugg {
            out.push(FixEdits {
                title: format!("change to `{}`", sugg),
                edits: vec![Edit {
                    line: d.span.line,
                    col: a as u32 + 1,
                    end_line: d.span.line,
                    end_col: b as u32 + 1,
                    text: sugg.to_string(),
                }],
            });
        }
    }
    match d.fix.as_deref() {
        Some(Fix::Keyword { at, from, to, name }) => {
            // exactly one `from name` (whole words) on the line
            let line = line_of(at.line);
            let pat: Vec<char> = format!("{} {}", from, name).chars().collect();
            let hits: Vec<usize> = (0..line.len())
                .filter(|&i| {
                    line[i..].starts_with(&pat)
                        && (i == 0 || !is_word(line[i - 1]))
                        && line.get(i + pat.len()).is_none_or(|c| !is_word(*c))
                })
                .collect();
            if let [i] = hits[..] {
                out.push(FixEdits {
                    title: format!("use `{}` instead of `{}`", to, from),
                    edits: vec![Edit {
                        line: at.line,
                        col: i as u32 + 1,
                        end_line: at.line,
                        end_col: (i + from.chars().count()) as u32 + 1,
                        text: to.to_string(),
                    }],
                });
            }
        }
        Some(Fix::Insert { at, text }) => {
            let line = line_of(at.line);
            let a = at.col.saturating_sub(1) as usize;
            let tc: Vec<char> = text.chars().collect();
            if a < line.len() && !line[a..].starts_with(&tc) {
                out.push(FixEdits {
                    title: format!("insert `{}`", text),
                    edits: vec![Edit {
                        line: at.line,
                        col: at.col,
                        end_line: at.line,
                        end_col: at.col,
                        text: text.clone(),
                    }],
                });
            }
        }
        Some(Fix::InoutArg { at }) | Some(Fix::InoutParam { at }) => {
            let line = line_of(at.line);
            let a = at.col.saturating_sub(1) as usize;
            let kw: Vec<char> = "inout".chars().collect();
            let mut e = a + kw.len();
            if line[a..].starts_with(&kw) && line.get(e) == Some(&' ') {
                while line.get(e) == Some(&' ') {
                    e += 1;
                }
                let edit = |col: usize, text: String| Edit {
                    line: at.line,
                    col: col as u32 + 1,
                    end_line: at.line,
                    end_col: e as u32 + 1,
                    text,
                };
                if matches!(d.fix.as_deref(), Some(Fix::InoutArg { .. })) {
                    out.push(FixEdits {
                        title: "write `&` for an `inout` argument".into(),
                        edits: vec![edit(a, "&".into())],
                    });
                } else {
                    // the parameter's name and colon just before: `name: inout `
                    let before: String = line[..a].iter().collect();
                    let head = before.trim_end();
                    if let Some(h) = head.strip_suffix(':') {
                        let h = h.trim_end();
                        let start = h
                            .char_indices()
                            .rev()
                            .take_while(|(_, c)| is_word(*c))
                            .last()
                            .map(|(i, _)| h[..i].chars().count());
                        if let Some(st) = start {
                            let name: String = line[st..h.chars().count()].iter().collect();
                            out.push(FixEdits {
                                title: format!("write `inout {}:`", name),
                                edits: vec![edit(st, format!("inout {}: ", name))],
                            });
                        }
                    }
                }
            }
        }
        Some(Fix::Replace { at, from, to }) => {
            let line = line_of(at.line);
            let a = at.col.saturating_sub(1) as usize;
            let f: Vec<char> = from.chars().collect();
            let end = a + f.len();
            let whole = !f.last().is_some_and(|c| is_word(*c))
                || line.get(end).is_none_or(|c| !is_word(*c));
            if a <= line.len() && line[a..].starts_with(&f) && whole {
                out.push(FixEdits {
                    title: format!("write `{}` instead of `{}`", to, from),
                    edits: vec![Edit {
                        line: at.line,
                        col: at.col,
                        end_line: at.line,
                        end_col: end as u32 + 1,
                        text: to.clone(),
                    }],
                });
            }
        }
        Some(Fix::DoubleBrace { at }) => {
            let line = line_of(at.line);
            let a = at.col.saturating_sub(1) as usize;
            if line.get(a..a + 2) == Some(&['{', '{'][..]) {
                let edit = |col: usize, text: &str| Edit {
                    line: at.line,
                    col: col as u32 + 1,
                    end_line: at.line,
                    end_col: col as u32 + 3,
                    text: text.into(),
                };
                let mut edits = vec![edit(a, "\\{")];
                if let Some(b) = (a + 2..line.len().saturating_sub(1))
                    .find(|&i| line[i] == '}' && line[i + 1] == '}')
                {
                    edits.push(edit(b, "\\}"));
                }
                out.push(FixEdits {
                    title: "write literal braces as `\\{` and `\\}`".into(),
                    edits,
                });
            }
        }
        Some(Fix::FloatLiteral { at }) => {
            let line = line_of(at.line);
            let a = at.col.saturating_sub(1) as usize;
            let mut i = a;
            if line.get(i) == Some(&'-') {
                i += 1;
            }
            let digits = i;
            while i < line.len() && (line[i].is_ascii_digit() || line[i] == '_') {
                i += 1;
            }
            // what surrounds the literal must end the expression on both sides
            let after = line[i..].iter().find(|c| **c != ' ');
            let before = line[..a].iter().rev().find(|c| **c != ' ');
            let ends = after.is_none_or(|c| matches!(c, ')' | ',' | ']' | '}' | ';'));
            let starts = before.is_none_or(|c| matches!(c, '(' | ',' | '[' | '{' | '=' | ':'))
                || line[..a]
                    .iter()
                    .collect::<String>()
                    .trim_end()
                    .ends_with("return");
            let is_int = i > digits && line[digits].is_ascii_digit();
            if is_int && ends && starts {
                let lit: String = line[a..i].iter().collect();
                out.push(FixEdits {
                    title: format!("write `{}.0`", lit),
                    edits: vec![Edit {
                        line: at.line,
                        col: i as u32 + 1,
                        end_line: at.line,
                        end_col: i as u32 + 1,
                        text: ".0".into(),
                    }],
                });
            }
        }
        None => {}
    }
    out
}

/// Apply non-overlapping edits to `src` (later edits first, so positions stay valid).
/// Overlapping edits after the first are skipped; returns the new text and how many
/// edits were applied.
pub fn apply_edits(src: &str, edits: &[Edit]) -> (String, usize) {
    let mut es: Vec<&Edit> = edits.iter().collect();
    es.sort_by_key(|e| (e.line, e.col));
    let mut kept: Vec<&Edit> = Vec::new();
    for e in es {
        if let Some(p) = kept.last() {
            if (e.line, e.col) < (p.end_line, p.end_col) || (e.line, e.col) == (p.line, p.col) {
                continue;
            }
        }
        kept.push(e);
    }
    // character offsets of each line start
    let chars: Vec<char> = src.chars().collect();
    let mut starts = vec![0usize];
    for (i, c) in chars.iter().enumerate() {
        if *c == '\n' {
            starts.push(i + 1);
        }
    }
    let off = |l: u32, c: u32| -> Option<usize> {
        let s = *starts.get(l.checked_sub(1)? as usize)?;
        Some(s + c.checked_sub(1)? as usize)
    };
    let mut out = chars.clone();
    let mut n = 0;
    for e in kept.iter().rev() {
        let (Some(a), Some(b)) = (off(e.line, e.col), off(e.end_line, e.end_col)) else {
            continue;
        };
        if a > b || b > out.len() {
            continue;
        }
        out.splice(a..b, e.text.chars());
        n += 1;
    }
    (out.into_iter().collect(), n)
}

#[derive(Default)]
pub struct SourceMap {
    pub files: Vec<(String, String)>, // (path, contents)
}

impl SourceMap {
    pub fn add(&mut self, path: &str, src: String) -> u32 {
        self.files.push((path.to_string(), src));
        (self.files.len() - 1) as u32
    }

    pub fn path(&self, file: u32) -> &str {
        self.files
            .get(file as usize)
            .map(|f| f.0.as_str())
            .unwrap_or("<unknown>")
    }

    pub fn render(&self, d: &Diag) -> String {
        if d.span.line == 0 {
            // no source location (e.g. a file that cannot be read)
            let mut out = format!("error[{}]: {}\n", d.code, d.msg);
            if let Some(h) = &d.help {
                out.push_str(&format!("  = help: {}\n", h));
            }
            return out;
        }
        let path = self.path(d.span.file);
        let mut out = format!(
            "error[{}]: {}\n  --> {}:{}:{}\n",
            d.code, d.msg, path, d.span.line, d.span.col
        );
        if let Some((_, src)) = self.files.get(d.span.file as usize) {
            if let Some(line) = src.lines().nth(d.span.line.saturating_sub(1) as usize) {
                let num = d.span.line.to_string();
                let pad = " ".repeat(num.len());
                out.push_str(&format!("{} |\n{} | {}\n{} | ", pad, num, line, pad));
                let col = d.span.col.saturating_sub(1) as usize;
                let prefix: String = line
                    .chars()
                    .take(col)
                    .map(|c| if c == '\t' { '\t' } else { ' ' })
                    .collect();
                out.push_str(&prefix);
                out.push_str("^\n");
            }
        }
        if let Some(h) = &d.help {
            out.push_str(&format!("  = help: {}\n", h));
        }
        out
    }

    /// The fixes of `d`, resolved against its file's text.
    pub fn fixes(&self, d: &Diag) -> Vec<FixEdits> {
        match self.files.get(d.span.file as usize) {
            Some((_, src)) if d.span.line > 0 => fixes(d, src),
            _ => vec![],
        }
    }

    pub fn render_json(&self, d: &Diag) -> String {
        let fixes: Vec<String> = self
            .fixes(d)
            .iter()
            .map(|f| {
                let edits: Vec<String> = f
                    .edits
                    .iter()
                    .map(|e| {
                        format!(
                            "{{\"line\":{},\"col\":{},\"end_line\":{},\"end_col\":{},\"text\":{}}}",
                            e.line,
                            e.col,
                            e.end_line,
                            e.end_col,
                            json_str(&e.text)
                        )
                    })
                    .collect();
                format!(
                    "{{\"title\":{},\"edits\":[{}]}}",
                    json_str(&f.title),
                    edits.join(",")
                )
            })
            .collect();
        format!(
            "{{\"severity\":\"error\",\"code\":\"{}\",\"message\":{},\"file\":{},\"line\":{},\"col\":{},\"help\":{},\"fixes\":[{}]}}",
            d.code,
            json_str(&d.msg),
            json_str(self.path(d.span.file)),
            d.span.line,
            d.span.col,
            match &d.help {
                Some(h) => json_str(h),
                None => "null".into(),
            },
            fixes.join(",")
        )
    }
}

pub fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            '\r' => o.push_str("\\r"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
