//! `pg`: the single entry point of the PG toolchain.

mod ast;
mod check;
mod codegen;
mod diag;
mod ed25519;
mod fmt;
mod json;
mod lastuse;
mod lexer;
mod lsp;
mod parser;
mod pkg;
mod registry;
mod tir;
mod tools;
mod verify;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const PRELUDE: &str = include_str!("../std/prelude.pg");

thread_local! {
    /// In-memory file contents that shadow the disk (the language server's open documents).
    static OVERLAY: std::cell::RefCell<HashMap<PathBuf, String>> = std::cell::RefCell::new(HashMap::new());
}

fn set_overlay(m: HashMap<PathBuf, String>) {
    OVERLAY.with(|o| *o.borrow_mut() = m);
}

/// Read a source file, preferring an open editor buffer.
fn read_source(path: &Path) -> std::io::Result<String> {
    let key = std::fs::canonicalize(path).unwrap_or(path.to_path_buf());
    if let Some(s) = OVERLAY.with(|o| o.borrow().get(&key).cloned()) {
        return Ok(s);
    }
    std::fs::read_to_string(path)
}

const USAGE: &str = "PG - a small, safe, fast programming language

usage:
  pg new NAME [--lib]         create a project (pg.toml, src/main.pg)
  pg add NAME --path DIR      add a dependency (or --git URL [--rev REV]);
             [--allow fs,net,...]  grant capabilities: io, fs, net, clock, rand, env, console, unsafe (default: none)
  pg fetch                    resolve dependencies and write pg.lock
  pg update                   re-resolve dependencies to their newest revisions
  pg add NAME --version REQ [--registry R] [--key KEY]
                              add a package from a registry (signed releases)
  pg keygen [--force]         create your Ed25519 signing key (~/.pg/signing.key)
  pg key                      print your public key
  pg publish [--registry R]   sign this package's version and add it to a registry
  pg owner add KEY [--registry R]
                              let another key publish this package
  pg yank VERSION [--undo] [--registry R]
                              hide a release from new resolutions
  pg run FILE.pg [ARGS...]    compile and run
  pg build FILE.pg [-o OUT]   compile to a native executable
  pg check FILE.pg            type-check only
  pg test FILE.pg             run the `test` blocks
  pg fmt FILE.pg [--check]    format source in place
  pg doc FILE.pg              print API docs (Markdown) from `///` comments
  pg audit FILE.pg            report which modules use Io and unsafe extern
  pg verify FILE.pg           show which contracts are proved at compile time
  pg emit-c FILE.pg           print the generated C
  pg lsp                      run the language server (stdin/stdout)
  pg version

Inside a project, FILE.pg may be omitted: the manifest's entry is used.

options:
  --json            machine-readable diagnostics (one JSON object per line)
  --release         optimize (-O2); default is a fast debug build (-O0 -g)
  --no-contracts    do not check `requires`/`ensures` at run time
  --no-moves        always copy references (disable last-use moves and owned parameters)
  --cc CC           C compiler to use (default: $CC or cc)
  --link FILE       also compile/link a C source, object or library (-lNAME, -LDIR); repeatable
  --target wasm32-wasi
                    build a WebAssembly module (clang + wasi-libc; run with wasmtime or node)
";

