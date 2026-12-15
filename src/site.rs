//! Static HTML: `pg doc --html DIR` (a project's API docs) and `pg site DIR` (the
//! language's website: guide, reference, error index, prelude, standard library and the
//! playground). Markdown is rendered by a small converter for the subset the docs use.

use std::fmt::Write as _;
use std::path::Path;

const REPO: &str = "https://github.com/Protsky/PGcoding-/tree/HEAD/";

pub const KEYWORDS: &[&str] = &[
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
    "enum",
    "impl",
    "trait",
    "type",
    "where",
    "const",
    "test",
    "import",
    "as",
    "pub",
    "requires",
    "ensures",
    "invariant",
    "decreases",
    "forall",
    "exists",
    "extern",
    "unsafe",
    "inout",
    "true",
    "false",
    "dyn",
    "self",
    "Self",
];

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '&' => o.push_str("&amp;"),
            '"' => o.push_str("&quot;"),
            _ => o.push(c),
        }
    }
    o
}

/// A heading's anchor, as GitHub makes it: `Standard library modules` →
/// `standard-library-modules`.
pub fn slug(text: &str) -> String {
    let mut s = String::new();
    for c in text.chars() {
        if c.is_alphanumeric() {
            s.extend(c.to_lowercase());
        } else if c == ' ' || c == '-' {
            s.push('-');
        }
    }
    s
}

/// PG source as HTML with `<span class=..>` for keywords, types, strings, numbers and
/// comments.
pub fn highlight(code: &str) -> String {
    let b: Vec<char> = code.chars().collect();
    let mut o = String::new();
    let mut i = 0;
    let span = |o: &mut String, class: &str, text: &str| {
        let _ = write!(o, "<span class=\"{}\">{}</span>", class, esc(text));
    };
    while i < b.len() {
        let c = b[i];
        if c == '/' && b.get(i + 1) == Some(&'/') {
            let j = (i..b.len()).find(|&j| b[j] == '\n').unwrap_or(b.len());
            span(&mut o, "c", &b[i..j].iter().collect::<String>());
            i = j;
        } else if c == 'r' && (i == 0 || !(b[i - 1].is_alphanumeric() || b[i - 1] == '_')) && {
            let h = b[i + 1..].iter().take_while(|&&x| x == '#').count();
            b.get(i + 1 + h) == Some(&'"')
        } {
            // r"..." / r#"..."#
            let h = b[i + 1..].iter().take_while(|&&x| x == '#').count();
            let mut j = i + 2 + h;
            while j < b.len()
                && !(b[j] == '"' && b[j + 1..].iter().take(h).filter(|&&x| x == '#').count() == h)
            {
                j += 1;
            }
            let j = (j + 1 + h).min(b.len());
            span(&mut o, "s", &b[i..j].iter().collect::<String>());
            i = j;
        } else if c == '"' {
            let mut j = i + 1;
            let mut depth = 0;
            while j < b.len() {
                match b[j] {
                    '\\' => j += 1,
                    '{' => depth += 1,
                    '}' => depth -= 1,
                    '"' if depth == 0 => break,
                    '\n' => break,
                    _ => {}
                }
                j += 1;
            }
            let j = (j + 1).min(b.len());
            span(&mut o, "s", &b[i..j].iter().collect::<String>());
            i = j;
        } else if c.is_ascii_digit() {
            let mut j = i;
            while j < b.len() && (b[j].is_ascii_alphanumeric() || b[j] == '_' || b[j] == '.') {
                if b[j] == '.' && !b.get(j + 1).is_some_and(|d| d.is_ascii_digit()) {
                    break;
                }
                j += 1;
            }
            span(&mut o, "n", &b[i..j].iter().collect::<String>());
            i = j;
        } else if c.is_alphabetic() || c == '_' || c == '@' {
            let mut j = i + 1;
            while j < b.len() && (b[j].is_alphanumeric() || b[j] == '_') {
                j += 1;
            }
            let w: String = b[i..j].iter().collect();
            if c == '@' {
                span(&mut o, "a", &w);
            } else if KEYWORDS.contains(&w.as_str()) {
                span(&mut o, "k", &w);
            } else if c.is_uppercase() {
                span(&mut o, "t", &w);
            } else {
                o.push_str(&esc(&w));
            }
            i = j;
        } else {
            o.push_str(&esc(&c.to_string()));
            i += 1;
        }
    }
    o
}

