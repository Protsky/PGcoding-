//! `pg`: the single entry point of the PG toolchain.

mod ast;
mod bindgen;
mod build;
mod check;
mod codegen;
mod coverage;
mod debugger;
mod derive;
mod diag;
mod ed25519;
mod explain;
mod facts;
mod fiv;
mod fmt;
mod json;
mod lastuse;
mod lexer;
mod lsp;
mod mcp;
mod parser;
mod pkg;
mod playground;
mod props;
mod registry;
mod regserver;
mod site;
mod tir;
mod tools;
mod uniq;
mod uniqfn;
mod verify;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const PRELUDE: &str = include_str!("../std/prelude.pg");
/// The standard library modules, imported with `import std.NAME`.
pub const STD_MODULES: &[(&str, &str)] = &[
    ("json", include_str!("../std/json.pg")),
    ("path", include_str!("../std/path.pg")),
    ("time", include_str!("../std/time.pg")),
    ("regex", include_str!("../std/regex.pg")),
    ("http", include_str!("../std/http.pg")),
    ("csv", include_str!("../std/csv.pg")),
    ("cli", include_str!("../std/cli.pg")),
    ("math", include_str!("../std/math.pg")),
    ("encoding", include_str!("../std/encoding.pg")),
    ("hash", include_str!("../std/hash.pg")),
    ("random", include_str!("../std/random.pg")),
    ("collections", include_str!("../std/collections.pg")),
    ("bigint", include_str!("../std/bigint.pg")),
    ("toml", include_str!("../std/toml.pg")),
    ("text", include_str!("../std/text.pg")),
];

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
  pg search [TERM]            list the first-party packages (packages/index.toml)
  pg add NAME                 add a package from that index, with the grants it lists
  pg add NAME --path DIR      add a dependency (or --git URL [--rev REV] [--dir SUBDIR]);
             [--allow fs,net,...]  grant capabilities: io, fs, net, clock, rand, env, console, proc, unsafe (default: none)
  pg fetch                    resolve dependencies and write pg.lock
  pg update                   re-resolve dependencies to their newest revisions
  pg add NAME --version REQ [--registry R] [--key KEY]
                              add a package from a registry (signed releases)
  pg keygen [--force]         create your Ed25519 signing key (~/.pg/signing.key)
  pg key                      print your public key
  pg publish [--registry R]   sign this package's version and add it to a registry
                              (a directory, or a git URL: committed and pushed)
  pg owner add KEY [--registry R]
                              let another key publish this package
  pg yank VERSION [--undo] [--registry R]
                              hide a release from new resolutions (signed)
  pg registry serve DIR [--port N] [--host H]
                              serve a registry over HTTP (clients use sparse+http://HOST:PORT)
  pg run FILE.pg [ARGS...]    compile and run
  pg build FILE.pg [-o OUT] [--coverage]
                              compile to a native executable; --coverage keeps counts of
                              the lines every run executes in OUT.coverage
  pg coverage OUT.coverage    report the lines run so far by a `build --coverage` program
  pg check FILE.pg|DIR...     type-check only (each .pg file of a directory)
  pg bench FILE.pg [--filter TEXT]...
                              run the `bench` blocks, optimized: median time per iteration
  pg test FILE.pg [--filter TEXT]... [--coverage]
                              run the `test` blocks (only those whose name contains TEXT);
                              --coverage reports the lines run (GCC and gcov) and writes
                              pg-coverage.lcov
  pg fmt FILE.pg|DIR... [--check]
                              format source in place (or only report)
  pg fix FILE.pg              apply the compiler's machine-applicable fixes in place
  pg doc FILE.pg [--html DIR] print API docs (Markdown) from `///` comments, or write HTML
  pg site DIR [--wasm PG.WASM]
                              write the language website (guide, reference, std, playground)
  pg playground [--port N] [--site DIR] [--native]
                              serve the site and run playground programs (sandboxed in wasm)
  pg audit FILE.pg            report which modules use Io and unsafe extern
  pg verify FILE.pg           show which contracts are proved at compile time
  pg facts FILE.pg [--compare OLD.json]
                              API, capabilities, contracts, proofs and tests as JSON; with
                              --compare, what changed since OLD (warnings exit 1)
  pg emit-c FILE.pg           print the generated C
  pg explain E0300            explain an error code (`pg explain --list` lists them)
  pg guide                    a one-page reference for writing PG (for people and AI agents)
  pg lsp                      run the language server (stdin/stdout)
  pg query KIND FILE.pg [LINE COL] [NEW] [--write]
                              semantic queries as JSON: symbols, hover, definition,
                              references, rename (checked; `pg query` alone explains)
  pg bindgen HEADER.h [-o OUT.pg] [-IDIR] [-DNAME]
                              PG extern declarations, structs and constants for a C header
  pg debug [FILE.pg] [ARGS]   run the program under gdb or lldb, stopped at main, with
                              PG names, PG values and runtime functions stepped over
  pg mcp                      run a Model Context Protocol server for AI agents (stdin/stdout)
  pg version

Inside a project, FILE.pg may be omitted: the manifest's entry is used.

options:
  --json            machine-readable diagnostics (one JSON object per line)
  --release         optimize (-O3 with GCC 12 or later, else -O2); default is a fast
                    debug build (-O0 -g, with tcc when installed and the program starts
                    no threads; PG_NO_TCC=1 opts out)
  --profile         run optimized and sample where the time goes: a table of functions
                    at exit and folded stacks for flame graphs in pg-profile.folded
                    ($PG_PROFILE_OUT); Linux and macOS
  --sanitize[=thread]
                    build with AddressSanitizer and UndefinedBehaviorSanitizer (or
                    ThreadSanitizer): any memory or UB error in the generated C, the runtime
                    or linked C code stops the program with a report
  --no-contracts    do not check `requires`/`ensures` at run time (bounds and overflow
                    checks the verifier removed stay in: their proofs may use contracts)
  --no-moves        always copy references (disable last-use moves and owned parameters)
  --cc CC           C compiler to use (default: $CC or cc)
  --link FILE       also compile/link a C source, object or library (-lNAME, -LDIR); repeatable
  --target wasm32-wasi
                    build a WebAssembly module (clang + wasi-libc; run with wasmtime or node)
  --target wasm32-wasip2
                    build a WASI preview 2 component (run with wasmtime)
  --target wasm32-wasi-threads
                    build a module whose parallel functions use threads (run with wasmtime)
";

struct Opts {
    json: bool,
    release: bool,
    contracts: bool,
    moves: bool,
    cc: String,
    /// the C compiler was chosen (`--cc` or $CC): no automatic fast debug backend
    cc_explicit: bool,
    link: Vec<String>,
    target: Option<String>,
    out: Option<String>,
    check_only: bool,
    html: Option<String>,
    /// sample the shadow stack while the program runs (`--profile`)
    profile: bool,
    /// `pg facts --compare OLD.json`
    compare: Option<String>,
    /// `pg test --filter TEXT` (repeatable): only tests whose name contains one of them
    filter: Vec<String>,
    /// `pg test --coverage`: report which lines of the program the run executed
    coverage: bool,
    /// `--sanitize[=address|thread]`: build with the C compiler's sanitizers
    sanitize: Option<String>,
}

/// The checker, verifier and code generator recurse over the program; deeply nested code
/// needs more than the main thread's stack (1 MiB on Windows), so the compiler runs on a
/// thread with a large one.
const COMPILER_STACK: usize = 256 << 20;

fn main() -> ExitCode {
    match std::thread::Builder::new()
        .name("pg".into())
        .stack_size(COMPILER_STACK)
        .spawn(real_main)
    {
        Ok(h) => h.join().unwrap_or(ExitCode::from(101)),
        Err(_) => real_main(),
    }
}

#[cfg(unix)]
fn default_sigpipe() {
    unsafe extern "C" {
        fn signal(sig: i32, handler: usize) -> usize;
    }
    // SIGPIPE is 13 on Linux, macOS and the BSDs; SIG_DFL is 0
    unsafe {
        signal(13, 0);
    }
}

#[cfg(not(unix))]
fn default_sigpipe() {}

fn real_main() -> ExitCode {
    // the program's own arguments (after the file or `--`) are passed on as the OS gave
    // them: a file name that is not UTF-8 must still name its file
    let mut os_args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let mut args: Vec<String> = os_args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if args.is_empty() {
        eprint!("{}", USAGE);
        return ExitCode::from(2);
    }
    let mut cmd = args.remove(0);
    os_args.remove(0);
    // commands that only print: `pg emit-c f.pg | head` ends quietly when the reader goes
    // away, instead of a "Broken pipe" panic (Rust ignores SIGPIPE by default). Not for
    // the servers and commands that write to child processes.
    if matches!(
        cmd.as_str(),
        "emit-c"
            | "doc"
            | "guide"
            | "explain"
            | "facts"
            | "audit"
            | "verify"
            | "check"
            | "version"
            | "help"
            | "--help"
            | "-h"
            | "search"
    ) {
        default_sigpipe();
    }
    // `pg debug` is `pg run` under a debugger
    let debug = cmd == "debug";
    if debug {
        cmd = "run".into();
    }
    let mut opts = Opts {
        json: false,
        release: false,
        contracts: true,
        moves: true,
        cc: std::env::var("CC").unwrap_or_else(|_| default_cc()),
        cc_explicit: std::env::var_os("CC").is_some(),
        link: vec![],
        target: None,
        out: None,
        check_only: false,
        html: None,
        profile: false,
        compare: None,
        filter: vec![],
        coverage: false,
        sanitize: None,
    };
    match cmd.as_str() {
        "new" | "add" | "fetch" | "update" | "search" => return pkg_cmd(&cmd, &args),
        "keygen" | "key" | "publish" | "owner" | "yank" => return registry_cmd(&cmd, &args),
        "lsp" => return lsp::run(),
        "coverage" => return coverage_cmd(&args),
        "mcp" => return mcp::run(),
        "query" => return lsp::query(&args),
        "registry" if args.first().map(|a| a.as_str()) == Some("serve") => {
            return regserver::run(&args[1..]);
        }
        "explain" => return explain_cmd(&args),
        "guide" => {
            print!("{}", explain::GUIDE);
            return ExitCode::SUCCESS;
        }
        "bindgen" => return bindgen::run(&args),
        "site" => return site_cmd(&args),
        "playground" => return playground::run(&args),
        _ => {}
    }
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    let mut file: Option<String> = None;
    // `pg fmt` / `pg check` take several files and directories
    let mut more_files: Vec<String> = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            rest.extend(os_args[i + 1..].iter().cloned());
            break;
        }
        if file.is_some() && cmd == "run" {
            rest.push(os_args[i].clone());
        } else {
            match a.as_str() {
                "--json" => opts.json = true,
                "--release" => opts.release = true,
                "--profile" => {
                    // optimized code with the shadow stack the sampler reads
                    opts.release = true;
                    opts.profile = true;
                }
                "--coverage" => opts.coverage = true,
                "--sanitize" => opts.sanitize = Some("address".into()),
                s if s.starts_with("--sanitize=") => {
                    opts.sanitize = Some(s["--sanitize=".len()..].to_string())
                }
                "--no-contracts" => opts.contracts = false,
                "--no-moves" => opts.moves = false,
                "--check" => opts.check_only = true,
                "--cc" => {
                    i += 1;
                    opts.cc = args.get(i).cloned().unwrap_or_default();
                    opts.cc_explicit = true;
                }
                "-o" => {
                    i += 1;
                    opts.out = args.get(i).cloned();
                }
                "--html" => {
                    i += 1;
                    opts.html = args.get(i).cloned();
                }
                "--compare" => {
                    i += 1;
                    opts.compare = args.get(i).cloned();
                }
                "--filter" => {
                    i += 1;
                    opts.filter.extend(args.get(i).cloned());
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
                        Some("wasm32-wasip2") => opts.target = Some("wasm32-wasip2".into()),
                        Some("wasm32-wasi-threads") | Some("wasm32-wasip1-threads") => {
                            opts.target = Some("wasm32-wasi-threads".into())
                        }
                        Some("native") => opts.target = None,
                        other => {
                            eprintln!(
                                "error: unknown target `{}` (known: native, wasm32-wasi, wasm32-wasip2, wasm32-wasi-threads)",
                                other.unwrap_or("")
                            );
                            return ExitCode::from(2);
                        }
                    }
                }
                _ if file.is_none() && !a.starts_with('-') => file = Some(a.clone()),
                _ if (cmd == "fmt" || cmd == "check") && !a.starts_with('-') => {
                    more_files.push(a.clone())
                }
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
    // several files, or a directory: each `.pg` file in turn (`check` runs once per file,
    // so that each finds its own project)
    if (cmd == "fmt" || cmd == "check")
        && (!more_files.is_empty() || file.as_ref().is_some_and(|f| Path::new(f).is_dir()))
    {
        let mut files: Vec<PathBuf> = Vec::new();
        for f in file.iter().chain(more_files.iter()) {
            let p = Path::new(f);
            if p.is_dir() {
                list_pg_files(p, &mut files);
            } else {
                files.push(p.to_path_buf());
            }
        }
        let flags: Vec<String> = args
            .iter()
            .filter(|a| file.as_ref() != Some(*a) && !more_files.contains(a))
            .cloned()
            .collect();
        let mut code = ExitCode::SUCCESS;
        for f in &files {
            let f = f.to_string_lossy().to_string();
            let ok = if cmd == "fmt" {
                fmt_cmd(&f, &opts) == ExitCode::SUCCESS
            } else {
                let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("pg"));
                std::process::Command::new(exe)
                    .arg("check")
                    .args(&flags)
                    .arg(&f)
                    .status()
                    .is_ok_and(|st| st.success())
            };
            if !ok {
                code = ExitCode::from(1);
            }
        }
        return code;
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
        "fix" => return fix_cmd(&file, project),
        "check" | "run" | "build" | "test" | "bench" | "emit-c" | "verify" => {}
        "facts" => return facts_cmd(&file, project, &opts),
        "doc" | "audit" => {
            if cmd == "audit" {
                // a report on code that does not type-check would describe a program that cannot be built
                let mut sm = diag::SourceMap::default();
                if let Err(ds) = load_and_check(&file, &mut sm, project) {
                    for d in &ds {
                        eprint!("{}", sm.render(d));
                    }
                    return ExitCode::from(1);
                }
            }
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
                let mut pages = vec![];
                for m in &mods {
                    if m.prefix == "std" || m.prefix.starts_with("std_") {
                        continue;
                    }
                    let title = if m.prefix == "main" {
                        file.clone()
                    } else {
                        format!("module {}", m.prefix)
                    };
                    pages.push((title.clone(), tools::doc(m, &title)));
                }
                match &opts.html {
                    Some(dir) => {
                        if let Err(e) = site::project_docs(&pages, Path::new(dir)) {
                            eprintln!("error: cannot write `{}`: {}", dir, e);
                            return ExitCode::from(1);
                        }
                        println!("wrote {}/index.html", dir);
                    }
                    None => {
                        for (_, md) in &pages {
                            print!("{}", md);
                        }
                    }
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
    // WASI has no unwinding, so derived tests could not discard inputs there
    if cmd == "test" && opts.target.is_none() && std::env::var("PG_NO_PROPERTIES").is_err() {
        PROPERTY_TESTS.store(true, std::sync::atomic::Ordering::Relaxed);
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
                if let Some(d) = ds.iter().find(|d| explain::title(&d.code).is_some()) {
                    eprintln!("run `pg explain {}` for more about this error", d.code);
                }
            }
            return ExitCode::from(1);
        }
    };
    if cmd == "verify" {
        print!("{}", verify_report(&prog, &sm));
        return ExitCode::SUCCESS;
    }
    if cmd == "bench" {
        // benchmarks measure optimized code
        opts.release = true;
    }
    let mut filters = opts.filter.clone();
    if cmd == "test" && !filters.is_empty() {
        // `module: name`, as `pg facts` lists tests, selects that test by name
        let named: Vec<(String, String)> = prog
            .tests
            .iter()
            .filter_map(|t| {
                let n = prog.fns.get(t)?.test_name.clone()?;
                Some((format!("{}: {}", t.split('.').next().unwrap_or(""), n), n))
            })
            .collect();
        for f in filters.iter_mut() {
            if let Some((_, n)) = named.iter().find(|(label, _)| label == f) {
                *f = n.clone();
            }
        }
        if !named
            .iter()
            .any(|(_, n)| filters.iter().any(|f| n.contains(f.as_str())))
        {
            let shown: Vec<String> = filters.iter().map(|f| format!("`{}`", f)).collect();
            println!("no test name contains {}", shown.join(" or "));
            return ExitCode::from(1);
        }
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
    // a link failure in a program with `unsafe extern` functions is most likely a missing
    // library, not a compiler bug
    let has_externs = !prog.externs.is_empty();
    let units = codegen::Gen::new(
        &prog,
        codegen::Options {
            test_mode: cmd == "test",
            contracts: opts.contracts,
            moves: opts.moves,
            trace: !opts.release || opts.profile,
            all_fns: opts.coverage,
            bench_mode: cmd == "bench",
        },
    )
    .generate_units(
        std::env::var("PG_UNITS")
            .ok()
            .and_then(|u| u.parse().ok())
            .or(if cmd == "emit-c" || opts.target.is_some() {
                Some(1)
            } else {
                None
            }),
    );
    if cmd == "emit-c" {
        print!("{}", units.join("\n/* ---- next unit ---- */\n"));
        return ExitCode::SUCCESS;
    }
    // native code declared by packages; only packages granted `unsafe` may bring any
    if let Some(p) = project {
        for pk in &p.packages {
            if (!pk.link.is_empty() || !pk.libs.is_empty()) && !pkg::holds(&pk.allow, "unsafe") {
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
            opts.link.extend(pk.libs.iter().map(|l| format!("-l{}", l)));
        }
    }
    let stem = match project {
        Some(p) if Path::new(&file) == p.entry => p.packages[0].name.clone(),
        _ => Path::new(&file)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "a".into()),
    };
    let wasm = opts.target.is_some();
    // `pg build --coverage`: the objects stay in OUT.coverage, where every run of the
    // program adds its counts, and `pg coverage OUT.coverage` reports them
    let cov_build = cmd == "build" && opts.coverage;
    let cov_out: Option<PathBuf> = cov_build.then(|| {
        let name = opts.out.clone().unwrap_or_else(|| stem.clone());
        let p = PathBuf::from(name);
        if p.is_absolute() {
            p
        } else {
            std::env::current_dir().unwrap_or_default().join(p)
        }
    });
    let build_dir = match &cov_out {
        Some(o) => {
            let mut d = o.clone().into_os_string();
            d.push(".coverage");
            let d = PathBuf::from(d);
            // a new build starts from zero counts
            let _ = std::fs::remove_dir_all(&d);
            d
        }
        None => std::env::temp_dir().join(format!("pg-build-{}", std::process::id())),
    };
    let _ = std::fs::create_dir_all(&build_dir);
    let out_name = if wasm {
        format!("{}.wasm", stem)
    } else if cfg!(windows) {
        format!("{}.exe", stem)
    } else {
        stem.clone()
    };
    let exe: PathBuf = match (&cmd[..], &opts.out) {
        // compiled inside the coverage directory, then copied out
        ("build", _) if cov_build => build_dir.join(&out_name),
        ("build", Some(o)) => PathBuf::from(o),
        ("build", None) => PathBuf::from(&out_name),
        _ => build_dir.join(&out_name),
    };
    if let ("build", Some(o)) = (&cmd[..], &opts.out) {
        if Path::new(o).is_dir() {
            eprintln!(
                "error: the output `{o}` is a directory: give `-o` a file name, such as `{o}/{out_name}`"
            );
            return ExitCode::from(1);
        }
    }
    // debug builds of programs without threads use tcc when it is installed: it
    // compiles about twenty times faster than an optimizing compiler
    let uses_threads = units.iter().any(|u| u.contains("#define PG_ATOMIC_RC"));
    let compiler = if wasm {
        std::env::var("PG_WASM_CC").unwrap_or_else(|_| "clang".into())
    } else if !opts.cc_explicit
        && !opts.release
        && opts.link.is_empty()
        && !debug
        && !opts.coverage
        && opts.sanitize.is_none()
        && !uses_threads
        && std::env::var_os("PG_NO_TCC").is_none()
        && !cfg!(windows)
        && on_path("tcc").is_some()
    {
        "tcc".to_string()
    } else {
        opts.cc.clone()
    };
    let target = opts.target.clone().unwrap_or_default();
    // a preview 2 component is a preview 1 module wrapped with the adapter, when
    // wasm-tools and the adapter are available; otherwise clang builds it directly
    let adapt = if target == "wasm32-wasip2" {
        match (wasm_tools(), wasi_adapter()) {
            (Some(t), Some(a)) => Some((t, a)),
            _ => None,
        }
    } else {
        None
    };
    let triple = match (target.as_str(), &adapt) {
        ("wasm32-wasip2", Some(_)) => "wasm32-wasi",
        (t, _) => t,
    };
    let core = if adapt.is_some() {
        build_dir.join(format!("{}.core.wasm", stem))
    } else {
        exe.clone()
    };
    let mut cflags: Vec<String> = vec!["-std=gnu11".into(), "-w".into()];
    let mut ldflags: Vec<String> = Vec::new();
    // tasks switch stacks with a routine of the runtime's own, which CET shadow stacks
    // would reject: build without them where the runtime uses it (x86-64 Linux)
    let cc_name = Path::new(&compiler)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    if !wasm
        && cfg!(all(target_os = "linux", target_arch = "x86_64"))
        && (cc_name == "cc" || cc_name.starts_with("gcc") || cc_name.starts_with("clang"))
    {
        cflags.push("-fcf-protection=none".into());
    }
    // `Float` arithmetic rounds each operation as IEEE 754 says: GCC (and clang outside
    // ISO modes) would otherwise fuse `a * b + c` into one FMA wherever the target has it
    // (ARM64 always; x86-64 when the system compiler targets x86-64-v3), so a program's
    // results would depend on the machine that built it
    if wasm || cc_name == "cc" || cc_name.contains("gcc") || cc_name.contains("clang") {
        cflags.push("-ffp-contract=off".into());
    }
    if wasm {
        match wasi_sysroot(triple) {
            Some(r) => {
                // newer sysroots name the preview 1 targets wasm32-wasip1(-threads) only
                let lib = Path::new(&r).join("lib");
                let alt = match triple {
                    "wasm32-wasi" => Some("wasm32-wasip1"),
                    "wasm32-wasi-threads" => Some("wasm32-wasip1-threads"),
                    _ => None,
                };
                let t = match alt {
                    Some(a) if !lib.join(triple).exists() && lib.join(a).exists() => a,
                    _ => triple,
                };
                cflags.push(format!("--target={}", t));
                cflags.push(format!("--sysroot={}", r))
            }
            None => {
                eprintln!("error: no WASI sysroot for {} found", triple);
                let help = match triple {
                    "wasm32-wasip2" => {
                        "install wasm-tools and set PG_WASI_ADAPTER to wasi_snapshot_preview1.command.wasm, or use the WASI SDK (22 or later) and set WASI_SYSROOT"
                    }
                    "wasm32-wasi-threads" => {
                        "install the WASI SDK (its sysroot has lib/wasm32-wasi-threads) and set WASI_SYSROOT"
                    }
                    _ => "install wasi-libc (or the WASI SDK) and set WASI_SYSROOT to its sysroot",
                };
                eprintln!("  = help: {}", help);
                return ExitCode::from(1);
            }
        }
        // a 1 MB stack (wasm-ld's default is 64 KB), placed first in memory: wasm has no
        // guard page, so a stack that overflows runs below address 0 and traps instead of
        // writing over the program's data (as Rust's wasm targets do)
        ldflags.push("-Wl,--stack-first,-z,stack-size=1048576".into());
        if triple == "wasm32-wasi-threads" {
            // threads share an imported memory, which needs a maximum size
            cflags.push("-pthread".into());
            ldflags.push("-Wl,--import-memory,--export-memory,--max-memory=1073741824".into());
        }
    }
    if opts.profile {
        if wasm || cfg!(windows) {
            eprintln!("error: --profile is not supported on this target yet (it needs SIGPROF)");
            return ExitCode::from(1);
        }
        cflags.push("-DPG_PROFILE".into());
    }
    if opts.release {
        if !wasm && gcc_major(&compiler).is_some_and(|v| v >= 12) {
            // GCC's -O3 without procedure cloning (which can blow up compile time on
            // recursive code), and a larger budget before a function counts as large, so
            // that functions called once (a scheduler's task bodies) are inlined into their
            // big caller. The vectorizer keeps -O3's cost model: it versions loops for
            // possible aliasing, which array loops need once their bounds checks are
            // hoisted (heat stencil, sieve, pipeline: 1.3-1.4x faster than with -O2's
            // `very-cheap` model, same compile time; nothing measured slower)
            cflags.extend(
                [
                    "-O3",
                    "-fno-ipa-cp-clone",
                    "--param=large-function-insns=6000",
                ]
                .map(String::from),
            );
        } else {
            cflags.push("-O2".into());
        }
        // PG never reads `errno`: `sqrt` and the like compile to single instructions
        cflags.push("-fno-math-errno".into());
    } else if wasm {
        cflags.push("-O1".into());
    } else {
        cflags.push("-O0".into());
        cflags.push("-g".into());
    }
    // files (C sources, objects, archives) before `-l`/`-L` flags: a library is only
    // searched for symbols that earlier files left undefined, so `--link -lsqlite3` given
    // on the command line must come after a package's `link = ["native/shim.c"]`
    let (link_flags, link_files): (Vec<String>, Vec<String>) =
        opts.link.iter().cloned().partition(|l| l.starts_with('-'));
    ldflags.extend(link_files);
    ldflags.extend(link_flags);
    ldflags.push("-lm".into());
    if !wasm {
        cflags.push("-pthread".into());
    }
    if !wasm && cfg!(windows) {
        // sockets come from Winsock; a static build runs without MinGW's DLLs on PATH
        ldflags.push("-lws2_32".into());
        ldflags.push("-static".into());
    }
    if opts.coverage {
        if wasm || opts.release || !(cmd == "test" || cmd == "run" || cmd == "build") {
            eprintln!(
                "error: --coverage works with `pg test`, `pg run` and `pg build` on native debug builds"
            );
            return ExitCode::from(1);
        }
        cflags.push("--coverage".into());
        ldflags.push("--coverage".into());
        // gcov names a source's data file after the output and the source's base name, so
        // two packages' `native/shim.c` would share one: compile each C file to an object
        // of its own name first
        let _ = std::fs::create_dir_all(&build_dir);
        let mut n = 0;
        for f in ldflags.iter_mut() {
            if !f.ends_with(".c") {
                continue;
            }
            let base = Path::new(f.as_str())
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let obj = build_dir.join(format!("link{}_{}.o", n, base));
            n += 1;
            let st = Command::new(&compiler)
                .args(&cflags)
                .arg("-c")
                .arg(f.as_str())
                .arg("-o")
                .arg(&obj)
                .status();
            if !matches!(st, Ok(s) if s.success()) {
                eprintln!("error: the C compiler failed on {}", f);
                return ExitCode::from(1);
            }
            *f = obj.to_string_lossy().to_string();
        }
    }
    if let Some(kind) = &opts.sanitize {
        let flags: &[&str] = match kind.as_str() {
            "address" => &[
                "-fsanitize=address,undefined",
                "-fno-sanitize-recover=undefined",
                "-fno-omit-frame-pointer",
            ],
            "thread" => &["-fsanitize=thread"],
            _ => {
                eprintln!(
                    "error: --sanitize takes `address` (with undefined behaviour) or `thread`"
                );
                return ExitCode::from(1);
            }
        };
        if wasm || cfg!(windows) {
            eprintln!("error: --sanitize works on native Linux and macOS builds");
            return ExitCode::from(1);
        }
        cflags.extend(flags.iter().map(|f| f.to_string()));
        ldflags.extend(flags.iter().map(|f| f.to_string()));
        if !opts.release {
            // sanitizers on -O0 code are slow; -O1 keeps line numbers usable
            cflags.retain(|f| f != "-O0");
            cflags.push("-O1".into());
        }
    }
    let job = build::Job {
        compiler: &compiler,
        units: &units,
        cflags: &cflags,
        ldflags: &ldflags,
        out: &core,
        dir: &build_dir,
        stem: &stem,
        cache: std::env::var_os("PG_NO_CACHE").is_none() && !opts.coverage,
    };
    match build::compile(&job) {
        Ok(()) => {}
        Err(build::Error::Spawn(e)) => {
            eprintln!("error: cannot run C compiler `{}`: {}", compiler, e);
            eprintln!("  = help: install a C compiler (cc, gcc or clang) or pass --cc");
            return ExitCode::from(1);
        }
        Err(build::Error::Failed(c_path)) => {
            if !opts.link.is_empty() {
                eprintln!("error: the C compiler failed (check the files passed with --link)");
                eprintln!("  generated C kept at {}", c_path.display());
                return ExitCode::from(1);
            }
            if has_externs {
                eprintln!(
                    "error: the C compiler failed (if it names an undefined `unsafe extern` symbol, link its library: `libs = [\"NAME\"]` in pg.toml or `--link -lNAME`)"
                );
                eprintln!("  generated C kept at {}", c_path.display());
                return ExitCode::from(1);
            }
            eprintln!(
                "error: the C compiler failed (this is a bug in the PG compiler; please report it)"
            );
            eprintln!("  generated C kept at {}", c_path.display());
            return ExitCode::from(1);
        }
    }
    if let Some((tools, adapter)) = &adapt {
        let st = Command::new(tools)
            .args(["component", "new"])
            .arg(&core)
            .arg("--adapt")
            .arg(format!("wasi_snapshot_preview1={}", adapter))
            .arg("-o")
            .arg(&exe)
            .status();
        if !matches!(st, Ok(s) if s.success()) {
            eprintln!("error: `{} component new` failed", tools);
            return ExitCode::from(1);
        }
    }
    if cmd == "build" {
        if let Some(out) = &cov_out {
            let names = prog.file_names.join("\n");
            if let Err(e) = std::fs::write(build_dir.join("pg-files.txt"), names)
                .and_then(|_| std::fs::copy(&exe, out).map(|_| ()))
            {
                eprintln!("error: cannot write {}: {}", out.display(), e);
                return ExitCode::from(1);
            }
            eprintln!(
                "note: each run of {} adds to the coverage counts in {}; `pg coverage {}` reports them",
                out.display(),
                build_dir.display(),
                build_dir.display()
            );
            return ExitCode::SUCCESS;
        }
        let _ = std::fs::remove_dir_all(&build_dir);
        return ExitCode::SUCCESS;
    }
    if wasm && cmd == "test" {
        // WASI cannot unwind a panic: run each test in a process of its own
        let names: Vec<String> = prog
            .tests
            .iter()
            .map(|t| prog.fns[t].test_name.clone().unwrap_or_default())
            .collect();
        let chosen =
            |n: &String| filters.is_empty() || filters.iter().any(|f| n.contains(f.as_str()));
        let total = names.iter().filter(|n| chosen(n)).count();
        let mut passed = 0;
        for (i, name) in names.iter().enumerate() {
            if !chosen(name) {
                continue;
            }
            print!("test {} ... ", name);
            let _ = std::io::Write::flush(&mut std::io::stdout());
            let st = wasm_runner(&exe, &build_dir, &target)
                .and_then(|mut c| c.arg("--pg-test").arg(i.to_string()).status());
            match st {
                Ok(s) if s.success() => {
                    println!("ok");
                    passed += 1;
                }
                Ok(_) => println!("FAILED"),
                Err(e) => {
                    eprintln!("error: cannot run program: {}", e);
                    let _ = std::fs::remove_dir_all(&build_dir);
                    return ExitCode::from(1);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&build_dir);
        println!("\n{} passed, {} failed", passed, total - passed);
        return if passed == total {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    }
    if debug {
        if wasm || opts.release {
            eprintln!("error: `pg debug` debugs native debug builds (no --target, no --release)");
            return ExitCode::from(1);
        }
        let main_c = format!(
            "pg_{}",
            prog.main.clone().unwrap_or_default().replace('.', "__")
        );
        let code = debugger::launch(&exe, &build_dir, &main_c, &rest);
        let _ = std::fs::remove_dir_all(&build_dir);
        return code;
    }
    let st = if wasm {
        wasm_runner(&exe, &build_dir, &target).and_then(|mut c| c.args(&rest).status())
    } else {
        let mut c = Command::new(&exe);
        if (cmd == "test" || cmd == "bench") && !filters.is_empty() {
            c.env("PG_TEST_FILTER", filters.join("\n"));
        }
        c.args(&rest).status()
    };
    if opts.coverage && st.is_ok() {
        if let Err(e) = coverage::report(&build_dir, &prog.file_names) {
            eprintln!("error: no coverage report: {}", e);
        }
    }
    let _ = std::fs::remove_dir_all(&build_dir);
    match st {
        Ok(s) => match s.code() {
            Some(c) => ExitCode::from(c as u8),
            None => {
                #[cfg(unix)]
                {
                    use std::os::unix::process::ExitStatusExt;
                    if let Some(sig) = s.signal() {
                        eprintln!("error: the program was killed by signal {}", sig);
                        return ExitCode::from((128 + sig) as u8);
                    }
                }
                ExitCode::from(1)
            }
        },
        Err(e) => {
            eprintln!("error: cannot run program: {}", e);
            ExitCode::from(1)
        }
    }
}

fn on_path(p: &str) -> Option<String> {
    let names: Vec<String> = if cfg!(windows) && Path::new(p).extension().is_none() {
        vec![format!("{}.exe", p), p.to_string()]
    } else {
        vec![p.to_string()]
    };
    std::env::var_os("PATH").and_then(|ps| {
        std::env::split_paths(&ps)
            .flat_map(|d| names.iter().map(move |n| d.join(n)))
            .find(|f| f.is_file())
            .map(|f| f.to_string_lossy().to_string())
    })
}

/// The major version of `cc` when it is GCC (not Clang, which may answer as `cc` or `gcc`).
fn gcc_major(cc: &str) -> Option<u32> {
    let out = |a: &str| {
        Command::new(cc)
            .arg(a)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
    };
    if out("--version")?.to_lowercase().contains("clang") {
        return None;
    }
    out("-dumpversion")?.trim().split('.').next()?.parse().ok()
}

/// The C compiler when $CC is not set: `cc`, else `gcc`, else `clang`.
fn default_cc() -> String {
    ["cc", "gcc", "clang"]
        .iter()
        .find(|c| on_path(c).is_some())
        .unwrap_or(&"cc")
        .to_string()
}

/// `wasm-tools`: $PG_WASM_TOOLS or the one on PATH.
fn wasm_tools() -> Option<String> {
    std::env::var("PG_WASM_TOOLS")
        .ok()
        .or_else(|| on_path("wasm-tools"))
}

/// The preview 1 to preview 2 adapter (`wasi_snapshot_preview1.command.wasm`, from a
/// wasmtime release): $PG_WASI_ADAPTER or a few usual places.
fn wasi_adapter() -> Option<String> {
    if let Ok(a) = std::env::var("PG_WASI_ADAPTER") {
        return Some(a);
    }
    let name = "wasi_snapshot_preview1.command.wasm";
    let mut dirs = vec![
        "/opt/wasi-sdk/share".to_string(),
        "/usr/share/wasi-adapters".to_string(),
        "/usr/local/share/wasi-adapters".to_string(),
    ];
    if let Some(t) = wasm_tools() {
        if let Some(d) = Path::new(&t).parent() {
            dirs.push(d.to_string_lossy().to_string());
        }
    }
    dirs.into_iter()
        .map(|d| Path::new(&d).join(name))
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().to_string())
}

/// The WASI sysroot holding `lib/<triple>`: $WASI_SYSROOT, the WASI SDK, or a
/// distribution's wasi-libc.
fn wasi_sysroot(triple: &str) -> Option<String> {
    let has = |root: &str| {
        let names: &[&str] = match triple {
            "wasm32-wasi" => &["wasm32-wasi", "wasm32-wasip1"],
            "wasm32-wasi-threads" => &["wasm32-wasi-threads", "wasm32-wasip1-threads"],
            t => &[t],
        };
        names
            .iter()
            .any(|n| Path::new(root).join("lib").join(n).join("libc.a").exists())
    };
    let env = std::env::var("WASI_SYSROOT").ok();
    if let Some(r) = env.as_ref().filter(|r| has(r)) {
        return Some(r.clone());
    }
    [
        "/opt/wasi-sdk/share/wasi-sysroot",
        "/usr",
        "/usr/share/wasi-sysroot",
    ]
    .into_iter()
    .find(|r| has(r))
    .map(|r| r.to_string())
    // a preview 1 sysroot with another layout: let clang find its way
    .or(env.filter(|_| triple == "wasm32-wasi"))
}

/// A command that runs a WASI program: wasmtime if installed; otherwise Node's WASI for
/// preview 1 modules, or `jco run` for components.
fn wasm_runner(module: &Path, dir: &Path, target: &str) -> std::io::Result<Command> {
    // `pg playground`: no preopened directories and no environment
    let sandbox = std::env::var_os("PG_WASI_SANDBOX").is_some();
    if sandbox && target == "wasm32-wasi" {
        if let Some(w) = on_path("wasmtime") {
            let mut c = Command::new(w);
            // no compilation cache: the sandbox may have no writable home
            c.args(["run", "-C", "cache=n"]).arg(module).env_clear();
            return Ok(c);
        }
        if on_path("node").is_some() {
            let js = dir.join("run_wasi.mjs");
            std::fs::write(&js, WASI_SANDBOX_RUNNER)?;
            let mut c = Command::new("node");
            c.arg("--no-warnings").arg(js).arg(module);
            return Ok(c);
        }
    }
    if let Some(w) = on_path("wasmtime") {
        let mut c = Command::new(w);
        c.arg("run");
        if target == "wasm32-wasi-threads" {
            c.args(["-W", "threads=y,shared-memory=y", "-S", "threads=y"]);
        }
        c.arg("--dir=.").arg(module);
        return Ok(c);
    }
    match target {
        "wasm32-wasip2" => {
            if let Some(j) = on_path("jco") {
                let mut c = Command::new(j);
                c.arg("run").arg(module);
                return Ok(c);
            }
            Err(std::io::Error::other(
                "running a WASI component needs wasmtime (or jco)",
            ))
        }
        "wasm32-wasi-threads" => Err(std::io::Error::other(
            "running wasm32-wasi-threads needs wasmtime",
        )),
        _ => {
            if on_path("node").is_some() {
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
    }
}

const WASI_NODE_RUNNER: &str = r#"import { readFile } from 'node:fs/promises';
import { WASI } from 'node:wasi';
import { argv, env, cwd } from 'node:process';
const wasi = new WASI({ version: 'preview1', args: argv.slice(2), env, preopens: { '.': cwd(), '/': '/' } });
const mod = await WebAssembly.compile(await readFile(argv[2]));
const inst = await WebAssembly.instantiate(mod, wasi.getImportObject());
process.exitCode = wasi.start(inst);
"#;

const WASI_SANDBOX_RUNNER: &str = r#"import { readFile } from 'node:fs/promises';
import { WASI } from 'node:wasi';
import { argv } from 'node:process';
const wasi = new WASI({ version: 'preview1', args: argv.slice(2), env: {}, preopens: {} });
const mod = await WebAssembly.compile(await readFile(argv[2]));
const inst = await WebAssembly.instantiate(mod, wasi.getImportObject());
process.exitCode = wasi.start(inst);
"#;

/// `pg verify`: which contracts were proved at compile time.
fn verify_report(prog: &tir::Program, sm: &diag::SourceMap) -> String {
    let mut out = String::from("PG contract verification\n");
    if std::env::var("PG_Z3").is_ok() {
        out.push_str("solver: built-in, then SMT (PG_Z3)\n");
    }
    out.push('\n');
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
    // in the program's own files (not the prelude, the standard library or derived code),
    // by what each check is: the obligations at the same position say
    let mut kinds: std::collections::BTreeMap<&str, usize> = Default::default();
    for k in &prog.invariants_static {
        if sm.path(k.0).starts_with('<') {
            continue;
        }
        let kind = prog
            .contracts
            .iter()
            .find(|o| (o.span.file, o.span.line, o.span.col) == *k)
            .and_then(|o| o.invariant);
        let name = match kind {
            Some("refinement") => "refinement check",
            Some("termination") | Some("loop termination") => "termination check",
            Some("unreachable") => "unreachable-code check",
            Some("assert") => "assertion",
            _ => "loop invariant",
        };
        *kinds.entry(name).or_default() += 1;
    }
    for (name, n) in kinds {
        dropped.push(format!("{} {}{}", n, name, if n == 1 { "" } else { "s" }));
    }
    // integer overflow checks proved unnecessary, outside the standard library
    let n_ops = prog
        .ops_static
        .iter()
        .filter(|k| !k.0.starts_with("std."))
        .count();
    if n_ops > 0 {
        dropped.push(format!(
            "{} integer overflow check{}",
            n_ops,
            if n_ops == 1 { "" } else { "s" }
        ));
    }
    // array bounds checks proved unnecessary, outside the standard library
    let n_ix = prog
        .ix_static
        .iter()
        .filter(|k| !k.0.starts_with("std."))
        .count();
    if n_ix > 0 {
        dropped.push(format!(
            "{} array bounds check{}",
            n_ix,
            if n_ix == 1 { "" } else { "s" }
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

/// Set by `pg test`: derive property tests from the main module's contracts.
static PROPERTY_TESTS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Records that module prefix `prefix` is the file `file`; a second, different file with
/// the same prefix (`a/b.pg` and `a_b.pg`, or `std_json.pg` and `std.json`) is an error.
fn check_origin(
    origin: &mut HashMap<String, (String, String)>,
    prefix: &str,
    file: String,
    imp: &ast::ImportDecl,
) -> Result<(), Vec<diag::Diag>> {
    let name = imp.path.join(".");
    match origin.get(prefix) {
        Some((f, first)) if *f != file => Err(vec![diag::err(
            imp.span,
            "E0006",
            format!(
                "modules `{}` and `{}` would share the internal name `{}` ({} and {}); rename one of the files",
                first, name, prefix, f, file
            ),
        )]),
        Some(_) => Ok(()),
        None => {
            origin.insert(prefix.to_string(), (file, name));
            Ok(())
        }
    }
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
    let mut main_ast = parser::parse_module(&src, mid).map_err(|d| vec![d])?;
    if PROPERTY_TESTS.load(std::sync::atomic::Ordering::Relaxed) {
        let text = props::property_tests(&main_ast, file);
        if !text.is_empty() {
            let pid = sm.add("<property tests>", text.clone());
            let extra = parser::parse_module(&text, pid).map_err(|d| vec![d])?;
            main_ast.items.extend(extra.items);
        }
    }
    // outside a project: one implicit package rooted at the main file's directory
    let mut packages: Vec<pkg::Package> = match project {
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
            libs: vec![],
        }],
    };
    // the standard library is a package of its own: trusted, it holds no capability but
    // the ones its callers pass in
    let std_pkg = packages.len();
    packages.push(pkg::Package {
        name: "std".into(),
        version: String::new(),
        src: PathBuf::new(),
        allow: pkg::CAPABILITIES.iter().map(|s| s.to_string()).collect(),
        deps: HashMap::new(),
        is_root: false,
        link: vec![],
        libs: vec![],
    });
    let mut mods: Vec<check::ModuleSrc> = Vec::new();
    let mut loaded: HashMap<String, usize> = HashMap::new();
    // which file each module prefix came from: `a/b.pg` and `a_b.pg` are both `a_b`, and
    // without this check the second import would silently bind the first module
    let mut origin: HashMap<String, (String, String)> = HashMap::new();
    let mut queue: Vec<(String, ast::Module, usize)> = vec![("main".into(), main_ast, 0)];
    while let Some((prefix, m, pi)) = queue.pop() {
        let mut imports = HashMap::new();
        for item in &m.items {
            if let ast::Item::Import(imp) = item {
                if imp.path[0] == "std" {
                    let name = imp.path[1..].join("_");
                    let Some((_, src)) = STD_MODULES.iter().find(|(n, _)| *n == name) else {
                        let known: Vec<&str> = STD_MODULES.iter().map(|(n, _)| *n).collect();
                        return Err(vec![diag::err(
                            imp.span,
                            "E0006",
                            format!(
                                "no module `{}` in the standard library (it has: {})",
                                imp.path.join("."),
                                known.join(", ")
                            ),
                        )]);
                    };
                    let mprefix = format!("std_{}", name);
                    check_origin(&mut origin, &mprefix, format!("<std/{}.pg>", name), imp)?;
                    if imports.insert(imp.alias.clone(), mprefix.clone()).is_some() {
                        return Err(vec![diag::err(
                            imp.span,
                            "E0006",
                            format!("`{}` is imported twice", imp.alias),
                        )]);
                    }
                    if !loaded.contains_key(&mprefix)
                        && !queue.iter().any(|(p, _, _)| p == &mprefix)
                        && prefix != mprefix
                    {
                        let fid = sm.add(&format!("<std/{}.pg>", name), src.to_string());
                        let ast = parser::parse_module(src, fid).map_err(|d| vec![d])?;
                        queue.push((mprefix, ast, std_pkg));
                    }
                    continue;
                }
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
                        "E0006",
                        "`main` and `std` are reserved module names",
                    )]);
                }
                let mut path = tp.src.clone();
                if rel.is_empty() {
                    path.push("lib.pg");
                } else {
                    for seg in &rel {
                        path.push(seg);
                    }
                    path.set_extension("pg");
                }
                check_origin(
                    &mut origin,
                    &mprefix,
                    path.to_string_lossy().into_owned(),
                    imp,
                )?;
                if imports.insert(imp.alias.clone(), mprefix.clone()).is_some() {
                    return Err(vec![diag::err(
                        imp.span,
                        "E0006",
                        format!("`{}` is imported twice", imp.alias),
                    )]);
                }
                if !loaded.contains_key(&mprefix)
                    && !queue.iter().any(|(p, _, _)| p == &mprefix)
                    && prefix != mprefix
                {
                    let src = read_source(&path).map_err(|e| {
                        vec![diag::err(
                            imp.span,
                            "E0006",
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
    // `@derive(...)`: generated items join their module
    for m in mods.iter_mut() {
        let has = m.ast.items.iter().any(|i| match i {
            ast::Item::Struct(s) => !s.derives.is_empty(),
            ast::Item::Enum(e) => !e.derives.is_empty(),
            _ => false,
        });
        if !has {
            continue;
        }
        let json = m
            .imports
            .iter()
            .find(|(_, p)| p.as_str() == "std_json")
            .map(|(a, _)| a.clone());
        let text = derive::expand(&m.ast, json.as_deref()).map_err(|d| vec![d])?;
        if !text.is_empty() {
            let fid = sm.add(&format!("<derived in {}>", m.prefix), text.clone());
            let extra = parser::parse_module(&text, fid).map_err(|d| vec![d])?;
            m.ast.items.extend(extra.items);
        }
    }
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
                "Fs" | "File" => "fs",
                "Net" | "TcpConn" | "TcpListener" => "net",
                "Clock" => "clock",
                "Rand" => "rand",
                "Env" => "env",
                "Console" => "console",
                "Proc" => "proc",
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

/// `pg coverage DIR`: the lines run by every run of a `pg build --coverage` program so far.
fn coverage_cmd(args: &[String]) -> ExitCode {
    let Some(dir) = args.iter().find(|a| !a.starts_with('-')) else {
        eprintln!("usage: pg coverage OUT.coverage (the directory `pg build --coverage` made)");
        return ExitCode::from(2);
    };
    // absolute: gcov runs inside the directory
    let dir = std::fs::canonicalize(dir).unwrap_or_else(|_| PathBuf::from(dir));
    let dir = dir.as_path();
    let names = match std::fs::read_to_string(dir.join("pg-files.txt")) {
        Ok(t) => t.lines().map(|l| l.to_string()).collect::<Vec<_>>(),
        Err(_) => {
            eprintln!(
                "error: {} is not a directory made by `pg build --coverage`",
                dir.display()
            );
            return ExitCode::from(1);
        }
    };
    match coverage::report(dir, &names) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: no coverage report: {}", e);
            ExitCode::from(1)
        }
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
        "search" => {
            let term = args
                .iter()
                .find(|a| !a.starts_with('-'))
                .map(|t| t.to_lowercase())
                .unwrap_or_default();
            let hits: Vec<pkg::IndexEntry> = pkg::index()
                .into_iter()
                .filter(|e| e.name.contains(&term) || e.description.to_lowercase().contains(&term))
                .collect();
            if hits.is_empty() {
                println!("no package matches `{}`", term);
                return ExitCode::from(1);
            }
            let w = hits.iter().map(|e| e.name.len()).max().unwrap_or(0);
            for e in &hits {
                let grants = if e.allow.is_empty() {
                    String::new()
                } else {
                    format!(" [allow: {}]", e.allow.join(", "))
                };
                println!("{:w$}  {}{}", e.name, e.description, grants, w = w);
            }
            println!("\n`pg add NAME` adds one to this project");
            ExitCode::SUCCESS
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
                    k @ ("--path" | "--git" | "--rev" | "--dir" | "--version" | "--registry"
                    | "--key") => {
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
                    "usage: pg add NAME [--path DIR | --git URL [--rev REV] [--dir SUBDIR] | --version REQ [--registry R]] [--allow io,unsafe]"
                        .into(),
                );
            };
            if !spec
                .iter()
                .any(|(k, _)| k == "path" || k == "git" || k == "version")
            {
                // no location: a package of the first-party index, with its grants
                let Some(e) = pkg::index().into_iter().find(|e| e.name == name) else {
                    return fail(format!(
                        "`{}` is not in the package index (`pg search` lists it); give its location with --path DIR, --git URL or --version REQ",
                        name
                    ));
                };
                spec.push(("git".into(), e.repo.clone()));
                spec.push(("dir".into(), e.dir.clone()));
                for a in &e.allow {
                    if !allow.contains(a) {
                        allow.push(a.clone());
                    }
                }
                if !e.system.is_empty() {
                    eprintln!("note: `{}` needs {} installed", name, e.system);
                }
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

/// `pg fix`: check, apply the first fix of each diagnostic in `file`, and repeat until the
/// file checks or no fix applies. Each fix is only offered when the source says what the fix
/// expects (see `diag::fixes`), and a fixed file is checked again before it counts as clean.
fn fix_cmd(file: &str, project: Option<&pkg::Resolved>) -> ExitCode {
    let mut applied = 0;
    for _round in 0..10 {
        let mut sm = diag::SourceMap::default();
        let ds = match load_and_check(file, &mut sm, project) {
            Ok(_) => {
                println!("{}: {} fix(es) applied, no errors", file, applied);
                return ExitCode::SUCCESS;
            }
            Err(ds) => ds,
        };
        let Some(fid) = sm.files.iter().position(|f| f.0 == file) else {
            break;
        };
        let src = sm.files[fid].1.clone();
        let mut edits = vec![];
        let mut titles = vec![];
        for d in ds.iter().filter(|d| d.span.file as usize == fid) {
            if let Some(f) = sm.fixes(d).into_iter().next() {
                titles.push(format!(
                    "{}:{}:{}: {} {}",
                    file, d.span.line, d.span.col, d.code, f.title
                ));
                edits.extend(f.edits);
            }
        }
        let (out, n) = diag::apply_edits(&src, &edits);
        if n == 0 || out == src {
            break;
        }
        if let Err(e) = std::fs::write(file, &out) {
            eprintln!("error: cannot write `{}`: {}", file, e);
            return ExitCode::from(1);
        }
        for t in &titles {
            println!("fixed {}", t);
        }
        applied += n;
    }
    let mut sm = diag::SourceMap::default();
    match load_and_check(file, &mut sm, project) {
        Ok(_) => {
            println!("{}: {} fix(es) applied, no errors", file, applied);
            ExitCode::SUCCESS
        }
        Err(ds) => {
            for d in &ds {
                eprint!("{}", sm.render(d));
            }
            eprintln!(
                "{} fix(es) applied; {} error(s) remain without a mechanical fix",
                applied,
                ds.len()
            );
            ExitCode::from(1)
        }
    }
}

/// `pg facts`: the program's facts as JSON, or with `--compare` the changes since an earlier
/// snapshot (exit 1 when any change is a warning, 2 when the snapshot cannot be read).
fn facts_cmd(file: &str, project: Option<&pkg::Resolved>, opts: &Opts) -> ExitCode {
    let mut sm = diag::SourceMap::default();
    let checked = load_modules(file, &mut sm, project).and_then(|mods| {
        let decls = facts::declarations(&mods);
        let names: Vec<String> = sm.files.iter().map(|f| f.0.clone()).collect();
        check::check_program(mods, names).map(|p| (p, decls))
    });
    let (prog, decls) = match checked {
        Ok(x) => x,
        Err(ds) => {
            for d in &ds {
                println!("{}", sm.render_json(d));
            }
            return ExitCode::from(1);
        }
    };
    let now = facts::facts(&prog, &decls);
    let Some(old) = &opts.compare else {
        println!("{}", now);
        return ExitCode::SUCCESS;
    };
    let old = match std::fs::read_to_string(old)
        .map_err(|e| e.to_string())
        .and_then(|t| json::parse(&t))
    {
        Ok(j) if !j.get("functions").is_null() => j,
        Ok(_) => {
            eprintln!("error: `{}` is not `pg facts` output", old);
            return ExitCode::from(2);
        }
        Err(e) => {
            eprintln!("error: cannot read `{}`: {}", old, e);
            return ExitCode::from(2);
        }
    };
    let diff = facts::compare(&old, &now);
    println!("{}", diff);
    if matches!(diff.get("ok"), json::Json::Bool(true)) {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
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
    // a file that does not parse is reported, not formatted: the formatter works on
    // tokens and would otherwise reindent (or pass) broken code
    if let Err(d) = parser::parse_module(&src, fid) {
        eprint!("{}", sm.render(&d));
        return ExitCode::from(1);
    }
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

fn explain_cmd(args: &[String]) -> ExitCode {
    match args.first().map(|s| s.as_str()) {
        None | Some("--list") => {
            for (code, title, _) in explain::entries() {
                println!("{}  {}", code, title);
            }
            ExitCode::SUCCESS
        }
        Some(code) => match explain::explain(code) {
            Some(text) => {
                print!("{}", text);
                ExitCode::SUCCESS
            }
            None => {
                eprintln!(
                    "error: no error code `{}` (`pg explain --list` lists them)",
                    code
                );
                ExitCode::from(2)
            }
        },
    }
}

/// The documentation of every standard module, as (name, Markdown).
fn std_docs() -> Vec<(String, String)> {
    let mut out = vec![];
    for (i, (name, src)) in STD_MODULES.iter().enumerate() {
        let Ok(ast) = parser::parse_module(src, 1000 + i as u32) else {
            continue;
        };
        let m = check::ModuleSrc {
            prefix: format!("std_{}", name),
            ast,
            imports: HashMap::new(),
            package: "std".into(),
            allow: vec![],
        };
        out.push((name.to_string(), tools::doc(&m, &format!("std.{}", name))));
    }
    out
}

fn site_cmd(args: &[String]) -> ExitCode {
    let mut dir = None;
    let mut wasm = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--wasm" => {
                i += 1;
                wasm = args.get(i).map(PathBuf::from);
            }
            a if dir.is_none() && !a.starts_with('-') => dir = Some(PathBuf::from(a)),
            a => {
                eprintln!("unknown option `{}`\n\n{}", a, USAGE);
                return ExitCode::from(2);
            }
        }
        i += 1;
    }
    let Some(dir) = dir else {
        eprintln!("missing DIR\n\n{}", USAGE);
        return ExitCode::from(2);
    };
    match site::language_site(&dir, &std_docs(), wasm.as_deref()) {
        Ok(()) => {
            println!("wrote {}/index.html", dir.display());
            if wasm.is_none() {
                println!(
                    "note: without --wasm the playground cannot load the compiler; build it with\n  cargo build --release --target wasm32-wasip1\nand pass --wasm target/wasm32-wasip1/release/pg.wasm"
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: cannot write the site to `{}`: {}", dir.display(), e);
            ExitCode::from(1)
        }
    }
}
