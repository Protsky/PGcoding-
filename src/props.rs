//! Property tests derived from contracts.
//!
//! For every function of the main module that has a `requires` or `ensures` clause, takes
//! no type parameters, capabilities or `inout` parameters, and whose parameter types can
//! be generated (`Int Bool Float Str`, arrays, `Option`, pairs, and non-generic structs of
//! the main module whose fields are all of these), `pg test` adds a
//! test that calls it with 100 pseudo-random inputs. Inputs that violate the function's own
//! `requires` are discarded; any other panic (a failed `ensures`, an overflow, an index out
//! of bounds, a nested contract) is a failure, which is then shrunk to a small
//! counterexample. Runs are deterministic: the seed comes from the function's name.

use crate::ast::{FnDecl, Item, Module, TypeExpr};
use std::collections::HashMap;

const CASES: u32 = 100;

/// Non-generic structs of the main module whose fields are not refined, with every field
/// type alias-expanded, so a value can be built field by field: name -> fields.
type Structs = HashMap<String, Vec<(String, TypeExpr)>>;

/// PG source text holding one `test` block per eligible function.
pub fn property_tests(m: &Module, file: &str) -> String {
    // the module's type aliases: name -> (underlying type, is a refinement)
    let mut aliases: HashMap<String, (TypeExpr, bool)> = HashMap::new();
    for item in &m.items {
        if let Item::Alias(a) = item {
            aliases.insert(a.name.clone(), (a.ty.clone(), a.pred.is_some()));
        }
    }
    let mut structs: Structs = HashMap::new();
    for item in &m.items {
        if let Item::Struct(sd) = item {
            if sd.type_params.is_empty() && !sd.fields.iter().any(|f| refined(&f.1, &aliases)) {
                let fields = sd
                    .fields
                    .iter()
                    .map(|f| (f.0.clone(), expand(&f.1, &aliases, 0)))
                    .collect();
                structs.insert(sd.name.clone(), fields);
            }
        }
    }
    let mut out = String::new();
    for item in &m.items {
        if let Item::Fn(f) = item {
            if let Some(t) = property_test(f, file, &aliases, &structs) {
                out.push_str(&t);
            }
        }
    }
    out
}

/// `t` with the module's aliases replaced by what they stand for.
fn expand(t: &TypeExpr, aliases: &HashMap<String, (TypeExpr, bool)>, depth: u32) -> TypeExpr {
    if depth > 32 {
        return t.clone();
    }
    match t {
        TypeExpr::Name(n, a, _) if a.is_empty() && aliases.contains_key(n) => {
            expand(&aliases[n].0, aliases, depth + 1)
        }
        TypeExpr::Name(n, a, s) => TypeExpr::Name(
            n.clone(),
            a.iter().map(|x| expand(x, aliases, depth + 1)).collect(),
            *s,
        ),
        TypeExpr::Array(e, s) => TypeExpr::Array(Box::new(expand(e, aliases, depth + 1)), *s),
        TypeExpr::Tuple(es, s) => TypeExpr::Tuple(
            es.iter().map(|x| expand(x, aliases, depth + 1)).collect(),
            *s,
        ),
        other => other.clone(),
    }
}

fn refined(t: &TypeExpr, aliases: &HashMap<String, (TypeExpr, bool)>) -> bool {
    let mut cur = t;
    for _ in 0..32 {
        match cur {
            TypeExpr::Name(n, a, _) if a.is_empty() && aliases.contains_key(n) => {
                if aliases[n].1 {
                    return true;
                }
                cur = &aliases[n].0;
            }
            _ => return false,
        }
    }
    false
}