struct Opts {
    json: bool,
    release: bool,
    contracts: bool,
    moves: bool,
    cc: String,
    link: Vec<String>,
    target: Option<String>,
    out: Option<String>,
    check_only: bool,
}

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        eprint!("{}", USAGE);
        return ExitCode::from(2);
    }
    let cmd = args.remove(0);
    let mut opts = Opts {
        json: false,
        release: false,
        contracts: true,
        moves: true,
        cc: std::env::var("CC").unwrap_or_else(|_| "cc".into()),
        link: vec![],
        target: None,
        out: None,
        check_only: false,
    };
    match cmd.as_str() {
        "new" | "add" | "fetch" | "update" => return pkg_cmd(&cmd, &args),
        "keygen" | "key" | "publish" | "owner" | "yank" => return registry_cmd(&cmd, &args),
        "lsp" => return lsp::run(),
        _ => {}
    }
    let mut rest = Vec::new();
    let mut file: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            rest.extend(args[i + 1..].iter().cloned());
            break;
        }
        if file.is_some() && cmd == "run" {
            rest.push(a.clone());
        } else {
            match a.as_str() {
                "--json" => opts.json = true,
                "--release" => opts.release = true,
                "--no-contracts" => opts.contracts = false,
                "--no-moves" => opts.moves = false,
                "--check" => opts.check_only = true,
                "--cc" => {
                    i += 1;
                    opts.cc = args.get(i).cloned().unwrap_or_default();
                }
                "-o" => {
                    i += 1;
                    opts.out = args.get(i).cloned();
                }
                "--link" => {
                    i += 1;
                    opts.link.extend(args.get(i).cloned());
                }
                "--target" => {
                    i += 1;
                    match args.get(i).map(|s| s.as_str()) {
                        Some("wasm32-wasi") | Some("wasm32-wasip1") => {
                            opts.target = Some("wasm32-wasi".into())
                        }
                        Some("native") => opts.target = None,
                        other => {
                            eprintln!(
                                "error: unknown target `{}` (known: native, wasm32-wasi)",
                                other.unwrap_or("")
                            );
                            return ExitCode::from(2);
                        }
                    }
                }
                _ if file.is_none() && !a.starts_with('-') => file = Some(a.clone()),
                _ => {
                    eprintln!("unknown option `{}`\n\n{}", a, USAGE);
                    return ExitCode::from(2);
                }
            }
        }
        i += 1;
    }
    match cmd.as_str() {
        "version" | "--version" => {
            println!("pg {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        "help" | "--help" | "-h" => {
            print!("{}", USAGE);
            return ExitCode::SUCCESS;
        }
        _ => {}
    }
    // project: explicit file inside a project, or the manifest's entry
    let start = match &file {
        Some(f) => Path::new(f)
            .parent()
            .map(|p| {
                if p.as_os_str().is_empty() {
                    Path::new(".")
                } else {
                    p
                }
            })
            .unwrap_or(Path::new("."))
            .to_path_buf(),
        None => PathBuf::from("."),
    };
    let project_root = pkg::find_root(&start);
    if cmd == "fmt" && file.is_none() {
        let Some(root) = &project_root else {
            eprintln!("missing FILE.pg (or run inside a project)\n\n{}", USAGE);
            return ExitCode::from(2);
        };
        let mut files = vec![];
        list_pg_files(&root.join("src"), &mut files);
        let mut code = ExitCode::SUCCESS;
        for f in files {
            if fmt_cmd(&f.to_string_lossy(), &opts) != ExitCode::SUCCESS {
                code = ExitCode::from(1);
            }
        }
        return code;
    }
    let project = match &project_root {
        Some(root) if cmd != "fmt" => match pkg::resolve(root, false, false) {
            Ok(r) => Some(r),
            Err(e) => {
                eprintln!("error: {}", e);
                return ExitCode::from(1);
            }
        },
        _ => None,
    };
    let file = match (file, &project) {
        (Some(f), _) => f,
        (None, Some(p)) => p.entry.to_string_lossy().to_string(),
        (None, None) => {
            eprintln!(
                "missing FILE.pg (or run inside a project with pg.toml)\n\n{}",
                USAGE
            );
            return ExitCode::from(2);
        }
    };
    let project = project.as_ref();
    match cmd.as_str() {
        "fmt" => return fmt_cmd(&file, &opts),
        "check" | "run" | "build" | "test" | "emit-c" | "verify" => {}
        "doc" | "audit" => {
            let mut sm = diag::SourceMap::default();
            let mods = match load_modules(&file, &mut sm, project) {
                Ok(m) => m,
                Err(ds) => {
                    for d in &ds {
                        eprint!("{}", sm.render(d));
                    }
                    return ExitCode::from(1);
                }
            };
            if cmd == "doc" {
                for m in &mods {
                    if m.prefix == "std" {
                        continue;
                    }
                    let title = if m.prefix == "main" {
                        file.clone()
                    } else {
                        format!("module {}", m.prefix)
                    };
                    print!("{}", tools::doc(m, &title));
                }
            } else {
                print!("{}", tools::audit(&mods, &|f| sm.path(f).to_string()));
            }
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("unknown command `{}`\n\n{}", cmd, USAGE);
            return ExitCode::from(2);
        }
    }
    let mut sm = diag::SourceMap::default();
    let prog = match load_and_check(&file, &mut sm, project) {
        Ok(p) => p,
        Err(ds) => {
            for d in &ds {
                if opts.json {
                    println!("{}", sm.render_json(d));
                } else {
                    eprint!("{}", sm.render(d));
                }
            }
            if !opts.json {
                eprintln!("{} error(s)", ds.len());
            }
            return ExitCode::from(1);
        }
    };
    if cmd == "verify" {
        print!("{}", verify_report(&prog, &sm));
        return ExitCode::SUCCESS;
    }
    if cmd == "check" {
        if opts.json {
            println!("{{\"ok\":true}}");
        }
        return ExitCode::SUCCESS;
    }
    if cmd == "run" || cmd == "build" {
        if prog.main.is_none() {
            eprintln!("error: `{}` has no `fn main`", file);
            return ExitCode::from(1);
        }
    }
    let c = codegen::Gen::new(
        &prog,
        codegen::Options {
            test_mode: cmd == "test",
            contracts: opts.contracts,
            moves: opts.moves,
        },
    )
    .generate();
    if cmd == "emit-c" {
        print!("{}", c);
        return ExitCode::SUCCESS;
    }
    // native code declared by packages; only packages granted `unsafe` may bring any
    if let Some(p) = project {
        for pk in &p.packages {
            if !pk.link.is_empty() && !pkg::holds(&pk.allow, "unsafe") {
                eprintln!(
                    "error[E0601]: package `{}` links native code but was not granted `unsafe`",
                    pk.name
                );
                eprintln!(
                    "  = help: add \"unsafe\" to its `allow` list in pg.toml if you trust it"
                );
                return ExitCode::from(1);
            }
            opts.link
                .extend(pk.link.iter().map(|f| f.to_string_lossy().to_string()));
        }
    }
    let stem = match project {
        Some(p) if Path::new(&file) == p.entry => p.packages[0].name.clone(),
        _ => Path::new(&file)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "a".into()),
    };
    let build_dir = std::env::temp_dir().join(format!("pg-build-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&build_dir);
    let c_path = build_dir.join(format!("{}.c", stem));
    if let Err(e) = std::fs::write(&c_path, &c) {
        eprintln!("error: cannot write {}: {}", c_path.display(), e);
        return ExitCode::from(1);
    }
    let wasm = opts.target.is_some();
    if wasm && cmd == "test" {
        eprintln!(
            "error: `pg test` runs natively only (tests unwind on panic; wasm32-wasi cannot)"
        );
        return ExitCode::from(1);
    }
    let out_name = if wasm {
        format!("{}.wasm", stem)
    } else {
        stem.clone()
    };
    let exe: PathBuf = match (&cmd[..], &opts.out) {
        ("build", Some(o)) => PathBuf::from(o),
        ("build", None) => PathBuf::from(&out_name),
        _ => build_dir.join(&out_name),
    };
    let compiler = if wasm {
        std::env::var("PG_WASM_CC").unwrap_or_else(|_| "clang".into())
    } else {
        opts.cc.clone()
    };
    let mut cc = Command::new(&compiler);
    cc.arg(&c_path)
        .arg("-o")
        .arg(&exe)
        .arg("-std=gnu11")
        .arg("-w");
    if wasm {
        cc.arg("--target=wasm32-wasi");
        match wasi_sysroot() {
            Some(r) => {
                cc.arg(format!("--sysroot={}", r));
            }
            None => {
                eprintln!("error: no WASI sysroot found");
                eprintln!(
                    "  = help: install wasi-libc (or the WASI SDK) and set WASI_SYSROOT to its sysroot"
                );
                return ExitCode::from(1);
            }
        }
    }
    if opts.release {
        cc.arg("-O2");
    } else if wasm {
        cc.arg("-O1");
    } else {
        cc.arg("-O0").arg("-g");
    }
    for l in &opts.link {
        cc.arg(l);
    }
    cc.arg("-lm");
    if !wasm {
        cc.arg("-pthread");
    }
    let status = match cc.status() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot run C compiler `{}`: {}", opts.cc, e);
            eprintln!("  = help: install a C compiler (cc, gcc or clang) or pass --cc");
            return ExitCode::from(1);
        }
    };
    if !status.success() {
        if !opts.link.is_empty() {
            eprintln!("error: the C compiler failed (check the files passed with --link)");
            eprintln!("  generated C kept at {}", c_path.display());
            return ExitCode::from(1);
        }
        eprintln!(
            "error: the C compiler failed (this is a bug in the PG compiler; please report it)"
        );
        eprintln!("  generated C kept at {}", c_path.display());
        return ExitCode::from(1);
    }
    if cmd == "build" {
        let _ = std::fs::remove_dir_all(&build_dir);
        return ExitCode::SUCCESS;
    }
    let st = if wasm {
        wasm_runner(&exe, &build_dir).and_then(|mut c| c.args(&rest).status())
    } else {
        Command::new(&exe).args(&rest).status()
    };
    let _ = std::fs::remove_dir_all(&build_dir);
    match st {
        Ok(s) => ExitCode::from(s.code().unwrap_or(1) as u8),
        Err(e) => {
            eprintln!("error: cannot run program: {}", e);
            ExitCode::from(1)
        }
    }
}

