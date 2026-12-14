//! `pg explain CODE`: the long explanation of a diagnostic, from docs/ERRORS.md.

const INDEX: &str = include_str!("../docs/ERRORS.md");

/// `pg guide`: the one-page reference for writing PG (docs/QUICKREF.md).
pub const GUIDE: &str = include_str!("../docs/QUICKREF.md");

/// Every (code, title, body) entry of the error index, in order.
pub fn entries() -> Vec<(&'static str, &'static str, &'static str)> {
    INDEX
        .split("\n## ")
        .skip(1)
        .filter(|e| e.starts_with('E'))
        .map(|e| {
            let (head, body) = e.split_once('\n').unwrap_or((e, ""));
            let (code, title) = head.split_once(": ").unwrap_or((head, ""));
            (code.trim(), title.trim(), body.trim())
        })
        .collect()
}

/// The explanation of `code` (`E0300`, `e0300` or `0300`), as plain text.
pub fn explain(code: &str) -> Option<String> {
    let want = code.trim().to_ascii_uppercase();
    let want = if want.starts_with('E') {
        want
    } else {
        format!("E{}", want)
    };
    entries()
        .into_iter()
        .find(|(c, _, _)| *c == want)
        .map(|(c, title, body)| format!("{}: {}\n\n{}\n", c, title, body))
}

/// The title of `code`, for listings.
pub fn title(code: &str) -> Option<&'static str> {
    entries()
        .into_iter()
        .find(|(c, _, _)| *c == code)
        .map(|(_, t, _)| t)
}