fn property_test(
    f: &FnDecl,
    file: &str,
    aliases: &HashMap<String, (TypeExpr, bool)>,
    structs: &Structs,
) -> Option<String> {
    let refined_sig = f
        .params
        .iter()
        .filter_map(|p| p.ty.as_ref())
        .chain(f.ret.iter())
        .any(|t| refined(t, aliases));
    if (f.requires.is_empty() && f.ensures.is_empty() && !refined_sig)
        || !f.type_params.is_empty()
        || f.name == "main"
        || f.params.is_empty()
    {
        return None;
    }
    let mut gens = Vec::new();
    let mut shrinks = Vec::new();
    let mut tys = Vec::new();
    let expanded: Vec<Option<TypeExpr>> = f
        .params
        .iter()
        .map(|p| p.ty.as_ref().map(|t| expand(t, aliases, 0)))
        .collect();
    for (p, t) in f.params.iter().zip(expanded.iter()) {
        let t = t.as_ref()?;
        if p.inout {
            return None;
        }
        gens.push(generator(
            t,
            &format!("__prop_mix(seed, {})", gens.len()),
            "z",
            structs,
            0,
        )?);
        shrinks.push(shrink(t, structs, 0)?);
        tys.push(t);
    }
    let names: Vec<&str> = f.params.iter().map(|p| p.name.as_str()).collect();
    let n = names.len();
    // a violated `requires`, or a parameter outside its refinement type, rejects the input
    let pre: Vec<String> = f
        .requires
        .iter()
        .map(|r| r.span)
        .chain(f.params.iter().map(|p| p.span))
        .map(|sp| format!("{}:{}:{}", file, sp.line, sp.col))
        .collect();
    let pre_lit = format!(
        "[{}]",
        pre.iter().map(|p| lit(p)).collect::<Vec<_>>().join(", ")
    );
    let call = |args: &[String]| format!("{}({})", f.name, args.join(", "));
    let seed = f
        .name
        .bytes()
        .fold(7u64, |h, b| (h * 31 + b as u64) % 2_147_483_648);
    let mut s = String::new();
    s.push_str(&format!(
        "test {} {{\n    let pre = {pre_lit}\n    var seed = {seed}\n    var ran = 0\n    var tries = 0\n    while ran < {CASES} && tries < {} {{\n        tries += 1\n        seed = __prop_next(seed)\n        let z = 2 + ran * 3\n",
        lit(&format!("contract of `{}` ({} generated cases)", f.name, CASES)),
        CASES * 10
    ));
    for (i, g) in gens.iter().enumerate() {
        s.push_str(&format!("        let a{i} = {g}\n"));
    }
    let a_args: Vec<String> = (0..n).map(|i| format!("a{i}")).collect();
    s.push_str(&format!(
        "        let r = __catch_panic(fn() {{ let _ = {} }})\n        if __prop_rejected(r, pre) {{\n            continue\n        }}\n        ran += 1\n        if r.is_some() {{\n            var msg = r.unwrap()\n",
        call(&a_args)
    ));
    for i in 0..n {
        s.push_str(&format!("            var b{i} = a{i}\n"));
    }
    s.push_str("            var steps = 0\n            var better = true\n            while better && steps < 500 {\n                better = false\n                steps += 1\n");
    for i in 0..n {
        let args: Vec<String> = (0..n)
            .map(|j| if j == i { "c".into() } else { format!("b{j}") })
            .collect();
        let snap: String = (0..n)
            .filter(|&j| j != i)
            .map(|j| format!("                    let b{j} = b{j}\n"))
            .collect();
        s.push_str(&format!(
            "                if !better {{\n{snap}                    for c in ({})(b{i}) {{\n                        let rc = __catch_panic(fn() {{ let _ = {} }})\n                        if rc.is_some() && !__prop_rejected(rc, pre) {{\n                            b{i} = c\n                            msg = rc.unwrap()\n                            better = true\n                            break\n                        }}\n                    }}\n                }}\n",
            shrinks[i],
            call(&args)
        ));
    }
    s.push_str("            }\n");
    let shown: Vec<String> = (0..n)
        .map(|i| {
            if is_str(tys[i]) {
                format!("{} = \\\"{{b{i}}}\\\"", names[i])
            } else {
                format!("{} = {{b{i}}}", names[i])
            }
        })
        .collect();
    s.push_str(&format!(
        "            panic(\"contract of `{}` fails for {}({}) after {{ran}} cases: {{msg}}\")\n        }}\n    }}\n}}\n\n",
        f.name,
        f.name,
        shown.join(", ")
    ));
    Some(s)
}

fn is_str(t: &TypeExpr) -> bool {
    matches!(t, TypeExpr::Name(n, a, _) if n == "Str" && a.is_empty())
}