/// The WASI sysroot: $WASI_SYSROOT, the WASI SDK, or a distribution's wasi-libc.
fn wasi_sysroot() -> Option<String> {
    if let Ok(r) = std::env::var("WASI_SYSROOT") {
        return Some(r);
    }
    for (root, probe) in [
        (
            "/opt/wasi-sdk/share/wasi-sysroot",
            "/opt/wasi-sdk/share/wasi-sysroot/lib",
        ),
        ("/usr", "/usr/lib/wasm32-wasi/libc.a"),
        ("/usr/share/wasi-sysroot", "/usr/share/wasi-sysroot/lib"),
    ] {
        if Path::new(probe).exists() {
            return Some(root.to_string());
        }
    }
    None
}

/// A command that runs a WASI module: wasmtime if installed, otherwise Node's WASI.
fn wasm_runner(module: &Path, dir: &Path) -> std::io::Result<Command> {
    let on_path = |p: &str| {
        std::env::var_os("PATH")
            .map(|ps| std::env::split_paths(&ps).any(|d| d.join(p).is_file()))
            .unwrap_or(false)
    };
    if on_path("wasmtime") {
        let mut c = Command::new("wasmtime");
        c.arg("run").arg("--dir=.").arg(module);
        return Ok(c);
    }
    if on_path("node") {
        let js = dir.join("run_wasi.mjs");
        std::fs::write(&js, WASI_NODE_RUNNER)?;
        let mut c = Command::new("node");
        c.arg("--no-warnings").arg(js).arg(module);
        return Ok(c);
    }
    Err(std::io::Error::other(
        "no WebAssembly runtime found (install wasmtime or node)",
    ))
}