/// Rewrites a link target from the repository's layout to the site's pages.
fn link_target(url: &str, links: &dyn Fn(&str) -> Option<String>) -> String {
    if url.starts_with("http://") || url.starts_with("https://") || url.starts_with('#') {
        return url.to_string();
    }
    let (path, anchor) = match url.split_once('#') {
        Some((p, a)) => (p, format!("#{}", a)),
        None => (url, String::new()),
    };
    match links(path) {
        Some(page) => format!("{}{}", page, anchor),
        None => format!("{}{}{}", REPO, path, anchor),
    }
}

fn inline(s: &str, links: &dyn Fn(&str) -> Option<String>) -> String {
    let b: Vec<char> = s.chars().collect();
    let mut o = String::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == '`' {
            let mut n = 0;
            while i + n < b.len() && b[i + n] == '`' {
                n += 1;
            }
            let fence: String = "`".repeat(n);
            let rest: String = b[i + n..].iter().collect();
            if let Some(end) = rest.find(&fence) {
                let code = rest[..end].trim();
                let _ = write!(o, "<code>{}</code>", esc(code));
                i += n + rest[..end].chars().count() + n;
                continue;
            }
            o.push_str(&fence);
            i += n;
        } else if c == '*' && b.get(i + 1) == Some(&'*') {
            let rest: String = b[i + 2..].iter().collect();
            if let Some(end) = rest.find("**") {
                let _ = write!(o, "<strong>{}</strong>", inline(&rest[..end], links));
                i += 2 + rest[..end].chars().count() + 2;
                continue;
            }
            o.push_str("**");
            i += 2;
        } else if c == '*'
            && b.get(i + 1)
                .is_some_and(|n| !n.is_whitespace() && *n != '*')
            && (i == 0 || !b[i - 1].is_alphanumeric())
        {
            // *emphasis*: closed by a `*` that follows a non-space, on the same line
            let close = (i + 2..b.len())
                .take_while(|&j| b[j] != '\n')
                .find(|&j| b[j] == '*' && !b[j - 1].is_whitespace());
            if let Some(j) = close {
                let text: String = b[i + 1..j].iter().collect();
                let _ = write!(o, "<em>{}</em>", inline(&text, links));
                i = j + 1;
                continue;
            }
            o.push('*');
            i += 1;
        } else if c == '[' {
            let rest: String = b[i + 1..].iter().collect();
            if let Some(close) = rest.find("](") {
                if let Some(end) = rest[close + 2..].find(')') {
                    let text = &rest[..close];
                    let url = &rest[close + 2..close + 2 + end];
                    let _ = write!(
                        o,
                        "<a href=\"{}\">{}</a>",
                        esc(&link_target(url, links)),
                        inline(text, links)
                    );
                    i += 1 + rest[..close + 2 + end + 1].chars().count();
                    continue;
                }
            }
            o.push('[');
            i += 1;
        } else {
            o.push_str(&esc(&c.to_string()));
            i += 1;
        }
    }
    o
}

fn is_block_start(l: &str) -> bool {
    let t = l.trim_start();
    t.starts_with("```")
        || t.starts_with('#')
        || t.starts_with('|')
        || list_marker(t).is_some()
        || t.starts_with("> ")
}

/// The length of a list marker (`- `, `* `, `1. `) at the start of `l`.
fn list_marker(l: &str) -> Option<(usize, bool)> {
    if l.starts_with("- ") || l.starts_with("* ") {
        return Some((2, false));
    }
    let digits = l.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && l[digits..].starts_with(". ") {
        return Some((digits + 2, true));
    }
    None
}

fn indent(l: &str) -> usize {
    l.len() - l.trim_start().len()
}

/// Renders Markdown. `links` maps repository paths (`docs/SPEC.md`) to site pages.
pub fn markdown(md: &str, links: &dyn Fn(&str) -> Option<String>) -> String {
    let lines: Vec<&str> = md.lines().collect();
    let mut o = String::new();
    blocks(&lines, links, &mut o);
    o
}

