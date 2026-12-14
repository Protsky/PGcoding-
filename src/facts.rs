//! `pg facts`: what a program promises and what it may do, as JSON, and what changed since
//! an earlier snapshot. Meant for reviewing a change (an agent's or a person's): public API
//! changes, new capabilities and `unsafe extern` code, removed `ensures`, checks that are no
//! longer proved, and removed tests are flagged as warnings.

use crate::ast::{FnDecl, Item};
use crate::check::ModuleSrc;
use crate::json::{Json, n, obj, s};
use crate::tir::Program;
use crate::verify::Status;
use std::collections::{BTreeMap, HashMap};

/// What the source says about a function (the typed program does not keep it).
struct Declared {
    public: bool,
    requires: Vec<String>,
    ensures: Vec<String>,
}

fn declared(f: &FnDecl) -> Declared {
    Declared {
        public: f.public,
        requires: f
            .requires
            .iter()
            .map(crate::check::calls::expr_text)
            .collect(),
        ensures: f
            .ensures
            .iter()
            .map(crate::check::calls::expr_text)
            .collect(),
    }
}

fn is_std(prefix: &str) -> bool {
    prefix == "std" || prefix.starts_with("std.") || prefix.starts_with("std_")
}

/// Collect the source-level facts of every user function before the modules are checked.
pub fn declarations(mods: &[ModuleSrc]) -> HashMap<String, (bool, Vec<String>, Vec<String>)> {
    let mut out = HashMap::new();
    for m in mods.iter().filter(|m| !is_std(&m.prefix)) {
        for it in &m.ast.items {
            let mut add = |q: String, f: &FnDecl| {
                let d = declared(f);
                out.insert(q, (d.public, d.requires, d.ensures));
            };
            match it {
                Item::Fn(f) => add(format!("{}.{}", m.prefix, f.name), f),
                Item::Impl(im) => {
                    for f in &im.fns {
                        add(format!("{}.{}.{}", m.prefix, im.type_name, f.name), f);
                    }
                }
                _ => {}
            }
        }
    }
    out
}

/// A fingerprint of what a function does: its typed body, contracts and lambdas, without
/// source positions, so moving code or editing comments and layout leaves it unchanged.
fn fingerprint(prog: &Program, q: &str) -> String {
    let mut parts: Vec<&crate::tir::TFn> = prog
        .fns
        .values()
        .filter(|g| g.name == q || (g.is_lambda && crate::lsp::owner_of(&g.name) == q))
        .collect();
    parts.sort_by(|a, b| a.name.cmp(&b.name));
    let mut text = String::new();
    for g in parts {
        text.push_str(&format!(
            "{}{:?}{:?}{:?}{:?}",
            g.name.strip_prefix(q).unwrap_or(""),
            g.body,
            g.requires,
            g.ensures,
            g.locals
                .iter()
                .map(|l| (&l.name, &l.ty))
                .collect::<Vec<_>>()
        ));
    }
    // drop `Span { file: .., line: .., col: .. }`
    let mut plain = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(i) = rest.find("Span {") {
        plain.push_str(&rest[..i]);
        rest = &rest[i..];
        rest = rest.find('}').map(|j| &rest[j + 1..]).unwrap_or("");
    }
    plain.push_str(rest);
    let mut h: u64 = 0xcbf29ce484222325;
    for b in plain.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{:016x}", h)
}

/// For each function, the test blocks (as `facts` names them) that reach it through calls.
fn tests_reaching(prog: &Program) -> HashMap<String, Vec<String>> {
    let mut graph: HashMap<String, Vec<String>> = HashMap::new();
    for (from, to, _) in crate::lsp::call_edges(prog) {
        graph.entry(from).or_default().push(to);
    }
    let mut out: HashMap<String, Vec<String>> = HashMap::new();
    for t in &prog.tests {
        let Some(name) = prog.fns.get(t).and_then(|f| f.test_name.as_ref()) else {
            continue;
        };
        let label = format!("{}: {}", t.split('.').next().unwrap_or(""), name);
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut todo = vec![t.as_str()];
        while let Some(x) = todo.pop() {
            if seen.insert(x) {
                todo.extend(graph.get(x).into_iter().flatten().map(String::as_str));
            }
        }
        for f in seen {
            if f != t {
                out.entry(f.to_string()).or_default().push(label.clone());
            }
        }
    }
    for v in out.values_mut() {
        v.sort();
        v.dedup();
    }
    out
}

