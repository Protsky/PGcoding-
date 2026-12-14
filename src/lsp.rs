//! `pg lsp`: a Language Server Protocol server over stdin/stdout.
//!
//! Diagnostics on open/change, hover (types and signatures), go to definition,
//! find references, call hierarchy, rename, inlay hints (inferred `let` types), code actions (quick fixes
//! from diagnostics), completion (after `.`, and names in scope), document symbols,
//! formatting. `pg query` answers the same queries as one-shot JSON commands, and renames
//! are checked (`checked_rename`) in both.
//! Every request re-checks the document from its in-memory text; the checker is
//! fast enough for that, and it keeps the server stateless and simple.

use crate::ast::{Item, Module, Span};
use crate::json::{self, Json, n, obj, s};
use crate::lexer::{Lexer, Tok};
use crate::tir::{Program, TBlock, TExpr, TExprKind, TPart, TStmt, Ty, ty_key};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

#[derive(Clone)]
struct Doc {
    text: String,
}

/// Result of checking one document.
struct Analysis {
    prog: Option<Program>,
    /// (module prefix, file id, AST) of every loaded module
    mods: Vec<(String, u32, Module)>,
    files: Vec<String>,
    /// file id of the analyzed document
    fid: u32,
    diags: Vec<crate::diag::Diag>,
}

pub fn run() -> std::process::ExitCode {
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    let mut docs: HashMap<String, Doc> = HashMap::new();
    let mut shutdown = false;
    loop {
        let Some(msg) = read_message(&mut input) else {
            break;
        };
        let Ok(req) = json::parse(&msg) else {
            // JSON-RPC: a message that does not parse gets a parse error, not silence (a
            // client waiting for its answer would wait forever)
            send(&obj(vec![
                ("jsonrpc", s("2.0")),
                ("id", Json::Null),
                (
                    "error",
                    obj(vec![("code", n(-32700)), ("message", s("parse error"))]),
                ),
            ]));
            continue;
        };
        let method = req.get("method").str().unwrap_or("").to_string();
        let id = req.get("id").clone();
        let params = req.get("params").clone();
        let result: Option<Json> = match method.as_str() {
            "initialize" => Some(obj(vec![
                (
                    "capabilities",
                    obj(vec![
                        ("textDocumentSync", n(1)),
                        ("hoverProvider", Json::Bool(true)),
                        ("definitionProvider", Json::Bool(true)),
                        ("documentFormattingProvider", Json::Bool(true)),
                        ("documentSymbolProvider", Json::Bool(true)),
                        ("referencesProvider", Json::Bool(true)),
                        ("callHierarchyProvider", Json::Bool(true)),
                        (
                            "renameProvider",
                            obj(vec![("prepareProvider", Json::Bool(true))]),
                        ),
                        ("inlayHintProvider", Json::Bool(true)),
                        ("codeActionProvider", Json::Bool(true)),
                        (
                            "completionProvider",
                            obj(vec![("triggerCharacters", Json::Arr(vec![s(".")]))]),
                        ),
                    ]),
                ),
                (
                    "serverInfo",
                    obj(vec![
                        ("name", s("pg")),
                        ("version", s(env!("CARGO_PKG_VERSION"))),
                    ]),
                ),
            ])),
            "shutdown" => {
                shutdown = true;
                Some(Json::Null)
            }
            "exit" => break,
            "textDocument/didOpen" => {
                let uri = params
                    .at("textDocument.uri")
                    .str()
                    .unwrap_or("")
                    .to_string();
                let text = params
                    .at("textDocument.text")
                    .str()
                    .unwrap_or("")
                    .to_string();
                docs.insert(uri.clone(), Doc { text });
                publish(&uri, &docs);
                None
            }
            "textDocument/didChange" => {
                let uri = params
                    .at("textDocument.uri")
                    .str()
                    .unwrap_or("")
                    .to_string();
                if let Json::Arr(changes) = params.get("contentChanges") {
                    if let Some(text) = changes.last().and_then(|c| c.get("text").str()) {
                        docs.insert(
                            uri.clone(),
                            Doc {
                                text: text.to_string(),
                            },
                        );
                    }
                }
                publish(&uri, &docs);
                None
            }
            "textDocument/didSave" => {
                let uri = params
                    .at("textDocument.uri")
                    .str()
                    .unwrap_or("")
                    .to_string();
                publish(&uri, &docs);
                None
            }
            "textDocument/didClose" => {
                let uri = params
                    .at("textDocument.uri")
                    .str()
                    .unwrap_or("")
                    .to_string();
                docs.remove(&uri);
                send(&obj(vec![
                    ("jsonrpc", s("2.0")),
                    ("method", s("textDocument/publishDiagnostics")),
                    (
                        "params",
                        obj(vec![("uri", s(uri)), ("diagnostics", Json::Arr(vec![]))]),
                    ),
                ]));
                None
            }
            "textDocument/hover" => Some(with_doc(&params, &docs, hover)),
            "textDocument/definition" => Some(with_doc(&params, &docs, definition)),
            "textDocument/completion" => Some(with_doc(&params, &docs, completion)),
            "textDocument/documentSymbol" => Some(with_doc(&params, &docs, symbols)),
            "textDocument/references" => Some(with_doc_and_files(
                &params,
                &docs,
                Json::Null,
                references_req,
            )),
            "textDocument/prepareCallHierarchy" => Some(with_doc_and_files(
                &params,
                &docs,
                Json::Null,
                prepare_call_hierarchy,
            )),
            "callHierarchy/incomingCalls" => Some(call_hierarchy(&params, &docs, true)),
            "callHierarchy/outgoingCalls" => Some(call_hierarchy(&params, &docs, false)),
            "textDocument/prepareRename" => Some(with_doc_and_files(
                &params,
                &docs,
                Json::Null,
                prepare_rename,
            )),
            "textDocument/rename" => {
                match with_doc_and_files(&params, &docs, Err("document is not open".into()), rename)
                {
                    Ok(edit) => Some(edit),
                    Err(msg) => {
                        send(&obj(vec![
                            ("jsonrpc", s("2.0")),
                            ("id", id.clone()),
                            ("error", obj(vec![("code", n(-32803)), ("message", s(msg))])),
                        ]));
                        None
                    }
                }
            }
            "textDocument/inlayHint" => Some(with_doc(&params, &docs, inlay_hints)),
            "textDocument/codeAction" => Some(code_actions(&params, &docs)),
            "textDocument/formatting" => {
                let uri = params.at("textDocument.uri").str().unwrap_or("");
                Some(match docs.get(uri) {
                    Some(d) => match crate::fmt::format(&d.text, 0) {
                        Ok(out) if out != d.text => {
                            let lines = d.text.lines().count() + 1;
                            Json::Arr(vec![obj(vec![
                                ("range", range(0, 0, lines as u32, 0)),
                                ("newText", s(out)),
                            ])])
                        }
                        _ => Json::Arr(vec![]),
                    },
                    None => Json::Null,
                })
            }
            _ => {
                if !id.is_null() {
                    // unknown request: answer with "method not found"
                    send(&obj(vec![
                        ("jsonrpc", s("2.0")),
                        ("id", id.clone()),
                        (
                            "error",
                            obj(vec![
                                ("code", n(-32601)),
                                ("message", s(format!("unsupported: {}", method))),
                            ]),
                        ),
                    ]));
                }
                None
            }
        };
        if let Some(r) = result {
            if !id.is_null() {
                send(&obj(vec![("jsonrpc", s("2.0")), ("id", id), ("result", r)]));
            }
        }
    }
    if shutdown {
        std::process::ExitCode::SUCCESS
    } else {
        std::process::ExitCode::from(1)
    }
}

// ------------------------------------------------------------------ transport

fn read_message(r: &mut impl BufRead) -> Option<String> {
    let mut len = None;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some(v) = line.strip_prefix("Content-Length:") {
            len = v.trim().parse::<usize>().ok();
        }
    }
    let mut buf = vec![0u8; len?];
    r.read_exact(&mut buf).ok()?;
    String::from_utf8(buf).ok()
}

fn send(j: &Json) {
    let body = j.to_string();
    let mut out = std::io::stdout().lock();
    let _ = write!(out, "Content-Length: {}\r\n\r\n{}", body.len(), body);
    let _ = out.flush();
}

// ------------------------------------------------------------------ documents and analysis

pub fn uri_to_path(uri: &str) -> PathBuf {
    let p = uri_to_path_str(uri);
    // Windows: `C:/x` works, but paths printed or compared later use `\`
    if cfg!(windows) {
        PathBuf::from(p.replace('/', "\\"))
    } else {
        PathBuf::from(p)
    }
}

