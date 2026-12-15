//! `pg doc` (API docs from `///` comments) and `pg audit` (capability report).

use crate::ast::*;
use crate::check::ModuleSrc;

pub fn type_text(t: &TypeExpr) -> String {
    match t {
        TypeExpr::Name(n, args, _) => {
            if args.is_empty() {
                n.clone()
            } else {
                format!(
                    "{}[{}]",
                    n,
                    args.iter().map(type_text).collect::<Vec<_>>().join(", ")
                )
            }
        }
        TypeExpr::Array(e, _) => format!("[{}]", type_text(e)),
        TypeExpr::Dyn(n, _) => format!("dyn {}", n),
        TypeExpr::Tuple(ts, _) => format!(
            "({})",
            ts.iter().map(type_text).collect::<Vec<_>>().join(", ")
        ),
        TypeExpr::Fn(ps, r, _) => format!(
            "fn({}) -> {}",
            ps.iter().map(type_text).collect::<Vec<_>>().join(", "),
            type_text(r)
        ),
    }
}

fn tparams_text(tps: &[TypeParam]) -> String {
    if tps.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = tps
        .iter()
        .map(|t| {
            if t.bounds.is_empty() {
                t.name.clone()
            } else {
                format!("{}: {}", t.name, t.bounds.join(" + "))
            }
        })
        .collect();
    format!("[{}]", parts.join(", "))
}

fn sig_text(f: &FnDecl) -> String {
    let params: Vec<String> = f
        .params
        .iter()
        .map(|p| {
            let io = if p.inout { "inout " } else { "" };
            match &p.ty {
                Some(t) => format!("{}{}: {}", io, p.name, type_text(t)),
                None => format!("{}{}", io, p.name),
            }
        })
        .collect();
    let mut s = format!(
        "fn {}{}({})",
        f.name,
        tparams_text(&f.type_params),
        params.join(", ")
    );
    if let Some(r) = &f.ret {
        s.push_str(&format!(" -> {}", type_text(r)));
    }
    for r in &f.requires {
        s.push_str(&format!("\n    requires {}", crate::check::expr_source(r)));
    }
    for e in &f.ensures {
        s.push_str(&format!("\n    ensures {}", crate::check::expr_source(e)));
    }
    if !f.decreases.is_empty() {
        let ds: Vec<String> = f.decreases.iter().map(crate::check::expr_source).collect();
        s.push_str(&format!("\n    decreases {}", ds.join(", ")));
    }
    s
}

fn doc_block(out: &mut String, doc: &str) {
    if !doc.trim().is_empty() {
        out.push_str(doc.trim_end());
        out.push_str("\n\n");
    }
}

pub fn doc(m: &ModuleSrc, title: &str) -> String {
    let mut out = format!("# {}\n\n", title);
    for item in &m.ast.items {
        match item {
            Item::Struct(s) if s.public => {
                out.push_str(&format!(
                    "## struct `{}{}`\n\n",
                    s.name,
                    tparams_text(&s.type_params)
                ));
                doc_block(&mut out, &s.doc);
                out.push_str("```pg\n");
                out.push_str(&format!(
                    "struct {}{} {{\n",
                    s.name,
                    tparams_text(&s.type_params)
                ));
                for (f, t, _) in &s.fields {
                    out.push_str(&format!("    {}: {},\n", f, type_text(t)));
                }
                out.push_str("}\n```\n\n");
            }
            Item::Const(k) if k.public => {
                out.push_str(&format!("## const `{}`\n\n", k.name));
                doc_block(&mut out, &k.doc);
                out.push_str(&format!(
                    "```pg\nconst {}: {} = {}\n```\n\n",
                    k.name,
                    type_text(&k.ty),
                    crate::check::calls::expr_text(&k.value)
                ));
            }
            Item::Alias(a) if a.public => {
                out.push_str(&format!("## type `{}`\n\n", a.name));
                doc_block(&mut out, &a.doc);
                let pred = match &a.pred {
                    Some(p) => format!(" where {}", crate::check::calls::expr_text(p)),
                    None => String::new(),
                };
                out.push_str(&format!(
                    "```pg\ntype {} = {}{}\n```\n\n",
                    a.name,
                    type_text(&a.ty),
                    pred
                ));
            }
            Item::Enum(e) if e.public => {
                out.push_str(&format!(
                    "## enum `{}{}`\n\n",
                    e.name,
                    tparams_text(&e.type_params)
                ));
                doc_block(&mut out, &e.doc);
                out.push_str("```pg\n");
                out.push_str(&format!(
                    "enum {}{} {{\n",
                    e.name,
                    tparams_text(&e.type_params)
                ));
                for v in &e.variants {
                    if v.fields.is_empty() {
                        out.push_str(&format!("    {},\n", v.name));
                    } else {
                        let fs: Vec<String> = v.fields.iter().map(type_text).collect();
                        out.push_str(&format!("    {}({}),\n", v.name, fs.join(", ")));
                    }
                }
                out.push_str("}\n```\n\n");
            }
            Item::Fn(f) if f.public && !f.name.starts_with("__") => {
                out.push_str(&format!("## fn `{}`\n\n", f.name));
                doc_block(&mut out, &f.doc);
                out.push_str(&format!("```pg\n{}\n```\n\n", sig_text(f)));
            }
            Item::Trait(t) if t.public => {
                out.push_str(&format!("## trait `{}`\n\n", t.name));
                doc_block(&mut out, &t.doc);
                out.push_str(&format!("```pg\ntrait {} {{\n", t.name));
                for (f, has_default) in &t.methods {
                    let sig = sig_text(f).replace('\n', "\n    ");
                    out.push_str(&format!(
                        "    {}{}\n",
                        sig,
                        if *has_default { " { ... }" } else { "" }
                    ));
                }
                out.push_str("}\n```\n\n");
                for (f, _) in &t.methods {
                    if !f.doc.trim().is_empty() {
                        out.push_str(&format!(
                            "- `{}`: {}\n",
                            f.name,
                            f.doc.trim().replace('\n', " ")
                        ));
                    }
                }
                out.push('\n');
            }
            Item::Impl(im) if im.trait_name.is_some() => {
                out.push_str(&format!(
                    "## impl `{}` for `{}{}`\n\n",
                    im.trait_name.as_ref().unwrap(),
                    im.type_name,
                    tparams_text(&im.type_params)
                ));
            }
            Item::Impl(im) => {
                let pubs: Vec<&FnDecl> = im.fns.iter().filter(|f| f.public).collect();
                if pubs.is_empty() {
                    continue;
                }
                out.push_str(&format!(
                    "## impl `{}{}`\n\n",
                    im.type_name,
                    tparams_text(&im.type_params)
                ));
                for f in pubs {
                    out.push_str(&format!("### `{}.{}`\n\n", im.type_name, f.name));
                    doc_block(&mut out, &f.doc);
                    out.push_str(&format!("```pg\n{}\n```\n\n", sig_text(f)));
                }
            }
            _ => {}
        }
    }
    out
}

