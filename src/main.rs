//! `pg`: the single entry point of the PG toolchain.

mod ast;
mod check;
mod codegen;
mod diag;
mod fmt;
mod lexer;
mod parser;
mod tir;
mod tools;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const PRELUDE: &str = include_str!("../std/prelude.pg");

const USAGE: &str = "PG - a small, safe, fast programming language

usage:
  pg run FILE.pg [ARGS...]    compile and run
  pg build FILE.pg [-o OUT]   compile to a native executable
  pg check FILE.pg            type-check only
  pg test FILE.pg             run the `test` blocks
  pg fmt FILE.pg [--check]    format source in place
  pg doc FILE.pg              print API docs (Markdown) from `///` comments
  pg audit FILE.pg            report which modules use Io and unsafe extern
  pg emit-c FILE.pg           print the generated C
  pg version

options:
  --json            machine-readable diagnostics (one JSON object per line)
  --release         optimize (-O2); default is a fast debug build (-O0 -g)
  --no-contracts    do not check `requires`/`ensures` at run time
  --cc CC           C compiler to use (default: $CC or cc)
";

struct Opts {
    json: bool,
    release: bool,
    contracts: bool,
    cc: String,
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
        cc: std::env::var("CC").unwrap_or_else(|_| "cc".into()),
        out: None,
        check_only: false,
    };
    let mut rest = Vec::new();
    let mut file: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if file.is_some() && cmd == "run" {
            rest.push(a.clone());
        } else {
            match a.as_str() {
                "--json" => opts.json = true,
                "--release" => opts.release = true,
                "--no-contracts" => opts.contracts = false,
                "--check" => opts.check_only = true,
                "--cc" => {
                    i += 1;
                    opts.cc = args.get(i).cloned().unwrap_or_default();
                }
                "-o" => {
                    i += 1;
                    opts.out = args.get(i).cloned();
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
    let Some(file) = file else {
        eprintln!("missing FILE.pg\n\n{}", USAGE);
        return ExitCode::from(2);
    };
    match cmd.as_str() {
        "fmt" => return fmt_cmd(&file, &opts),
        "check" | "run" | "build" | "test" | "emit-c" => {}
        "doc" | "audit" => {
            let mut sm = diag::SourceMap::default();
            let mods = match load_modules(&file, &mut sm) {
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
                    if m.prefix == "std" && !file.ends_with("prelude.pg") {
                        continue;
                    }
                    let title = if m.prefix == "main" { file.clone() } else { format!("module {}", m.prefix) };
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
    let prog = match load_and_check(&file, &mut sm) {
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
        },
    )
    .generate();
    if cmd == "emit-c" {
        print!("{}", c);
        return ExitCode::SUCCESS;
    }
    let stem = Path::new(&file)
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "a".into());
    let build_dir = std::env::temp_dir().join(format!("pg-build-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&build_dir);
    let c_path = build_dir.join(format!("{}.c", stem));
    if let Err(e) = std::fs::write(&c_path, &c) {
        eprintln!("error: cannot write {}: {}", c_path.display(), e);
        return ExitCode::from(1);
    }
    let exe: PathBuf = match (&cmd[..], &opts.out) {
        ("build", Some(o)) => PathBuf::from(o),
        ("build", None) => PathBuf::from(&stem),
        _ => build_dir.join(&stem),
    };
    let mut cc = Command::new(&opts.cc);
    cc.arg(&c_path).arg("-o").arg(&exe).arg("-std=gnu11").arg("-w");
    if opts.release {
        cc.arg("-O2");
    } else {
        cc.arg("-O0").arg("-g");
    }
    cc.arg("-lm");
    let status = match cc.status() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot run C compiler `{}`: {}", opts.cc, e);
            eprintln!("  = help: install a C compiler (cc, gcc or clang) or pass --cc");
            return ExitCode::from(1);
        }
    };
    if !status.success() {
        eprintln!("error: the C compiler failed (this is a bug in the PG compiler; please report it)");
        eprintln!("  generated C kept at {}", c_path.display());
        return ExitCode::from(1);
    }
    if cmd == "build" {
        let _ = std::fs::remove_dir_all(&build_dir);
        return ExitCode::SUCCESS;
    }
    let st = Command::new(&exe).args(&rest).status();
    let _ = std::fs::remove_dir_all(&build_dir);
    match st {
        Ok(s) => ExitCode::from(s.code().unwrap_or(1) as u8),
        Err(e) => {
            eprintln!("error: cannot run program: {}", e);
            ExitCode::from(1)
        }
    }
}

fn load_and_check(file: &str, sm: &mut diag::SourceMap) -> Result<tir::Program, Vec<diag::Diag>> {
    let mods = load_modules(file, sm)?;
    let names: Vec<String> = sm.files.iter().map(|f| f.0.clone()).collect();
    check::check_program(mods, names)
}

fn load_modules(file: &str, sm: &mut diag::SourceMap) -> Result<Vec<check::ModuleSrc>, Vec<diag::Diag>> {
    let pid = sm.add("<prelude>", PRELUDE.to_string());
    let prelude_ast = parser::parse_module(PRELUDE, pid).map_err(|d| vec![d])?;
    let src = std::fs::read_to_string(file).map_err(|e| {
        vec![diag::err(
            ast::Span::default(),
            "E0000",
            format!("cannot read `{}`: {}", file, e),
        )]
    })?;
    let mid = sm.add(file, src.clone());
    let main_ast = parser::parse_module(&src, mid).map_err(|d| vec![d])?;
    let root = Path::new(file).parent().unwrap_or(Path::new(".")).to_path_buf();
    let mut mods: Vec<check::ModuleSrc> = Vec::new();
    let mut loaded: HashMap<String, usize> = HashMap::new();
    let mut queue: Vec<(String, ast::Module)> = vec![("main".into(), main_ast)];
    while let Some((prefix, m)) = queue.pop() {
        let mut imports = HashMap::new();
        for item in &m.items {
            if let ast::Item::Import(imp) = item {
                let mprefix = imp.path.join("_");
                if mprefix == "main" || mprefix == "std" {
                    return Err(vec![diag::err(imp.span, "E0002", "`main` and `std` are reserved module names")]);
                }
                if imports.insert(imp.alias.clone(), mprefix.clone()).is_some() {
                    return Err(vec![diag::err(imp.span, "E0002", format!("`{}` is imported twice", imp.alias))]);
                }
                if !loaded.contains_key(&mprefix) && !queue.iter().any(|(p, _)| p == &mprefix) && prefix != mprefix {
                    let mut path = root.clone();
                    for seg in &imp.path {
                        path.push(seg);
                    }
                    path.set_extension("pg");
                    let src = std::fs::read_to_string(&path).map_err(|e| {
                        vec![diag::err(
                            imp.span,
                            "E0002",
                            format!("cannot find module `{}` at {}: {}", imp.path.join("."), path.display(), e),
                        )]
                    })?;
                    let fid = sm.add(&path.to_string_lossy(), src.clone());
                    let ast = parser::parse_module(&src, fid).map_err(|d| vec![d])?;
                    queue.push((mprefix.clone(), ast));
                }
            }
        }
        loaded.insert(prefix.clone(), mods.len());
        mods.push(check::ModuleSrc { prefix, ast: m, imports });
    }
    mods.push(check::ModuleSrc {
        prefix: "std".into(),
        ast: prelude_ast,
        imports: HashMap::new(),
    });
    Ok(mods)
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