const WASI_NODE_RUNNER: &str = r#"import { readFile } from 'node:fs/promises';
import { WASI } from 'node:wasi';
import { argv, env, cwd } from 'node:process';
const wasi = new WASI({ version: 'preview1', args: argv.slice(2), env, preopens: { '.': cwd(), '/': '/' } });
const mod = await WebAssembly.compile(await readFile(argv[2]));
const inst = await WebAssembly.instantiate(mod, wasi.getImportObject());
process.exitCode = wasi.start(inst);
"#;

/// `pg verify`: which contracts were proved at compile time.
fn verify_report(prog: &tir::Program, sm: &diag::SourceMap) -> String {
    let mut out = String::from("PG contract verification\n\n");
    let (mut proved, mut unknown) = (0, 0);
    let mut obs: Vec<&verify::Obligation> = prog
        .contracts
        .iter()
        .filter(|o| !o.site.starts_with("std."))
        .collect();
    obs.sort_by_key(|o| (o.span.file, o.span.line, o.span.col));
    for o in obs {
        let st = match o.status {
            verify::Status::Proved => {
                proved += 1;
                "proved "
            }
            verify::Status::Violated => "VIOLATED",
            verify::Status::Unknown => {
                unknown += 1;
                "runtime"
            }
        };
        let site = if let Some(phase) = o.invariant {
            format!("{} in {}", phase, o.func.trim_start_matches("main."))
        } else if o.is_requires {
            format!("call to {}", o.func.trim_start_matches("main."))
        } else {
            format!("return from {}", o.func.trim_start_matches("main."))
        };
        out.push_str(&format!(
            "  {}  {}:{}:{}  {} ({})\n",
            st,
            sm.path(o.span.file),
            o.span.line,
            o.span.col,
            o.text,
            site
        ));
    }
    let mut dropped: Vec<String> = prog
        .requires_static
        .iter()
        .map(|f| format!("{} (requires)", f))
        .chain(
            prog.ensures_static
                .iter()
                .map(|f| format!("{} (ensures)", f)),
        )
        .filter(|f| !f.starts_with("std."))
        .map(|f| f.trim_start_matches("main.").to_string())
        .collect();
    dropped.sort();
    let n_inv = prog.invariants_static.len();
    if n_inv > 0 {
        dropped.push(format!(
            "{} loop invariant{}",
            n_inv,
            if n_inv == 1 { "" } else { "s" }
        ));
    }
    out.push_str(&format!(
        "\n{} proved, {} left to run-time checks.\n",
        proved, unknown
    ));
    if !dropped.is_empty() {
        out.push_str(&format!(
            "Run-time checks removed: {}\n",
            dropped.join(", ")
        ));
    }
    out
}

