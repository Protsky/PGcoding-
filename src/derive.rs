//! `@derive(...)`: code generated for structs and enums before type checking.
//!
//! - `Json` adds `to_json(self) -> json.Json` and `Type.from_json(j) -> Result[Type, Str]`
//!   (the module must `import std.json`). Struct fields become object members; a field of
//!   type `Option[T]` may be missing or `null`. Unit variants become strings, the others
//!   `{"Variant": [payload...]}`. Field types other than `Int Float Bool Str`, arrays,
//!   options and `json.Json` must have `to_json`/`from_json` of their own (derived or
//!   written by hand).
//! - `Ord` adds `impl Ord`: structs compare field by field, enums by variant order, then
//!   payload. On generic types every type parameter is bounded by `Ord`.

use crate::ast::{EnumDecl, Item, Module, StructDecl, TypeExpr};
use crate::diag::{Diag, err};

/// PG source with the derived items of module `m`. `json` is the name `std.json` is
/// imported under, if it is.
pub fn expand(m: &Module, json: Option<&str>) -> Result<String, Diag> {
    let mut out = String::new();
    for item in &m.items {
        let (name, tps, derives) = match item {
            Item::Struct(s) => (&s.name, &s.type_params, &s.derives),
            Item::Enum(e) => (&e.name, &e.type_params, &e.derives),
            _ => continue,
        };
        for (d, sp) in derives {
            if !tps.is_empty() && d != "Ord" {
                return Err(err(
                    *sp,
                    "E0372",
                    format!(
                        "cannot derive `{}` for generic type `{}` in this version",
                        d, name
                    ),
                )
                .help("write `to_json`/`from_json` by hand, or derive on a non-generic wrapper"));
            }
            match (d.as_str(), item) {
                ("Json", _) => {
                    let j = json.ok_or_else(|| {
                        err(*sp, "E0372", "`@derive(Json)` needs `import std.json`")
                            .help("add `import std.json` to this module")
                    })?;
                    out.push_str(&match item {
                        Item::Struct(s) => json_struct(s, j),
                        Item::Enum(e) => json_enum(e, j),
                        _ => unreachable!(),
                    });
                }
                ("Ord", Item::Struct(s)) => out.push_str(&ord_struct(s)),
                ("Ord", Item::Enum(e)) => out.push_str(&ord_enum(e)),
                _ => {
                    return Err(err(*sp, "E0372", format!("cannot derive `{}`", d)).help(
                        "derivable: `Json`, `Ord` (`Eq`, `Show` and `Hash` are always derived)",
                    ));
                }
            }
        }
    }
    Ok(out)
}

/// Source text of a type.
pub fn ty_text(t: &TypeExpr) -> String {
    match t {
        TypeExpr::Name(n, a, _) if a.is_empty() => n.clone(),
        TypeExpr::Name(n, a, _) => format!(
            "{}[{}]",
            n,
            a.iter().map(ty_text).collect::<Vec<_>>().join(", ")
        ),
        TypeExpr::Array(e, _) => format!("[{}]", ty_text(e)),
        TypeExpr::Tuple(es, _) => format!(
            "({})",
            es.iter().map(ty_text).collect::<Vec<_>>().join(", ")
        ),
        TypeExpr::Fn(ps, r, _) => format!(
            "fn({}) -> {}",
            ps.iter().map(ty_text).collect::<Vec<_>>().join(", "),
            ty_text(r)
        ),
        TypeExpr::Dyn(n, _) => format!("dyn {}", n),
    }
}

fn is_json(t: &TypeExpr, j: &str) -> bool {
    matches!(t, TypeExpr::Name(n, a, _) if a.is_empty() && (*n == format!("{}.Json", j)))
}

/// An expression encoding `v` (of type `t`) as JSON.
fn enc(t: &TypeExpr, v: &str, j: &str) -> String {
    match t {
        _ if is_json(t, j) => v.to_string(),
        TypeExpr::Name(n, a, _) if a.is_empty() => match n.as_str() {
            "Int" => format!("{j}.int({v})"),
            "Float" => format!("{j}.Number({v})"),
            "Bool" => format!("{j}.Boolean({v})"),
            "Str" => format!("{j}.Text({v})"),
            _ => format!("{v}.to_json()"),
        },
        TypeExpr::Name(n, a, _) if n == "Option" && a.len() == 1 => format!(
            "{j}.encode_option({v}, fn(x: {}) -> {j}.Json {{ {} }})",
            ty_text(&a[0]),
            enc(&a[0], "x", j)
        ),
        TypeExpr::Array(e, _) => format!(
            "{j}.encode_array({v}, fn(x: {}) -> {j}.Json {{ {} }})",
            ty_text(e),
            enc(e, "x", j)
        ),
        _ => format!("{v}.to_json()"),
    }
}