/// The facts of a checked program.
pub fn facts(prog: &Program, decls: &HashMap<String, (bool, Vec<String>, Vec<String>)>) -> Json {
    // checks by the function they arise in
    let mut checks: HashMap<&str, [u32; 3]> = HashMap::new();
    for o in &prog.contracts {
        let c = checks.entry(o.site.as_str()).or_default();
        match o.status {
            Status::Proved => c[0] += 1,
            Status::Unknown => c[1] += 1,
            Status::Violated => c[2] += 1,
        }
    }
    let mut ops: HashMap<&str, u32> = HashMap::new();
    for k in &prog.ops_static {
        *ops.entry(k.0.as_str()).or_default() += 1;
    }
    let reaching = tests_reaching(prog);
    let mut fns = BTreeMap::new();
    let mut tests = vec![];
    let (mut proved, mut runtime, mut violated, mut ops_total) = (0, 0, 0, 0);
    for (q, f) in &prog.fns {
        let prefix = q.split('.').next().unwrap_or("");
        if is_std(prefix) || f.is_lambda {
            continue;
        }
        if let Some(t) = &f.test_name {
            tests.push(s(format!("{}: {}", prefix, t)));
            continue;
        }
        // only functions written in the program (not generated ones, such as `Int.default`)
        if !decls.contains_key(q) {
            continue;
        }
        let caps: Vec<Json> = f
            .params
            .iter()
            .map(|&id| &f.locals[id].ty)
            .filter(|t| crate::check::is_cap(t))
            .map(|t| s(t.to_string().replace("std.", "")))
            .collect();
        let (public, requires, ensures) = decls.get(q).cloned().unwrap_or_default();
        let c = checks.get(q.as_str()).copied().unwrap_or_default();
        let o = ops.get(q.as_str()).copied().unwrap_or(0);
        proved += c[0];
        runtime += c[1];
        violated += c[2];
        ops_total += o;
        let sig = crate::lsp::fn_signature(prog, q).unwrap_or_default();
        fns.insert(
            q.clone(),
            obj(vec![
                ("signature", s(sig)),
                ("public", Json::Bool(public)),
                ("capabilities", Json::Arr(caps)),
                ("requires", Json::Arr(requires.into_iter().map(s).collect())),
                ("ensures", Json::Arr(ensures.into_iter().map(s).collect())),
                (
                    "checks",
                    obj(vec![
                        ("proved", n(c[0])),
                        ("runtime", n(c[1])),
                        ("violated", n(c[2])),
                    ]),
                ),
                ("overflow_checks_removed", n(o)),
                ("body", s(fingerprint(prog, q))),
                (
                    "tests",
                    Json::Arr(
                        reaching
                            .get(q)
                            .into_iter()
                            .flatten()
                            .map(|t| s(t.as_str()))
                            .collect(),
                    ),
                ),
            ]),
        );
    }
    tests.sort_by_key(|t| t.to_string());
    let mut externs: Vec<Json> = prog
        .externs
        .keys()
        .filter(|q| !is_std(q.split('.').next().unwrap_or("")))
        .map(|q| s(q.clone()))
        .collect();
    externs.sort_by_key(|e| e.to_string());
    obj(vec![
        ("functions", Json::Obj(fns)),
        ("tests", Json::Arr(tests)),
        ("unsafe_externs", Json::Arr(externs)),
        (
            "totals",
            obj(vec![
                ("proved", n(proved)),
                ("runtime", n(runtime)),
                ("violated", n(violated)),
                ("overflow_checks_removed", n(ops_total)),
            ]),
        ),
    ])
}

fn strs(j: &Json) -> Vec<String> {
    match j {
        Json::Arr(xs) => xs
            .iter()
            .filter_map(|x| x.str().map(String::from))
            .collect(),
        _ => vec![],
    }
}

fn num(j: &Json, path: &str) -> i64 {
    j.at(path).num().unwrap_or(0.0) as i64
}