/// `file:///home/a%20b/x.pg` -> `/home/a b/x.pg`; `file:///C:/x.pg` (or `C%3A`) -> `C:/x.pg`.
fn uri_to_path_str(uri: &str) -> String {
    let p = uri.strip_prefix("file://").unwrap_or(uri);
    let mut out = Vec::new();
    let b = p.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&p[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    let s = String::from_utf8_lossy(&out).to_string();
    // a Windows drive: `/C:/...`
    let d = s.as_bytes();
    if d.len() >= 3 && d[0] == b'/' && d[1].is_ascii_alphabetic() && d[2] == b':' {
        return s[1..].to_string();
    }
    s
}

fn path_to_uri(p: &str) -> String {
    let abs = std::fs::canonicalize(p)
        .map(|x| x.to_string_lossy().to_string())
        .unwrap_or(p.to_string());
    encode_path_uri(&abs)
}

/// A file URI for an absolute path, Unix or Windows (`C:\x`, or `\\?\C:\x` as
/// `canonicalize` gives it there): `file:///C:/x`.
fn encode_path_uri(abs: &str) -> String {
    let mut path = abs.strip_prefix(r"\\?\").unwrap_or(abs).replace('\\', "/");
    if !path.starts_with('/') {
        path.insert(0, '/');
    }
    let mut o = String::from("file://");
    for c in path.bytes() {
        if c.is_ascii_alphanumeric() || b"/-_.~".contains(&c) {
            o.push(c as char);
        } else {
            o.push_str(&format!("%{:02X}", c));
        }
    }
    o
}

fn analyze(uri: &str, docs: &HashMap<String, Doc>) -> Analysis {
    let path = uri_to_path(uri);
    // open documents shadow the files on disk
    let overlay: HashMap<PathBuf, String> = docs
        .iter()
        .map(|(u, d)| {
            (
                std::fs::canonicalize(uri_to_path(u)).unwrap_or(uri_to_path(u)),
                d.text.clone(),
            )
        })
        .collect();
    crate::set_overlay(overlay);
    let file = path.to_string_lossy().to_string();
    let project = path
        .parent()
        .and_then(crate::pkg::find_root)
        .and_then(|r| crate::pkg::resolve(&r, false, false).ok());
    let mut sm = crate::diag::SourceMap::default();
    let mut a = Analysis {
        prog: None,
        mods: vec![],
        files: vec![],
        fid: 0,
        diags: vec![],
    };
    match crate::load_modules(&file, &mut sm, project.as_ref()) {
        Ok(mods) => {
            a.mods = mods
                .iter()
                .map(|m| {
                    let fid = m
                        .ast
                        .items
                        .first()
                        .map(item_span)
                        .map(|s| s.file)
                        .unwrap_or(u32::MAX);
                    (m.prefix.clone(), fid, m.ast.clone())
                })
                .collect();
            let names: Vec<String> = sm.files.iter().map(|f| f.0.clone()).collect();
            match crate::check::check_program(mods, names) {
                Ok(p) => a.prog = Some(p),
                Err(ds) => a.diags = ds,
            }
        }
        Err(ds) => a.diags = ds,
    }
    a.files = sm.files.iter().map(|f| f.0.clone()).collect();
    a.fid = a.files.iter().position(|f| *f == file).unwrap_or(1) as u32;
    crate::set_overlay(HashMap::new());
    a
}

fn item_span(i: &Item) -> Span {
    match i {
        Item::Fn(f) => f.span,
        Item::Struct(s) => s.span,
        Item::Enum(e) => e.span,
        Item::Alias(a) => a.span,
        Item::Const(k) => k.span,
        Item::Impl(im) => im.span,
        Item::Trait(t) => t.span,
        Item::Test(t) => t.span,
        Item::Import(im) => im.span,
        Item::Extern(e) => e.span,
    }
}

fn range(l1: u32, c1: u32, l2: u32, c2: u32) -> Json {
    obj(vec![
        ("start", obj(vec![("line", n(l1)), ("character", n(c1))])),
        ("end", obj(vec![("line", n(l2)), ("character", n(c2))])),
    ])
}

/// Range of the token starting at `sp` (1-based line/col) in `text`.
fn span_range(text: &str, sp: Span) -> Json {
    let l = sp.line.saturating_sub(1);
    let c = sp.col.saturating_sub(1);
    let len = token_len_at(text, sp).max(1);
    range(l, c, l, c + len)
}

fn token_len_at(text: &str, sp: Span) -> u32 {
    let Ok(toks) = Lexer::new(text, sp.file).tokenize() else {
        return 1;
    };
    for (i, t) in toks.iter().enumerate() {
        if t.span.line == sp.line && t.span.col == sp.col {
            if let Tok::Ident(name) = &t.tok {
                return name.chars().count() as u32;
            }
            if let Some(nx) = toks.get(i + 1) {
                if nx.span.line == sp.line && nx.span.col > sp.col {
                    return nx.span.col - sp.col;
                }
            }
            return 1;
        }
    }
    1
}

fn publish(uri: &str, docs: &HashMap<String, Doc>) {
    let a = analyze(uri, docs);
    let text = docs.get(uri).map(|d| d.text.clone()).unwrap_or_default();
    let mut out = vec![];
    for d in &a.diags {
        let in_doc = d.span.file == a.fid;
        let (r, msg) = if in_doc {
            (span_range(&text, Span { file: 0, ..d.span }), d.msg.clone())
        } else {
            // an error in another file: show it at the top of this one
            let f = a
                .files
                .get(d.span.file as usize)
                .cloned()
                .unwrap_or_default();
            (
                range(0, 0, 0, 1),
                format!("{} ({}:{}:{})", d.msg, f, d.span.line, d.span.col),
            )
        };
        let mut message = msg;
        if let Some(h) = &d.help {
            message.push_str(&format!("\nhelp: {}", h));
        }
        out.push(obj(vec![
            ("range", r),
            ("severity", n(1)),
            ("code", s(d.code)),
            ("source", s("pg")),
            ("message", s(message)),
        ]));
    }
    send(&obj(vec![
        ("jsonrpc", s("2.0")),
        ("method", s("textDocument/publishDiagnostics")),
        (
            "params",
            obj(vec![("uri", s(uri)), ("diagnostics", Json::Arr(out))]),
        ),
    ]));
}

fn with_doc(params: &Json, docs: &HashMap<String, Doc>, f: fn(&Ctx) -> Json) -> Json {
    let uri = params.at("textDocument.uri").str().unwrap_or("");
    let Some(doc) = docs.get(uri) else {
        return Json::Null;
    };
    let line = params.at("position.line").num().unwrap_or(0.0) as u32 + 1;
    let col = params.at("position.character").num().unwrap_or(0.0) as u32 + 1;
    let a = analyze(uri, docs);
    let ctx = Ctx {
        uri,
        text: &doc.text,
        line,
        col,
        a: &a,
    };
    f(&ctx)
}

struct Ctx<'a> {
    uri: &'a str,
    text: &'a str,
    line: u32,
    col: u32,
    a: &'a Analysis,
}

impl Ctx<'_> {
    /// The identifier under the cursor and its start column (also inside string interpolation).
    fn ident(&self) -> Option<(String, u32)> {
        let line: Vec<char> = self
            .text
            .lines()
            .nth(self.line as usize - 1)?
            .chars()
            .collect();
        let is_id = |c: char| c.is_alphanumeric() || c == '_';
        let mut i = (self.col as usize).saturating_sub(1).min(line.len());
        if i == line.len() || !is_id(line[i]) {
            if i > 0 && is_id(line[i - 1]) {
                i -= 1;
            } else {
                return None;
            }
        }
        let mut a = i;
        while a > 0 && is_id(line[a - 1]) {
            a -= 1;
        }
        let mut b = i;
        while b < line.len() && is_id(line[b]) {
            b += 1;
        }
        let w: String = line[a..b].iter().collect();
        if w.starts_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        Some((w, a as u32 + 1))
    }
}

// ------------------------------------------------------------------ typed-IR queries

/// What an expression refers to, by name, for hover and definition.
enum Target {
    Local {
        name: String,
        ty: Ty,
        decl: Span,
    },
    Func(String),
    /// field `name` of struct `owner` (qualified)
    Field {
        name: String,
        ty: Ty,
        owner: String,
    },
    Variant {
        name: String,
        ty: Ty,
    },
}

fn target_name(t: &Target) -> &str {
    match t {
        Target::Local { name, .. } | Target::Field { name, .. } | Target::Variant { name, .. } => {
            name
        }
        Target::Func(f) => f.rsplit('.').next().unwrap_or(f),
    }
}

/// Every named reference in the program, with its span.
fn references(p: &Program) -> Vec<(Span, Target)> {
    let mut out = vec![];
    for f in p.fns.values() {
        for (i, l) in f.locals.iter().enumerate() {
            if !l.is_capture && l.span.line > 0 {
                let _ = i;
                out.push((
                    l.span,
                    Target::Local {
                        name: l.name.clone(),
                        ty: l.ty.clone(),
                        decl: l.span,
                    },
                ));
            }
        }
        let mut v = |e: &TExpr| {
            let t = match &e.kind {
                TExprKind::Local(id) => {
                    let l = &f.locals[*id];
                    Some(Target::Local {
                        name: l.name.clone(),
                        ty: l.ty.clone(),
                        decl: l.span,
                    })
                }
                TExprKind::Call { func, .. } | TExprKind::FnRef { func, .. } => {
                    Some(Target::Func(func.clone()))
                }
                TExprKind::Field(b, idx) => match &b.ty {
                    Ty::Adt(sn, _) => {
                        p.structs
                            .get(sn)
                            .and_then(|s| s.fields.get(*idx))
                            .map(|(fname, _)| Target::Field {
                                name: fname.clone(),
                                ty: e.ty.clone(),
                                owner: sn.clone(),
                            })
                    }
                    _ => None,
                },
                TExprKind::Variant { index, .. } => match &e.ty {
                    Ty::Adt(en, _) => {
                        p.enums
                            .get(en)
                            .and_then(|x| x.variants.get(*index))
                            .map(|(vn, _)| Target::Variant {
                                name: vn.clone(),
                                ty: e.ty.clone(),
                            })
                    }
                    _ => None,
                },
                _ => None,
            };
            if let Some(t) = t {
                out.push((e.span, t));
            }
        };
        walk_block(&f.body, &mut v);
        for e in f.requires.iter().chain(f.ensures.iter()) {
            walk_expr(e, &mut v);
        }
    }
    // field names in struct literals and assignments (accesses are also in the typed IR)
    for (sp, q, i) in &p.field_uses {
        if let Some((fname, ty)) = p.structs.get(q).and_then(|s| s.fields.get(*i)) {
            out.push((
                *sp,
                Target::Field {
                    name: fname.clone(),
                    ty: ty.clone(),
                    owner: q.clone(),
                },
            ));
        }
    }
    out
}

