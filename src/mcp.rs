//! `pg mcp`: a Model Context Protocol server on stdin/stdout, so that AI agents can check,
//! run, test, format and verify PG code and read the error index. Messages are JSON-RPC
//! 2.0, one per line. Each tool runs this executable as a subprocess with a time limit,
//! on a file path or on source text given inline.

use crate::json::{self, Json, obj, s};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

const PROTOCOL: &str = "2025-06-18";

/// Documents served as MCP resources (`resources/list`, `resources/read`). The card is
/// also appended to the server's `instructions`, which clients load into the agent's
/// context at start: PG is newer than most training data, and an always-loaded short
/// reference measurably helps (evals/RESULTS.md).
const CARD: &str = include_str!("../docs/CARD.md");
const RESOURCES: &[(&str, &str, &str, &str)] = &[
    (
        "pg://docs/card",
        "PG in one page",
        "The language card: examples first, with the habits from other languages that PG rejects. Read it before writing PG.",
        CARD,
    ),
    (
        "pg://docs/quickref",
        "PG quick reference",
        "The longer one-page reference that pg_guide returns: every example and habit tested.",
        include_str!("../docs/QUICKREF.md"),
    ),
    (
        "pg://docs/agents",
        "Working on PG code as an agent",
        "The check, fix, test and review loop.",
        include_str!("../docs/AGENTS.md"),
    ),
    (
        "pg://docs/spec",
        "PG language specification",
        "The full reference.",
        include_str!("../docs/SPEC.md"),
    ),
    (
        "pg://docs/prelude",
        "PG prelude",
        "Every built-in function and type, with signatures.",
        include_str!("../docs/PRELUDE.md"),
    ),
    (
        "pg://docs/errors",
        "PG error codes",
        "Every diagnostic code with an example and its fix.",
        include_str!("../docs/ERRORS.md"),
    ),
];

struct Tool {
    name: &'static str,
    description: &'static str,
    /// (argument, JSON type, description, required)
    args: &'static [(&'static str, &'static str, &'static str, bool)],
}

const SOURCE: (&str, &str, &str, bool) = (
    "source",
    "string",
    "PG source code of a whole file (used when `path` is not given)",
    false,
);
const PATH: (&str, &str, &str, bool) = (
    "path",
    "string",
    "path of a .pg file (its imports are resolved next to it, and in its project)",
    false,
);