/// What changed from `old` to `new` (both `facts` output). Warnings are changes a reviewer
/// should look at: they can be right, but they weaken what the program promises or widen
/// what it may do.
pub fn compare(old: &Json, new: &Json) -> Json {
    let mut changes: Vec<Json> = vec![];
    let mut warnings = 0;
    let mut add = |warn: bool, kind: &str, item: &str, detail: String| {
        if warn {
            warnings += 1;
        }
        changes.push(obj(vec![
            ("severity", s(if warn { "warning" } else { "info" })),
            ("kind", s(kind)),
            ("item", s(item)),
            ("detail", s(detail)),
        ]));
    };
    let empty = BTreeMap::new();
    let fns = |j: &Json| match j.get("functions") {
        Json::Obj(m) => m.clone(),
        _ => empty.clone(),
    };
    let (of, nf) = (fns(old), fns(new));
    // functions whose behaviour may have changed: their tests are the ones to run first
    let mut touched: Vec<&String> = vec![];
    for (q, o) in &of {
        let public = matches!(o.get("public"), Json::Bool(true));
        let Some(nw) = nf.get(q) else {
            add(
                public,
                "function_removed",
                q,
                format!("`{}` is gone", o.get("signature").str().unwrap_or(q)),
            );
            continue;
        };
        let (os, ns) = (
            o.get("signature").str().unwrap_or(""),
            nw.get("signature").str().unwrap_or(""),
        );
        if os != ns {
            add(
                public,
                "signature_changed",
                q,
                format!("`{}` is now `{}`", os, ns),
            );
        }
        // snapshots from before bodies were recorded have no `body`
        let (ob, nb) = (o.get("body").str(), nw.get("body").str());
        if ob.is_some() && nb.is_some() && ob != nb {
            add(
                false,
                "body_changed",
                q,
                "what the function does changed".into(),
            );
        }
        if os != ns || ob.is_none() || ob != nb {
            touched.push(q);
        }
        let ocaps = strs(o.get("capabilities"));
        for c in strs(nw.get("capabilities")) {
            if !ocaps.contains(&c) {
                add(true, "capability_added", q, format!("now takes `{}`", c));
            }
        }
        let (oreq, nreq) = (strs(o.get("requires")), strs(nw.get("requires")));
        for r in &nreq {
            if !oreq.contains(r) {
                add(
                    public,
                    "requires_added",
                    q,
                    format!("callers must now satisfy `{}`", r),
                );
            }
        }
        for r in &oreq {
            if !nreq.contains(r) {
                add(false, "requires_removed", q, format!("`{}` was dropped", r));
            }
        }
        let (oens, nens) = (strs(o.get("ensures")), strs(nw.get("ensures")));
        for e in &oens {
            if !nens.contains(e) {
                add(
                    true,
                    "ensures_removed",
                    q,
                    format!("no longer promises `{}`", e),
                );
            }
        }
        for e in &nens {
            if !oens.contains(e) {
                add(false, "ensures_added", q, format!("now promises `{}`", e));
            }
        }
        let (op, np) = (num(o, "checks.proved"), num(nw, "checks.proved"));
        let (or, nr) = (num(o, "checks.runtime"), num(nw, "checks.runtime"));
        let nv = num(nw, "checks.violated");
        // fewer proved checks alone means fewer obligations (a contract or call removed);
        // a check moved to run time, or a violation, is a weakening
        if nr > or || np < op || nv > 0 {
            let warn = nr > or || nv > 0;
            add(
                warn,
                if warn {
                    "checks_weakened"
                } else {
                    "checks_removed"
                },
                q,
                format!(
                    "contract checks: proved {} -> {}, left to run time {} -> {}{}",
                    op,
                    np,
                    or,
                    nr,
                    if nv > 0 {
                        format!(", violated {}", nv)
                    } else {
                        String::new()
                    }
                ),
            );
        }
        let (oo, no) = (
            num(o, "overflow_checks_removed"),
            num(nw, "overflow_checks_removed"),
        );
        if no < oo {
            add(
                true,
                "overflow_proofs_lost",
                q,
                format!("overflow checks proved unnecessary: {} -> {}", oo, no),
            );
        }
    }
    for (q, nw) in &nf {
        if !of.contains_key(q) {
            touched.push(q);
            let caps = strs(nw.get("capabilities"));
            add(
                !caps.is_empty(),
                "function_added",
                q,
                if caps.is_empty() {
                    format!("`{}`", nw.get("signature").str().unwrap_or(q))
                } else {
                    format!(
                        "`{}` takes {}",
                        nw.get("signature").str().unwrap_or(q),
                        caps.join(", ")
                    )
                },
            );
        }
    }
    let (ot, nt) = (strs(old.get("tests")), strs(new.get("tests")));
    for t in &ot {
        if !nt.contains(t) {
            add(true, "test_removed", t, "a test block is gone".into());
        }
    }
    for t in &nt {
        if !ot.contains(t) {
            add(false, "test_added", t, "a new test block".into());
        }
    }
    let (oe, ne) = (
        strs(old.get("unsafe_externs")),
        strs(new.get("unsafe_externs")),
    );
    for e in &ne {
        if !oe.contains(e) {
            add(true, "unsafe_extern_added", e, "new C code".into());
        }
    }
    let mut to_run: Vec<String> = touched
        .iter()
        .filter_map(|q| nf.get(*q))
        .flat_map(|f| strs(f.get("tests")))
        .chain(nt.iter().filter(|t| !ot.contains(t)).cloned())
        .collect();
    to_run.sort();
    to_run.dedup();
    obj(vec![
        ("ok", Json::Bool(warnings == 0)),
        ("warnings", n(warnings)),
        ("changes", Json::Arr(changes)),
        (
            "tests_to_run",
            Json::Arr(to_run.into_iter().map(s).collect()),
        ),
    ])
}