/// The declaration of field `name` of struct `owner`.
fn field_decl(a: &Analysis, owner: &str, name: &str) -> Option<Span> {
    for (prefix, _, m) in &a.mods {
        for it in &m.items {
            if let Item::Struct(st) = it {
                if format!("{}.{}", prefix, st.name) == owner {
                    return st.fields.iter().find(|f| f.0 == name).map(|f| f.2);
                }
            }
        }
    }
    None
}

fn walk_block(b: &TBlock, v: &mut dyn FnMut(&TExpr)) {
    for st in &b.stmts {
        match st {
            TStmt::Let(_, e) | TStmt::Expr(e) => walk_expr(e, v),
            TStmt::Assign(_, e) => walk_expr(e, v),
            TStmt::While(c, body) => {
                walk_expr(c, v);
                walk_block(body, v);
            }
            TStmt::ForRange {
                lo, hi, inv, body, ..
            } => {
                walk_expr(lo, v);
                walk_expr(hi, v);
                inv.iter().for_each(|i| walk_expr(i, v));
                walk_block(body, v);
            }
            TStmt::ForArray { arr, body, .. } => {
                walk_expr(arr, v);
                walk_block(body, v);
            }
            TStmt::Return(Some(e), _) => walk_expr(e, v),
            _ => {}
        }
    }
    if let Some(t) = &b.tail {
        walk_expr(t, v);
    }
}

fn walk_expr(e: &TExpr, v: &mut dyn FnMut(&TExpr)) {
    v(e);
    match &e.kind {
        TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => {
            for a in args {
                walk_expr(&a.expr, v);
            }
        }
        TExprKind::CallValue { callee, args } => {
            walk_expr(callee, v);
            for a in args {
                walk_expr(a, v);
            }
        }
        TExprKind::Variant { args, .. }
        | TExprKind::StructLit(args)
        | TExprKind::Tuple(args)
        | TExprKind::Array(args) => {
            for a in args {
                walk_expr(a, v);
            }
        }
        TExprKind::Field(b, _)
        | TExprKind::TupleField(b, _)
        | TExprKind::Unary(_, b)
        | TExprKind::Try(b, _)
        | TExprKind::Assert(b, _)
        | TExprKind::ToDyn(b) => walk_expr(b, v),
        TExprKind::Index(a, b) | TExprKind::Binary(_, a, b) => {
            walk_expr(a, v);
            walk_expr(b, v);
        }
        TExprKind::Quant { lo, hi, body, .. } => {
            walk_expr(lo, v);
            walk_expr(hi, v);
            walk_expr(body, v);
        }
        TExprKind::If(c, t, f) => {
            walk_expr(c, v);
            walk_block(t, v);
            if let Some(f) = f {
                walk_block(f, v);
            }
        }
        TExprKind::Match(s, arms) => {
            walk_expr(s, v);
            for a in arms {
                if let Some(g) = &a.guard {
                    walk_expr(g, v);
                }
                walk_expr(&a.body, v);
            }
        }
        TExprKind::Block(b) => walk_block(b, v),
        TExprKind::Interp(parts) => {
            for p in parts {
                if let TPart::Expr(e) = p {
                    walk_expr(e, v);
                }
            }
        }
        _ => {}
    }
}

/// The reference under the cursor: same name, same line, nearest start at or before it.
fn target_at(c: &Ctx) -> Option<Target> {
    let p = c.a.prog.as_ref()?;
    let (name, col) = c.ident()?;
    let mut best: Option<(u32, Target)> = None;
    for (sp, t) in references(p) {
        if sp.file != c.a.fid || sp.line != c.line || sp.col > col || target_name(&t) != name {
            continue;
        }
        if best.as_ref().is_none_or(|(bc, _)| sp.col >= *bc) {
            best = Some((sp.col, t));
        }
    }
    best.map(|(_, t)| t)
}

// ------------------------------------------------------------------ call graph

/// The function a lifted lambda belongs to (`main.f.lambda0.lambda1` -> `main.f`).
pub(crate) fn owner_of(name: &str) -> &str {
    let mut n = name;
    while let Some((head, last)) = n.rsplit_once('.') {
        if last.starts_with("lambda") && last[6..].chars().all(|c| c.is_ascii_digit()) {
            n = head;
        } else {
            break;
        }
    }
    n
}

/// Every call or reference to a function: (calling function, called function, span of the
/// call). Lambdas count as part of the function they are written in, and a reference to a
/// function as a value counts as a call. A call of a trait method (through `dyn` or a
/// bounded type parameter) is a call of every user implementation of it.
pub(crate) fn call_edges(p: &Program) -> Vec<(String, String, Span)> {
    let mut out = vec![];
    for f in p.fns.values() {
        let owner = owner_of(&f.name).to_string();
        let mut v = |e: &TExpr| match &e.kind {
            TExprKind::Call { func, .. } | TExprKind::FnRef { func, .. } => {
                let impls = trait_impls_of(p, func);
                if impls.is_empty() {
                    out.push((owner.clone(), func.clone(), e.span));
                }
                for g in impls {
                    out.push((owner.clone(), g, e.span));
                }
            }
            // operators and interpolation call user `eq`, `cmp` and `show` implementations
            TExprKind::Binary(op, a, _) => {
                use crate::ast::BinOp;
                let used: &[(&str, &str)] = match op {
                    BinOp::Eq | BinOp::Ne => &[("Eq", "eq"), ("Ord", "cmp")],
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => &[("Ord", "cmp")],
                    _ => &[],
                };
                for g in operator_impls(p, &a.ty, used) {
                    out.push((owner.clone(), g, e.span));
                }
            }
            TExprKind::Interp(parts) => {
                for part in parts {
                    if let TPart::Expr(x) = part {
                        for g in operator_impls(p, &x.ty, &[("Show", "show")]) {
                            out.push((owner.clone(), g, x.span));
                        }
                    }
                }
            }
            _ => {}
        };
        walk_block(&f.body, &mut v);
        for e in f.requires.iter().chain(f.ensures.iter()) {
            walk_expr(e, &mut v);
        }
    }
    out
}

/// The user implementations of trait method `func` (`main.Shape.area`), or none when
/// `func` is not a trait method.
fn trait_impls_of(p: &Program, func: &str) -> Vec<String> {
    if !p.trait_methods.contains(func) {
        return vec![];
    }
    let Some((tq, m)) = func.rsplit_once('.') else {
        return vec![];
    };
    let mut out: Vec<String> = p
        .trait_impls
        .keys()
        .filter(|(t, _)| crate::tir::trait_qname(t) == tq)
        .filter_map(|(_, ty)| p.methods.get(&(ty.clone(), m.to_string())).cloned())
        .collect();
    out.sort();
    out
}