const TOOLS: &[Tool] = &[
    Tool {
        name: "pg_check",
        description: "Type-check PG code and verify its contracts. Returns `ok` or the diagnostics as JSON objects with code, message, file, line, col, help and fixes (each a title and exact text edits: 1-based line/col to end_line/end_col, exclusive, with the replacement text). `pg_explain` explains a code.",
        args: &[PATH, SOURCE],
    },
    Tool {
        name: "pg_fix",
        description: "Apply the compiler's machine-applicable fixes (for example `let` to `var`, a missing `&`, a misspelled name) until the code checks or no fix applies. With `path` the file is rewritten in place; with `source` the fixed source is returned. Reports each fix and any errors that remain.",
        args: &[PATH, SOURCE],
    },
    Tool {
        name: "pg_run",
        description: "Compile and run a PG program (its `main`), returning its exit code, stdout and stderr. Programs get the capabilities `main` asks for, so only run code you would run yourself.",
        args: &[
            PATH,
            SOURCE,
            (
                "args",
                "array",
                "command-line arguments for the program",
                false,
            ),
            (
                "timeout_seconds",
                "number",
                "time limit (default 30)",
                false,
            ),
            (
                "release",
                "boolean",
                "build with optimizations (for timing and heavy work; default: a fast debug build with checks and stack traces)",
                false,
            ),
            (
                "stdin",
                "string",
                "text given to the program on standard input",
                false,
            ),
            (
                "max_output_bytes",
                "number",
                "keep at most this much of each output stream: its start and its end (default 1048576)",
                false,
            ),
        ],
    },
    Tool {
        name: "pg_test",
        description: "Run the `test` blocks of a PG file, and the property tests derived from its functions' contracts and refinement types. `filter` runs only the tests whose name contains it; several filters go on separate lines (for example the `tests_to_run` of pg_facts with `compare`, whose `module: name` entries select those tests).",
        args: &[
            PATH,
            SOURCE,
            (
                "filter",
                "string",
                "run only tests whose name contains this text (or one of several, one per line)",
                false,
            ),
            (
                "timeout_seconds",
                "number",
                "time limit (default 60)",
                false,
            ),
        ],
    },
    Tool {
        name: "pg_fmt",
        description: "Format PG code in the canonical style and return it. With `path` and `write: true`, the file is rewritten in place.",
        args: &[
            PATH,
            SOURCE,
            ("write", "boolean", "rewrite the file at `path`", false),
        ],
    },
    Tool {
        name: "pg_verify",
        description: "Show which `requires`/`ensures` contracts, loop invariants and refinement types the compiler proved statically and which remain run-time checks.",
        args: &[PATH, SOURCE],
    },
    Tool {
        name: "pg_guide",
        description: "A one-page reference for writing PG: syntax, value semantics, errors, contracts, capabilities, and the habits from other languages the compiler rejects. Every example in it is tested. Read it before writing PG for the first time.",
        args: &[],
    },
    Tool {
        name: "pg_explain",
        description: "Explain a PG error code (such as E0300) with an example and the usual fix. Without a code, lists every code with its title.",
        args: &[("code", "string", "error code, e.g. E0342", false)],
    },
    Tool {
        name: "pg_doc",
        description: "API documentation (Markdown) of a PG file and its modules from `///` comments; `module` set to `prelude` or a standard module name (json, http, toml, collections, ...) documents the standard library instead, `std` lists the standard modules, and `language` returns the language reference (syntax, types, contracts, tests, capabilities): read it first if you have not written PG before.",
        args: &[
            PATH,
            SOURCE,
            (
                "module",
                "string",
                "`language`, `prelude`, `std` (the list), or a standard module such as `json`, `http`, `toml`, `collections`",
                false,
            ),
        ],
    },
    Tool {
        name: "pg_packages",
        description: "Search the first-party packages (sqlite, web, crypto, markdown, yaml, ...): for each match, what it does, the grants a dependency on it needs, the system library it binds (if any), and the `pg add` command that adds it to a project. Prefer a package here, or a standard module, to writing the same code again.",
        args: &[(
            "term",
            "string",
            "words to look for in names and descriptions; empty lists every package",
            false,
        )],
    },
    Tool {
        name: "pg_query",
        description: "Semantic navigation from the type-checked program: `symbols` (the file's declarations, nested), `hover` (type or signature and docs at a position), `definition` (where the name at a position is declared), `references` (every place naming the same symbol, across modules), `members` (the type of the variable or field named at a position, and its fields and methods), `calls` (callers and callees of the function named at or enclosing a position, and the tests that reach it through calls: the tests to run first after changing it). Positions are 1-based `line` and `col`; results are JSON with `file`, `line`, `col`, `end_line`, `end_col`.",
        args: &[
            PATH,
            SOURCE,
            (
                "query",
                "string",
                "`symbols`, `hover`, `definition`, `references`, `members` or `calls`",
                true,
            ),
            ("line", "number", "1-based line (not for `symbols`)", false),
            ("col", "number", "1-based column (not for `symbols`)", false),
        ],
    },
    Tool {
        name: "pg_rename",
        description: "Rename the symbol at a position (local, function, method, field or variant) across modules, checked: refused when the renamed program would not type-check or when any name would refer to something else afterwards (PG allows shadowing, so a rename can compile and still change meaning). Returns the edits; with `path` and `write: true` the files are rewritten, with `source` the renamed source is returned too.",
        args: &[
            PATH,
            SOURCE,
            ("line", "number", "1-based line of the name", true),
            ("col", "number", "1-based column of the name", true),
            ("new_name", "string", "the new name", true),
            ("write", "boolean", "rewrite the files (with `path`)", false),
        ],
    },
    Tool {
        name: "pg_facts",
        description: "Snapshot what a program promises and may do, as JSON: each function's signature, visibility, capabilities, requires/ensures, contract checks proved or left to run time, and overflow checks removed; plus test blocks and unsafe externs. Take a snapshot before changing code, then call again with `compare` set to it: the result lists the changes, with warnings for public API changes, new capabilities or unsafe externs, removed `ensures`, checks moved to run time, lost overflow proofs and removed tests.",
        args: &[
            PATH,
            SOURCE,
            (
                "compare",
                "string",
                "an earlier pg_facts result (the JSON text) to compare with",
                false,
            ),
        ],
    },
    Tool {
        name: "pg_audit",
        description: "Report which modules of a PG program use I/O capabilities and `unsafe extern` functions. The program must type-check; otherwise its errors are returned.",
        args: &[PATH, SOURCE],
    },
];