/// Capabilities, and the network resources made from `Net` (a function given a
/// `TcpConn` uses the network as surely as one given `Net`).
const CAP_NAMES: [&str; 11] = [
    "Io",
    "Fs",
    "Net",
    "Clock",
    "Rand",
    "Env",
    "Console",
    "Proc",
    "TcpListener",
    "TcpConn",
    "File",
];

/// The capability types a function takes, e.g. `Io` or `Fs, Clock`, also inside arrays,
/// tuples, options and other generic types.
fn caps_taken(f: &FnDecl) -> Vec<&'static str> {
    fn walk(t: &TypeExpr, out: &mut Vec<&'static str>) {
        match t {
            TypeExpr::Name(n, args, _) => {
                if let Some(c) = CAP_NAMES.iter().find(|c| *c == n) {
                    if !out.contains(c) {
                        out.push(*c);
                    }
                }
                for a in args {
                    walk(a, out);
                }
            }
            TypeExpr::Array(t, _) => walk(t, out),
            TypeExpr::Tuple(ts, _) => ts.iter().for_each(|t| walk(t, out)),
            TypeExpr::Fn(..) | TypeExpr::Dyn(..) => {}
        }
    }
    let mut out = Vec::new();
    for p in &f.params {
        if let Some(t) = &p.ty {
            walk(t, &mut out);
        }
    }
    out
}

fn takes_io(f: &FnDecl) -> Option<String> {
    let cs = caps_taken(f);
    if cs.is_empty() {
        None
    } else {
        Some(cs.join(", "))
    }
}

/// Capability report: PG has no ambient authority, so a module can only do I/O
/// through an `Io` value it is given, and only reach C through `unsafe extern`.
pub fn audit(mods: &[ModuleSrc], names: &dyn Fn(u32) -> String) -> String {
    let mut out = String::from("PG capability audit\n\n");
    let mut total_unsafe = 0;
    for m in mods {
        if m.prefix == "std" {
            continue;
        }
        let mut io_fns = Vec::new();
        let mut externs = Vec::new();
        let mut file = String::new();
        for item in &m.ast.items {
            match item {
                Item::Fn(f) => {
                    file = names(f.span.file);
                    if let Some(cs) = takes_io(f) {
                        io_fns.push(format!("{} [{}] (line {})", f.name, cs, f.span.line));
                    }
                }
                Item::Impl(im) => {
                    for f in &im.fns {
                        file = names(f.span.file);
                        if let Some(cs) = takes_io(f) {
                            io_fns.push(format!(
                                "{}.{} [{}] (line {})",
                                im.type_name, f.name, cs, f.span.line
                            ));
                        }
                    }
                }
                Item::Extern(e) => {
                    file = names(e.span.file);
                    externs.push(format!(
                        "{} -> C `{}` (line {})",
                        e.name, e.symbol, e.span.line
                    ));
                }
                _ => {}
            }
        }
        total_unsafe += externs.len();
        let label = if m.prefix == "main" {
            "main module".to_string()
        } else {
            format!("module `{}`", m.prefix.replace('_', "."))
        };
        out.push_str(&format!("{} ({})\n", label, file));
        if !m.package.is_empty() {
            let caps = if m.allow.len() == crate::pkg::CAPABILITIES.len() {
                "all (root package)".to_string()
            } else if m.allow.is_empty() {
                "none".to_string()
            } else {
                m.allow.join(", ")
            };
            out.push_str(&format!("  package: {} (granted: {})\n", m.package, caps));
        }
        if io_fns.is_empty() && externs.is_empty() {
            out.push_str(
                "  capabilities: none (pure: cannot touch files, network, clock or console)\n",
            );
        } else if io_fns.is_empty() {
            // C code is not bound by capabilities: an extern can open files or sockets
            out.push_str(
                "  capabilities: none through `Io`, but its unsafe extern functions run C code, which can do anything\n",
            );
        } else {
            out.push_str(&format!("  capabilities: {}\n", io_fns.join(", ")));
        }
        if externs.is_empty() {
            out.push_str("  unsafe extern: none\n");
        } else {
            for e in externs {
                out.push_str(&format!("  unsafe extern: {}\n", e));
            }
        }
        out.push('\n');
    }
    out.push_str(&format!(
        "{} unsafe extern declaration(s). Everything else is memory-safe by construction.\n",
        total_unsafe
    ));
    out
}