/// The user implementations an operator on a value of type `t` calls: the first of
/// `used` ((trait, method), in the order codegen tries them) that `t` implements, or for a
/// type parameter every user implementation of each.
fn operator_impls(p: &Program, t: &Ty, used: &[(&str, &str)]) -> Vec<String> {
    let mut out = vec![];
    for (tr, m) in used {
        if matches!(t, Ty::Param(_)) {
            for (_, ty) in p.trait_impls.keys().filter(|(k, _)| k == tr) {
                out.extend(p.methods.get(&(ty.clone(), m.to_string())).cloned());
            }
        } else if let Some(k) = ty_key(t) {
            if p.trait_impls.contains_key(&(tr.to_string(), k.clone())) {
                if let Some(f) = p.methods.get(&(k, m.to_string())) {
                    return vec![f.clone()];
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// How a function is shown in call results: tests by their name.
fn fn_label(p: &Program, q: &str) -> String {
    match p.fns.get(q).and_then(|f| f.test_name.as_ref()) {
        Some(t) => format!("test \"{}\"", t),
        None => q.to_string(),
    }
}

/// The last line of a function's body (the closing brace is at most one line later).
fn last_line(f: &crate::tir::TFn) -> u32 {
    let mut last = f.span.line;
    walk_block(&f.body, &mut |e: &TExpr| {
        if e.span.file == f.span.file {
            last = last.max(e.span.line);
        }
    });
    last
}

/// The function named under the cursor, else the (non-lambda) function whose body holds it.
fn function_at(c: &Ctx) -> Option<String> {
    let p = c.a.prog.as_ref()?;
    if let Some(Target::Func(f)) = target_at(c).or_else(|| decl_target(c)) {
        return Some(f);
    }
    p.fns
        .iter()
        .filter(|(_, f)| {
            !f.is_lambda
                && f.span.file == c.a.fid
                && f.span.line <= c.line
                && c.line <= last_line(f) + 1
        })
        .max_by_key(|(q, f)| (f.span.line, f.span.col, (*q).clone()))
        .map(|(q, _)| q.clone())
}

/// A call site as JSON: the calling or called function and where the call is.
fn call_site(c: &Ctx, files: &Files, func: &str, at: Span, callee: &str) -> Json {
    let p = c.a.prog.as_ref().unwrap();
    let path = c.a.files.get(at.file as usize).cloned().unwrap_or_default();
    let short = callee.rsplit('.').next().unwrap_or(callee);
    let at = name_at(&files.text(&path), at, short).unwrap_or(at);
    obj(vec![
        ("function", s(fn_label(p, func))),
        ("file", s(display_path(Path::new(&path)))),
        ("line", n(at.line)),
        ("col", n(at.col)),
    ])
}

/// `pg query calls`: who calls the function at the cursor, what it calls, and which tests
/// reach it through calls.
fn calls(c: &Ctx, files: &Files) -> Result<Json, String> {
    let p = c.a.prog.as_ref().ok_or("the program has errors")?;
    let f = function_at(c).ok_or("no function here")?;
    let tf = p.fns.get(&f).ok_or("no function here")?;
    let edges = call_edges(p);
    let mut callers: Vec<(Span, String)> = edges
        .iter()
        .filter(|(from, to, _)| to == &f && from != &f)
        .map(|(from, _, sp)| (*sp, from.clone()))
        .collect();
    callers.sort_by_key(|(sp, q)| (sp.file, sp.line, sp.col, q.clone()));
    callers.dedup();
    let mut callees: Vec<(Span, String)> = edges
        .iter()
        .filter(|(from, _, _)| from == &f)
        .map(|(_, to, sp)| (*sp, to.clone()))
        .collect();
    callees.sort_by_key(|(sp, q)| (sp.file, sp.line, sp.col, q.clone()));
    callees.dedup();
    // tests that reach `f`: walk the calls forward from each test
    let mut graph: HashMap<&str, Vec<&str>> = HashMap::new();
    for (from, to, _) in &edges {
        graph.entry(from.as_str()).or_default().push(to.as_str());
    }
    let mut tests = vec![];
    for t in &p.tests {
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut todo = vec![t.as_str()];
        while let Some(x) = todo.pop() {
            if seen.insert(x) {
                todo.extend(graph.get(x).into_iter().flatten().copied());
            }
        }
        if seen.contains(f.as_str()) && t != &f {
            tests.push(s(fn_label(p, t)));
        }
    }
    let path =
        c.a.files
            .get(tf.span.file as usize)
            .cloned()
            .unwrap_or_default();
    let short = f.rsplit('.').next().unwrap_or(&f);
    let at = name_at(&files.text(&path), tf.span, short).unwrap_or(tf.span);
    Ok(obj(vec![
        ("function", s(fn_label(p, &f))),
        (
            "signature",
            match tf.test_name {
                Some(_) => Json::Null,
                None => fn_signature(p, &f).map(s).unwrap_or(Json::Null),
            },
        ),
        ("file", s(display_path(Path::new(&path)))),
        ("line", n(at.line)),
        ("col", n(at.col)),
        (
            "callers",
            Json::Arr(
                callers
                    .iter()
                    .map(|(sp, q)| call_site(c, files, q, *sp, &f))
                    .collect(),
            ),
        ),
        (
            "callees",
            Json::Arr(
                callees
                    .iter()
                    .map(|(sp, q)| call_site(c, files, q, *sp, q))
                    .collect(),
            ),
        ),
        ("tests", Json::Arr(tests)),
    ]))
}

/// An LSP call hierarchy item for function `q` (`data.func` names it for later requests).
fn fn_item(a: &Analysis, files: &Files, q: &str) -> Option<Json> {
    let p = a.prog.as_ref()?;
    let tf = p.fns.get(q)?;
    let path = a.files.get(tf.span.file as usize).cloned()?;
    let short = q.rsplit('.').next().unwrap_or(q);
    let text = files.text(&path);
    let r = match name_at(&text, tf.span, short) {
        Some(at) => name_range(at, short),
        None => span_range(&text, Span { file: 0, ..tf.span }),
    };
    Some(obj(vec![
        ("name", s(fn_label(p, q).rsplit('.').next().unwrap_or(q))),
        ("kind", n(12)),
        ("detail", fn_signature(p, q).map(s).unwrap_or(s(""))),
        ("uri", s(path_to_uri(&path))),
        ("range", r.clone()),
        ("selectionRange", r),
        ("data", obj(vec![("func", s(q))])),
    ]))
}

fn prepare_call_hierarchy(c: &Ctx, files: &Files, _params: &Json) -> Json {
    match function_at(c).and_then(|f| fn_item(c.a, files, &f)) {
        Some(item) => Json::Arr(vec![item]),
        None => Json::Null,
    }
}

/// `callHierarchy/incomingCalls` and `outgoingCalls`: calls grouped by the other function,
/// with the ranges of the call sites (which are in the caller's file).
fn call_hierarchy(params: &Json, docs: &HashMap<String, Doc>, incoming: bool) -> Json {
    let uri = params.at("item.uri").str().unwrap_or("");
    let Some(f) = params.at("item.data.func").str() else {
        return Json::Null;
    };
    let a = analyze(uri, docs);
    let Some(p) = a.prog.as_ref() else {
        return Json::Null;
    };
    let files = Files { docs };
    let mut groups: Vec<(String, Vec<Json>)> = vec![];
    for (from, to, sp) in call_edges(p) {
        let other = match (incoming, from == f, to == f) {
            (true, false, true) => from,
            (false, true, _) => to.clone(),
            _ => continue,
        };
        let path = a.files.get(sp.file as usize).cloned().unwrap_or_default();
        let short = to.rsplit('.').next().unwrap_or(&to).to_string();
        let r = match name_at(&files.text(&path), sp, &short) {
            Some(at) => name_range(at, &short),
            None => span_range(&files.text(&path), Span { file: 0, ..sp }),
        };
        match groups.iter_mut().find(|(q, _)| *q == other) {
            Some((_, rs)) => {
                if !rs.contains(&r) {
                    rs.push(r)
                }
            }
            None => groups.push((other, vec![r])),
        }
    }
    groups.sort_by(|x, y| x.0.cmp(&y.0));
    let key = if incoming { "from" } else { "to" };
    Json::Arr(
        groups
            .into_iter()
            .map(|(q, rs)| {
                let item = fn_item(&a, &files, &q).unwrap_or_else(|| {
                    // a function without a body here (an extern or builtin trait method)
                    obj(vec![
                        ("name", s(q.rsplit('.').next().unwrap_or(&q))),
                        ("kind", n(12)),
                        ("uri", s(uri)),
                        ("range", rs[0].clone()),
                        ("selectionRange", rs[0].clone()),
                        ("data", obj(vec![("func", s(q.as_str()))])),
                    ])
                });
                obj(vec![(key, item), ("fromRanges", Json::Arr(rs))])
            })
            .collect(),
    )
}

fn show_ty(t: &Ty) -> String {
    t.to_string().replace("main.", "").replace("std.", "")
}

pub(crate) fn fn_signature(p: &Program, func: &str) -> Option<String> {
    let f = p.fns.get(func)?;
    let ps: Vec<String> = f
        .params
        .iter()
        .map(|&id| {
            let l = &f.locals[id];
            let io = if l.inout { "inout " } else { "" };
            if l.name == "self" {
                format!("{}self", io)
            } else {
                format!("{}{}: {}", io, l.name, show_ty(&l.ty))
            }
        })
        .collect();
    let tps = if f.type_params.is_empty() {
        String::new()
    } else {
        format!("[{}]", f.type_params.join(", "))
    };
    let name = func
        .strip_prefix("main.")
        .or_else(|| func.strip_prefix("std."))
        .unwrap_or(func);
    Some(format!(
        "fn {}{}({}) -> {}",
        name,
        tps,
        ps.join(", "),
        show_ty(&f.ret)
    ))
}

fn doc_of(a: &Analysis, func: &str) -> String {
    let short = func.rsplit('.').next().unwrap_or(func);
    for (_, _, m) in &a.mods {
        for it in &m.items {
            match it {
                Item::Fn(f) if f.name == short => return f.doc.clone(),
                Item::Impl(im) => {
                    if let Some(f) = im
                        .fns
                        .iter()
                        .find(|f| f.name == short && func.contains(&format!("{}.", im.type_name)))
                    {
                        return f.doc.clone();
                    }
                }
                _ => {}
            }
        }
    }
    String::new()
}

fn hover(c: &Ctx) -> Json {
    let Some(t) = target_at(c) else {
        return Json::Null;
    };
    let p = c.a.prog.as_ref().unwrap();
    let text = match &t {
        Target::Local { name, ty, .. } => format!("```pg\n{}: {}\n```", name, show_ty(ty)),
        Target::Func(f) => {
            let sig = fn_signature(p, f).unwrap_or_else(|| f.clone());
            let doc = doc_of(c.a, f);
            if doc.trim().is_empty() {
                format!("```pg\n{}\n```", sig)
            } else {
                format!("```pg\n{}\n```\n\n{}", sig, doc.trim())
            }
        }
        Target::Field { name, ty, .. } => format!("```pg\n(field) {}: {}\n```", name, show_ty(ty)),
        Target::Variant { name, ty } => format!("```pg\n{}: {}\n```", name, show_ty(ty)),
    };
    obj(vec![(
        "contents",
        obj(vec![("kind", s("markdown")), ("value", s(text))]),
    )])
}

/// The location of a declaration at `sp`: its name `name` when it is on that line at or
/// after `sp` (a `let`, `fn`, ... span starts at the keyword), else the token at `sp`.
fn location(a: &Analysis, sp: Span, name: &str) -> Json {
    let file = a.files.get(sp.file as usize).cloned().unwrap_or_default();
    let text = crate::read_source(Path::new(&file)).unwrap_or_default();
    let r = match name_at(&text, sp, name) {
        Some(at) if !name.is_empty() => name_range(at, name),
        _ => span_range(&text, Span { file: 0, ..sp }),
    };
    obj(vec![("uri", s(path_to_uri(&file))), ("range", r)])
}

fn definition(c: &Ctx) -> Json {
    if let Some(t) = target_at(c) {
        match t {
            Target::Local { decl, name, .. } => return location(c.a, decl, &name),
            Target::Field { owner, name, .. } => {
                if let Some(sp) = field_decl(c.a, &owner, &name) {
                    return location(c.a, sp, &name);
                }
            }
            Target::Func(f) => {
                if let Some(tf) = c.a.prog.as_ref().and_then(|p| p.fns.get(&f)) {
                    let short = f.rsplit('.').next().unwrap_or(&f);
                    return location(c.a, tf.span, short);
                }
            }
            _ => {}
        }
    }
    // fall back to declarations by name (works even when the program has type errors)
    let Some((name, _)) = c.ident() else {
        return Json::Null;
    };
    for (_, _, m) in &c.a.mods {
        for it in &m.items {
            let hit = match it {
                Item::Fn(f) if f.name == name => Some(f.span),
                Item::Struct(s) if s.name == name => Some(s.span),
                Item::Struct(s) => s.fields.iter().find(|f| f.0 == name).map(|f| f.2),
                Item::Enum(e) if e.name == name => Some(e.span),
                Item::Alias(a) if a.name == name => Some(a.span),
                Item::Const(k) if k.name == name => Some(k.span),
                Item::Enum(e) => e.variants.iter().find(|v| v.name == name).map(|v| v.span),
                Item::Trait(t) if t.name == name => Some(t.span),
                Item::Trait(t) => t
                    .methods
                    .iter()
                    .find(|(f, _)| f.name == name)
                    .map(|(f, _)| f.span),
                Item::Impl(im) => im.fns.iter().find(|f| f.name == name).map(|f| f.span),
                Item::Extern(e) if e.name == name => Some(e.span),
                _ => None,
            };
            if let Some(sp) = hit {
                return location(c.a, sp, &name);
            }
        }
    }
    Json::Null
}

const KEYWORDS: [&str; 23] = [
    "fn", "let", "var", "if", "else", "while", "for", "in", "match", "return", "break", "continue",
    "struct", "enum", "trait", "impl", "test", "import", "pub", "requires", "ensures", "inout",
    "unsafe",
];

fn completion(c: &Ctx) -> Json {
    let mut items: Vec<(String, u32, String)> = vec![]; // label, kind, detail
    let line_text = c.text.lines().nth(c.line as usize - 1).unwrap_or("");
    let before: String = line_text.chars().take(c.col as usize - 1).collect();
    let trimmed = before.trim_end_matches(|ch: char| ch.is_alphanumeric() || ch == '_');
    if let Some(recv) = trimmed.strip_suffix('.') {
        // members of the receiver's type
        let rname: String = recv
            .chars()
            .rev()
            .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        // the receiver's type: the local named right before the `.` (the exact binding in
        // scope there), else any local of that name
        let start = recv.chars().count() as u32 + 1 - rname.chars().count() as u32;
        let ty = c.a.prog.as_ref().and_then(|p| {
            references(p)
                .into_iter()
                .find_map(|(sp, t)| match t {
                    Target::Local { name, ty, .. }
                        if sp.file == c.a.fid
                            && sp.line == c.line
                            && sp.col == start
                            && name == rname =>
                    {
                        Some(ty)
                    }
                    _ => None,
                })
                .or_else(|| {
                    p.fns
                        .values()
                        .flat_map(|f| f.locals.iter())
                        .find(|l| l.name == rname)
                        .map(|l| l.ty.clone())
                })
        });
        if let (Some(ty), Some(p)) = (ty, c.a.prog.as_ref()) {
            items.extend(members_of(p, &ty));
        }
    } else {
        for k in KEYWORDS {
            items.push((k.to_string(), 14, "keyword".into()));
        }
        for (_, _, m) in &c.a.mods {
            for it in &m.items {
                match it {
                    Item::Fn(f) => items.push((f.name.clone(), 3, String::new())),
                    Item::Struct(s) => items.push((s.name.clone(), 22, "struct".into())),
                    Item::Enum(e) => {
                        items.push((e.name.clone(), 13, "enum".into()));
                        for v in &e.variants {
                            items.push((v.name.clone(), 20, e.name.clone()));
                        }
                    }
                    Item::Trait(t) => items.push((t.name.clone(), 8, "trait".into())),
                    Item::Alias(a) => items.push((a.name.clone(), 22, "type".into())),
                    Item::Const(k) => items.push((k.name.clone(), 21, "const".into())),
                    _ => {}
                }
            }
        }
        if let Some(p) = &c.a.prog {
            for f in p.fns.values() {
                if f.span.file == c.a.fid {
                    for l in &f.locals {
                        if !l.name.starts_with('$') && l.span.line <= c.line {
                            items.push((l.name.clone(), 6, show_ty(&l.ty)));
                        }
                    }
                }
            }
        }
    }
    items.sort();
    items.dedup_by(|a, b| a.0 == b.0);
    Json::Arr(
        items
            .into_iter()
            .map(|(l, k, d)| obj(vec![("label", s(l)), ("kind", n(k)), ("detail", s(d))]))
            .collect(),
    )
}

/// The fields and methods of a value of type `ty`, as (label, LSP completion kind, detail).
fn members_of(p: &Program, ty: &Ty) -> Vec<(String, u32, String)> {
    let mut items = vec![];
    if let Ty::Adt(n, _) = ty {
        if let Some(st) = p.structs.get(n) {
            for (f, ft) in &st.fields {
                items.push((f.clone(), 5, show_ty(ft)));
            }
        }
    }
    if let Some(k) = ty_key(ty) {
        for ((tk, m), fq) in &p.methods {
            if *tk == k {
                items.push((m.clone(), 2, fn_signature(p, fq).unwrap_or_default()));
            }
        }
    }
    for m in crate::check::method_names(ty) {
        items.push((m.to_string(), 2, "built-in".into()));
    }
    // prelude functions callable with method syntax
    for f in p
        .fns
        .keys()
        .filter(|f| f.starts_with("std.") && f.matches('.').count() == 1)
        .filter(|f| !f.starts_with("std.__"))
    {
        let short = &f[4..];
        let first = p.fns[f]
            .params
            .first()
            .map(|&id| p.fns[f].locals[id].ty.clone());
        if first.is_some_and(|t| !matches!(t, Ty::Param(_)) && param_accepts(&t, ty)) {
            items.push((short.to_string(), 3, fn_signature(p, f).unwrap_or_default()));
        }
    }
    items
}

/// `pg query members`: the type of the variable, field or parameter named at a position,
/// and its fields and methods.
fn members(c: &Ctx) -> Result<Json, String> {
    let p = c.a.prog.as_ref().ok_or("the program has errors")?;
    let ty = match target_at(c).or_else(|| decl_target(c)) {
        Some(Target::Local { ty, .. }) | Some(Target::Field { ty, .. }) => ty,
        _ => return Err("no variable or field here".into()),
    };
    let mut items = members_of(p, &ty);
    items.sort();
    items.dedup_by(|a, b| a.0 == b.0);
    let list = Json::Arr(
        items
            .into_iter()
            .map(|(l, k, d)| obj(vec![("label", s(l)), ("kind", n(k)), ("detail", s(d))]))
            .collect(),
    );
    Ok(obj(vec![
        ("type", s(show_ty(&ty))),
        ("members", completion_kinds(list)),
    ]))
}

/// Could a value of type `actual` be passed where `param` (possibly generic) is expected?
fn param_accepts(param: &Ty, actual: &Ty) -> bool {
    match (param, actual) {
        (Ty::Param(_), _) => true,
        (Ty::Array(a), Ty::Array(b)) => param_accepts(a, b),
        (Ty::Adt(x, xa), Ty::Adt(y, ya)) => {
            x == y && xa.iter().zip(ya.iter()).all(|(a, b)| param_accepts(a, b))
        }
        (Ty::Tuple(xs), Ty::Tuple(ys)) => {
            xs.len() == ys.len() && xs.iter().zip(ys.iter()).all(|(a, b)| param_accepts(a, b))
        }
        _ => param == actual,
    }
}

fn symbols(c: &Ctx) -> Json {
    let Ok(m) = crate::parser::parse_module(c.text, 0) else {
        return Json::Arr(vec![]);
    };
    let sym = |name: &str, kind: u32, sp: Span, children: Vec<Json>| {
        // the name, when the declaration's line has it (a span starts at `fn`, `struct`, ...)
        let r = match name_at(c.text, sp, name) {
            Some(at) => name_range(at, name),
            None => span_range(c.text, sp),
        };
        obj(vec![
            ("name", s(name)),
            ("kind", n(kind)),
            ("range", r.clone()),
            ("selectionRange", r),
            ("children", Json::Arr(children)),
        ])
    };
    let mut out = vec![];
    for it in &m.items {
        match it {
            Item::Fn(f) => out.push(sym(&f.name, 12, f.span, vec![])),
            Item::Struct(st) => {
                let ch = st
                    .fields
                    .iter()
                    .map(|(f, _, sp)| sym(f, 8, *sp, vec![]))
                    .collect();
                out.push(sym(&st.name, 23, st.span, ch));
            }
            Item::Enum(e) => {
                let ch = e
                    .variants
                    .iter()
                    .map(|v| sym(&v.name, 22, v.span, vec![]))
                    .collect();
                out.push(sym(&e.name, 10, e.span, ch));
            }
            Item::Trait(t) => {
                let ch = t
                    .methods
                    .iter()
                    .map(|(f, _)| sym(&f.name, 6, f.span, vec![]))
                    .collect();
                out.push(sym(&t.name, 11, t.span, ch));
            }
            Item::Alias(a) => out.push(sym(&a.name, 26, a.span, vec![])),
            Item::Const(k) => out.push(sym(&k.name, 14, k.span, vec![])),
            Item::Impl(im) => {
                let ch = im
                    .fns
                    .iter()
                    .map(|f| sym(&f.name, 6, f.span, vec![]))
                    .collect();
                let label = match &im.trait_name {
                    Some(t) => format!("impl {} for {}", t, im.type_name),
                    None => format!("impl {}", im.type_name),
                };
                out.push(sym(&label, 19, im.span, ch));
            }
            Item::Test(t) => out.push(sym(&format!("test \"{}\"", t.name), 12, t.span, vec![])),
            _ => {}
        }
    }
    Json::Arr(out)
}

// ------------------------------------------------------------------ references and rename

/// Like `with_doc`, for requests that also read other files and the request parameters.
fn with_doc_and_files<R>(
    params: &Json,
    docs: &HashMap<String, Doc>,
    none: R,
    f: fn(&Ctx, &Files, &Json) -> R,
) -> R {
    let uri = params.at("textDocument.uri").str().unwrap_or("");
    let Some(doc) = docs.get(uri) else {
        return none;
    };
    let line = params.at("position.line").num().unwrap_or(0.0) as u32 + 1;
    let col = params.at("position.character").num().unwrap_or(0.0) as u32 + 1;
    let a = analyze(uri, docs);
    let ctx = Ctx {
        uri,
        text: &doc.text,
        line,
        col,
        a: &a,
    };
    let files = Files { docs };
    f(&ctx, &files, params)
}

/// Source text of files, preferring open documents.
struct Files<'a> {
    docs: &'a HashMap<String, Doc>,
}

impl Files<'_> {
    fn text(&self, path: &str) -> String {
        let uri = path_to_uri(path);
        if let Some(d) = self.docs.get(&uri) {
            return d.text.clone();
        }
        let canon = std::fs::canonicalize(path).ok();
        for (u, d) in self.docs {
            if canon.is_some() && std::fs::canonicalize(uri_to_path(u)).ok() == canon {
                return d.text.clone();
            }
        }
        crate::read_source(Path::new(path)).unwrap_or_default()
    }
}

/// The first whole-word occurrence of `name` on the span's line at or after its column.
fn name_at(text: &str, sp: Span, name: &str) -> Option<Span> {
    let line: Vec<char> = text
        .lines()
        .nth(sp.line.checked_sub(1)? as usize)?
        .chars()
        .collect();
    let pat: Vec<char> = name.chars().collect();
    let is_id = |c: char| c.is_alphanumeric() || c == '_';
    let mut i = (sp.col as usize).saturating_sub(1);
    while i + pat.len() <= line.len() {
        if line[i..i + pat.len()] == pat[..]
            && (i == 0 || !is_id(line[i - 1]))
            && (i + pat.len() == line.len() || !is_id(line[i + pat.len()]))
        {
            return Some(Span {
                col: i as u32 + 1,
                ..sp
            });
        }
        i += 1;
    }
    None
}

/// Every occurrence (declaration included) of the symbol under the cursor, as
/// (file id, line, column) of the name, and the name.
fn occurrences(c: &Ctx, files: &Files) -> Option<(String, Vec<Span>)> {
    let p = c.a.prog.as_ref()?;
    let t = target_at(c).or_else(|| decl_target(c))?;
    let name = target_name(&t).to_string();
    let mut spans: Vec<Span> = vec![];
    match &t {
        Target::Local { decl, .. } => {
            for (sp, r) in references(p) {
                if let Target::Local {
                    name: n, decl: d, ..
                } = &r
                {
                    if n == &name && d == decl {
                        spans.push(sp);
                    }
                }
            }
        }
        Target::Func(f) => {
            if let Some(tf) = p.fns.get(f) {
                spans.push(tf.span);
            }
            for (sp, r) in references(p) {
                if matches!(&r, Target::Func(g) if g == f) {
                    spans.push(sp);
                }
            }
        }
        Target::Field { .. } | Target::Variant { .. } => {
            if let Target::Field { owner, .. } = &t {
                spans.extend(field_decl(c.a, owner, &name));
            }
            for (sp, r) in references(p) {
                let same = match (&t, &r) {
                    (
                        Target::Field {
                            name: a, owner: x, ..
                        },
                        Target::Field {
                            name: b, owner: y, ..
                        },
                    ) => a == b && x == y,
                    (Target::Variant { name: a, ty: x }, Target::Variant { name: b, ty: y }) => {
                        a == b && ty_key(x) == ty_key(y)
                    }
                    _ => false,
                };
                if same {
                    spans.push(sp);
                }
            }
        }
    }
    // point every span at the name itself, once
    let mut out: Vec<Span> = vec![];
    for sp in spans {
        let path = c.a.files.get(sp.file as usize).cloned().unwrap_or_default();
        let text = files.text(&path);
        if let Some(at) = name_at(&text, sp, &name) {
            if !out.contains(&at) {
                out.push(at);
            }
        }
    }
    out.sort_by_key(|s| (s.file, s.line, s.col));
    Some((name, out))
}

/// A function or struct field whose declaration names the identifier under the cursor.
fn decl_target(c: &Ctx) -> Option<Target> {
    let p = c.a.prog.as_ref()?;
    let (name, col) = c.ident()?;
    for (prefix, fid, m) in &c.a.mods {
        if *fid != c.a.fid {
            continue;
        }
        for it in &m.items {
            if let Item::Struct(st) = it {
                for (fname, _, sp) in &st.fields {
                    let here = sp.line == c.line
                        && *fname == name
                        && name_at(c.text, Span { file: 0, ..*sp }, &name)
                            .is_some_and(|s| s.col == col);
                    if here {
                        let owner = format!("{}.{}", prefix, st.name);
                        let ty = p
                            .structs
                            .get(&owner)
                            .and_then(|s| s.fields.iter().find(|f| f.0 == name))
                            .map(|f| f.1.clone())?;
                        return Some(Target::Field { name, ty, owner });
                    }
                }
            }
        }
    }
    p.fns
        .iter()
        .filter(|(q, f)| {
            f.span.file == c.a.fid
                && f.span.line == c.line
                && q.rsplit('.').next() == Some(name.as_str())
        })
        .find(|(_, f)| {
            name_at(c.text, Span { file: 0, ..f.span }, &name).is_some_and(|s| s.col == col)
        })
        .map(|(q, _)| Target::Func(q.clone()))
}

fn name_range(sp: Span, name: &str) -> Json {
    let l = sp.line - 1;
    let c0 = sp.col - 1;
    range(l, c0, l, c0 + name.chars().count() as u32)
}

fn references_req(c: &Ctx, files: &Files, _params: &Json) -> Json {
    let Some((name, spans)) = occurrences(c, files) else {
        return Json::Arr(vec![]);
    };
    Json::Arr(
        spans
            .iter()
            .map(|sp| {
                let path = c.a.files.get(sp.file as usize).cloned().unwrap_or_default();
                obj(vec![
                    ("uri", s(path_to_uri(&path))),
                    ("range", name_range(*sp, &name)),
                ])
            })
            .collect(),
    )
}

fn renamable(c: &Ctx, files: &Files) -> Result<(String, Vec<Span>), String> {
    let (name, spans) = occurrences(c, files).ok_or("no symbol to rename here")?;
    if spans.is_empty() {
        return Err("no symbol to rename here".into());
    }
    if spans.iter().any(|sp| {
        c.a.files
            .get(sp.file as usize)
            .is_none_or(|f| f.starts_with('<'))
    }) {
        return Err(format!("`{}` belongs to the standard library", name));
    }
    Ok((name, spans))
}

fn prepare_rename(c: &Ctx, files: &Files, _params: &Json) -> Json {
    match renamable(c, files) {
        Ok((name, spans)) => {
            let here = spans
                .iter()
                .find(|sp| sp.file == c.a.fid && sp.line == c.line)
                .copied()
                .unwrap_or(spans[0]);
            obj(vec![
                ("range", name_range(here, &name)),
                ("placeholder", s(name)),
            ])
        }
        Err(_) => Json::Null,
    }
}

fn rename(c: &Ctx, files: &Files, params: &Json) -> Result<Json, String> {
    let new = params.get("newName").str().unwrap_or("").to_string();
    let r = checked_rename(c, files, &new)?;
    let mut changes: Vec<(String, Json)> = vec![];
    for sp in &r.spans {
        let path = c.a.files.get(sp.file as usize).cloned().unwrap_or_default();
        let uri = path_to_uri(&path);
        let edit = obj(vec![
            ("range", name_range(*sp, &r.name)),
            ("newText", s(new.clone())),
        ]);
        match changes.iter_mut().find(|(u, _)| *u == uri) {
            Some((_, Json::Arr(v))) => v.push(edit),
            _ => changes.push((uri, Json::Arr(vec![edit]))),
        }
    }
    Ok(obj(vec![(
        "changes",
        Json::Obj(changes.into_iter().collect()),
    )]))
}

/// A rename that was checked: `spans` are the old name's places, `texts` the new contents
/// of every file it changes (path, text).
struct Renamed {
    name: String,
    spans: Vec<Span>,
    texts: Vec<(String, String)>,
}

/// Rename the symbol under the cursor to `new`, refusing when the result would not check or
/// when it would change what any name refers to. Shadowing is allowed in PG, so a rename
/// can compile and still mean something else (renaming `x` to `y` next to another `y`);
/// the renamed program is analyzed again and the new name's references must be exactly the
/// renamed places.
fn checked_rename(c: &Ctx, files: &Files, new: &str) -> Result<Renamed, String> {
    let valid = new.starts_with(|ch: char| ch.is_alphabetic() || ch == '_')
        && new.chars().all(|ch| ch.is_alphanumeric() || ch == '_')
        && crate::lexer::Lexer::new(new, 0)
            .tokenize()
            .is_ok_and(|t| matches!(t.first().map(|x| &x.tok), Some(Tok::Ident(_))));
    if !valid {
        return Err(format!("`{}` is not a valid name", new));
    }
    let (name, spans) = renamable(c, files)?;
    let delta = new.chars().count() as i64 - name.chars().count() as i64;
    let len = name.chars().count() as u32;
    let mut docs2: HashMap<String, Doc> = files.docs.clone();
    let mut texts = vec![];
    // where each renamed place is afterwards: (path, line, col)
    let mut expected: Vec<(String, u32, u32)> = vec![];
    let mut fids: Vec<u32> = spans.iter().map(|sp| sp.file).collect();
    fids.dedup();
    for fid in fids {
        let path = c.a.files.get(fid as usize).cloned().unwrap_or_default();
        let text = files.text(&path);
        let mine: Vec<&Span> = spans.iter().filter(|sp| sp.file == fid).collect();
        let edits: Vec<crate::diag::Edit> = mine
            .iter()
            .map(|sp| crate::diag::Edit {
                line: sp.line,
                col: sp.col,
                end_line: sp.line,
                end_col: sp.col + len,
                text: new.to_string(),
            })
            .collect();
        let (out, k) = crate::diag::apply_edits(&text, &edits);
        if k != edits.len() {
            return Err(format!("cannot rename `{}`: overlapping places", name));
        }
        for sp in &mine {
            let before = mine
                .iter()
                .filter(|o| o.line == sp.line && o.col < sp.col)
                .count() as i64;
            let col = (sp.col as i64 + delta * before) as u32;
            expected.push((path.clone(), sp.line, col));
        }
        // the open document for this file, if any, else a new one
        let canon = std::fs::canonicalize(&path).ok();
        let key = docs2
            .keys()
            .find(|u| {
                **u == path_to_uri(&path)
                    || (canon.is_some() && std::fs::canonicalize(uri_to_path(u)).ok() == canon)
            })
            .cloned()
            .unwrap_or_else(|| path_to_uri(&path));
        docs2.insert(key, Doc { text: out.clone() });
        texts.push((path, out));
    }
    if new == name {
        return Ok(Renamed { name, spans, texts });
    }
    let a2 = analyze(c.uri, &docs2);
    if let Some(d) = a2.diags.first() {
        let f = a2
            .files
            .get(d.span.file as usize)
            .cloned()
            .unwrap_or_default();
        return Err(format!(
            "renaming `{}` to `{}` would break the program: error[{}] {} ({}:{}:{})",
            name, new, d.code, d.msg, f, d.span.line, d.span.col
        ));
    }
    let main_path = c.a.files.get(c.a.fid as usize).cloned().unwrap_or_default();
    let Some(&(_, line, col)) = expected.iter().find(|e| e.0 == main_path) else {
        return Ok(Renamed { name, spans, texts });
    };
    let text2 = docs2.get(c.uri).map(|d| d.text.clone()).unwrap_or_default();
    let c2 = Ctx {
        uri: c.uri,
        text: &text2,
        line,
        col,
        a: &a2,
    };
    let mut got: Vec<(String, u32, u32)> = occurrences(&c2, &Files { docs: &docs2 })
        .map(|(_, sps)| {
            sps.iter()
                .map(|sp| {
                    let p = a2.files.get(sp.file as usize).cloned().unwrap_or_default();
                    (p, sp.line, sp.col)
                })
                .collect()
        })
        .unwrap_or_default();
    got.sort();
    expected.sort();
    if got != expected {
        return Err(format!(
            "renaming `{}` to `{}` would change what a name refers to (another `{}` is in scope)",
            name, new, new
        ));
    }
    Ok(Renamed { name, spans, texts })
}

// ------------------------------------------------------------------ inlay hints

/// `: Type` after every `let`/`var` name whose type is inferred.
fn inlay_hints(c: &Ctx) -> Json {
    let Some(p) = &c.a.prog else {
        return Json::Arr(vec![]);
    };
    let lines: Vec<&str> = c.text.lines().collect();
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    for f in p.fns.values() {
        for l in &f.locals {
            if l.span.file != c.a.fid
                || l.is_param
                || l.is_capture
                || l.name.starts_with('$')
                || l.name == "result"
                || l.span.line == 0
            {
                continue;
            }
            let Some(line) = lines.get(l.span.line as usize - 1) else {
                continue;
            };
            let chars: Vec<char> = line.chars().collect();
            let start = (l.span.col as usize).saturating_sub(1);
            let rest: String = chars.get(start..).unwrap_or(&[]).iter().collect();
            let Some(after_kw) = rest
                .strip_prefix("let ")
                .or_else(|| rest.strip_prefix("var "))
            else {
                continue;
            };
            let trimmed = after_kw.trim_start();
            if !trimmed.starts_with(l.name.as_str()) {
                continue;
            }
            let after_name = &trimmed[l.name.len()..];
            if after_name.trim_start().starts_with(':')
                || after_name.starts_with(|ch: char| ch.is_alphanumeric() || ch == '_')
            {
                continue;
            }
            let col = start + 4 + (after_kw.len() - trimmed.len()) + l.name.chars().count();
            if !seen.insert((l.span.line, col)) {
                continue;
            }
            out.push(obj(vec![
                (
                    "position",
                    obj(vec![
                        ("line", n(l.span.line - 1)),
                        ("character", n(col as u32)),
                    ]),
                ),
                ("label", s(format!(": {}", show_ty(&l.ty)))),
                ("kind", n(1)),
                ("paddingLeft", Json::Bool(false)),
            ]));
        }
    }
    Json::Arr(out)
}

// ------------------------------------------------------------------ code actions

/// Quick fixes for the diagnostics in the requested range.
fn code_actions(params: &Json, docs: &HashMap<String, Doc>) -> Json {
    let uri = params
        .at("textDocument.uri")
        .str()
        .unwrap_or("")
        .to_string();
    let Some(doc) = docs.get(&uri) else {
        return Json::Arr(vec![]);
    };
    let first = params.at("range.start.line").num().unwrap_or(0.0) as u32 + 1;
    let last = params.at("range.end.line").num().unwrap_or(0.0) as u32 + 1;
    let a = analyze(&uri, docs);
    let mut out = vec![];
    for d in &a.diags {
        if d.span.file != a.fid || d.span.line < first || d.span.line > last {
            continue;
        }
        // the same fixes as `pg check --json` and `pg fix` (positions there are 1-based)
        for f in crate::diag::fixes(d, &doc.text) {
            let edits: Vec<Json> = f
                .edits
                .iter()
                .map(|e| {
                    obj(vec![
                        (
                            "range",
                            range(e.line - 1, e.col - 1, e.end_line - 1, e.end_col - 1),
                        ),
                        ("newText", s(e.text.clone())),
                    ])
                })
                .collect();
            let mut title = f.title.clone();
            if let Some(c) = title.get(..1) {
                title = c.to_uppercase() + &title[1..];
            }
            out.push(obj(vec![
                ("title", s(title)),
                ("kind", s("quickfix")),
                ("isPreferred", Json::Bool(true)),
                (
                    "edit",
                    obj(vec![(
                        "changes",
                        Json::Obj(vec![(uri.clone(), Json::Arr(edits))].into_iter().collect()),
                    )]),
                ),
            ]));
        }
    }
    Json::Arr(out)
}

// ------------------------------------------------------------------ pg query

/// LSP results in the form of the compiler's other JSON: `file` paths instead of URIs, and
/// ranges as 1-based `line`, `col`, `end_line`, `end_col` (end exclusive).
fn to_cli(j: &Json) -> Json {
    match j {
        Json::Obj(m) => {
            let mut out = std::collections::BTreeMap::new();
            for (k, v) in m {
                match k.as_str() {
                    "range" => {
                        let at = |p: &str| v.at(p).num().unwrap_or(0.0) as u32 + 1;
                        out.insert("line".into(), n(at("start.line")));
                        out.insert("col".into(), n(at("start.character")));
                        out.insert("end_line".into(), n(at("end.line")));
                        out.insert("end_col".into(), n(at("end.character")));
                    }
                    "selectionRange" => {}
                    "uri" => {
                        let p = uri_to_path(v.str().unwrap_or(""));
                        out.insert("file".into(), s(display_path(&p)));
                    }
                    _ => {
                        out.insert(k.clone(), to_cli(v));
                    }
                }
            }
            Json::Obj(out)
        }
        Json::Arr(xs) => Json::Arr(xs.iter().map(to_cli).collect()),
        x => x.clone(),
    }
}

/// LSP completion item kinds as words.
fn completion_kinds(j: Json) -> Json {
    match j {
        Json::Arr(xs) => Json::Arr(
            xs.into_iter()
                .map(|x| match x {
                    Json::Obj(mut m) => {
                        let k = m.get("kind").and_then(|k| k.num()).unwrap_or(0.0) as u32;
                        let w = match k {
                            2 => "method",
                            3 => "function",
                            5 => "field",
                            6 => "variable",
                            8 => "trait",
                            13 => "enum",
                            14 => "keyword",
                            20 => "variant",
                            21 => "constant",
                            22 => "type",
                            _ => "other",
                        };
                        m.insert("kind".into(), s(w));
                        Json::Obj(m)
                    }
                    x => x,
                })
                .collect(),
        ),
        x => x,
    }
}

/// LSP symbol kinds as words.
fn kind_names(j: Json) -> Json {
    match j {
        Json::Obj(mut m) => {
            if let Some(k) = m.get("kind").and_then(|k| k.num()) {
                let w = match k as u32 {
                    6 => "method",
                    8 => "field",
                    10 => "enum",
                    11 => "trait",
                    12 => "function",
                    14 => "constant",
                    19 => "impl",
                    22 => "variant",
                    23 => "struct",
                    26 => "type",
                    _ => "other",
                };
                m.insert("kind".into(), s(w));
            }
            if let Some(Json::Arr(ch)) = m.remove("children") {
                m.insert(
                    "children".into(),
                    Json::Arr(ch.into_iter().map(kind_names).collect()),
                );
            }
            Json::Obj(m)
        }
        Json::Arr(xs) => Json::Arr(xs.into_iter().map(kind_names).collect()),
        x => x,
    }
}

/// A path for output: relative to the current directory when it is inside it, and without
/// Windows' verbatim `\\?\` prefix (which `canonicalize` adds).
fn display_path(p: &Path) -> String {
    let plain = |p: &Path| {
        let t = p.to_string_lossy().to_string();
        t.strip_prefix(r"\\?\").map(String::from).unwrap_or(t)
    };
    let mut full = plain(p);
    if cfg!(windows) {
        full = full.replace('/', "\\");
    }
    if let Some(cwd) = std::env::current_dir()
        .ok()
        .and_then(|d| std::fs::canonicalize(d).ok())
    {
        let base = plain(&cwd);
        if let Some(rest) = full.strip_prefix(&base) {
            if let Some(rel) = rest.strip_prefix(std::path::MAIN_SEPARATOR) {
                return rel.to_string();
            }
        }
    }
    full
}

const QUERY_USAGE: &str = "usage:
  pg query symbols FILE.pg                      the file's declarations, nested
  pg query hover FILE.pg LINE COL               type or signature (and docs) at a position
  pg query definition FILE.pg LINE COL          where the name at a position is declared
  pg query references FILE.pg LINE COL          every place that names the same symbol
  pg query members FILE.pg LINE COL             the type of the variable or field named at
                                                a position, and its fields and methods
  pg query calls FILE.pg LINE COL               callers and callees of the function named or
                                                enclosing a position, and the tests reaching it
  pg query rename FILE.pg LINE COL NEW [--write]
                                                rename the symbol, checked: refused when the
                                                program would not check or a name would change
                                                what it refers to; --write applies it
Lines and columns start at 1. Output is one JSON value; errors are {\"error\": ...}.";

/// `pg query`: the language server's semantic queries as one-shot JSON commands, for tools
/// and agents that do not speak LSP.
pub fn query(args: &[String]) -> std::process::ExitCode {
    let fail = |msg: String| {
        println!("{}", obj(vec![("error", s(msg))]));
        std::process::ExitCode::from(1)
    };
    let write = args.iter().any(|a| a == "--write");
    let args: Vec<&String> = args.iter().filter(|a| *a != "--write").collect();
    let (Some(kind), Some(file)) = (args.first(), args.get(1)) else {
        eprintln!("{}", QUERY_USAGE);
        return std::process::ExitCode::from(2);
    };
    let pos = |i: usize| {
        args.get(i)
            .and_then(|x| x.parse::<u32>().ok())
            .filter(|v| *v > 0)
    };
    let needs_pos = kind.as_str() != "symbols";
    let (line, col) = match (pos(2), pos(3)) {
        (Some(l), Some(c)) => (l, c),
        _ if !needs_pos => (1, 1),
        _ => {
            eprintln!("{}", QUERY_USAGE);
            return std::process::ExitCode::from(2);
        }
    };
    let text = match crate::read_source(Path::new(file.as_str())) {
        Ok(t) => t,
        Err(e) => return fail(format!("cannot read `{}`: {}", file, e)),
    };
    let uri = path_to_uri(file);
    let mut docs = HashMap::new();
    docs.insert(uri.clone(), Doc { text: text.clone() });
    let a = analyze(&uri, &docs);
    let c = Ctx {
        uri: &uri,
        text: &text,
        line,
        col,
        a: &a,
    };
    let files = Files { docs: &docs };
    let semantic = !matches!(kind.as_str(), "symbols" | "definition");
    if semantic && a.prog.is_none() {
        let msg = a
            .diags
            .first()
            .map(|d| {
                format!(
                    "the program has errors (first: error[{}] {})",
                    d.code, d.msg
                )
            })
            .unwrap_or_else(|| "the program has errors".into());
        return fail(msg);
    }
    let out = match kind.as_str() {
        "symbols" => kind_names(to_cli(&symbols(&c))),
        "definition" => to_cli(&definition(&c)),
        "references" => to_cli(&references_req(&c, &files, &Json::Null)),
        "members" => match members(&c) {
            Ok(j) => j,
            Err(e) => return fail(e),
        },
        "calls" => match calls(&c, &files) {
            Ok(j) => j,
            Err(e) => return fail(e.to_string()),
        },
        "hover" => match hover(&c).at("contents.value").str() {
            Some(md) => obj(vec![("info", s(md))]),
            None => Json::Null,
        },
        "rename" => {
            let Some(new) = args.get(4) else {
                eprintln!("{}", QUERY_USAGE);
                return std::process::ExitCode::from(2);
            };
            let r = match checked_rename(&c, &files, new) {
                Ok(r) => r,
                Err(e) => return fail(e),
            };
            let len = r.name.chars().count() as u32;
            let edits: Vec<Json> = r
                .spans
                .iter()
                .map(|sp| {
                    let f = a.files.get(sp.file as usize).cloned().unwrap_or_default();
                    obj(vec![
                        ("file", s(display_path(Path::new(&f)))),
                        ("line", n(sp.line)),
                        ("col", n(sp.col)),
                        ("end_line", n(sp.line)),
                        ("end_col", n(sp.col + len)),
                        ("text", s(new.as_str())),
                    ])
                })
                .collect();
            if write {
                for (path, t) in &r.texts {
                    if let Err(e) = std::fs::write(path, t) {
                        return fail(format!("cannot write `{}`: {}", path, e));
                    }
                }
            }
            obj(vec![
                ("name", s(r.name.clone())),
                ("new_name", s(new.as_str())),
                ("edits", Json::Arr(edits)),
                ("written", Json::Bool(write)),
            ])
        }
        _ => {
            eprintln!("unknown query `{}`\n\n{}", kind, QUERY_USAGE);
            return std::process::ExitCode::from(2);
        }
    };
    println!("{}", out);
    std::process::ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris() {
        assert_eq!(encode_path_uri("/home/a b/x.pg"), "file:///home/a%20b/x.pg");
        assert_eq!(uri_to_path_str("file:///home/a%20b/x.pg"), "/home/a b/x.pg");
        // Windows paths, as canonicalize returns them and as editors send them
        assert_eq!(
            encode_path_uri(r"\\?\C:\Users\me\x.pg"),
            "file:///C%3A/Users/me/x.pg"
        );
        assert_eq!(encode_path_uri(r"C:\x.pg"), "file:///C%3A/x.pg");
        assert_eq!(
            uri_to_path_str("file:///C%3A/Users/me/x.pg"),
            "C:/Users/me/x.pg"
        );
        assert_eq!(uri_to_path_str("file:///c:/x.pg"), "c:/x.pg");
    }
}