fn schema(t: &Tool) -> Json {
    let mut props = std::collections::BTreeMap::new();
    let mut required = vec![];
    for (name, ty, desc, req) in t.args {
        let mut p = vec![("type", s(*ty)), ("description", s(*desc))];
        if *ty == "array" {
            p.push(("items", obj(vec![("type", s("string"))])));
        }
        props.insert(name.to_string(), obj(p));
        if *req {
            required.push(s(*name));
        }
    }
    obj(vec![
        ("type", s("object")),
        ("properties", Json::Obj(props)),
        ("required", Json::Arr(required)),
    ])
}

pub fn run() -> std::process::ExitCode {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    let scratch = std::env::temp_dir().join(format!("pg-mcp-{}", std::process::id()));
    let mut calls = 0usize;
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let msg = match json::parse(&line) {
            Ok(m) => m,
            Err(e) => {
                let r = error(Json::Null, -32700, &format!("parse error: {}", e));
                let _ = writeln!(out, "{}", r);
                let _ = out.flush();
                continue;
            }
        };
        let id = msg.get("id").clone();
        let method = msg.get("method").str().unwrap_or("").to_string();
        let params = msg.get("params").clone();
        let reply = match method.as_str() {
            "initialize" => Some(result(
                id,
                obj(vec![
                    (
                        "protocolVersion",
                        s(params.get("protocolVersion").str().unwrap_or(PROTOCOL)),
                    ),
                    (
                        "capabilities",
                        obj(vec![("tools", obj(vec![])), ("resources", obj(vec![]))]),
                    ),
                    (
                        "serverInfo",
                        obj(vec![
                            ("name", s("pg")),
                            ("version", s(env!("CARGO_PKG_VERSION"))),
                        ]),
                    ),
                    (
                        "instructions",
                        s(
                            "Tools for the PG programming language. If you have not written PG before, read pg_guide first. Source can be passed inline (`source`) or as a file `path`. Before changing code, take a pg_facts snapshot; navigate with pg_query (`calls` lists the tests that reach a function) and rename with pg_rename (checked, unlike text replacement); check with pg_check (diagnostics carry stable codes that pg_explain explains, and exact fix edits that pg_fix applies); run pg_test; finally call pg_facts with `compare` set to the snapshot and justify every warning (a removed test or ensures, a check moved to run time, a new capability).\n\nThe PG language card follows (also the resource pg://docs/card; the full documentation is under pg://docs/).\n\n".to_string()
                                + CARD,
                        ),
                    ),
                ]),
            )),
            "ping" => Some(result(id, obj(vec![]))),
            "resources/list" => Some(result(
                id,
                obj(vec![(
                    "resources",
                    Json::Arr(
                        RESOURCES
                            .iter()
                            .map(|(uri, name, desc, _)| {
                                obj(vec![
                                    ("uri", s(*uri)),
                                    ("name", s(*name)),
                                    ("description", s(*desc)),
                                    ("mimeType", s("text/markdown")),
                                ])
                            })
                            .collect(),
                    ),
                )]),
            )),
            "resources/read" => {
                let uri = params.get("uri").str().unwrap_or("");
                Some(match RESOURCES.iter().find(|r| r.0 == uri) {
                    Some((uri, _, _, text)) => result(
                        id,
                        obj(vec![(
                            "contents",
                            Json::Arr(vec![obj(vec![
                                ("uri", s(*uri)),
                                ("mimeType", s("text/markdown")),
                                ("text", s(*text)),
                            ])]),
                        )]),
                    ),
                    None => error(id, -32002, &format!("unknown resource `{}`", uri)),
                })
            }
            "tools/list" => Some(result(
                id,
                obj(vec![(
                    "tools",
                    Json::Arr(
                        TOOLS
                            .iter()
                            .map(|t| {
                                obj(vec![
                                    ("name", s(t.name)),
                                    ("description", s(t.description)),
                                    ("inputSchema", schema(t)),
                                ])
                            })
                            .collect(),
                    ),
                )]),
            )),
            "tools/call" => {
                calls += 1;
                let dir = scratch.join(calls.to_string());
                let name = params.get("name").str().unwrap_or("");
                let r = if TOOLS.iter().any(|t| t.name == name) {
                    let (text, is_error) = call(name, params.get("arguments"), &dir);
                    result(
                        id,
                        obj(vec![
                            (
                                "content",
                                Json::Arr(vec![obj(vec![("type", s("text")), ("text", s(text))])]),
                            ),
                            ("isError", Json::Bool(is_error)),
                        ]),
                    )
                } else {
                    error(id, -32602, &format!("unknown tool `{}`", name))
                };
                let _ = std::fs::remove_dir_all(&dir);
                Some(r)
            }
            _ if id.is_null() => None, // a notification
            _ => Some(error(id, -32601, &format!("method `{}` not found", method))),
        };
        if let Some(r) = reply {
            let _ = writeln!(out, "{}", r);
            let _ = out.flush();
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    std::process::ExitCode::SUCCESS
}

fn result(id: Json, r: Json) -> Json {
    obj(vec![("jsonrpc", s("2.0")), ("id", id), ("result", r)])
}

fn error(id: Json, code: i32, message: &str) -> Json {
    obj(vec![
        ("jsonrpc", s("2.0")),
        ("id", id),
        (
            "error",
            obj(vec![("code", json::n(code)), ("message", s(message))]),
        ),
    ])
}

/// The file a tool works on: `path`, or `source` written to a scratch file.
fn target(args: &Json, dir: &std::path::Path) -> Result<PathBuf, String> {
    if let Some(p) = args.get("path").str() {
        let p = PathBuf::from(p);
        if !p.is_file() {
            return Err(format!("no file at `{}`", p.display()));
        }
        return Ok(p);
    }
    if let Some(src) = args.get("source").str() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let f = dir.join("main.pg");
        std::fs::write(&f, src).map_err(|e| e.to_string())?;
        return Ok(f);
    }
    Err("give `path` or `source`".into())
}