/// An expression of type `Result[t, Str]` decoding JSON value `v`.
fn dec(t: &TypeExpr, v: &str, j: &str) -> String {
    match t {
        _ if is_json(t, j) => format!("Ok({v})"),
        TypeExpr::Name(n, a, _) if a.is_empty() => match n.as_str() {
            "Int" => format!("{j}.decode_int({v})"),
            "Float" => format!("{j}.decode_float({v})"),
            "Bool" => format!("{j}.decode_bool({v})"),
            "Str" => format!("{j}.decode_str({v})"),
            _ => format!("{}.from_json({v})", n),
        },
        TypeExpr::Name(n, a, _) if n == "Option" && a.len() == 1 => format!(
            "{j}.decode_option({v}, fn(x: {j}.Json) -> Result[{}, Str] {{ {} }})",
            ty_text(&a[0]),
            dec(&a[0], "x", j)
        ),
        TypeExpr::Array(e, _) => format!(
            "{j}.decode_array({v}, fn(x: {j}.Json) -> Result[{}, Str] {{ {} }})",
            ty_text(e),
            dec(e, "x", j)
        ),
        _ => format!("{}.from_json({v})", ty_text(t)),
    }
}

fn is_option(t: &TypeExpr) -> bool {
    matches!(t, TypeExpr::Name(n, a, _) if n == "Option" && a.len() == 1)
}

fn lit(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn json_struct(s: &StructDecl, j: &str) -> String {
    let name = &s.name;
    let members: Vec<String> = s
        .fields
        .iter()
        .map(|(f, t, _)| format!("({}, {})", lit(f), enc(t, &format!("self.{f}"), j)))
        .collect();
    let inits: Vec<String> = s
        .fields
        .iter()
        .map(|(f, t, _)| {
            let get = if is_option(t) {
                "field_or_null"
            } else {
                "field"
            };
            format!(
                "            {f}: {{\n                let x = {j}.within({j}.{get}(j, {}), {})?\n                {j}.within({}, {})?\n            }},\n",
                lit(f),
                lit(name),
                dec(t, "x", j),
                lit(&format!("{name}.{f}"))
            )
        })
        .collect();
    format!(
        "impl {name} {{\n    /// This value as JSON (derived).\n    pub fn to_json(self) -> {j}.Json {{\n        {j}.object([{}])\n    }}\n\n    /// A value from JSON, as `to_json` writes it (derived).\n    pub fn from_json(j: {j}.Json) -> Result[{name}, Str] {{\n        Ok({name} {{\n{}        }})\n    }}\n}}\n\n",
        members.join(", "),
        inits.concat()
    )
}

fn json_enum(e: &EnumDecl, j: &str) -> String {
    let name = &e.name;
    let mut to = String::new();
    let mut units = String::new();
    let mut tagged = String::new();
    for v in &e.variants {
        let vn = &v.name;
        if v.fields.is_empty() {
            to.push_str(&format!("            {vn} => {j}.Text({}),\n", lit(vn)));
            units.push_str(&format!(
                "                if s == {} {{\n                    return Ok({vn})\n                }}\n",
                lit(vn)
            ));
        } else {
            let xs: Vec<String> = (0..v.fields.len()).map(|i| format!("x{i}")).collect();
            let parts: Vec<String> = v
                .fields
                .iter()
                .zip(&xs)
                .map(|(t, x)| enc(t, x, j))
                .collect();
            to.push_str(&format!(
                "            {vn}({}) => {j}.object([({}, {j}.Array([{}]))]),\n",
                xs.join(", "),
                lit(vn),
                parts.join(", ")
            ));
            let args: Vec<String> = v
                .fields
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    format!(
                        "{j}.within({}, {})?",
                        dec(t, &format!("p[{i}]"), j),
                        lit(&format!("{name}.{vn}[{i}]"))
                    )
                })
                .collect();
            tagged.push_str(&format!(
                "                    if k == {} {{\n                        let p = {j}.within({j}.payload(v, {}), {})?\n                        return Ok({vn}({}))\n                    }}\n",
                lit(vn),
                v.fields.len(),
                lit(&format!("{name}.{vn}")),
                args.join(", ")
            ));
        }
    }
    format!(
        "impl {name} {{\n    /// This value as JSON (derived).\n    pub fn to_json(self) -> {j}.Json {{\n        match self {{\n{to}        }}\n    }}\n\n    /// A value from JSON, as `to_json` writes it (derived).\n    pub fn from_json(j: {j}.Json) -> Result[{name}, Str] {{\n        match j {{\n            {j}.Text(s) => {{\n{units}                Err(\"unknown variant `\" + s + \"` of {name}\")\n            }}\n            {j}.Object(ps) => {{\n                if ps.len() == 1 {{\n                    let (k, v) = ps[0]\n{tagged}                    return Err(\"unknown variant `\" + k + \"` of {name}\")\n                }}\n                Err(\"expected one variant of {name}\")\n            }}\n            _ => Err(\"expected a variant of {name}, found \" + {j}.kind(j)),\n        }}\n    }}\n}}\n\n"
    )
}