fn blocks(lines: &[&str], links: &dyn Fn(&str) -> Option<String>, o: &mut String) {
    let mut i = 0;
    while i < lines.len() {
        let l = lines[i];
        let t = l.trim_start();
        if t.is_empty() {
            i += 1;
        } else if let Some(lang) = t.strip_prefix("```") {
            let ind = indent(l);
            let mut j = i + 1;
            let mut code = String::new();
            while j < lines.len() && !lines[j].trim_start().starts_with("```") {
                let line = lines[j];
                code.push_str(line.get(ind.min(indent(line))..).unwrap_or(""));
                code.push('\n');
                j += 1;
            }
            let lang = lang.trim();
            if lang == "pg" {
                let _ = write!(
                    o,
                    "<pre class=\"pg\"><code>{}</code></pre>\n",
                    highlight(&code)
                );
            } else {
                let _ = write!(o, "<pre><code>{}</code></pre>\n", esc(&code));
            }
            i = j + 1;
        } else if t.starts_with('#') {
            let level = t.chars().take_while(|&c| c == '#').count().min(6);
            let text = t[level..].trim();
            let _ = write!(
                o,
                "<h{l} id=\"{}\">{}</h{l}>\n",
                slug(&text.replace('`', "")),
                inline(text, links),
                l = level
            );
            i += 1;
        } else if t.starts_with('|') {
            let mut rows = vec![];
            while i < lines.len() && lines[i].trim_start().starts_with('|') {
                rows.push(lines[i].trim());
                i += 1;
            }
            o.push_str("<table>\n");
            for (n, row) in rows.iter().enumerate() {
                let cells = split_row(row);
                if n == 1 && cells.iter().all(|c| c.chars().all(|ch| "-: ".contains(ch))) {
                    continue;
                }
                let tag = if n == 0 { "th" } else { "td" };
                o.push_str("<tr>");
                for c in cells {
                    let _ = write!(o, "<{t}>{}</{t}>", inline(c.trim(), links), t = tag);
                }
                o.push_str("</tr>\n");
            }
            o.push_str("</table>\n");
        } else if let Some(q) = t.strip_prefix("> ") {
            let mut inner = vec![q];
            i += 1;
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                inner.push(lines[i].trim_start().trim_start_matches('>').trim_start());
                i += 1;
            }
            o.push_str("<blockquote>");
            blocks(&inner, links, o);
            o.push_str("</blockquote>\n");
        } else if let Some((_, ordered)) = list_marker(t) {
            let base = indent(l);
            o.push_str(if ordered { "<ol>\n" } else { "<ul>\n" });
            while i < lines.len() {
                let l = lines[i];
                let t = l.trim_start();
                let Some((m, _)) = list_marker(t).filter(|_| indent(l) == base) else {
                    break;
                };
                let mut item: Vec<String> = vec![t[m..].to_string()];
                let content = base + m;
                i += 1;
                while i < lines.len() {
                    let n = lines[i];
                    if n.trim().is_empty() {
                        // a blank line continues the item only if indented content follows
                        if lines
                            .get(i + 1)
                            .is_some_and(|x| !x.trim().is_empty() && indent(x) >= content)
                        {
                            item.push(String::new());
                            i += 1;
                            continue;
                        }
                        break;
                    }
                    if indent(n) >= content {
                        item.push(n[content..].to_string());
                    } else if indent(n) > base || !is_block_start(n) {
                        item.push(n.trim_start().to_string());
                    } else {
                        break;
                    }
                    i += 1;
                }
                let refs: Vec<&str> = item.iter().map(|s| s.as_str()).collect();
                let simple = !refs
                    .iter()
                    .skip(1)
                    .any(|x| is_block_start(x) || x.is_empty());
                o.push_str("<li>");
                if simple {
                    o.push_str(&inline(&refs.join(" "), links));
                } else {
                    blocks(&refs, links, o);
                }
                o.push_str("</li>\n");
                while i < lines.len() && lines[i].trim().is_empty() {
                    if lines
                        .get(i + 1)
                        .is_some_and(|x| indent(x) == base && list_marker(x.trim_start()).is_some())
                    {
                        i += 1;
                    } else {
                        break;
                    }
                }
            }
            o.push_str(if ordered { "</ol>\n" } else { "</ul>\n" });
        } else {
            let mut para = vec![t];
            i += 1;
            while i < lines.len() && !lines[i].trim().is_empty() && !is_block_start(lines[i]) {
                para.push(lines[i].trim());
                i += 1;
            }
            let _ = write!(o, "<p>{}</p>\n", inline(&para.join(" "), links));
        }
    }
}