fn load_and_check(
    file: &str,
    sm: &mut diag::SourceMap,
    project: Option<&pkg::Resolved>,
) -> Result<tir::Program, Vec<diag::Diag>> {
    let mods = load_modules(file, sm, project)?;
    let names: Vec<String> = sm.files.iter().map(|f| f.0.clone()).collect();
    check::check_program(mods, names)
}

fn load_modules(
    file: &str,
    sm: &mut diag::SourceMap,
    project: Option<&pkg::Resolved>,
) -> Result<Vec<check::ModuleSrc>, Vec<diag::Diag>> {
    let pid = sm.add("<prelude>", PRELUDE.to_string());
    let prelude_ast = parser::parse_module(PRELUDE, pid).map_err(|d| vec![d])?;
    let src = read_source(Path::new(file)).map_err(|e| {
        vec![diag::err(
            ast::Span::default(),
            "E0000",
            format!("cannot read `{}`: {}", file, e),
        )]
    })?;
    let mid = sm.add(file, src.clone());
    let main_ast = parser::parse_module(&src, mid).map_err(|d| vec![d])?;
    // outside a project: one implicit package rooted at the main file's directory
    let packages: Vec<pkg::Package> = match project {
        Some(p) => p.packages.clone(),
        None => vec![pkg::Package {
            name: String::new(),
            version: String::new(),
            src: Path::new(file)
                .parent()
                .unwrap_or(Path::new("."))
                .to_path_buf(),
            allow: pkg::CAPABILITIES.iter().map(|s| s.to_string()).collect(),
            deps: HashMap::new(),
            is_root: true,
            link: vec![],
        }],
    };
    let mut mods: Vec<check::ModuleSrc> = Vec::new();
    let mut loaded: HashMap<String, usize> = HashMap::new();
    let mut queue: Vec<(String, ast::Module, usize)> = vec![("main".into(), main_ast, 0)];
    while let Some((prefix, m, pi)) = queue.pop() {
        let mut imports = HashMap::new();
        for item in &m.items {
            if let ast::Item::Import(imp) = item {
                let me = &packages[pi];
                // `import dep` / `import dep.sub` reach a dependency; anything else is local
                let (target, rel): (usize, Vec<String>) = match me.deps.get(&imp.path[0]) {
                    Some(&d) => (d, imp.path[1..].to_vec()),
                    None => (pi, imp.path.clone()),
                };
                let tp = &packages[target];
                let mut parts: Vec<String> = Vec::new();
                if !tp.is_root {
                    parts.push(tp.name.clone());
                }
                parts.extend(rel.iter().cloned());
                let mprefix = parts.join("_");
                if mprefix == "main" || mprefix == "std" || mprefix.is_empty() && tp.is_root {
                    return Err(vec![diag::err(
                        imp.span,
                        "E0002",
                        "`main` and `std` are reserved module names",
                    )]);
                }
                if imports.insert(imp.alias.clone(), mprefix.clone()).is_some() {
                    return Err(vec![diag::err(
                        imp.span,
                        "E0002",
                        format!("`{}` is imported twice", imp.alias),
                    )]);
                }
                if !loaded.contains_key(&mprefix)
                    && !queue.iter().any(|(p, _, _)| p == &mprefix)
                    && prefix != mprefix
                {
                    let mut path = tp.src.clone();
                    if rel.is_empty() {
                        path.push("lib.pg");
                    } else {
                        for seg in &rel {
                            path.push(seg);
                        }
                        path.set_extension("pg");
                    }
                    let src = read_source(&path).map_err(|e| {
                        vec![diag::err(
                            imp.span,
                            "E0002",
                            format!(
                                "cannot find module `{}` at {}: {}",
                                imp.path.join("."),
                                path.display(),
                                e
                            ),
                        )]
                    })?;
                    let fid = sm.add(&path.to_string_lossy(), src.clone());
                    if !tp.is_root {
                        check_capabilities(&src, fid, tp)?;
                    }
                    let ast = parser::parse_module(&src, fid).map_err(|d| vec![d])?;
                    queue.push((mprefix.clone(), ast, target));
                }
            }
        }
        loaded.insert(prefix.clone(), mods.len());
        mods.push(check::ModuleSrc {
            prefix,
            ast: m,
            imports,
            package: packages[pi].name.clone(),
            allow: packages[pi].allow.clone(),
        });
    }
    mods.push(check::ModuleSrc {
        prefix: "std".into(),
        ast: prelude_ast,
        imports: HashMap::new(),
        package: "std".into(),
        allow: vec![],
    });
    Ok(mods)
}