/// `Name[T: Ord, ...]` (the impl head) and `Name[T, ...]` (the type), for type params `tps`.
fn heads(name: &str, tps: &[crate::ast::TypeParam]) -> (String, String, String) {
    if tps.is_empty() {
        return (name.to_string(), name.to_string(), String::new());
    }
    let bound: Vec<String> = tps
        .iter()
        .map(|t| {
            let mut b = t.bounds.clone();
            if !b.iter().any(|x| x == "Ord") {
                b.push("Ord".into());
            }
            format!("{}: {}", t.name, b.join(" + "))
        })
        .collect();
    let plain: Vec<&str> = tps.iter().map(|t| t.name.as_str()).collect();
    (
        format!("{}[{}]", name, bound.join(", ")),
        format!("{}[{}]", name, plain.join(", ")),
        format!("[{}]", plain.join(", ")),
    )
}

fn ord_struct(s: &StructDecl) -> String {
    let mut body = String::new();
    for (f, _, _) in &s.fields {
        body.push_str(&format!(
            "        let c_{f} = self.{f}.cmp(other.{f})\n        if c_{f} != 0 {{\n            return c_{f}\n        }}\n"
        ));
    }
    let (head, ty, _) = heads(&s.name, &s.type_params);
    format!(
        "impl Ord for {head} {{\n    fn cmp(self, other: {ty}) -> Int {{\n{body}        0\n    }}\n}}\n\n"
    )
}

fn ord_enum(e: &EnumDecl) -> String {
    let n = &e.name;
    let mut tags = String::new();
    let mut same = String::new();
    for (i, v) in e.variants.iter().enumerate() {
        let vn = &v.name;
        if v.fields.is_empty() {
            tags.push_str(&format!("            {vn} => {i},\n"));
            continue;
        }
        let wild = vec!["_"; v.fields.len()].join(", ");
        tags.push_str(&format!("            {vn}({wild}) => {i},\n"));
        let a: Vec<String> = (0..v.fields.len()).map(|k| format!("a{k}")).collect();
        let b: Vec<String> = (0..v.fields.len()).map(|k| format!("b{k}")).collect();
        let mut cmp = String::new();
        for k in 0..v.fields.len() {
            cmp.push_str(&format!(
                "                let c{k} = a{k}.cmp(b{k})\n                if c{k} != 0 {{\n                    return c{k}\n                }}\n"
            ));
        }
        same.push_str(&format!(
            "            ({vn}({}), {vn}({})) => {{\n{cmp}                0\n            }}\n",
            a.join(", "),
            b.join(", ")
        ));
    }
    let (head, ty, tp) = heads(n, &e.type_params);
    format!(
        "impl Ord for {head} {{\n    fn cmp(self, other: {ty}) -> Int {{\n        let ta = __tag_{n}(self)\n        let tb = __tag_{n}(other)\n        if ta != tb {{\n            return ta - tb\n        }}\n        match (self, other) {{\n{same}            _ => 0,\n        }}\n    }}\n}}\n\nfn __tag_{n}{tp}(x: {ty}) -> Int {{\n    match x {{\n{tags}    }}\n}}\n\n"
    )
}
