//! Diagnostics: human-readable (with source excerpt and caret) or JSON for tools and agents.

use crate::ast::Span;

#[derive(Debug, Clone)]
pub struct Diag {
    pub span: Span,
    pub code: &'static str,
    pub msg: String,
    pub help: Option<String>,
}

pub type Result<T> = std::result::Result<T, Diag>;

pub fn err(span: Span, code: &'static str, msg: impl Into<String>) -> Diag {
    Diag {
        span,
        code,
        msg: msg.into(),
        help: None,
    }
}

impl Diag {
    pub fn help(mut self, h: impl Into<String>) -> Diag {
        self.help = Some(h.into());
        self
    }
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

    pub fn render_json(&self, d: &Diag) -> String {
        format!(
            "{{\"severity\":\"error\",\"code\":\"{}\",\"message\":{},\"file\":{},\"line\":{},\"col\":{},\"help\":{}}}",
            d.code,
            json_str(&d.msg),
            json_str(self.path(d.span.file)),
            d.span.line,
            d.span.col,
            match &d.help {
                Some(h) => json_str(h),
                None => "null".into(),
            }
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