/// A dependency may only use the capabilities its dependent granted in pg.toml.
fn check_capabilities(src: &str, fid: u32, p: &pkg::Package) -> Result<(), Vec<diag::Diag>> {
    let toks = lexer::Lexer::new(src, fid)
        .tokenize()
        .map_err(|d| vec![d])?;
    for t in &toks {
        let cap = match &t.tok {
            lexer::Tok::Ident(n) => match n.as_str() {
                "Io" => "io",
                "Fs" => "fs",
                "Net" | "TcpConn" | "TcpListener" => "net",
                "Clock" => "clock",
                "Rand" => "rand",
                "Env" => "env",
                "Console" => "console",
                _ => continue,
            },
            lexer::Tok::Unsafe => "unsafe",
            _ => continue,
        };
        if !pkg::holds(&p.allow, cap) {
            let (code, what) = match cap {
                "unsafe" => ("E0601", "declares `unsafe extern` functions".to_string()),
                "io" => ("E0600", "uses the `Io` capability".to_string()),
                c => ("E0600", format!("uses the `{}` capability", c)),
            };
            return Err(vec![
                diag::err(
                    t.span,
                    code,
                    format!(
                        "package `{}` {} but was not granted `{}`",
                        p.name, what, cap
                    ),
                )
                .help(format!(
                    "if you trust it, grant it in pg.toml: `{} = {{ ..., allow = [\"{}\"] }}`",
                    p.name, cap
                )),
            ]);
        }
    }
    Ok(())
}

fn list_pg_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut es: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    es.sort();
    for p in es {
        if p.is_dir() {
            list_pg_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "pg") {
            out.push(p);
        }
    }
}

/// Registry commands: keys, publishing, owners, yanking.
fn registry_cmd(cmd: &str, args: &[String]) -> ExitCode {
    let fail = |e: String| {
        eprintln!("error: {}", e);
        ExitCode::from(1)
    };
    let done = |r: Result<String, String>| match r {
        Ok(m) => {
            println!("{}", m);
            ExitCode::SUCCESS
        }
        Err(e) => fail(e),
    };
    let mut reg: Option<String> = std::env::var("PG_REGISTRY").ok();
    let mut pos: Vec<&str> = vec![];
    let mut flags: Vec<&str> = vec![];
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--registry" => {
                i += 1;
                reg = args.get(i).cloned();
            }
            f if f.starts_with("--") => flags.push(f),
            p => pos.push(p),
        }
        i += 1;
    }
    match cmd {
        "keygen" => {
            return done(
                registry::keygen(flags.contains(&"--force")).map(|k| format!("public key: {}", k)),
            );
        }
        "key" => return done(registry::public_hex()),
        _ => {}
    }
    let Some(root) = pkg::find_root(Path::new(".")) else {
        return fail("no pg.toml here or in a parent directory".into());
    };
    if reg.is_none() {
        reg = std::fs::read_to_string(root.join(pkg::MANIFEST))
            .ok()
            .and_then(|s| pkg::parse_toml(&s).ok())
            .and_then(|t| match t.get("registry") {
                Some(pkg::Value::Table(r)) => r
                    .get("default")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                _ => None,
            });
    }
    let Some(reg) = reg else {
        return fail(
            "which registry? pass --registry DIR (or set [registry] default in pg.toml)".into(),
        );
    };
    match (cmd, pos.as_slice()) {
        ("publish", []) => done(registry::publish(&root, &reg)),
        ("owner", ["add", key]) => done(registry::owner_add(&root, &reg, key)),
        ("yank", [v]) => done(registry::yank(&root, &reg, v, flags.contains(&"--undo"))),
        _ => fail(format!("usage: see `pg help` ({} {})", cmd, pos.join(" "))),
    }
}