/// The cells of a table row; `|` inside backticks does not split.
fn split_row(row: &str) -> Vec<&str> {
    let inner = row.trim().trim_start_matches('|');
    let inner = inner.strip_suffix('|').unwrap_or(inner);
    let mut cells = vec![];
    let mut start = 0;
    let mut in_code = false;
    let mut escaped = false;
    for (k, c) in inner.char_indices() {
        match c {
            '\\' => {
                escaped = !escaped;
                continue;
            }
            '`' => in_code = !in_code,
            '|' if !in_code && !escaped => {
                cells.push(&inner[start..k]);
                start = k + 1;
            }
            _ => {}
        }
        escaped = false;
    }
    cells.push(&inner[start..]);
    cells
}

pub const CSS: &str = r#"
:root { --fg:#1d1f23; --muted:#5d6470; --bg:#fff; --side:#f6f7f9; --line:#e3e6ea; --accent:#3557c8; --code:#f3f4f6; }
@media (prefers-color-scheme: dark) { :root { --fg:#e6e8eb; --muted:#9aa3ae; --bg:#15171a; --side:#1c1f23; --line:#2c3036; --accent:#8aa6ff; --code:#1f2328; } }
* { box-sizing: border-box; }
body { margin:0; font:16px/1.6 system-ui,-apple-system,"Segoe UI",sans-serif; color:var(--fg); background:var(--bg); display:flex; min-height:100vh; }
nav { width:240px; flex:none; background:var(--side); border-right:1px solid var(--line); padding:20px 16px; position:sticky; top:0; height:100vh; overflow:auto; }
nav .brand { font-weight:700; font-size:20px; margin-bottom:12px; display:block; color:var(--fg); }
nav a { display:block; color:var(--muted); text-decoration:none; padding:3px 0; font-size:15px; }
nav a.here, nav a:hover { color:var(--accent); }
nav h4 { margin:16px 0 4px; font-size:12px; text-transform:uppercase; letter-spacing:.06em; color:var(--muted); }
main { flex:1; min-width:0; max-width:900px; padding:24px 40px 80px; }
a { color:var(--accent); }
code { font:14px/1.5 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace; background:var(--code); padding:1px 4px; border-radius:4px; }
pre { background:var(--code); padding:12px 14px; border-radius:6px; overflow:auto; }
pre code { padding:0; background:none; }
table { border-collapse:collapse; margin:12px 0; display:block; overflow:auto; }
th, td { border:1px solid var(--line); padding:5px 10px; text-align:left; vertical-align:top; }
h1, h2, h3 { line-height:1.25; } h2 { border-bottom:1px solid var(--line); padding-bottom:4px; margin-top:36px; }
blockquote { margin:0; padding:0 14px; border-left:3px solid var(--line); color:var(--muted); }
.k { color:#a626a4; } .t { color:#c18401; } .s { color:#50a14f; } .n { color:#986801; } .c { color:#8a919c; font-style:italic; } .a { color:#4078f2; }
@media (prefers-color-scheme: dark) { .k { color:#c678dd; } .t { color:#e5c07b; } .s { color:#98c379; } .n { color:#d19a66; } .a { color:#61afef; } }
@media (max-width: 760px) { body { display:block; } nav { width:auto; height:auto; position:static; } main { padding:16px; } }
"#;

/// A complete page. `nav` is a list of (section, [(label, href)]).
pub fn page(
    title: &str,
    here: &str,
    nav: &[(&str, Vec<(String, String)>)],
    body: &str,
    root: &str,
) -> String {
    let mut n = format!("<a class=\"brand\" href=\"{}index.html\">PG</a>\n", root);
    for (section, links) in nav {
        if !section.is_empty() {
            let _ = writeln!(n, "<h4>{}</h4>", esc(section));
        }
        for (label, href) in links {
            let class = if href == here { " class=\"here\"" } else { "" };
            let _ = writeln!(
                n,
                "<a{} href=\"{}{}\">{}</a>",
                class,
                root,
                href,
                esc(label)
            );
        }
    }
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<link rel=\"stylesheet\" href=\"{}style.css\">\n</head>\n<body>\n<nav>\n{}</nav>\n<main>\n{}</main>\n</body>\n</html>\n",
        esc(title),
        root,
        n,
        body
    )
}

pub fn write(dir: &Path, name: &str, text: &str) -> std::io::Result<()> {
    let p = dir.join(name);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(p, text)
}

/// `pg doc --html DIR`: one page per module of the project, from `///` comments.
pub fn project_docs(pages: &[(String, String)], dir: &Path) -> std::io::Result<()> {
    let names: Vec<(String, String)> = pages
        .iter()
        .map(|(title, _)| (title.clone(), format!("{}.html", file_name(title))))
        .collect();
    let nav = [("Modules", names.clone())];
    let none = |_: &str| None;
    let mut index = String::from("<h1>API documentation</h1>\n<ul>\n");
    for ((title, md), (_, href)) in pages.iter().zip(&names) {
        let _ = writeln!(index, "<li><a href=\"{}\">{}</a></li>", href, esc(title));
        write(
            dir,
            href,
            &page(title, href, &nav, &markdown(md, &none), ""),
        )?;
    }
    index.push_str("</ul>\n");
    write(
        dir,
        "index.html",
        &page("API documentation", "index.html", &nav, &index, ""),
    )?;
    write(dir, "style.css", CSS)
}

fn file_name(title: &str) -> String {
    title
        .trim_start_matches("module ")
        .trim_end_matches(".pg")
        .replace(['/', '.', ' '], "_")
}

const README: &str = include_str!("../README.md");
const PACKAGES: &str = include_str!("../packages/README.md");
pub const SPEC: &str = include_str!("../docs/SPEC.md");
const DESIGN: &str = include_str!("../docs/DESIGN.md");
const ERRORS: &str = include_str!("../docs/ERRORS.md");
const PRELUDE: &str = include_str!("../docs/PRELUDE.md");
const PLAYGROUND_HTML: &str = include_str!("../playground/index.html");
const PLAYGROUND_JS: &str = include_str!("../playground/playground.js");

/// The prelude's documentation (Markdown).
pub fn prelude_doc() -> &'static str {
    PRELUDE
}

/// `pg site DIR`: the language's website. `std_docs` is (module, Markdown) for each
/// standard module; `wasm` is the compiler built for wasm32-wasip1, which the playground
/// runs in the browser.
pub fn language_site(
    dir: &Path,
    std_docs: &[(String, String)],
    wasm: Option<&Path>,
) -> std::io::Result<()> {
    let std_links: Vec<(String, String)> = std_docs
        .iter()
        .map(|(m, _)| (format!("std.{}", m), format!("std/{}.html", m)))
        .collect();
    let nav: Vec<(&str, Vec<(String, String)>)> = vec![
        (
            "",
            vec![
                ("Overview".into(), "index.html".into()),
                ("Playground".into(), "playground/index.html".into()),
                ("Language reference".into(), "reference.html".into()),
                ("Prelude".into(), "prelude.html".into()),
                ("Packages".into(), "packages.html".into()),
                ("Error index".into(), "errors.html".into()),
                ("Design and roadmap".into(), "design.html".into()),
            ],
        ),
        ("Standard library", std_links),
    ];
    let links = |path: &str| -> Option<String> {
        let p = path.trim_start_matches("./").trim_start_matches("../");
        Some(
            match p {
                "README.md" | "" => "index.html",
                "docs/SPEC.md" | "SPEC.md" => "reference.html",
                "docs/DESIGN.md" | "DESIGN.md" => "design.html",
                "docs/ERRORS.md" | "ERRORS.md" => "errors.html",
                "docs/PRELUDE.md" | "PRELUDE.md" => "prelude.html",
                "packages/README.md" | "packages/" | "packages" => "packages.html",
                _ => return None,
            }
            .to_string(),
        )
    };
    let mut pages: Vec<(&str, &str, String)> = vec![
        ("PG", "index.html", markdown(README, &links)),
        (
            "PG language reference",
            "reference.html",
            markdown(SPEC, &links),
        ),
        (
            "PG design and roadmap",
            "design.html",
            markdown(DESIGN, &links),
        ),
        ("PG error index", "errors.html", markdown(ERRORS, &links)),
        ("PG prelude", "prelude.html", markdown(PRELUDE, &links)),
        (
            "PG packages",
            "packages.html",
            // the page's links are relative to packages/ in the repository
            markdown(PACKAGES, &|p: &str| Some(format!("{}packages/{}", REPO, p))),
        ),
    ];
    let std_pages: Vec<(String, String, String)> = std_docs
        .iter()
        .map(|(m, md)| {
            (
                format!("std.{}", m),
                format!("std/{}.html", m),
                markdown(md, &links),
            )
        })
        .collect();
    for (t, h, b) in &std_pages {
        pages.push((t, h, b.clone()));
    }
    for (title, href, body) in &pages {
        let root = "../".repeat(href.matches('/').count());
        write(dir, href, &page(title, href, &nav, body, &root))?;
    }
    write(dir, "style.css", CSS)?;
    write(dir, "playground/index.html", PLAYGROUND_HTML)?;
    write(dir, "playground/playground.js", PLAYGROUND_JS)?;
    if let Some(w) = wasm {
        std::fs::copy(w, dir.join("playground/pg.wasm"))?;
    }
    // a static copy of the site (GitHub Pages) has no server to run programs: record
    // what each example prints, so Run on an unchanged example still shows its output
    if let Some(json) = example_outputs(dir) {
        write(dir, "playground/outputs.json", &json)?;
    }
    Ok(())
}

/// The playground's examples: (name, source), as the page embeds them.
fn playground_examples() -> Vec<(String, String)> {
    let mut out = Vec::new();
    let open = "<script type=\"text/x-pg\" data-name=\"";
    let mut rest = PLAYGROUND_HTML;
    while let Some(i) = rest.find(open) {
        rest = &rest[i + open.len()..];
        let Some(q) = rest.find("\">") else { break };
        let name = rest[..q].to_string();
        rest = &rest[q + 2..];
        let Some(end) = rest.find("</script>") else {
            break;
        };
        out.push((name, rest[..end].trim().to_string()));
        rest = &rest[end..];
    }
    out
}

/// `{"name": "output", ...}` for the examples that compile and run with this compiler
/// and a C compiler; `None` if none does (no C compiler, say).
fn example_outputs(dir: &Path) -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let tmp = dir.join(".examples");
    std::fs::create_dir_all(&tmp).ok()?;
    let mut entries = Vec::new();
    for (k, (name, src)) in playground_examples().iter().enumerate() {
        let file = tmp.join(format!("ex{k}.pg"));
        if std::fs::write(&file, format!("{src}\n")).is_err() {
            continue;
        }
        let out = std::process::Command::new(&exe)
            .arg("run")
            .arg(&file)
            .env("PG_NO_CACHE", "1")
            .stdin(std::process::Stdio::null())
            .output();
        if let Ok(o) = out {
            if o.status.success() {
                let text = String::from_utf8_lossy(&o.stdout).to_string();
                entries.push(format!(
                    "{}: {}",
                    crate::json::s(name.as_str()).to_string(),
                    crate::json::s(text.as_str()).to_string()
                ));
            }
        }
    }
    let _ = std::fs::remove_dir_all(&tmp);
    if entries.is_empty() {
        None
    } else {
        Some(format!("{{\n  {}\n}}\n", entries.join(",\n  ")))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn emphasis() {
        let none = |_: &str| None;
        assert_eq!(super::inline("a *should* b", &none), "a <em>should</em> b");
        assert_eq!(super::inline("2 * 3 * 4", &none), "2 * 3 * 4");
        assert_eq!(
            super::inline("**bold** and *it*", &none),
            "<strong>bold</strong> and <em>it</em>"
        );
        assert_eq!(
            super::inline("`a*b*c` x*y*", &none),
            "<code>a*b*c</code> x*y*"
        );
    }

    #[test]
    fn highlight_raw_strings() {
        let h = super::highlight(r###"let p = r#"a "b" {c}"# + r"\d""###);
        assert!(
            h.contains(r#"<span class="s">r#&quot;a &quot;b&quot; {c}&quot;#</span>"#),
            "{h}"
        );
        assert!(
            h.contains(r#"<span class="s">r&quot;\d&quot;</span>"#),
            "{h}"
        );
        // an identifier ending in r before a string is not a raw string
        let h = super::highlight(r#"bar"x""#);
        assert!(!h.contains("r&quot;x"), "{h}");
    }
}