/// A PG string literal.
fn lit(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '{' => o.push_str("\\{"),
            '\n' => o.push_str("\\n"),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// PG source for a type.
fn ty_text(t: &TypeExpr) -> Option<String> {
    Some(match t {
        TypeExpr::Name(n, a, _) if a.is_empty() => n.clone(),
        TypeExpr::Name(n, a, _) => {
            let args: Option<Vec<String>> = a.iter().map(ty_text).collect();
            format!("{}[{}]", n, args?.join(", "))
        }
        TypeExpr::Array(e, _) => format!("[{}]", ty_text(e)?),
        TypeExpr::Tuple(es, _) => {
            let args: Option<Vec<String>> = es.iter().map(ty_text).collect();
            format!("({})", args?.join(", "))
        }
        _ => return None,
    })
}

/// An expression generating a value of type `t` from seed `s` and size `z`.
fn generator(t: &TypeExpr, s: &str, z: &str, st: &Structs, depth: u32) -> Option<String> {
    if depth > 4 {
        return None;
    }
    let d = depth + 1;
    Some(match t {
        TypeExpr::Name(n, a, _) if a.is_empty() => match n.as_str() {
            "Int" => format!("__prop_int({s}, {z})"),
            "Bool" => format!("__prop_bool({s})"),
            "Float" => format!("__prop_float({s}, {z})"),
            "Str" => format!("__prop_str({s}, {z})"),
            name => {
                let fields = st.get(name)?;
                let mut parts = Vec::new();
                for (k, (f, ft)) in fields.iter().enumerate() {
                    let g = generator(ft, &format!("__prop_mix({s}, {})", k + 3), z, st, d)?;
                    parts.push(format!("{f}: {g}"));
                }
                format!("{name} {{ {} }}", parts.join(", "))
            }
        },
        TypeExpr::Name(n, a, _) if n == "Option" && a.len() == 1 => format!(
            "__prop_option({s}, {z}, fn(s: Int, z: Int) -> {} {{ {} }})",
            ty_text(&a[0])?,
            generator(&a[0], "s", "z", st, d)?
        ),
        TypeExpr::Array(e, _) => format!(
            "__prop_array({s}, {z}, fn(s: Int, z: Int) -> {} {{ {} }})",
            ty_text(e)?,
            generator(e, "s", "z", st, d)?
        ),
        TypeExpr::Tuple(es, _) if es.len() == 2 => format!(
            "({}, {})",
            generator(&es[0], &format!("__prop_mix({s}, 1)"), z, st, d)?,
            generator(&es[1], &format!("__prop_mix({s}, 2)"), z, st, d)?
        ),
        _ => return None,
    })
}

/// A function value that lists simpler candidates for a value of type `t`.
fn shrink(t: &TypeExpr, st: &Structs, depth: u32) -> Option<String> {
    if depth > 4 {
        return None;
    }
    let d = depth + 1;
    Some(match t {
        TypeExpr::Name(n, a, _) if a.is_empty() => match n.as_str() {
            "Int" => "__prop_shrink_int".into(),
            "Bool" => "__prop_shrink_bool".into(),
            "Float" => "__prop_shrink_float".into(),
            "Str" => "__prop_shrink_str".into(),
            name => {
                // one field at a time, the others kept: `S { f: c, ..v }`
                let fields = st.get(name)?;
                let mut body = String::new();
                for (f, ft) in fields {
                    body.push_str(&format!(
                        " for c in ({})(v.{f}) {{ out.push({name} {{ {f}: c, ..v }}) }};",
                        shrink(ft, st, d)?
                    ));
                }
                format!("fn(v: {name}) -> [{name}] {{ var out: [{name}] = [];{body} out }}")
            }
        },
        TypeExpr::Name(n, a, _) if n == "Option" && a.len() == 1 => {
            let tt = ty_text(t)?;
            format!(
                "fn(o: {tt}) -> [{tt}] {{ __prop_shrink_option(o, {}) }}",
                shrink(&a[0], st, d)?
            )
        }
        TypeExpr::Array(e, _) => {
            let tt = ty_text(t)?;
            format!(
                "fn(xs: {tt}) -> [{tt}] {{ __prop_shrink_array(xs, {}) }}",
                shrink(e, st, d)?
            )
        }
        TypeExpr::Tuple(es, _) if es.len() == 2 => {
            let tt = ty_text(t)?;
            format!(
                "fn(p: {tt}) -> [{tt}] {{ __prop_shrink_pair(p, {}, {}) }}",
                shrink(&es[0], st, d)?,
                shrink(&es[1], st, d)?
            )
        }
        _ => return None,
    })
}