fn pkg_cmd(cmd: &str, args: &[String]) -> ExitCode {
    let fail = |e: String| {
        eprintln!("error: {}", e);
        ExitCode::from(1)
    };
    match cmd {
        "new" => {
            let lib = args.iter().any(|a| a == "--lib");
            let Some(name) = args.iter().find(|a| !a.starts_with('-')) else {
                return fail("usage: pg new NAME [--lib]".into());
            };
            match pkg::new_project(name, lib) {
                Ok(()) => {
                    println!(
                        "created {} `{}`",
                        if lib { "library" } else { "application" },
                        name
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        "add" => {
            let Some(root) = pkg::find_root(Path::new(".")) else {
                return fail("no pg.toml here or in a parent directory".into());
            };
            let mut name = None;
            let mut spec = vec![];
            let mut allow = vec![];
            let mut i = 0;
            while i < args.len() {
                match args[i].as_str() {
                    k @ ("--path" | "--git" | "--rev" | "--version" | "--registry" | "--key") => {
                        i += 1;
                        let Some(v) = args.get(i) else {
                            return fail(format!("{} needs a value", k));
                        };
                        spec.push((k[2..].to_string(), v.clone()));
                    }
                    "--allow" => {
                        i += 1;
                        let Some(v) = args.get(i) else {
                            return fail("--allow needs a value".into());
                        };
                        allow.extend(
                            v.split(',')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty()),
                        );
                    }
                    a if !a.starts_with('-') && name.is_none() => name = Some(a.to_string()),
                    a => return fail(format!("unknown option `{}`", a)),
                }
                i += 1;
            }
            let Some(name) = name else {
                return fail(
                    "usage: pg add NAME --path DIR | --git URL [--rev REV] | --version REQ [--registry R] [--allow io,unsafe]"
                        .into(),
                );
            };
            if !spec
                .iter()
                .any(|(k, _)| k == "path" || k == "git" || k == "version")
            {
                return fail(
                    "give the dependency's location with --path DIR, --git URL or --version REQ"
                        .into(),
                );
            }
            if let Err(e) = pkg::add_dependency(&root, &name, &spec, &allow) {
                return fail(e);
            }
            match pkg::resolve(&root, false, false) {
                Ok(_) => {
                    println!(
                        "added `{}`{}",
                        name,
                        if allow.is_empty() {
                            String::new()
                        } else {
                            format!(" (allowed: {})", allow.join(", "))
                        }
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
        _ => {
            let Some(root) = pkg::find_root(Path::new(".")) else {
                return fail("no pg.toml here or in a parent directory".into());
            };
            match pkg::resolve(&root, cmd == "update", false) {
                Ok(r) => {
                    for p in r.packages.iter().skip(1) {
                        let caps = if p.allow.is_empty() {
                            "pure".to_string()
                        } else {
                            format!("allowed: {}", p.allow.join(", "))
                        };
                        println!("  {} {} ({})", p.name, p.version, caps);
                    }
                    println!(
                        "{} dependencies resolved; {} is up to date",
                        r.packages.len() - 1,
                        pkg::LOCKFILE
                    );
                    ExitCode::SUCCESS
                }
                Err(e) => fail(e),
            }
        }
    }
}

fn fmt_cmd(file: &str, opts: &Opts) -> ExitCode {
    let src = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot read `{}`: {}", file, e);
            return ExitCode::from(1);
        }
    };
    let mut sm = diag::SourceMap::default();
    let fid = sm.add(file, src.clone());
    match fmt::format(&src, fid) {
        Ok(out) => {
            if opts.check_only {
                if out != src {
                    eprintln!("{} is not formatted", file);
                    return ExitCode::from(1);
                }
                return ExitCode::SUCCESS;
            }
            if out != src {
                if let Err(e) = std::fs::write(file, out) {
                    eprintln!("error: cannot write `{}`: {}", file, e);
                    return ExitCode::from(1);
                }
            }
            ExitCode::SUCCESS
        }
        Err(d) => {
            eprint!("{}", sm.render(&d));
            ExitCode::from(1)
        }
    }
}