/// Runs a tool: (text, is_error).
fn call(name: &str, args: &Json, dir: &std::path::Path) -> (String, bool) {
    let exe = match std::env::current_exe() {
        Ok(e) => e,
        Err(e) => return (e.to_string(), true),
    };
    if name == "pg_guide" {
        return (crate::explain::GUIDE.to_string(), false);
    }
    if name == "pg_explain" {
        return match args.get("code").str() {
            Some(c) => match crate::explain::explain(c) {
                Some(t) => (t, false),
                None => (format!("no error code `{}`", c), true),
            },
            None => (
                crate::explain::entries()
                    .iter()
                    .map(|(c, t, _)| format!("{}  {}\n", c, t))
                    .collect(),
                false,
            ),
        };
    }
    if name == "pg_packages" {
        let term = args.get("term").str().unwrap_or("").to_lowercase();
        let mut out = String::new();
        for e in crate::pkg::index() {
            let hay = format!("{} {}", e.name, e.description).to_lowercase();
            if !term.split_whitespace().all(|w| hay.contains(w)) {
                continue;
            }
            out.push_str(&format!("{}: {}\n", e.name, e.description));
            out.push_str(&format!(
                "  grants: {}\n",
                if e.allow.is_empty() {
                    "none".to_string()
                } else {
                    e.allow.join(", ")
                }
            ));
            if !e.system.is_empty() {
                out.push_str(&format!("  system library: {}\n", e.system));
            }
            out.push_str(&format!(
                "  add: pg add {}   (then `import {}`)\n",
                e.name, e.name
            ));
        }
        if out.is_empty() {
            return (format!("no package matches `{}`", term), false);
        }
        return (out, false);
    }
    if name == "pg_doc" {
        if let Some(m) = args.get("module").str() {
            if m == "std" {
                return (
                    crate::std_docs()
                        .into_iter()
                        .map(|(n, md)| {
                            let first = md
                                .lines()
                                .map(|l| l.trim())
                                .find(|l| !l.is_empty() && !l.starts_with('#'))
                                .unwrap_or("")
                                .to_string();
                            format!("std.{}: {}\n", n, first)
                        })
                        .collect(),
                    false,
                );
            }
            if m == "prelude" {
                return (crate::site::prelude_doc().to_string(), false);
            }
            if m == "language" || m == "spec" {
                return (crate::site::SPEC.to_string(), false);
            }
            return match crate::std_docs()
                .into_iter()
                .find(|(n, _)| n == m.trim_start_matches("std."))
            {
                Some((_, md)) => (md, false),
                None => (format!("no standard module `{}`", m), true),
            };
        }
    }
    let file = match target(args, dir) {
        Ok(f) => f,
        Err(e) => return (e, true),
    };
    let timeout = args
        .get("timeout_seconds")
        .num()
        .unwrap_or(if name == "pg_test" { 60.0 } else { 30.0 });
    let mut cmd = Command::new(&exe);
    // inline source runs in its scratch directory, so messages say `main.pg`
    let file = if args.get("path").str().is_none() {
        cmd.current_dir(dir);
        PathBuf::from("main.pg")
    } else {
        file
    };
    match name {
        "pg_check" => {
            cmd.arg("check").arg("--json").arg(&file);
        }
        "pg_run" => {
            cmd.arg("run");
            if matches!(args.get("release"), Json::Bool(true)) {
                cmd.arg("--release");
            }
            cmd.arg(&file);
            if let Json::Arr(xs) = args.get("args") {
                cmd.arg("--");
                cmd.args(xs.iter().filter_map(|x| x.str()));
            }
        }
        "pg_test" => {
            cmd.arg("test").arg(&file);
            let filters: Vec<String> = match args.get("filter") {
                Json::Arr(xs) => xs
                    .iter()
                    .filter_map(|x| x.str().map(String::from))
                    .collect(),
                f => f
                    .str()
                    .map(|t| t.lines().map(String::from).collect())
                    .unwrap_or_default(),
            };
            for f in filters.iter().filter(|f| !f.is_empty()) {
                cmd.arg("--filter").arg(f);
            }
        }
        "pg_fmt" => {
            if matches!(args.get("write"), Json::Bool(true)) && args.get("path").str().is_some() {
                cmd.arg("fmt").arg(&file);
            } else {
                // format a copy, so that the original is left alone
                let original = if args.get("path").str().is_some() {
                    file.clone()
                } else {
                    dir.join("main.pg")
                };
                let copy = dir.join("formatted.pg");
                let text = std::fs::read_to_string(&original).unwrap_or_default();
                if std::fs::create_dir_all(dir)
                    .and_then(|_| std::fs::write(&copy, text))
                    .is_err()
                {
                    return ("cannot write a scratch file".into(), true);
                }
                let (code, _, err, _) = exec(Command::new(&exe).arg("fmt").arg(&copy), timeout);
                return match code {
                    0 => (std::fs::read_to_string(&copy).unwrap_or_default(), false),
                    _ => (clean(&err, dir).replace("formatted.pg", "main.pg"), true),
                };
            }
        }
        "pg_fix" => {
            cmd.arg("fix").arg(&file);
        }
        "pg_query" | "pg_rename" => {
            let num = |k: &str| {
                args.get(k)
                    .num()
                    .map(|v| (v as i64).to_string())
                    .unwrap_or_default()
            };
            cmd.arg("query");
            if name == "pg_query" {
                cmd.arg(args.get("query").str().unwrap_or("")).arg(&file);
                if args.get("line").num().is_some() {
                    cmd.arg(num("line")).arg(num("col"));
                }
            } else {
                cmd.arg("rename")
                    .arg(&file)
                    .arg(num("line"))
                    .arg(num("col"))
                    .arg(args.get("new_name").str().unwrap_or(""));
                // inline source is renamed in its scratch copy and returned
                if matches!(args.get("write"), Json::Bool(true)) || args.get("path").str().is_none()
                {
                    cmd.arg("--write");
                }
            }
        }
        "pg_facts" => {
            cmd.arg("facts").arg(&file);
            if let Some(old) = args.get("compare").str() {
                let f = dir.join("facts-before.json");
                if std::fs::create_dir_all(dir)
                    .and_then(|_| std::fs::write(&f, old))
                    .is_err()
                {
                    return ("cannot write a scratch file".into(), true);
                }
                cmd.arg("--compare").arg(&f);
            }
        }
        "pg_verify" => {
            cmd.arg("verify").arg(&file);
        }
        "pg_doc" => {
            cmd.arg("doc").arg(&file);
        }
        "pg_audit" => {
            cmd.arg("audit").arg(&file);
        }
        _ => unreachable!(),
    }
    let (code, stdout, stderr, timed_out) = if name == "pg_run" {
        let max = args.get("max_output_bytes").num().unwrap_or(1048576.0);
        let c = std::mem::replace(&mut cmd, Command::new("true"));
        crate::playground::run_limited_with(
            c,
            Duration::from_secs_f64(timeout.clamp(1.0, 600.0)),
            max.clamp(1024.0, 64.0 * 1048576.0) as usize,
            args.get("stdin").str().map(String::from),
        )
        .unwrap_or_else(|e| (1, String::new(), e.to_string(), false))
    } else {
        exec(&mut cmd, timeout)
    };
    let mut text = match name {
        "pg_check" if code == 0 => "ok: no errors".to_string(),
        "pg_check" => stdout,
        "pg_run" => format!(
            "exit code: {}\n--- stdout ---\n{}--- stderr ---\n{}",
            code, stdout, stderr
        ),
        "pg_fmt" if code == 0 => "formatted".to_string(),
        "pg_rename" if code == 0 && args.get("path").str().is_none() => format!(
            "{}--- renamed source ---\n{}",
            stdout,
            std::fs::read_to_string(dir.join("main.pg")).unwrap_or_default()
        ),
        "pg_fix" if args.get("path").str().is_none() => format!(
            "{}{}--- fixed source ---\n{}",
            stdout,
            stderr,
            std::fs::read_to_string(dir.join("main.pg")).unwrap_or_default()
        ),
        _ => format!("{}{}", stdout, stderr),
    };
    if timed_out {
        text.push_str(&format!("\n[stopped after {} seconds]", timeout));
    }
    (clean(&text, dir), code != 0 || timed_out)
}

/// Scratch paths are noise to the caller.
fn clean(text: &str, dir: &std::path::Path) -> String {
    let mut t = text.to_string();
    if let Ok(c) = std::fs::canonicalize(dir) {
        t = t.replace(&format!("{}/", c.display()), "");
    }
    t.replace(&format!("{}/", dir.display()), "")
}

fn exec(cmd: &mut Command, timeout: f64) -> (i32, String, String, bool) {
    let c = std::mem::replace(cmd, Command::new("true"));
    crate::playground::run_limited(c, Duration::from_secs_f64(timeout.clamp(1.0, 600.0)))
        .unwrap_or_else(|e| (1, String::new(), e.to_string(), false))
}
