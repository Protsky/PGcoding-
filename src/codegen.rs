//! C code generation with monomorphization and reference counting.
//!
//! Ownership model of the generated code:
//! - every `let`/`var` local owns one reference to its value;
//! - parameters, pattern bindings, loop variables and captures are borrowed;
//! - an expression yields a `Val` that is either *owned* (a temporary the
//!   consumer must move or release) or *borrowed* (a view of a live variable);
//! - arrays are copy-on-write, so value semantics hold while sharing storage.

use crate::ast::{BinOp, Span, UnOp};
use crate::tir::*;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fmt::Write as _;

const RUNTIME: &str = include_str!("../runtime/pg_runtime.h");

#[derive(Clone)]
struct Val {
    code: String,
    owned: bool,
}

#[derive(Clone)]
enum LKind {
    Owned(String),
    Borrowed(String),
    Inout(String),
    Capture(String),
}

/// An index checked in bounds: (array variable, field path to the array, index variable).
type IxcKey = (LocalId, Vec<usize>, LocalId);

/// An offset from a loop variable in an index: a constant, or plus (`true`) or minus a
/// local.
#[derive(Clone, Debug, PartialEq)]
enum VOff {
    Lit(i64),
    Local(LocalId, bool),
}

/// An index site of a versioned loop: array (root, fields), loop variable, offset.
type VKey = (LocalId, Vec<usize>, LocalId, VOff);

pub struct Options {
    pub test_mode: bool,
    pub contracts: bool,
    /// move values at their last use and pass consumed parameters owned
    pub moves: bool,
    /// debug builds: `#line` markers and a shadow stack for panic stack traces
    pub trace: bool,
    /// `pg bench`: the entry point runs the `bench` blocks
    pub bench_mode: bool,
    /// generate every non-generic function of the program's own files, called or not
    /// (`--coverage` counts the lines of functions no test reached)
    pub all_fns: bool,
}

pub struct Gen<'a> {
    p: &'a Program,
    opts: Options,
    // sections
    fwd: String,
    struct_defs: String,
    enum_defs: String,
    env_defs: String,
    globals: String,
    helper_protos: String,
    fn_protos: String,
    helpers: String,
    bodies: String,
    /// function definitions one by one (name, text), for compiling in several units
    parts: Vec<(String, String)>,
    // registries
    types: HashMap<Ty, String>,
    managed_cache: HashMap<Ty, bool>,
    boxed_cache: HashMap<Ty, bool>,
    descs: HashSet<Ty>,
    fns: HashMap<(String, Vec<Ty>), String>,
    work: VecDeque<(String, Vec<Ty>, String)>,
    wrappers: HashSet<String>,
    lits: HashMap<String, String>,
    cmp_done: HashSet<Ty>,
    hash_done: HashSet<Ty>,
    par_done: HashSet<String>,
    uses_threads: bool,
    // per function
    lines: Vec<String>,
    indent: usize,
    tmp: usize,
    subst: HashMap<String, Ty>,
    locals: Vec<Option<LKind>>,
    /// arrays made unique before the enclosing loop (see `uniq.rs`): element writes skip
    /// the copy-on-write check
    /// arrays known unique: (root local, field path to the array)
    uniq: HashSet<(LocalId, Vec<usize>)>,
    /// uniqueness through `inout` parameters (`uniqfn.rs`)
    uniqfn: crate::uniqfn::Uniq,
    /// borrowed parameters that are never reassigned: alive for the whole call
    pinned: HashSet<LocalId>,
    /// the TIR function being generated (keys of `ops_static`)
    cur_fn: String,
    /// hidden locals of destructuring (`let (a, b) = ...`) and struct update (`..base`):
    /// each of their fields is read once, so the reads move the fields out
    hidden: Vec<bool>,
    /// inside a function body with a `pg_fr` frame; the last line marked
    in_frame: bool,
    ty_depth: u32,
    deferred_tys: Vec<Ty>,
    mark_line: (u32, u32),
    local_tys: Vec<Ty>,
    /// C names of the current function's locals: the PG name and the local's number,
    /// so that a debugger shows `count_3` rather than `l3`
    local_names: Vec<String>,
    /// `pat_bind` assigns to already-declared locals (or-pattern alternatives)
    bind_assign: bool,
    vt_types: HashSet<String>,
    vtables: HashSet<String>,
    /// array literals of constants built once (`pg_karr_N`)
    const_arrays: usize,
    /// the table built for each distinct constant array literal
    karr_keys: HashMap<String, String>,
    scopes: Vec<Vec<(String, Ty)>>,
    /// owned temporaries held while sibling expressions are evaluated
    live: Vec<(String, Ty)>,
    loop_marks: Vec<(usize, usize)>,
    /// `(previous, first)` C variables of the enclosing `while ... decreases` loops
    dec_vars: Vec<(String, String)>,
    ret_ty: Ty,
    env_type: String,
    /// last-use reads per function, and the parameters each function takes owned
    moves: HashMap<String, HashSet<crate::lastuse::Key>>,
    owned_params: HashMap<String, Vec<bool>>,
    /// copies of functions that borrow some consumed parameters (see `gen_call`): C name
    /// to the mask of those parameters
    variants: HashMap<String, u64>,
    variant_names: HashMap<(String, Vec<Ty>, u64), String>,
    /// borrowed cursors per function (see `lastuse::cursors`)
    cursors: HashMap<String, HashSet<LocalId>>,
    cur_cursors: HashSet<LocalId>,
    cur_moves: HashSet<crate::lastuse::Key>,
    /// per function: `match`es on a local that can move it out and put it back (see
    /// `gen_match`), with the arms in which the local is live at the start
    restores: HashMap<String, HashMap<crate::lastuse::Key, Vec<bool>>>,
    cur_restores: HashMap<crate::lastuse::Key, Vec<bool>>,
    /// the scrutinee temporary of the arm being bound, when its array may be taken over
    take_slice_of: Option<String>,
    /// the arm being bound reads its scrutinee (that temporary) from this place, and its
    /// body: a `[x, ..rest]` there whose `rest` only goes back into the place is lazy
    /// (and whether the scrutinee is borrowed from the place)
    lazy_ctx: Option<(String, TPlace, TExpr, bool)>,
    /// lazy `rest` variables: scrutinee temporary, elements dropped, element type, whether
    /// the scrutinee is borrowed
    lazy_rest: HashMap<LocalId, (String, usize, Ty, bool)>,
    move_cands: HashSet<String>,
    /// > 0 while generating code that may run more than once for one evaluation
    /// (quantifier bodies, loop invariants): no last-use moves there
    no_moves: u32,
    /// per enclosing match arm: the scrutinee temp whose cell a tail constructor may reuse
    reuse: Vec<Option<(String, String, HashSet<(u32, u32, u32)>)>>,
    /// places moved out of (left zeroed) whose next write is known to come before anything
    /// else touches them: (place, pointer to its slot). That write reuses the pointer (no
    /// second index or copy-on-write check) and releases nothing (the slot is empty).
    taken_slots: Vec<(TPlace, String)>,
    /// indexes already checked in bounds at this point of the function: (array variable,
    /// field path to the array, index variable); see `ix_checked`
    ixc: Vec<IxcKey>,
    /// checks made by the statement being generated, kept if it runs them all
    ixc_pending: Vec<IxcKey>,
    /// every change of an array's length or of an index variable so far: (root, fields)
    ixc_log: Vec<(LocalId, Vec<usize>)>,
    /// taken array slots and the scrutinee temporary that holds their array
    slot_scr: HashMap<String, String>,
    /// while generating the fast copy of a versioned loop: index sites checked in bounds
    /// for every round before the loop started (see `version_plan`)
    vfast: Vec<VKey>,
}

pub fn mangle(t: &Ty) -> String {
    match t {
        Ty::Int => "I".into(),
        Ty::IntN(w) => format!("W{}", w.short()),
        Ty::Float => "F".into(),
        Ty::Bool => "B".into(),
        Ty::Str => "S".into(),
        Ty::Unit => "U".into(),
        Ty::Never => "N".into(),
        Ty::Io => "O".into(),
        Ty::Array(e) => format!("A{}_", mangle(e)),
        Ty::Tuple(ts) => format!(
            "T{}{}_",
            ts.len(),
            ts.iter().map(mangle).collect::<String>()
        ),
        Ty::Fn(ps, r) => format!(
            "Fn{}{}{}_",
            ps.len(),
            ps.iter().map(mangle).collect::<String>(),
            mangle(r)
        ),
        Ty::Adt(n, args) => {
            let base = n.replace('.', "_");
            if args.is_empty() {
                base
            } else {
                format!("{}_G{}_", base, args.iter().map(mangle).collect::<String>())
            }
        }
        Ty::Param(p) => format!("P{}", p),
        Ty::Var(v) => format!("V{}", v),
        Ty::Dyn(k) => format!("D{}_", k.replace('.', "_")),
    }
}

fn c_escape(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'a'..=b'z'
            | b'A'..=b'Z'
            | b'0'..=b'9'
            | b' '
            | b'_'
            | b'.'
            | b','
            | b':'
            | b';'
            | b'-'
            | b'+'
            | b'='
            | b'('
            | b')'
            | b'['
            | b']'
            | b'{'
            | b'}'
            | b'<'
            | b'>'
            | b'/'
            | b'*'
            | b'&'
            | b'|'
            | b'!'
            | b'#'
            | b'%'
            | b'^'
            | b'~'
            | b'@'
            | b'$'
            | b'\'' => o.push(b as char),
            _ => {
                let _ = write!(o, "\\{:03o}", b);
            }
        }
    }
    o
}

fn fn_ident(name: &str) -> String {
    name.replace('.', "__")
}

impl<'a> Gen<'a> {
    pub fn new(p: &'a Program, opts: Options) -> Self {
        Gen {
            p,
            opts,
            fwd: String::new(),
            struct_defs: String::new(),
            enum_defs: String::new(),
            env_defs: String::new(),
            globals: String::new(),
            helper_protos: String::new(),
            fn_protos: String::new(),
            helpers: String::new(),
            bodies: String::new(),
            parts: Vec::new(),
            types: HashMap::new(),
            managed_cache: HashMap::new(),
            boxed_cache: HashMap::new(),
            descs: HashSet::new(),
            fns: HashMap::new(),
            work: VecDeque::new(),
            wrappers: HashSet::new(),
            lits: HashMap::new(),
            cmp_done: HashSet::new(),
            hash_done: HashSet::new(),
            par_done: HashSet::new(),
            uses_threads: false,
            lines: vec![],
            indent: 1,
            tmp: 0,
            subst: HashMap::new(),
            locals: vec![],
            uniq: HashSet::new(),
            uniqfn: crate::uniqfn::Uniq {
                preserves: HashSet::new(),
                assumes: HashSet::new(),
            },
            pinned: HashSet::new(),
            cur_fn: String::new(),
            hidden: vec![],
            in_frame: false,
            ty_depth: 0,
            deferred_tys: vec![],
            mark_line: (u32::MAX, 0),
            local_tys: vec![],
            local_names: vec![],
            bind_assign: false,
            vt_types: HashSet::new(),
            vtables: HashSet::new(),
            const_arrays: 0,
            karr_keys: HashMap::new(),
            scopes: vec![],
            live: vec![],
            loop_marks: vec![],
            dec_vars: vec![],
            ret_ty: Ty::Unit,
            env_type: String::new(),
            moves: HashMap::new(),
            owned_params: HashMap::new(),
            variants: HashMap::new(),
            variant_names: HashMap::new(),
            cursors: HashMap::new(),
            cur_cursors: HashSet::new(),
            cur_moves: HashSet::new(),
            restores: HashMap::new(),
            cur_restores: HashMap::new(),
            take_slice_of: None,
            lazy_ctx: None,
            lazy_rest: HashMap::new(),
            move_cands: HashSet::new(),
            no_moves: 0,
            reuse: vec![],
            taken_slots: vec![],
            ixc: vec![],
            ixc_pending: vec![],
            ixc_log: vec![],
            vfast: vec![],
            slot_scr: HashMap::new(),
        }
        .with_moves()
    }

    fn with_moves(mut self) -> Self {
        if self.opts.moves {
            let esc = crate::verify::escaping_fns(self.p);
            let (m, o, r, c) = crate::lastuse::analyze_program(self.p, &esc);
            self.cursors = c;
            self.moves = m;
            self.restores = r;
            self.uniqfn = crate::uniqfn::analyze(self.p, &o, &esc);
            self.owned_params = o;
        }
        self
    }

    fn is_enum(&self, t: &Ty) -> bool {
        matches!(t, Ty::Adt(n, _) if self.p.enums.contains_key(n))
    }

    /// `->` for a boxed enum, `.` for one passed by value (see `boxed`).
    fn enum_arrow(&mut self, t: &Ty) -> &'static str {
        if self.boxed(t) { "->" } else { "." }
    }

    /// Whether enum `t` lives in a reference-counted cell: only when it can contain itself
    /// by value (a recursive type has no finite size). Other enums are a tag and a union
    /// passed by value, like a struct, even when their payloads hold references (`Option[T]`
    /// of a struct with an array): no allocation per value, and a payload is read in place.
    fn boxed(&mut self, t: &Ty) -> bool {
        let Ty::Adt(n, _) = t else { return false };
        if !self.p.enums.contains_key(n) {
            return false;
        }
        if let Some(&b) = self.boxed_cache.get(t) {
            return b;
        }
        let b = recursive_enum(self.p, t);
        self.boxed_cache.insert(t.clone(), b);
        b
    }

    /// The value of payload-free variant `i` of enum `t`.
    fn nullary(&mut self, t: &Ty, i: usize) -> String {
        let c = self.cty(t);
        let m = mangle(t);
        if self.boxed(t) {
            format!("(({})&inst_{}_{})", c, m, i)
        } else {
            format!("mk_{}_{}()", m, i)
        }
    }

    /// `PgFn.own` for lambda `func`: a bit for each consumed parameter of managed type.
    fn own_mask(&mut self, func: &str, targs: &[Ty]) -> u32 {
        let f = &self.p.fns[func];
        let sub: HashMap<String, Ty> = f
            .type_params
            .iter()
            .cloned()
            .zip(targs.iter().cloned())
            .collect();
        let tys: Vec<Ty> = f
            .params
            .iter()
            .map(|&p| f.locals[p].ty.subst(&sub))
            .collect();
        let mut m = 0u32;
        for (i, t) in tys.iter().enumerate().take(32) {
            if self.param_owned(func, i) && self.managed(t) {
                m |= 1 << i;
            }
        }
        m
    }

    /// `if (f.own & bit) retain(code);` for a borrowed argument `code` of type `t` passed as
    /// parameter `i` of function value `f`, or nothing if `t` is not reference-counted.
    fn retain_if_owned(&mut self, f: &str, i: usize, code: &str, t: &Ty) -> Option<String> {
        if i >= 32 {
            return None;
        }
        let r = self.retain_stmt(code.to_string(), t)?;
        Some(format!("if ({f}.own & {}u) {{ {r}; }}", 1u32 << i))
    }

    fn param_owned(&self, f: &str, i: usize) -> bool {
        self.owned_params
            .get(f)
            .and_then(|v| v.get(i))
            .copied()
            .unwrap_or(false)
    }

    // ================================================================= driver

    /// The whole program as one translation unit.
    fn assemble(&self, main_c: &str) -> String {
        let mut out = String::new();
        out.push_str("/* generated by the PG compiler; to build it by hand:\n *   cc -std=gnu11 -ffp-contract=off FILE.c -lm -pthread\n * (-ffp-contract=off: each Float operation is rounded on its own, never fused into an\n * FMA, so results do not depend on the machine) */\n#pragma STDC FP_CONTRACT OFF\n");
        if self.uses_threads {
            out.push_str("#define PG_ATOMIC_RC 1\n");
        }
        out.push_str(RUNTIME);
        out.push_str("\n/* ---- types ---- */\n");
        out.push_str(&self.fwd);
        out.push_str(&self.struct_defs);
        out.push_str(&self.enum_defs);
        out.push_str(&self.env_defs);
        out.push_str("\n/* ---- literals ---- */\n");
        out.push_str(&self.globals);
        out.push_str("\n/* ---- prototypes ---- */\n");
        out.push_str(&self.helper_protos);
        out.push_str(&self.fn_protos);
        out.push_str("\n/* ---- helpers ---- */\n");
        out.push_str(&self.helpers);
        out.push_str("\n/* ---- functions ---- */\n");
        out.push_str(&self.bodies);
        out.push_str(main_c);
        out
    }

    /// The program as `units` C translation units that can be compiled separately (and
    /// cached one by one). Functions go to a unit chosen by a hash of their name, so an
    /// edit changes only the units of the functions it touches; each unit declares only
    /// the literals and functions it uses. Unit 0 holds `main` and the runtime's state.
    /// `units: None` picks one unit for small programs and eight for large ones.
    pub fn generate_units(mut self, units: Option<usize>) -> Vec<String> {
        let main_c = self.prepare();
        let size: usize = self.parts.iter().map(|(_, t)| t.len()).sum();
        let units = units.unwrap_or(if size > 150_000 { 8 } else { 1 });
        if units <= 1 {
            return vec![self.assemble(&main_c)];
        }
        let ident_set = |t: &str| -> HashSet<String> {
            t.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .filter(|w| !w.is_empty())
                .map(|w| w.to_string())
                .collect()
        };
        let name_of = |line: &str, stop: &str| -> Option<String> {
            let head = &line[..line.find(stop)?];
            head.split_whitespace()
                .last()
                .map(|w| w.trim_start_matches('*').to_string())
        };
        let mut protos: HashMap<String, String> = HashMap::new();
        for l in self.fn_protos.lines() {
            if let Some(n) = name_of(l, "(") {
                protos.insert(n, format!("{}\n", l.trim_start_matches("static ")));
            }
        }
        let mut globals: Vec<(String, String)> = Vec::new();
        for l in self.globals.lines() {
            if let Some(n) = name_of(l, " = ") {
                globals.push((n, format!("{}\n", l)));
            }
        }
        let mut chunks: Vec<String> = vec![String::new(); units];
        for (name, text) in &self.parts {
            let mut h: u64 = 0xcbf29ce484222325;
            for b in name.bytes() {
                h = (h ^ b as u64).wrapping_mul(0x100000001b3);
            }
            let k = (h % units as u64) as usize;
            // the definition is shared between units: drop its `static` (after any `#line`)
            let at = text.find("static ").unwrap_or(0);
            if text[..at].lines().all(|l| l.starts_with("#line "))
                && text[at..].starts_with("static ")
            {
                chunks[k].push_str(&text[..at]);
                chunks[k].push_str(&text[at + 7..]);
            } else {
                chunks[k].push_str(text);
            }
        }
        chunks[0].push_str(&main_c);
        let helper_ids = ident_set(&self.helpers);
        let mut out = Vec::new();
        for (k, body) in chunks.iter().enumerate() {
            let mut used = ident_set(body);
            used.extend(helper_ids.iter().cloned());
            let mut u = String::from("/* generated by the PG compiler */\n#define PG_UNIT 1\n");
            if k == 0 {
                u.push_str("#define PG_UNIT_STATE 1\n");
            }
            if self.uses_threads {
                u.push_str("#define PG_ATOMIC_RC 1\n");
            }
            u.push_str(RUNTIME);
            u.push_str("\n/* ---- types ---- */\n");
            u.push_str(&self.fwd);
            u.push_str(&self.struct_defs);
            u.push_str(&self.enum_defs);
            u.push_str(&self.env_defs);
            u.push_str("\n/* ---- literals ---- */\n");
            for (n, l) in &globals {
                if used.contains(n) {
                    u.push_str(l);
                }
            }
            u.push_str("\n/* ---- prototypes ---- */\n");
            u.push_str(&self.helper_protos);
            let mut ps: Vec<&String> = used.iter().filter(|n| protos.contains_key(*n)).collect();
            ps.sort();
            for n in ps {
                u.push_str(&protos[n]);
            }
            u.push_str("\n/* ---- helpers ---- */\n");
            u.push_str(&self.helpers);
            u.push_str("\n/* ---- functions ---- */\n");
            u.push_str(body);
            out.push(u);
        }
        out
    }

    /// Generate `main` and every function it needs; returns the C `main`.
    fn prepare(&mut self) -> String {
        let mut main_c = String::new();
        if self.opts.bench_mode {
            let benches = self.p.benches.clone();
            let mut calls = String::new();
            for b in &benches {
                let c = self.request_fn(b, &[]);
                let name = self.p.fns[b].test_name.clone().unwrap_or_default();
                let _ = writeln!(
                    calls,
                    "    if (pg_test_chosen(\"{n}\", pg_filter)) {{ total++; pg_bench_run(\"{n}\", {c}); }}",
                    n = c_escape(&name),
                    c = c
                );
            }
            let _ = write!(
                main_c,
                "static int pg_entry(int argc, char **argv) {{\n    pg_init(argc, argv);\n    int total = 0;\n    const char *pg_filter = getenv(\"PG_TEST_FILTER\");\n{}    if (total == 0) {{ printf(pg_filter ? \"no bench name contains a filter\\n\" : \"no bench blocks\\n\"); return 1; }}\n    return 0;\n}}\n",
                calls
            );
        } else if self.opts.test_mode {
            let tests = self.p.tests.clone();
            let mut calls = String::new();
            // on WASI the driver runs one test per process: `--pg-test N`
            let mut one = String::new();
            // a test that takes `io: Io` gets the program's (a placeholder, as for `main`)
            let arg = |p: &Program, t: &str| if p.fns[t].params.is_empty() { "" } else { "0" };
            for (k, t) in tests.iter().enumerate() {
                let c = self.request_fn(t, &[]);
                let _ = write!(one, " case {}: {}({}); return 0;", k, c, arg(self.p, t));
            }
            for t in &tests {
                let c = self.request_fn(t, &[]);
                let a = arg(self.p, t);
                let name = self.p.fns[t].test_name.clone().unwrap_or_default();
                let _ = writeln!(
                    calls,
                    "    if (pg_test_chosen(\"{n}\", pg_filter)) {{\n    total++; printf(\"test %s ... \", \"{n}\"); fflush(stdout);\n    int pg_r = pg_test_spawn();\n    if (pg_r < 0) {{ if (setjmp(pg_test_jmp) == 0) {{ {c}({a}); pg_r = pg_test_end(0); }} else pg_r = pg_test_end(1); }}\n    if (pg_r == 0) {{ printf(\"ok\\n\"); passed++; }} else if (pg_r == 1) printf(\"FAILED\\n\");\n    }}",
                    n = c_escape(&name),
                    c = c,
                    a = a
                );
            }
            let _ = write!(
                main_c,
                "static int pg_entry(int argc, char **argv) {{\n    pg_init(argc, argv);\n    if (argc > 2 && strcmp(argv[1], \"--pg-test\") == 0) {{\n        switch (atoi(argv[2])) {{{} }}\n        return 2;\n    }}\n    pg_test_mode = 1;\n    int total = 0, passed = 0;\n    const char *pg_filter = getenv(\"PG_TEST_FILTER\");\n{}    if (pg_filter && total == 0) {{ printf(\"no test name contains a filter\\n\"); return 1; }}\n    printf(\"\\n%d passed, %d failed\\n\", passed, total - passed);\n    return pg_test_exit(passed == total ? 0 : 1);\n}}\n",
                one, calls
            );
        } else if let Some(m) = self.p.main.clone() {
            let c = self.request_fn(&m, &[]);
            let arg = if self.p.main_takes_io { "0" } else { "" };
            if self.p.main_returns_result {
                let rt = self.p.fns[&m].ret.clone();
                let ct = self.cty(&rt);
                let err_ty = match &rt {
                    Ty::Adt(_, a) => a[1].clone(),
                    _ => unreachable!(),
                };
                let err_idx = self.variant_index(&rt, "Err");
                let ect = self.cty(&err_ty);
                let show = self.show_call("&b", "e", &err_ty, false);
                let ar = self.enum_arrow(&rt);
                // the result (and the message) are released before exiting
                let rel = match self.release_stmt("r".into(), &rt) {
                    Some(r) => format!("{r};"),
                    None => String::new(),
                };
                let _ = write!(
                    main_c,
                    "static int pg_entry(int argc, char **argv) {{\n    pg_init(argc, argv);\n    {ct} r = {c}({arg});\n    if (r{ar}tag == {err_idx}) {{\n        {ect} e = r{ar}u.v{err_idx}.f0;\n        PgBuf b; pg_buf_init(&b); pg_buf_cstr(&b, \"error: \"); {show};\n        PgStr *s = pg_buf_finish(&b); fflush(stdout); pg_io_print(s, 1, stderr); pg_str_release(s); {rel} return 1;\n    }}\n    {rel}\n    return 0;\n}}\n"
                );
            } else {
                let _ = write!(
                    main_c,
                    "static int pg_entry(int argc, char **argv) {{\n    pg_init(argc, argv);\n    {c}({arg});\n    return 0;\n}}\n"
                );
            }
        } else {
            main_c.push_str(
                "int main(void) { fprintf(stderr, \"no main function\\n\"); return 1; }\n",
            );
        }
        if self.opts.all_fns {
            let mut names: Vec<String> = self
                .p
                .fns
                .iter()
                .filter(|(n, f)| {
                    f.type_params.is_empty()
                        && !n.contains(".lambda")
                        && !self.p.lemmas.contains(*n)
                        // `test` blocks count only where they can run (`pg test`)
                        && (self.opts.test_mode || f.test_name.is_none())
                        && self
                            .p
                            .file_names
                            .get(f.span.file as usize)
                            .is_some_and(|name| !name.starts_with('<'))
                })
                .map(|(n, _)| n.clone())
                .collect();
            names.sort();
            for n in names {
                self.request_fn(&n, &[]);
            }
        }
        if main_c.contains("static int pg_entry(") {
            // the program runs on a thread with a large stack (pg_run_entry in the runtime)
            main_c.push_str(
                "int main(int argc, char **argv) { return pg_run_entry(pg_entry, argc, argv); }\n",
            );
        }
        while let Some((name, targs, cname)) = self.work.pop_front() {
            self.gen_fn(&name, &targs, &cname);
        }
        main_c
    }

    fn request_fn(&mut self, name: &str, targs: &[Ty]) -> String {
        let key = (name.to_string(), targs.to_vec());
        if let Some(c) = self.fns.get(&key) {
            return c.clone();
        }
        let mut c = format!("pg_{}", fn_ident(name));
        if !targs.is_empty() {
            c.push_str("_G");
            for t in targs {
                c.push_str(&mangle(t));
            }
        }
        self.fns.insert(key, c.clone());
        self.work
            .push_back((name.to_string(), targs.to_vec(), c.clone()));
        c
    }

    /// The copy of `name` that borrows the consumed parameters in `mask`.
    fn request_variant(&mut self, name: &str, targs: &[Ty], mask: u64) -> String {
        let key = (name.to_string(), targs.to_vec(), mask);
        if let Some(c) = self.variant_names.get(&key) {
            return c.clone();
        }
        let c = format!("{}__b{}", self.request_fn(name, targs), mask);
        self.variant_names.insert(key, c.clone());
        self.variants.insert(c.clone(), mask);
        self.work
            .push_back((name.to_string(), targs.to_vec(), c.clone()));
        c
    }

    /// Whether `func` is small enough to get copies that borrow consumed parameters.
    fn variant_ok(&self, func: &str) -> bool {
        let Some(f) = self.p.fns.get(func) else {
            return false;
        };
        if f.is_lambda || f.params.len() > 64 || !f.requires.is_empty() || !f.ensures.is_empty() {
            return false;
        }
        let n = std::cell::Cell::new(0usize);
        walk_block(&f.body, &mut |_| n.set(n.get() + 1), &mut |_| {
            n.set(n.get() + 1)
        });
        n.get() <= 60
    }

    /// `file:line:col`, unquoted and unescaped
    fn loc_text(&self, s: Span) -> String {
        let f = self
            .p
            .file_names
            .get(s.file as usize)
            .cloned()
            .unwrap_or_default();
        format!("{}:{}:{}", f, s.line, s.col)
    }

    fn loc(&self, s: Span) -> String {
        let f = self
            .p
            .file_names
            .get(s.file as usize)
            .cloned()
            .unwrap_or_default();
        format!("\"{}:{}:{}\"", c_escape(&f), s.line, s.col)
    }

    // ================================================================= types

    fn sub(&self, t: &Ty) -> Ty {
        t.subst(&self.subst)
    }

    fn is_unitlike(t: &Ty) -> bool {
        matches!(t, Ty::Unit | Ty::Never | Ty::Io)
    }

    fn managed(&mut self, t: &Ty) -> bool {
        if let Some(&m) = self.managed_cache.get(t) {
            return m;
        }
        let m = match t {
            Ty::Str | Ty::Array(_) | Ty::Fn(..) | Ty::Dyn(_) => true,
            Ty::Adt(n, args) => {
                if self.p.enums.contains_key(n) {
                    // an enum whose payloads are all plain values is itself a plain value (a
                    // tag and a union, copied); recursive enums stay boxed
                    self.managed_cache.insert(t.clone(), true);
                    let fts: Vec<Ty> = self
                        .enum_variants(n, args)
                        .into_iter()
                        .flat_map(|(_, fs)| fs)
                        .collect();
                    fts.iter().any(|ft| self.managed(ft))
                } else {
                    self.managed_cache.insert(t.clone(), false);
                    let fts = self.struct_fields(n, args);
                    fts.iter().any(|(_, ft)| self.managed(ft))
                }
            }
            Ty::Tuple(ts) => {
                let ts = ts.clone();
                ts.iter().any(|t| self.managed(t))
            }
            _ => false,
        };
        self.managed_cache.insert(t.clone(), m);
        m
    }

    /// Whether a value of type `t` can contain a `Float` (and so a NaN, which is not equal to
    /// itself): equality may then not answer `true` just because both sides are one value.
    fn may_hold_float(&self, t: &Ty, seen: &mut HashSet<Ty>) -> bool {
        match t {
            Ty::Float => true,
            Ty::Array(e) => self.may_hold_float(e, seen),
            Ty::Tuple(ts) => ts.iter().any(|t| self.may_hold_float(t, seen)),
            Ty::Adt(n, args) => {
                if !seen.insert(t.clone()) {
                    return false;
                }
                if self.p.structs.contains_key(n) {
                    self.struct_fields(n, args)
                        .iter()
                        .any(|(_, t)| self.may_hold_float(t, seen))
                } else if self.p.enums.contains_key(n) {
                    self.enum_variants(n, args)
                        .iter()
                        .any(|(_, fs)| fs.iter().any(|t| self.may_hold_float(t, seen)))
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn struct_fields(&self, n: &str, args: &[Ty]) -> Vec<(String, Ty)> {
        let s = &self.p.structs[n];
        let sub: HashMap<String, Ty> = s
            .type_params
            .iter()
            .cloned()
            .zip(args.iter().cloned())
            .collect();
        s.fields
            .iter()
            .map(|(f, t)| (f.clone(), t.subst(&sub)))
            .collect()
    }

    fn enum_variants(&self, n: &str, args: &[Ty]) -> Vec<(String, Vec<Ty>)> {
        let e = &self.p.enums[n];
        let sub: HashMap<String, Ty> = e
            .type_params
            .iter()
            .cloned()
            .zip(args.iter().cloned())
            .collect();
        e.variants
            .iter()
            .map(|(v, fs)| (v.clone(), fs.iter().map(|t| t.subst(&sub)).collect()))
            .collect()
    }

    fn variant_index(&self, enum_ty: &Ty, name: &str) -> usize {
        match enum_ty {
            Ty::Adt(n, _) => self.p.enums[n]
                .variants
                .iter()
                .position(|v| v.0 == name)
                .unwrap(),
            _ => panic!("not an enum"),
        }
    }

    /// C type for a concrete PG type; registers definitions and helpers.
    fn cty(&mut self, t: &Ty) -> String {
        self.ty_depth += 1;
        let c = self.cty_inner(t);
        self.ty_depth -= 1;
        // element types of pointer types (arrays, functions) need not be complete inside a
        // definition, and may refer back to it: define them once the outer type is done
        while self.ty_depth == 0 {
            let Some(d) = self.deferred_tys.pop() else {
                break;
            };
            self.cty(&d);
        }
        c
    }

    fn cty_inner(&mut self, t: &Ty) -> String {
        let defer = self.ty_depth > 1;
        match t {
            Ty::Int => return "int64_t".into(),
            Ty::IntN(w) => return w.c_type().into(),
            Ty::Float => return "double".into(),
            Ty::Bool => return "bool".into(),
            Ty::Unit | Ty::Never | Ty::Io => return "pg_unit".into(),
            Ty::Str => return "PgStr*".into(),
            // an opaque C pointer: `CPtr {}` is NULL
            Ty::Adt(n, _) if n == "std.CPtr" => return "void*".into(),
            Ty::Array(e) => {
                let e = (**e).clone();
                if defer {
                    self.deferred_tys.push(e);
                } else {
                    self.cty(&e);
                }
                return "PgArr*".into();
            }
            Ty::Fn(ps, r) => {
                for p in ps.clone().into_iter().chain([(**r).clone()]) {
                    if defer {
                        self.deferred_tys.push(p);
                    } else {
                        self.cty(&p);
                    }
                }
                return "PgFn".into();
            }
            Ty::Dyn(k) => {
                self.vt_type(&k.clone());
                return "PgDyn".into();
            }
            Ty::Param(p) => panic!("unsubstituted type parameter {}", p),
            Ty::Var(_) => panic!("unresolved type variable"),
            _ => {}
        }
        if let Some(c) = self.types.get(t) {
            return c.clone();
        }
        let m = mangle(t);
        match t {
            Ty::Tuple(ts) => {
                let name = format!("Tup_{}", m);
                self.types.insert(t.clone(), name.clone());
                let _ = writeln!(self.fwd, "typedef struct {0} {0};", name);
                let mut def = format!("struct {} {{", name);
                for (i, ft) in ts.clone().iter().enumerate() {
                    let c = self.cty(ft);
                    let _ = write!(def, " {} _{};", c, i);
                }
                def.push_str(" };\n");
                self.struct_defs.push_str(&def);
                self.gen_helpers(t, &name);
                name
            }
            Ty::Adt(n, args) if self.p.structs.contains_key(n) => {
                let name = format!("S_{}", m);
                self.types.insert(t.clone(), name.clone());
                let _ = writeln!(self.fwd, "typedef struct {0} {0};", name);
                let fields = self.struct_fields(n, args);
                let mut def = format!("struct {} {{", name);
                if fields.is_empty() {
                    def.push_str(" char _dummy;");
                }
                for (f, ft) in &fields {
                    let c = self.cty(ft);
                    let _ = write!(def, " {} f_{};", c, f);
                }
                def.push_str(" };\n");
                self.struct_defs.push_str(&def);
                self.gen_helpers(t, &name);
                name
            }
            Ty::Adt(n, args) => {
                let name = format!("E_{}", m);
                self.types.insert(t.clone(), name.clone());
                let boxed = self.boxed(t);
                if boxed {
                    let _ = writeln!(self.fwd, "typedef struct {0}_node *{0};", name);
                } else {
                    let _ = writeln!(self.fwd, "typedef struct {0} {0};", name);
                }
                let vs = self.enum_variants(n, args);
                let mut def = if boxed {
                    format!("struct {}_node {{ int64_t rc; int32_t tag; union {{", name)
                } else {
                    format!("struct {} {{ int32_t tag; union {{", name)
                };
                let mut any = false;
                for (i, (_, fs)) in vs.iter().enumerate() {
                    if fs.is_empty() {
                        continue;
                    }
                    any = true;
                    let _ = write!(def, " struct {{");
                    for (k, ft) in fs.iter().enumerate() {
                        let c = self.cty(ft);
                        let _ = write!(def, " {} f{};", c, k);
                    }
                    let _ = write!(def, " }} v{};", i);
                }
                if !any {
                    def.push_str(" char _dummy;");
                }
                def.push_str(" } u; };\n");
                if boxed {
                    self.enum_defs.push_str(&def);
                } else {
                    // by value: defined in order with the structs that contain it
                    self.struct_defs.push_str(&def);
                }
                self.gen_helpers(t, &name);
                name
            }
            _ => unreachable!(),
        }
    }

    /// `Vt_<trait>`: the vtable layout of a trait, one function pointer per method.
    fn vt_type(&mut self, k: &str) -> String {
        let name = format!("Vt_{}", k.replace('.', "_"));
        if !self.vt_types.insert(k.to_string()) {
            return name;
        }
        let ms = self.p.trait_sigs.get(k).cloned().unwrap_or_default();
        let mut fields = String::new();
        for (i, (_, ps, r)) in ms.iter().enumerate() {
            let rc = self.cty(r);
            let mut pcs = vec!["void *".to_string()];
            for p in ps {
                pcs.push(self.cty(p));
            }
            let _ = write!(fields, " {} (*m{})({});", rc, i, pcs.join(", "));
        }
        if ms.is_empty() {
            fields.push_str(" int unused;");
        }
        if k == "Show" {
            // set for `Str`: an element of a collection is shown quoted
            fields.push_str(" int quoted;");
        }
        let _ = writeln!(
            self.helper_protos,
            "typedef struct {{{} }} {};",
            fields, name
        );
        name
    }

    /// A call through the vtable of the trait object `d` (a C lvalue of type `PgDyn`).
    fn dyn_call(&mut self, k: &str, m: &str, d: &str, args: &[String]) -> String {
        let vt = self.vt_type(k);
        let ms = self.p.trait_sigs.get(k).cloned().unwrap_or_default();
        let i = ms
            .iter()
            .position(|(n, _, _)| n == m)
            .unwrap_or_else(|| panic!("no method {} in trait {}", m, k));
        let mut a = vec![format!("pg_box_val({}.box)", d)];
        a.extend(args.iter().cloned());
        format!("(({}*){}.vt)->m{}({})", vt, d, i, a.join(", "))
    }

    /// The vtable of trait `k` for the concrete type `t`, with a wrapper per method.
    fn vtable(&mut self, k: &str, t: &Ty) -> String {
        let vt = self.vt_type(k);
        let name = format!("vt_{}_{}", k.replace('.', "_"), mangle(t));
        if !self.vtables.insert(name.clone()) {
            return name;
        }
        let ms = self.p.trait_sigs.get(k).cloned().unwrap_or_default();
        let tc = self.cty(t);
        let tq = trait_qname(k);
        let mut entries = Vec::new();
        for (i, (m, ps, r)) in ms.iter().enumerate() {
            let w = format!("{}_m{}", name, i);
            let rc = self.cty(r);
            let mut params = vec!["void *self_".to_string()];
            let mut codes = vec![format!("(*({}*)self_)", tc)];
            for (j, p) in ps.iter().enumerate() {
                let pc = self.cty(p);
                params.push(format!("{} a{}", pc, j));
                codes.push(format!("a{}", j));
            }
            // generate the body in a scratch buffer
            let saved_lines = std::mem::take(&mut self.lines);
            let saved_indent = self.indent;
            self.indent = 1;
            let call = self.trait_call(&format!("{}.{}", tq, m), std::slice::from_ref(t), &codes);
            let body = std::mem::replace(&mut self.lines, saved_lines);
            self.indent = saved_indent;
            let _ = writeln!(
                self.helper_protos,
                "static {} {}({});",
                rc,
                w,
                params.join(", ")
            );
            let _ = writeln!(
                self.helpers,
                "static {} {}({}) {{\n{}\n    return {};\n}}",
                rc,
                w,
                params.join(", "),
                body.join("\n"),
                call
            );
            entries.push(w);
        }
        if entries.is_empty() {
            entries.push("0".into());
        }
        if k == "Show" {
            entries.push(if *t == Ty::Str { "1" } else { "0" }.into());
        }
        let _ = writeln!(self.helper_protos, "static const {} {};", vt, name);
        let _ = writeln!(
            self.helpers,
            "static const {} {} = {{ {} }};",
            vt,
            name,
            entries.join(", ")
        );
        name
    }

    fn desc(&mut self, t: &Ty) -> String {
        let name = format!("desc_{}", mangle(t));
        if self.descs.insert(t.clone()) {
            let c = self.cty(t);
            if self.managed(t) {
                let m = mangle(t);
                let rt = self.retain_stmt("*(".to_string() + &c + "*)p", t).unwrap();
                let rl = self.release_stmt("*(".to_string() + &c + "*)p", t).unwrap();
                let _ = writeln!(self.helper_protos, "static const PgTypeDesc {};", name);
                let _ = writeln!(
                    self.helpers,
                    "static void rtp_{m}(void *p) {{ {rt}; }}\nstatic void rlp_{m}(void *p) {{ {rl}; }}\nstatic const PgTypeDesc {name} = {{ sizeof({c}), rtp_{m}, rlp_{m} }};"
                );
            } else {
                let _ = writeln!(self.helper_protos, "static const PgTypeDesc {};", name);
                let _ = writeln!(
                    self.helpers,
                    "static const PgTypeDesc {} = {{ sizeof({}), NULL, NULL }};",
                    name, c
                );
            }
        }
        name
    }

    fn retain_stmt(&mut self, code: String, t: &Ty) -> Option<String> {
        if !self.managed(t) {
            return None;
        }
        Some(match t {
            Ty::Str => format!("pg_str_retain({})", code),
            Ty::Array(_) => format!("pg_arr_retain({})", code),
            Ty::Fn(..) => format!("pg_fn_retain({})", code),
            Ty::Dyn(_) => format!("pg_dyn_retain({})", code),
            _ => {
                self.cty(t);
                format!("rt_{}({})", mangle(t), code)
            }
        })
    }

    fn release_stmt(&mut self, code: String, t: &Ty) -> Option<String> {
        if !self.managed(t) {
            return None;
        }
        Some(match t {
            Ty::Str => format!("pg_str_release({})", code),
            Ty::Array(_) => format!("pg_arr_release({})", code),
            Ty::Fn(..) => format!("pg_fn_release({})", code),
            Ty::Dyn(_) => format!("pg_dyn_release({})", code),
            _ => {
                self.cty(t);
                format!("rl_{}({})", mangle(t), code)
            }
        })
    }

    /// C expression computing `a == b` for type t.
    fn eq_expr(&mut self, a: &str, b: &str, t: &Ty) -> String {
        match t {
            Ty::Int | Ty::IntN(_) | Ty::Float | Ty::Bool => format!("({} == {})", a, b),
            Ty::Unit | Ty::Never | Ty::Io => "true".into(),
            Ty::Str => format!("pg_str_eq({}, {})", a, b),
            Ty::Fn(..) => "false".into(),
            // trait objects are not `Eq`; array helpers still need an expression
            Ty::Dyn(_) => format!("(({}).box == ({}).box)", a, b),
            _ => {
                if let Some(f) = self.user_impl("Eq", t, "eq") {
                    return format!("{}({}, {})", f, a, b);
                }
                // a type with `Ord` but no `Eq` compares with `cmp`; Option and Result keep
                // structural equality, so a NaN inside is unequal as `==` on Float is
                let structural =
                    matches!(t, Ty::Adt(n, _) if n == "std.Option" || n == "std.Result");
                if !structural {
                    if let Some(f) = self.user_impl("Ord", t, "cmp") {
                        return format!("({}({}, {}) == 0)", f, a, b);
                    }
                }
                self.cty(t);
                self.ensure_array_helpers(t);
                format!("eq_{}({}, {})", mangle(t), a, b)
            }
        }
    }

    /// The C function implementing `impl trait_key for t`, if the program has one.
    fn user_impl(&mut self, trait_key: &str, t: &Ty, method: &str) -> Option<String> {
        let k = ty_key(t)?;
        if !self.impl_applies(trait_key, t) {
            return None;
        }
        let fq = self.p.methods.get(&(k, method.to_string()))?.clone();
        let targs = match t {
            Ty::Adt(_, a) => a.clone(),
            _ => vec![],
        };
        Some(self.request_fn(&fq, &targs))
    }

    /// Whether `impl Trait for T` exists and its type parameters' bounds hold for `t`'s
    /// arguments (`impl Ord for Option[T: Ord]` does not apply to `Option[Json]`).
    fn impl_applies(&self, trait_key: &str, t: &Ty) -> bool {
        let Some(k) = ty_key(t) else { return false };
        let Some(bounds) = self.p.trait_impls.get(&(trait_key.to_string(), k)) else {
            return false;
        };
        let args = match t {
            Ty::Adt(_, a) => a.as_slice(),
            _ => &[],
        };
        bounds
            .iter()
            .zip(args)
            .all(|(bs, a)| bs.iter().all(|b| self.satisfies(a, b)))
    }

    /// The checker's `satisfies`, for the concrete types code is generated for.
    fn satisfies(&self, t: &Ty, bound: &str) -> bool {
        if self.impl_applies(bound, t) || (bound == "Eq" && self.impl_applies("Ord", t)) {
            return true;
        }
        if bound == "Hash" && (self.impl_applies("Eq", t) || self.impl_applies("Ord", t)) {
            return false;
        }
        match bound {
            "Ord" => match t {
                Ty::Int | Ty::IntN(_) | Ty::Float | Ty::Str | Ty::Bool | Ty::Unit => true,
                Ty::Array(e) => self.satisfies(e, bound),
                Ty::Tuple(ts) => ts.iter().all(|t| self.satisfies(t, bound)),
                _ => false,
            },
            "Eq" | "Show" | "Hash" => true,
            _ => false,
        }
    }

    /// `static int cmp_<m>(T a, T b)` returning -1, 0 or 1, for any ordered type.
    fn cmp_fn(&mut self, t: &Ty) -> String {
        let m = mangle(t);
        let name = format!("cmp_{}", m);
        if !self.cmp_done.insert(t.clone()) {
            return name;
        }
        let c = self.cty(t);
        let _ = writeln!(
            self.helper_protos,
            "static int {name}({c} a, {c} b);\nstatic int cmpv_{m}(const void *a, const void *b);"
        );
        let body = match t {
            Ty::Int | Ty::IntN(_) | Ty::Bool => "return (a > b) - (a < b);".to_string(),
            Ty::Float => "return pg_fcmp(a, b);".to_string(),
            Ty::Unit | Ty::Never | Ty::Io => "(void)a; (void)b; return 0;".to_string(),
            Ty::Str => "int c = pg_str_cmp(a, b); return (c > 0) - (c < 0);".to_string(),
            Ty::Array(e) => {
                let e = (**e).clone();
                let ec = self.cty(&e);
                let ce = self.cmp_fn(&e);
                format!(
                    "int64_t n = a->len < b->len ? a->len : b->len; for (int64_t i = 0; i < n; i++) {{ int c = {ce}((({ec}*)a->data)[i], (({ec}*)b->data)[i]); if (c) return c; }} return (a->len > b->len) - (a->len < b->len);"
                )
            }
            Ty::Tuple(ts) => {
                let mut b = String::new();
                for (i, ft) in ts.clone().iter().enumerate() {
                    let cf = self.cmp_fn(ft);
                    let _ = write!(
                        b,
                        "{{ int c = {}(a._{}, b._{}); if (c) return c; }} ",
                        cf, i, i
                    );
                }
                b.push_str("return 0;");
                b
            }
            _ => match self.user_impl("Ord", t, "cmp") {
                Some(f) => format!("int64_t c = {}(a, b); return (c > 0) - (c < 0);", f),
                None => panic!("type {} is not ordered", t),
            },
        };
        let _ = writeln!(
            self.helpers,
            "static int {name}({c} a, {c} b) {{ {body} }}\nstatic int cmpv_{m}(const void *a, const void *b) {{ return {name}(*({c} const *)a, *({c} const *)b); }}"
        );
        name
    }

    /// `static int64_t hash_<m>(T v)`, consistent with `==`.
    fn hash_fn(&mut self, t: &Ty) -> String {
        let m = mangle(t);
        let name = format!("hash_{}", m);
        if !self.hash_done.insert(t.clone()) {
            return name;
        }
        let c = self.cty(t);
        let _ = writeln!(self.helper_protos, "static int64_t {name}({c} v);");
        let body = match t {
            Ty::Int => "return pg_hash_mix((uint64_t)v);".to_string(),
            Ty::IntN(_) => "return pg_hash_mix((uint64_t)(int64_t)v);".to_string(),
            Ty::Bool => "return pg_hash_mix(v ? 1 : 2);".to_string(),
            Ty::Float => {
                "if (v == 0.0) v = 0.0; uint64_t u; memcpy(&u, &v, 8); return pg_hash_mix(u);"
                    .to_string()
            }
            Ty::Unit | Ty::Never | Ty::Io => "(void)v; return 0;".to_string(),
            Ty::Str => "return pg_str_hash(v);".to_string(),
            Ty::Dyn(k) => {
                let call = self.dyn_call(k, "hash", "v", &[]);
                format!("return {};", call)
            }
            Ty::Array(e) => {
                let e = (**e).clone();
                let ec = self.cty(&e);
                let he = self.hash_fn(&e);
                format!(
                    "uint64_t h = pg_hash_mix((uint64_t)v->len); for (int64_t i = 0; i < v->len; i++) h = pg_hash_combine(h, {he}((({ec}*)v->data)[i])); return (int64_t)h;"
                )
            }
            Ty::Tuple(ts) => {
                let mut b = String::from("uint64_t h = 7; ");
                for (i, ft) in ts.clone().iter().enumerate() {
                    let hf = self.hash_fn(ft);
                    let _ = write!(b, "h = pg_hash_combine(h, {}(v._{})); ", hf, i);
                }
                b.push_str("return (int64_t)h;");
                b
            }
            Ty::Adt(n, args) => {
                if let Some(f) = self.user_impl("Hash", t, "hash") {
                    format!("return {}(v);", f)
                } else if self.p.structs.contains_key(n) {
                    let fields = self.struct_fields(n, args);
                    let mut b = String::from("uint64_t h = 11; ");
                    for (f, ft) in &fields {
                        let hf = self.hash_fn(ft);
                        let _ = write!(b, "h = pg_hash_combine(h, {}(v.f_{})); ", hf, f);
                    }
                    b.push_str("return (int64_t)h;");
                    b
                } else {
                    let vs = self.enum_variants(n, args);
                    let ar = self.enum_arrow(t);
                    let mut b = format!(
                        "uint64_t h = pg_hash_mix((uint64_t)v{ar}tag + 13); switch (v{ar}tag) {{"
                    );
                    for (i, (_, fs)) in vs.iter().enumerate() {
                        if fs.is_empty() {
                            continue;
                        }
                        let _ = write!(b, " case {}:", i);
                        for (k, ft) in fs.iter().enumerate() {
                            let hf = self.hash_fn(ft);
                            let _ = write!(
                                b,
                                " h = pg_hash_combine(h, {}(v{}u.v{}.f{}));",
                                hf, ar, i, k
                            );
                        }
                        b.push_str(" break;");
                    }
                    b.push_str(" } return (int64_t)h;");
                    b
                }
            }
            Ty::Fn(..) => "(void)v; return 0;".to_string(),
            Ty::Param(_) | Ty::Var(_) => unreachable!(),
        };
        let _ = writeln!(self.helpers, "static int64_t {name}({c} v) {{ {body} }}");
        name
    }

    /// Statement appending the textual form of `v` (type t) to buffer `buf` (a PgBuf*).
    fn show_call(&mut self, buf: &str, v: &str, t: &Ty, top: bool) -> String {
        match t {
            Ty::Int => format!("pg_show_Int({}, {})", buf, v),
            Ty::IntN(_) => format!("pg_show_Int({}, (int64_t)({}))", buf, v),
            Ty::Float => format!("pg_show_Float({}, {})", buf, v),
            Ty::Bool => format!("pg_show_Bool({}, {})", buf, v),
            Ty::Unit | Ty::Never => format!("pg_show_Unit({}, {})", buf, v),
            Ty::Io => format!("pg_buf_cstr({}, \"<io>\")", buf),
            Ty::Str => {
                if top {
                    format!("pg_buf_str({}, {})", buf, v)
                } else {
                    format!("pg_show_Str_quoted({}, {})", buf, v)
                }
            }
            Ty::Fn(..) => format!("pg_buf_cstr({}, \"<fn>\")", buf),
            Ty::Dyn(k) => {
                if k != "Show" {
                    return format!("pg_buf_cstr({}, \"<dyn {}>\")", buf, k);
                }
                let call = self.dyn_call(k, "show", "d_", &[]);
                if !top {
                    // an element of a collection: a string is quoted, as a plain `Str` is
                    let vt = self.vt_type(k);
                    return format!(
                        "do {{ PgDyn d_ = {}; PgStr *s_ = {}; if ((({}*)d_.vt)->quoted) pg_show_Str_quoted({}, s_); else pg_buf_str({}, s_); pg_str_release(s_); }} while (0)",
                        v, call, vt, buf, buf
                    );
                }
                format!(
                    "do {{ PgDyn d_ = {}; PgStr *s_ = {}; pg_buf_str({}, s_); pg_str_release(s_); }} while (0)",
                    v, call, buf
                )
            }
            _ => {
                if let Some(f) = self.user_impl("Show", t, "show") {
                    return format!(
                        "do {{ PgStr *s_ = {}({}); pg_buf_str({}, s_); pg_str_release(s_); }} while (0)",
                        f, v, buf
                    );
                }
                self.cty(t);
                self.ensure_array_helpers(t);
                format!("sh_{}({}, {})", mangle(t), buf, v)
            }
        }
    }

    fn ensure_array_helpers(&mut self, t: &Ty) {
        if let Ty::Array(e) = t {
            let key = Ty::Tuple(vec![Ty::Array(e.clone()), Ty::Never, Ty::Never]); // sentinel key
            if self.types.contains_key(&key) {
                return;
            }
            self.types.insert(key, String::new());
            let e = (**e).clone();
            let ec = self.cty(&e);
            let m = mangle(t);
            let eq = self
                .eq_expr("((xa*)a->data)[i]", "((xa*)b->data)[i]", &e)
                .replace("xa", &ec);
            let sh = self.show_call("b", &format!("(({}*)a->data)[i]", ec), &e, false);
            let _ = writeln!(
                self.helper_protos,
                "static bool eq_{m}(PgArr *a, PgArr *b);\nstatic void sh_{m}(PgBuf *b, PgArr *a);"
            );
            let _ = writeln!(
                self.helpers,
                "static bool eq_{m}(PgArr *a, PgArr *b) {{ if (a->len != b->len) return false; for (int64_t i = 0; i < a->len; i++) if (!{eq}) return false; return true; }}\nstatic void sh_{m}(PgBuf *b, PgArr *a) {{ pg_buf_cstr(b, \"[\"); for (int64_t i = 0; i < a->len; i++) {{ if (i) pg_buf_cstr(b, \", \"); {sh}; }} pg_buf_cstr(b, \"]\"); }}"
            );
        }
    }

    fn gen_helpers(&mut self, t: &Ty, name: &str) {
        let m = mangle(t);
        match t {
            Ty::Tuple(_) | Ty::Adt(..) if !matches!(t, Ty::Adt(n, _) if self.p.enums.contains_key(n)) =>
            {
                // struct or tuple, passed by value
                let (fields, display, is_tuple): (Vec<(String, Ty)>, String, bool) = match t {
                    Ty::Tuple(ts) => (
                        ts.iter()
                            .enumerate()
                            .map(|(i, t)| (format!("_{}", i), t.clone()))
                            .collect(),
                        String::new(),
                        true,
                    ),
                    Ty::Adt(n, args) => (
                        self.struct_fields(n, args)
                            .into_iter()
                            .map(|(f, t)| (format!("f_{}", f), t))
                            .collect(),
                        crate::check::short_name(n),
                        false,
                    ),
                    _ => unreachable!(),
                };
                let managed = self.managed(t);
                if managed {
                    let mut rt = String::new();
                    let mut rl = String::new();
                    for (f, ft) in &fields {
                        if let Some(s) = self.retain_stmt(format!("v.{}", f), ft) {
                            let _ = write!(rt, " {};", s);
                        }
                        if let Some(s) = self.release_stmt(format!("v.{}", f), ft) {
                            let _ = write!(rl, " {};", s);
                        }
                    }
                    let _ = writeln!(
                        self.helper_protos,
                        "static void rt_{m}({name} v);\nstatic void rl_{m}({name} v);"
                    );
                    let _ = writeln!(
                        self.helpers,
                        "static void rt_{m}({name} v) {{{rt} }}\nstatic void rl_{m}({name} v) {{{rl} }}"
                    );
                }
                let mut eq = String::from("true");
                for (f, ft) in &fields {
                    let e = self.eq_expr(&format!("a.{}", f), &format!("b.{}", f), ft);
                    eq = format!("{} && {}", eq, e);
                }
                let mut sh = String::new();
                if is_tuple {
                    sh.push_str("pg_buf_cstr(b, \"(\");");
                    for (i, (f, ft)) in fields.iter().enumerate() {
                        if i > 0 {
                            sh.push_str(" pg_buf_cstr(b, \", \");");
                        }
                        let s = self.show_call("b", &format!("v.{}", f), ft, false);
                        let _ = write!(sh, " {};", s);
                    }
                    sh.push_str(" pg_buf_cstr(b, \")\");");
                } else {
                    let _ = write!(sh, "pg_buf_cstr(b, \"{} {{\");", c_escape(&display));
                    for (i, (f, ft)) in fields.iter().enumerate() {
                        let s = self.show_call("b", &format!("v.{}", f), ft, false);
                        let _ = write!(
                            sh,
                            " pg_buf_cstr(b, \"{}{}: \"); {};",
                            if i > 0 { ", " } else { " " },
                            &f[2..],
                            s
                        );
                    }
                    sh.push_str(if fields.is_empty() {
                        " pg_buf_cstr(b, \"}\");"
                    } else {
                        " pg_buf_cstr(b, \" }\");"
                    });
                }
                let _ = writeln!(
                    self.helper_protos,
                    "static bool eq_{m}({name} a, {name} b);\nstatic void sh_{m}(PgBuf *b, {name} v);"
                );
                let _ = writeln!(
                    self.helpers,
                    "static bool eq_{m}({name} a, {name} b) {{ (void)a; (void)b; return {eq}; }}\nstatic void sh_{m}(PgBuf *b, {name} v) {{ (void)v; {sh} }}"
                );
            }
            Ty::Adt(n, args) => {
                let vs = self.enum_variants(n, args);
                let boxed = self.boxed(t);
                let managed = self.managed(t);
                let ar = if boxed { "->" } else { "." };
                let mut rt_cases = String::new();
                let mut rl_cases = String::new();
                let mut eq_cases = String::new();
                let mut sh_cases = String::new();
                for (i, (vname, fs)) in vs.iter().enumerate() {
                    let mut rel = String::new();
                    let mut ret = String::new();
                    let mut eqc = String::from("true");
                    let mut shc = format!("pg_buf_cstr(b, \"{}\");", c_escape(vname));
                    if !fs.is_empty() {
                        shc.push_str(" pg_buf_cstr(b, \"(\");");
                    }
                    for (k, ft) in fs.iter().enumerate() {
                        if let Some(s) = self.release_stmt(format!("x{}u.v{}.f{}", ar, i, k), ft) {
                            let _ = write!(rel, " {};", s);
                        }
                        if let Some(s) = self.retain_stmt(format!("x.u.v{}.f{}", i, k), ft) {
                            let _ = write!(ret, " {};", s);
                        }
                        let e = self.eq_expr(
                            &format!("a{}u.v{}.f{}", ar, i, k),
                            &format!("b{}u.v{}.f{}", ar, i, k),
                            ft,
                        );
                        eqc = format!("{} && {}", eqc, e);
                        if k > 0 {
                            shc.push_str(" pg_buf_cstr(b, \", \");");
                        }
                        let s = self.show_call("b", &format!("v{}u.v{}.f{}", ar, i, k), ft, false);
                        let _ = write!(shc, " {};", s);
                    }
                    if !fs.is_empty() {
                        shc.push_str(" pg_buf_cstr(b, \")\");");
                    }
                    let _ = write!(rl_cases, " case {}:{} break;", i, rel);
                    if !ret.is_empty() {
                        let _ = write!(rt_cases, " case {}:{} break;", i, ret);
                    }
                    let _ = write!(eq_cases, " case {}: return {};", i, eqc);
                    let _ = write!(sh_cases, " case {}: {} break;", i, shc);
                    // constructor / static instance
                    if !boxed {
                        let mut params = Vec::new();
                        let mut assigns = String::new();
                        for (k, ft) in fs.iter().enumerate() {
                            let c = self.cty(ft);
                            params.push(format!("{} a{}", c, k));
                            let _ = write!(assigns, " x.u.v{}.f{} = a{};", i, k, k);
                        }
                        let ps = if params.is_empty() {
                            "void".to_string()
                        } else {
                            params.join(", ")
                        };
                        let _ =
                            writeln!(self.helper_protos, "static inline {name} mk_{m}_{i}({ps});");
                        let _ = writeln!(
                            self.helpers,
                            "static inline {name} mk_{m}_{i}({ps}) {{ {name} x = {{ .tag = {i} }};{assigns} return x; }}"
                        );
                    } else if fs.is_empty() {
                        let _ = writeln!(
                            self.globals,
                            "static struct {name}_node inst_{m}_{i} = {{ -1, {i} }};"
                        );
                    } else {
                        let mut params = Vec::new();
                        let mut assigns = String::new();
                        for (k, ft) in fs.iter().enumerate() {
                            let c = self.cty(ft);
                            params.push(format!("{} a{}", c, k));
                            let _ = write!(assigns, " x->u.v{}.f{} = a{};", i, k, k);
                        }
                        let ps = params.join(", ");
                        let _ = writeln!(
                            self.helper_protos,
                            "static {name} mk_{m}_{i}({ps});\nstatic {name} re_{m}_{i}({name} x, {ps});"
                        );
                        let _ = writeln!(
                            self.helpers,
                            "static {name} re_{m}_{i}({name} x, {ps}) {{ rf_{m}(x); x->tag = {i};{assigns} return x; }}"
                        );
                        let _ = writeln!(
                            self.helpers,
                            "static {name} mk_{m}_{i}({ps}) {{ {name} x = pg_node_alloc(sizeof(struct {name}_node)); x->rc = 1; x->tag = {i};{assigns} return x; }}"
                        );
                    }
                }
                if !boxed && managed {
                    // by value: retain / release the payload of the current variant
                    let _ = writeln!(
                        self.helper_protos,
                        "static void rt_{m}({name} x);\nstatic void rl_{m}({name} x);"
                    );
                    let _ = writeln!(
                        self.helpers,
                        "static void rt_{m}({name} x) {{ switch (x.tag) {{{rt_cases} }} }}\nstatic void rl_{m}({name} x) {{ switch (x.tag) {{{rl_cases} }} }}"
                    );
                }
                if !boxed {
                    let _ = writeln!(
                        self.helper_protos,
                        "static bool eq_{m}({name} a, {name} b);\nstatic void sh_{m}(PgBuf *b, {name} v);"
                    );
                    let _ = writeln!(
                        self.helpers,
                        "static bool eq_{m}({name} a, {name} b) {{ if (a.tag != b.tag) return false; switch (a.tag) {{{eq_cases} }} return false; }}\nstatic void sh_{m}(PgBuf *b, {name} v) {{ switch (v.tag) {{{sh_cases} }} }}"
                    );
                    return;
                }
                // a shared node equals itself, unless it can hold a NaN somewhere
                let same = if self.may_hold_float(t, &mut HashSet::new()) {
                    ""
                } else {
                    "if (a == b) return true; "
                };
                let _ = writeln!(
                    self.helper_protos,
                    "static inline void rt_{m}({name} x);\nstatic inline void rl_{m}({name} x);\nstatic void rd_{m}({name} x);\nstatic void rf_{m}({name} x);\nstatic bool eq_{m}({name} a, {name} b);\nstatic void sh_{m}(PgBuf *b, {name} v);"
                );
                let _ = writeln!(
                    self.helpers,
                    "static inline void rt_{m}({name} x) {{ if (x->rc >= 0) PG_INC(x->rc); }}\nstatic void rf_{m}({name} x) {{ switch (x->tag) {{{rl_cases} }} }}\nstatic PG_COLD void rd_{m}({name} x) {{ rf_{m}(x); pg_node_free(x, sizeof(struct {name}_node)); }}\nstatic inline void rl_{m}({name} x) {{ if (x && x->rc > 0 && PG_DEC(x->rc) == 0) rd_{m}(x); }}\nstatic bool eq_{m}({name} a, {name} b) {{ {same}if (a->tag != b->tag) return false; switch (a->tag) {{{eq_cases} }} return false; }}\nstatic void sh_{m}(PgBuf *b, {name} v) {{ switch (v->tag) {{{sh_cases} }} }}"
                );
            }
            _ => {}
        }
    }

    // ================================================================= emission helpers

    fn emit(&mut self, s: impl AsRef<str>) {
        let line = format!("{}{}", "    ".repeat(self.indent), s.as_ref());
        self.lines.push(line);
    }

    fn fresh(&mut self) -> String {
        self.tmp += 1;
        format!("t{}", self.tmp)
    }

    fn lit(&mut self, s: &str) -> String {
        if let Some(n) = self.lits.get(s) {
            return format!("((PgStr*)&{})", n);
        }
        // named by content, so that names stay put when other literals come and go
        let mut h: u64 = 0xcbf29ce484222325;
        for b in s.bytes() {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
        let mut n = format!("lit_{:x}", h);
        while self.lits.values().any(|v| *v == n) {
            n.push('_');
        }
        let _ = writeln!(
            self.globals,
            "static struct {{ int64_t rc; int64_t len; int64_t cap; char d[{}]; }} {} = {{ -1, {}, {}, \"{}\" }};",
            s.len() + 1,
            n,
            s.len(),
            s.len() + 1,
            c_escape(s)
        );
        self.lits.insert(s.to_string(), n.clone());
        format!("((PgStr*)&{})", n)
    }

    /// Make a value owned (retaining borrowed managed values); returns code of an owned value.
    fn own(&mut self, v: Val, t: &Ty) -> String {
        if v.owned || !self.managed(t) {
            return v.code;
        }
        let c = self.cty(t);
        let tmp = self.fresh();
        if self.move_cands.remove(&v.code) {
            // last use of an owned local: take its reference and leave the local empty
            self.emit(format!(
                "{} {} = {}; {} = ({}){{0}};",
                c, tmp, v.code, v.code, c
            ));
            return tmp;
        }
        self.emit(format!("{} {} = {};", c, tmp, v.code));
        let r = self.retain_stmt(tmp.clone(), t).unwrap();
        self.emit(format!("{};", r));
        tmp
    }

    fn drop_val(&mut self, v: &Val, t: &Ty) {
        if v.owned {
            if let Some(s) = self.release_stmt(v.code.clone(), t) {
                self.emit(format!("{};", s));
            }
        }
    }

    /// Store an owned value in a fresh temporary (so it is evaluated exactly once).
    fn materialize(&mut self, code: String, t: &Ty) -> String {
        if Self::is_unitlike(t) {
            self.emit(format!("{};", code));
            return "0".into();
        }
        let c = self.cty(t);
        let tmp = self.fresh();
        self.emit(format!("{} {} = {};", c, tmp, code));
        tmp
    }

    fn local_code(&self, id: LocalId) -> String {
        match self.locals[id].as_ref().expect("local not yet declared") {
            LKind::Owned(c) | LKind::Borrowed(c) => c.clone(),
            LKind::Inout(c) => format!("(*{})", c),
            LKind::Capture(c) => c.clone(),
        }
    }

    fn release_live_from(&mut self, from: usize) {
        let temps: Vec<(String, Ty)> = self.live[from..].iter().rev().cloned().collect();
        for (c, t) in temps {
            if let Some(s) = self.release_stmt(c, &t) {
                self.emit(format!("{};", s));
            }
        }
    }

    /// Release everything owned by the function before an early `return`.
    fn release_all(&mut self) {
        self.release_live_from(0);
        self.release_scopes_from(0);
    }

    fn release_scopes_from(&mut self, from: usize) {
        let mut stmts = Vec::new();
        for sc in self.scopes[from..].iter().rev() {
            for (c, t) in sc.iter().rev() {
                stmts.push((c.clone(), t.clone()));
            }
        }
        for (c, t) in stmts {
            if let Some(s) = self.release_stmt(c, &t) {
                self.emit(format!("{};", s));
            }
        }
    }

    // ================================================================= functions

    fn gen_fn(&mut self, name: &str, targs: &[Ty], cname: &str) {
        let f = self
            .p
            .fns
            .get(name)
            .unwrap_or_else(|| panic!("missing function {}", name))
            .clone();
        self.subst = f
            .type_params
            .iter()
            .cloned()
            .zip(targs.iter().cloned())
            .collect();
        self.lines.clear();
        self.tmp = 0;
        self.indent = 1;
        self.ixc.clear();
        self.ixc_pending.clear();
        self.ixc_log.clear();
        self.locals = vec![None; f.locals.len()];
        self.uniq.clear();
        self.pinned.clear();
        self.cur_fn = name.to_string();
        self.local_tys = f.locals.iter().map(|l| l.ty.subst(&self.subst)).collect();
        self.local_names = f
            .locals
            .iter()
            .enumerate()
            .map(|(id, l)| {
                let ok = !l.name.is_empty()
                    && l.name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || c == '_')
                    && !l.name.starts_with(|c: char| c.is_ascii_digit());
                if ok {
                    format!("{}_{}", l.name, id)
                } else {
                    format!("l{}", id)
                }
            })
            .collect();
        self.hidden = f
            .locals
            .iter()
            .map(|l| l.name.starts_with("$t") || l.name == "$base")
            .collect();
        self.scopes = vec![vec![]];
        self.live.clear();
        self.loop_marks.clear();
        self.ret_ty = self.sub(&f.ret);
        let ret_c = self.cty(&self.ret_ty.clone());
        let mut params = Vec::new();
        if f.is_lambda {
            params.push("PgEnv *env_".to_string());
        }
        self.cur_moves = self.moves.get(name).cloned().unwrap_or_default();
        self.cur_cursors = self.cursors.get(name).cloned().unwrap_or_default();
        self.cur_restores = self.restores.get(name).cloned().unwrap_or_default();
        self.move_cands.clear();
        let bmask = self.variants.get(cname).copied().unwrap_or(0);
        if bmask != 0 {
            let mut o = self.owned_params.clone();
            if let Some(v) = o.get_mut(name) {
                for (k, b) in v.iter_mut().enumerate() {
                    if bmask >> k & 1 == 1 {
                        *b = false;
                    }
                }
            }
            self.cur_cursors = crate::lastuse::cursors(self.p, name, &f, &o).0;
        }
        for (k, &pid) in f.params.iter().enumerate() {
            let l = &f.locals[pid];
            let t = self.local_tys[pid].clone();
            let c = self.cty(&t);
            let pname = format!("p{}_{}", pid, l.name);
            if l.inout {
                params.push(format!("{} *{}", c, pname));
                self.locals[pid] = Some(LKind::Inout(pname));
            } else if self.param_owned(name, k) && bmask >> k & 1 == 0 {
                params.push(format!("{} {}", c, pname));
                if self.managed(&t) {
                    self.scopes[0].push((pname.clone(), t.clone()));
                }
                self.locals[pid] = Some(LKind::Owned(pname));
            } else {
                params.push(format!("{} {}", c, pname));
                self.locals[pid] = Some(LKind::Borrowed(pname));
                if !l.mutable {
                    self.pinned.insert(pid);
                }
            }
        }
        let params_s = if params.is_empty() {
            "void".to_string()
        } else {
            params.join(", ")
        };
        // contracts proved at compile time need no run-time check
        let mut f = f;
        if self.p.requires_static.contains(name) {
            f.requires.clear();
        }
        if self.p.ensures_static.contains(name) {
            f.ensures.clear();
        }
        let has_contracts =
            self.opts.contracts && (!f.requires.is_empty() || !f.ensures.is_empty());
        let body_name = if has_contracts {
            format!("{}__impl", cname)
        } else {
            cname.to_string()
        };
        if f.is_lambda {
            // env struct and capture access
            let env_t = format!("Env_{}", cname);
            self.env_type = env_t.clone();
            let mut def = format!("typedef struct {{ PgEnv h;");
            let mut drop = String::new();
            for (k, &cid) in f.captures.iter().enumerate() {
                let t = self.local_tys[cid].clone();
                let c = self.cty(&t);
                let _ = write!(def, " {} c{};", c, k);
                if let Some(s) = self.release_stmt(format!("e->c{}", k), &t) {
                    let _ = write!(drop, " {};", s);
                }
                self.locals[cid] = Some(LKind::Capture(format!("(({}*)env_)->c{}", env_t, k)));
            }
            def.push_str(&format!(" }} {};\n", env_t));
            self.env_defs.push_str(&def);
            let _ = writeln!(self.helper_protos, "static void drop_{env_t}(PgEnv *pe);");
            let _ = writeln!(
                self.helpers,
                "static void drop_{env_t}(PgEnv *pe) {{ {env_t} *e = ({env_t}*)pe; (void)e;{drop} free(pe); }}"
            );
        }
        let _ = writeln!(
            self.fn_protos,
            "static {} {}({});",
            ret_c, body_name, params_s
        );
        // body
        let body = f.body.clone();
        let rt = self.ret_ty.clone();
        self.in_frame = self.opts.trace;
        self.mark_line = (u32::MAX, 0);
        if self.in_frame {
            let file = self
                .p
                .file_names
                .get(f.span.file as usize)
                .cloned()
                .unwrap_or_default();
            let shown = if f.is_lambda {
                closure_name(&f.name, f.span.line)
            } else {
                name.to_string()
            };
            self.emit(format!(
                "PgFrame pg_fr = {{\"{}\", \"{}\", {}, pg_top}}; PG_FRAME_FENCE(); pg_top = &pg_fr;",
                c_escape(&shown),
                c_escape(&file),
                f.span.line
            ));
        }
        // inout parameters that preserve uniqueness (`uniqfn.rs`): their arrays are unique
        // on entry (the callers made them so) or are made unique here, once
        if self.opts.moves {
            for (k, &pid) in f.params.iter().enumerate() {
                let key = (name.to_string(), k);
                if !f.locals[pid].inout || !self.uniqfn.preserves.contains(&key) {
                    continue;
                }
                let Some(LKind::Inout(base)) = self.locals[pid].clone() else {
                    continue;
                };
                let t = self.local_tys[pid].clone();
                let assumed = self.uniqfn.assumes.contains(&key);
                for q in crate::uniqfn::array_paths(self.p, &t) {
                    if !assumed {
                        let ptr = self.field_ptr(base.clone(), &t, &q);
                        self.emit(format!("pg_arr_unique({});", ptr));
                    }
                    self.uniq.insert((pid, q));
                }
            }
        }
        // arrays the body writes element-wise more than once, and never shares: one
        // copy-on-write check at entry instead of one per write
        if crate::uniq::writes(&body) >= 2 {
            self.hoist_unique(crate::uniq::Loop {
                exprs: vec![],
                body: &body,
            });
        }
        let v = self.gen_block_inline(&body);
        if body.ty != Ty::Never {
            match v {
                Some(v) if !Self::is_unitlike(&rt) => {
                    let o = self.own(v, &rt);
                    let r = self.fresh();
                    self.emit(format!("{} {} = {};", ret_c, r, o));
                    self.release_scopes_from(0);
                    self.emit(format!("return {};", r));
                }
                Some(v) => {
                    let bt = self.sub(&body.ty);
                    self.discard_val(&v, &bt);
                    self.release_scopes_from(0);
                    self.emit("return 0;");
                }
                None => {
                    self.release_scopes_from(0);
                    self.emit("return 0;");
                }
            }
        }
        let mut out = String::new();
        let framed = self.in_frame;
        // in debug builds every C line gets the PG line it comes from: after a `#line`,
        // C would count on from it, putting the rest of a statement on later PG lines
        let mut cur = String::new();
        if framed {
            // the header and the frame push belong to the `fn` line
            let file = self
                .p
                .file_names
                .get(f.span.file as usize)
                .cloned()
                .unwrap_or_default();
            cur = format!("#line {} \"{}\"", f.span.line, c_escape(&file));
        }
        let mut marked = false;
        let mut put = |out: &mut String, line: &str| {
            let t = line.trim_start();
            if framed && t.starts_with("#line ") {
                cur = t.to_string();
                marked = true;
            } else if framed && !marked {
                out.push_str(&cur);
                out.push('\n');
            } else {
                marked = false;
            }
            out.push_str(line);
            out.push('\n');
            if framed && !t.starts_with("#line ") {
                marked = false;
            }
        };
        // small straight bodies are offered to the C compiler for inlining (`inline`
        // raises its size limits): a call's prologue and argument moves cost more than
        // such a body (accessors, `swap`, small arithmetic helpers)
        let small = !framed
            && self
                .lines
                .iter()
                .filter(|l| !matches!(l.trim(), "{" | "}" | "else" | "else {"))
                .count()
                <= 40
            && !self
                .lines
                .iter()
                .any(|l| l.contains("while (") || l.contains("for ("));
        let inl = if small { "inline " } else { "" };
        put(
            &mut out,
            &format!("static {}{} {}({}) {{", inl, ret_c, body_name, params_s),
        );
        self.in_frame = false;
        for l in &self.lines {
            for phys in l.split('\n') {
                if framed && phys.trim_start().starts_with("return") {
                    let ind = &phys[..phys.len() - phys.trim_start().len()];
                    put(
                        &mut out,
                        &format!(
                            "{}pg_top = pg_fr.prev; PG_FRAME_FENCE(); {}",
                            ind,
                            phys.trim_start()
                        ),
                    );
                } else {
                    put(&mut out, phys);
                }
            }
        }
        out.push_str("}\n");
        if framed {
            // what follows is not PG code: keep a debugger from placing it on PG lines
            out.push_str("#line 1 \"<generated>\"\n");
        }
        out.push('\n');
        self.bodies.push_str(&out);
        self.parts.push((body_name.clone(), out));

        if has_contracts {
            self.lines.clear();
            self.scopes = vec![vec![]];
            // with preconditions, the checks take the caller's location: direct calls pass
            // it to `NAME__at`; `NAME` itself (for function values) passes NULL, and the
            // clause's own location is used
            let at = !f.requires.is_empty() && !f.is_lambda;
            for r in &f.requires {
                self.gen_contract_at(r, "precondition", at.then_some(name));
            }
            let args: Vec<String> = f
                .params
                .iter()
                .map(|&pid| match self.locals[pid].clone().unwrap() {
                    LKind::Inout(c) | LKind::Borrowed(c) | LKind::Owned(c) | LKind::Capture(c) => c,
                })
                .collect();
            let call = format!("{}({})", body_name, args.join(", "));
            if let Some(rid) = f.result_local {
                self.emit(format!("{} result_ = {};", ret_c, call));
                self.locals[rid] = Some(LKind::Borrowed("result_".into()));
                // the function's frame is back while its postcondition is checked, so a
                // failure's trace starts at the function
                let traced = self.opts.trace && !f.ensures.is_empty();
                if traced {
                    let file = self
                        .p
                        .file_names
                        .get(f.span.file as usize)
                        .cloned()
                        .unwrap_or_default();
                    let shown = if f.is_lambda {
                        closure_name(&f.name, f.span.line)
                    } else {
                        name.to_string()
                    };
                    self.emit(format!(
                        "PgFrame pg_fr = {{\"{}\", \"{}\", {}, pg_top}}; PG_FRAME_FENCE(); pg_top = &pg_fr;",
                        c_escape(&shown),
                        c_escape(&file),
                        f.ensures[0].span.line
                    ));
                }
                for e in &f.ensures {
                    self.gen_contract(e, "postcondition");
                }
                if traced {
                    self.emit("pg_top = pg_fr.prev; PG_FRAME_FENCE();");
                }
                self.emit("return result_;");
            } else {
                self.emit(format!("return {};", call));
            }
            let (checked, checked_params) = if at {
                let ps = if f.params.is_empty() {
                    "const char *pg_at".to_string()
                } else {
                    format!("{}, const char *pg_at", params_s)
                };
                (format!("{}__at", cname), ps)
            } else {
                (cname.to_string(), params_s.clone())
            };
            let _ = writeln!(
                self.fn_protos,
                "static {} {}({});",
                ret_c, checked, checked_params
            );
            let mut out = format!("static {} {}({}) {{\n", ret_c, checked, checked_params);
            for l in &self.lines {
                out.push_str(l);
                out.push('\n');
            }
            out.push_str("}\n\n");
            self.bodies.push_str(&out);
            self.parts.push((checked.clone(), out));
            if at {
                let mut fwd: Vec<String> = args.clone();
                fwd.push("NULL".into());
                let _ = writeln!(self.fn_protos, "static {} {}({});", ret_c, cname, params_s);
                let out = format!(
                    "static {} {}({}) {{\n    return {}({});\n}}\n\n",
                    ret_c,
                    cname,
                    params_s,
                    checked,
                    fwd.join(", ")
                );
                self.bodies.push_str(&out);
                self.parts.push((cname.to_string(), out));
            }
        }
    }

    /// Whether direct calls to `func` pass their location to `NAME__at` (it checks
    /// preconditions at run time).
    fn checks_at_call(&self, func: &str) -> bool {
        self.opts.contracts
            && !self.p.requires_static.contains(func)
            && self
                .p
                .fns
                .get(func)
                .is_some_and(|f| !f.is_lambda && !f.requires.is_empty())
    }

    /// A run-time check of a loop invariant, unless it was proved statically.
    fn gen_invariant(&mut self, e: &TExpr) {
        let TExprKind::Assert(c, text) = &e.kind else {
            return;
        };
        if self
            .p
            .invariants_static
            .contains(&(e.span.file, e.span.line, e.span.col))
        {
            return;
        }
        self.no_moves += 1;
        let v = self.gen_expr(c);
        self.no_moves -= 1;
        let msg = format!(
            "loop invariant violated: {}",
            text.strip_prefix("invariant ").unwrap_or(text)
        );
        let loc = self.loc(e.span);
        self.emit(format!(
            "if (!({})) pg_panic(\"{}\", {});",
            v.code,
            c_escape(&msg),
            loc
        ));
    }

    fn gen_contract(&mut self, e: &TExpr, kind: &str) {
        self.gen_contract_at(e, kind, None);
    }

    /// With `caller` (the function's name), the panic is placed at `pg_at`, the call's
    /// location, when it is not NULL, and the message names where the clause is.
    fn gen_contract_at(&mut self, e: &TExpr, kind: &str, caller: Option<&str>) {
        let (cond, text) = match &e.kind {
            TExprKind::Assert(c, t) => ((**c).clone(), t.clone()),
            _ => (e.clone(), String::from("condition")),
        };
        let v = self.gen_expr(&cond);
        let loc = self.loc(e.span);
        let (msg, at) = match caller {
            Some(f) => (
                format!(
                    "{} violated: {} (required by `{}` at {})",
                    kind,
                    text,
                    f,
                    self.loc_text(e.span)
                ),
                format!("(pg_at ? pg_at : {})", loc),
            ),
            None => (format!("{} violated: {}", kind, text), loc),
        };
        self.emit(format!(
            "if (!({})) pg_panic(\"{}\", {});",
            v.code,
            c_escape(&msg),
            at
        ));
    }

    // ================================================================= blocks and statements

    /// Generate a block's statements in the current C scope (caller manages braces);
    /// returns the tail value (if any). Locals declared are released by the caller's scope.
    fn gen_block_inline(&mut self, b: &TBlock) -> Option<Val> {
        let slots0 = self.taken_slots.len();
        let v = self.gen_block_inline_(b);
        self.taken_slots.truncate(slots0);
        v
    }

    fn gen_block_inline_(&mut self, b: &TBlock) -> Option<Val> {
        // checks made in this block hold after it only if it always runs: the caller's
        // set comes back, less what the block invalidated
        let saved = self.ixc.clone();
        let log0 = self.ixc_log.len();
        let v = self.gen_block_stmts(b);
        if self.sub(&b.ty) == Ty::Never && !breaks(b) {
            // the block leaves the function (or panics): what it changed is not seen by
            // anything after it
            self.ixc_log.truncate(log0);
        }
        self.ixc = self.ixc_survivors(saved, log0);
        v
    }

    /// `saved`, less the checks that the changes logged since `log0` invalidate.
    fn ixc_survivors(&self, saved: Vec<IxcKey>, log0: usize) -> Vec<IxcKey> {
        let ev = &self.ixc_log[log0..];
        saved
            .into_iter()
            .filter(|k| !ev.iter().any(|(r, f)| ixc_hits(k, *r, f)))
            .collect()
    }

    /// An array's length or an index variable may have changed: `root` and the field
    /// path `fields` name the place written (or moved, or passed `inout`).
    fn ixc_invalidate(&mut self, p: &TPlace) {
        let mut fields = vec![];
        for el in &p.path {
            match el {
                PlaceElem::Field(i) => fields.push(*i),
                // an element or tuple part: no checked array is reached only by fields
                // under it
                _ => return,
            }
        }
        let r = p.root;
        self.ixc.retain(|k| !ixc_hits(k, r, &fields));
        self.ixc_pending.retain(|k| !ixc_hits(k, r, &fields));
        self.ixc_log.push((r, fields));
    }

    /// The C `for` of `for v in lo..hi` (or `..=`) and its body.
    #[allow(clippy::too_many_arguments)]
    fn gen_range_loop(
        &mut self,
        v: &str,
        lt: &str,
        ht: &str,
        inclusive: bool,
        inv: &[TExpr],
        body: &TBlock,
        lo: &TExpr,
        hi: &TExpr,
    ) {
        if inclusive {
            let done = self.fresh();
            self.emit(format!(
                        "for (int64_t {v} = {lt}, {done} = ({lt} > {ht}); !{done}; {done} = ({v} == {ht}), {v} += !{done}) {{"
                    ));
        } else {
            self.emit(format!("for (int64_t {v} = {lt}; {v} < {ht}; {v}++) {{"));
        }
        let head = self.lines.len() - 1;
        self.indent += 1;
        for i in inv {
            self.gen_invariant(i);
        }
        self.loop_marks.push((self.scopes.len(), self.live.len()));
        self.gen_block_scoped(body, None);
        self.loop_marks.pop();
        self.indent -= 1;
        self.emit("}");
        // a loop of a few rounds known at compile time, with a small body, is
        // unrolled in optimized builds: the counter becomes a constant in each
        // copy, so indexes fold and the loop's branch goes
        let trips = match (&lo.kind, &hi.kind) {
            (TExprKind::Int(a), TExprKind::Int(b)) => b
                .checked_sub(*a)
                .and_then(|d| d.checked_add(inclusive as i64)),
            _ => None,
        };
        if let Some(n) = trips.filter(|n| (2..=8).contains(n))
            && !self.opts.trace
            && inv.is_empty()
            && self.lines.len() - head <= 40
        {
            self.lines
                .insert(head, format!("_Pragma(\"GCC unroll {n}\")"));
        }
    }

    /// In the fast copy of a versioned loop: the offset of `idx`, when `root.fields[idx]`
    /// is one of the sites checked before the loop.
    fn vfast_match(&self, root: LocalId, fields: &[usize], idx: &TExpr) -> Option<VOff> {
        self.vfast.iter().find_map(|(r, f, var, off)| {
            (*r == root && f == fields && vmatch(idx, *var).as_ref() == Some(off))
                .then(|| off.clone())
        })
    }

    /// `vfast_match` for an index expression `base[idx]`.
    fn vfast_site(&self, base: &TExpr, idx: &TExpr) -> Option<VOff> {
        if self.vfast.is_empty() {
            return None;
        }
        let pl = expr_place(base)?;
        let f = fields_only(&pl)?;
        self.vfast_match(pl.root, &f, idx)
    }

    /// C code of an index checked before the loop: the loop variable plus or minus its
    /// offset, with no overflow check (the check covered the first and last values).
    fn vfast_index(&mut self, idx: &TExpr, _off: &VOff) -> String {
        match &idx.kind {
            TExprKind::Binary(op, l, r) => {
                let lc = self.gen_expr(l).code;
                let rc = self.gen_expr(r).code;
                let o = if *op == BinOp::Sub { "-" } else { "+" };
                format!("({lc} {o} {rc})")
            }
            _ => self.gen_expr(idx).code,
        }
    }

    /// Loop versioning: the index sites of an innermost `for v in lo..hi` loop whose bounds
    /// can be checked once before it. A site is `a[v]`, `a[v + k]`, `a[v - k]` or
    /// `a[v + w]`, `a[v - w]`, with `a` a variable or a field path of one whose length the
    /// body cannot change (element writes are fine) and `w` a local the body does not write.
    /// The loop is then generated twice: an unchecked copy, run when every site is in
    /// bounds for the first and last rounds, and the ordinary one otherwise.
    fn version_plan(&self, var: LocalId, body: &TBlock) -> Vec<(VKey, TPlace)> {
        if self.opts.trace {
            return vec![];
        }
        use std::cell::RefCell;
        let nested = RefCell::new(false);
        let mut size = 0usize;
        // writes: (root, fields before the first non-field, whether an index follows)
        let writes: RefCell<Vec<(LocalId, Vec<usize>, bool)>> = RefCell::new(vec![]);
        // locals declared in the body: not yet bound before the loop
        let declared: RefCell<Vec<LocalId>> = RefCell::new(vec![]);
        let sites: RefCell<Vec<(VKey, TPlace)>> = RefCell::new(vec![]);
        fn write_of(p: &TPlace) -> (LocalId, Vec<usize>, bool) {
            let mut f = vec![];
            for el in &p.path {
                match el {
                    PlaceElem::Field(i) => f.push(*i),
                    PlaceElem::Index(_) => return (p.root, f, true),
                    PlaceElem::TupleField(_) => return (p.root, f, false),
                }
            }
            (p.root, f, false)
        }
        let site = |base: TPlace, idx: &TExpr| {
            if let (Some(off), Some(f)) = (vmatch(idx, var), fields_only(&base)) {
                let key = (base.root, f, var, off);
                let mut sites = sites.borrow_mut();
                if !sites.iter().any(|(k, _)| *k == key) {
                    sites.push((key, base));
                }
            }
        };
        walk_block(
            body,
            &mut |e| {
                size += 1;
                match &e.kind {
                    TExprKind::Match(_, arms) => {
                        for a in arms {
                            crate::lastuse::pat_binds(&a.pat, &mut declared.borrow_mut());
                        }
                    }
                    TExprKind::Quant { var: q, .. } => declared.borrow_mut().push(*q),
                    TExprKind::Index(base, idx) => {
                        if let Some(pl) = expr_place(base) {
                            site(pl, idx);
                        }
                    }
                    TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => {
                        for a in args {
                            if let Some(p) = &a.inout {
                                writes.borrow_mut().push(write_of(p));
                            }
                        }
                    }
                    _ => {}
                }
            },
            &mut |st| match st {
                TStmt::While(..) | TStmt::ForRange { .. } | TStmt::ForArray { .. } => {
                    *nested.borrow_mut() = true
                }
                TStmt::Let(id, _) => declared.borrow_mut().push(*id),
                TStmt::Assign(p, _) => {
                    writes.borrow_mut().push(write_of(p));
                    // `a[v + k] = x`: the first index after fields is a site too
                    let mut f = 0;
                    while let Some(PlaceElem::Field(_)) = p.path.get(f) {
                        f += 1;
                    }
                    if let Some(PlaceElem::Index(ix)) = p.path.get(f) {
                        let base = TPlace {
                            root: p.root,
                            path: p.path[..f].to_vec(),
                            ty: p.ty.clone(),
                            span: p.span,
                        };
                        site(base, ix);
                    }
                }
                _ => {}
            },
        );
        if *nested.borrow() || size > 400 {
            return vec![];
        }
        let writes = writes.into_inner();
        let declared = declared.into_inner();
        let mut sites = sites.into_inner();
        sites.retain(|((root, f, _, off), _)| {
            // an element write (`a[i] = x`, `a[i].push(x)`) keeps every array's length;
            // a write or `inout` of a whole place changes those above and below it
            let len_kept = !writes.iter().any(|(r, g, elem)| {
                *r == *root && !*elem && (f.starts_with(g) || g.starts_with(f))
            });
            let off_kept = match off {
                VOff::Lit(_) => true,
                VOff::Local(w, _) => {
                    !writes.iter().any(|(r, _, _)| r == w)
                        && !declared.contains(w)
                        && self.locals[*w].is_some()
                }
            };
            len_kept
                && off_kept
                && !declared.contains(root)
                && self.locals[*root].is_some()
                && !writes.iter().any(|(r, _, _)| *r == var)
        });
        sites
    }

    /// The key of `base[idx]`, when `base` is a variable or its fields and `idx` a variable.
    fn ixc_key(base: &TExpr, idx: &TExpr) -> Option<IxcKey> {
        let TExprKind::Local(i) = &idx.kind else {
            return None;
        };
        let pl = expr_place(base)?;
        let mut fields = vec![];
        for el in &pl.path {
            match el {
                PlaceElem::Field(f) => fields.push(*f),
                _ => return None,
            }
        }
        Some((pl.root, fields, *i))
    }

    /// Whether `k` was checked; if not, it is being checked now.
    fn ixc_checked(&mut self, k: IxcKey) -> bool {
        if self.ixc.contains(&k) {
            return true;
        }
        if !self.ixc_pending.contains(&k) {
            self.ixc_pending.push(k);
        }
        false
    }

    fn gen_block_stmts(&mut self, b: &TBlock) -> Option<Val> {
        // variables declared in this block are released right after their last mention
        // (not at the end of the block), so their memory can be used again sooner
        let early = self.opts.moves && self.no_moves == 0 && b.stmts.len() > 1;
        let depth = self.scopes.len();
        let start = self.scopes.last().map_or(0, |sc| sc.len());
        let (later, captured) = if early {
            later_mentions(b)
        } else {
            (vec![], HashSet::new())
        };
        for (k, s) in b.stmts.iter().enumerate() {
            let outer = std::mem::take(&mut self.ixc_pending);
            self.gen_block_stmt(b, k, s);
            let mine = std::mem::replace(&mut self.ixc_pending, outer);
            if straight_stmt(s) {
                for key in mine {
                    if !self.ixc.contains(&key) {
                        self.ixc.push(key);
                    }
                }
            }
            if early && depth > 0 && self.scopes.len() == depth && k + 1 < b.stmts.len() {
                self.release_dead(depth - 1, start, &later[k + 1], &captured);
            }
        }
        if let Some(t) = &b.tail {
            self.mark(t.span);
        }
        let v = b.tail.as_ref().map(|t| self.gen_expr(t));
        if let Some(t) = &b.tail {
            self.remark(t.span);
        }
        v
    }

    /// Release the variables declared in scope `d` (from entry `start` on) that nothing
    /// in `later` mentions. A borrowed cursor may point into any of them, so none is
    /// released while one is still mentioned; a variable a closure captures is kept.
    fn release_dead(
        &mut self,
        d: usize,
        start: usize,
        later: &HashSet<LocalId>,
        captured: &HashSet<LocalId>,
    ) {
        if later.iter().any(|i| self.cur_cursors.contains(i)) {
            return;
        }
        let mut i = start;
        while i < self.scopes[d].len() {
            let (c, t) = self.scopes[d][i].clone();
            let id = (0..self.locals.len())
                .find(|&j| matches!(&self.locals[j], Some(LKind::Owned(n)) if *n == c));
            let ok = matches!(t, Ty::Str | Ty::Array(_) | Ty::Adt(..) | Ty::Tuple(_))
                && id.is_some_and(|id| {
                    !later.contains(&id)
                        && !captured.contains(&id)
                        && !self.lazy_rest.contains_key(&id)
                        && !self.pinned.contains(&id)
                        && !self.cur_cursors.contains(&id)
                });
            if ok && let Some(r) = self.release_stmt(c.clone(), &t) {
                self.emit(format!("{};", r));
                self.scopes[d].remove(i);
                continue;
            }
            i += 1;
        }
    }

    fn gen_block_stmt(&mut self, b: &TBlock, k: usize, s: &TStmt) {
        {
            if let TStmt::Let(id, e) = s
                && let Some(place) = self.takeable(*id, e, &b.stmts[k + 1..])
            {
                self.mark(e.span);
                self.gen_take(*id, &place);
                return;
            }
            if let TStmt::Let(id, e) = s
                && let Some(call) = self.map_take(e, &b.stmts[k + 1..], b.tail.as_deref())
            {
                self.mark(e.span);
                self.gen_stmt(&TStmt::Let(*id, call));
                return;
            }
            let sp = match s {
                TStmt::Let(_, e) | TStmt::Assign(_, e) | TStmt::Expr(e) | TStmt::While(e, _) => {
                    Some(e.span)
                }
                TStmt::ForRange { lo, .. } => Some(lo.span),
                TStmt::ForArray { arr, .. } => Some(arr.span),
                TStmt::Return(_, sp) => Some(*sp),
                TStmt::Break | TStmt::Continue => None,
            };
            if let Some(sp) = sp {
                self.mark(sp);
            }
            self.gen_stmt(s);
            if let Some(sp) = sp {
                self.remark(sp);
            }
        }
    }

    /// After a statement whose branches or body marked lines of their own: the code that
    /// follows it (releases, the function's return) belongs to the statement's line, which
    /// ran, not to the last line of its last branch, which may not have (coverage counted
    /// an `else` branch as run because the return after it carried its line).
    fn remark(&mut self, sp: Span) {
        if !self.opts.trace || !self.in_frame || sp.line == 0 {
            return;
        }
        if self.mark_line == (sp.file, sp.line) {
            return;
        }
        self.mark_line = (sp.file, sp.line);
        let f = self
            .p
            .file_names
            .get(sp.file as usize)
            .cloned()
            .unwrap_or_default();
        self.emit(format!("#line {} \"{}\"", sp.line, c_escape(&f)));
    }

    /// Debug builds: map the C that follows to its PG line, for debuggers and stack traces.
    fn mark(&mut self, sp: Span) {
        if !self.opts.trace || !self.in_frame || sp.line == 0 {
            return;
        }
        if self.mark_line == (sp.file, sp.line) {
            return;
        }
        self.mark_line = (sp.file, sp.line);
        let f = self
            .p
            .file_names
            .get(sp.file as usize)
            .cloned()
            .unwrap_or_default();
        self.emit(format!("#line {} \"{}\"", sp.line, c_escape(&f)));
        self.emit(format!("pg_fr.line = {};", sp.line));
    }

    /// Generate a block as a C compound statement; if `dest` is given and the block
    /// yields a value, it is moved (owned) into `dest`.
    /// A value nobody uses. It can still carry a check (`pg_add_i`, a bounds check, a
    /// conversion) that must panic, so it is evaluated; C leaves out what has no effect.
    fn discard_val(&mut self, v: &Val, t: &Ty) {
        if !v.owned && v.code.contains('(') {
            self.emit(format!("(void)({});", v.code));
        }
        self.drop_val(v, t);
    }

    /// `var b = P` (P a field or element of a local, read here) followed in the same block
    /// by `P = v`, with nothing in between that reads or writes P's root variable, changes
    /// an index variable of P or leaves the block: the value is *moved* out of P (P keeps
    /// an empty placeholder that is never read), so `b` is unique and changing it does not
    /// copy it. A panic in between unwinds every frame that could see P.
    fn takeable(&mut self, id: LocalId, e: &TExpr, rest: &[TStmt]) -> Option<TPlace> {
        if !self.opts.moves {
            return None;
        }
        let t = self.local_tys[id].clone();
        if !matches!(t, Ty::Str | Ty::Array(_) | Ty::Adt(..)) || !self.managed(&t) {
            return None;
        }
        let place = expr_place(e)?;
        if place.path.is_empty() {
            return None;
        }
        // only a variable of this function or an `inout` parameter (never a borrowed
        // value or a capture: their storage is shared with others)
        if !matches!(
            self.locals.get(place.root).cloned().flatten(),
            Some(LKind::Owned(_) | LKind::Inout(_))
        ) {
            return None;
        }
        let ix_vars = self.place_ix_vars(&place)?;
        for (j, st) in rest.iter().enumerate() {
            if let TStmt::Assign(p2, v) = st
                && same_tplace(p2, &place)
            {
                let between = &rest[..j];
                let root: HashSet<LocalId> = [place.root].into_iter().collect();
                return (!stmts_mention(between, &root)
                    && !stmts_write(between, &ix_vars)
                    && !stmts_exit(between)
                    && !stmts_mention(std::slice::from_ref(&TStmt::Expr(v.clone())), &root))
                .then_some(place);
            }
        }
        None
    }

    /// The variables of a place's index expressions; `None` unless every index is a pure
    /// expression of variables and constants (evaluated again where the place is written).
    fn place_ix_vars(&self, place: &TPlace) -> Option<HashSet<LocalId>> {
        let mut vars = HashSet::new();
        for el in &place.path {
            if let PlaceElem::Index(i) = el {
                if !pure_ix(i) {
                    return None;
                }
                let mut ids = vec![];
                walk_expr(
                    i,
                    &mut |e| {
                        if let TExprKind::Local(id) = &e.kind {
                            ids.push(*id);
                        }
                    },
                    &mut |_| {},
                );
                vars.extend(ids);
            }
        }
        Some(vars)
    }

    /// A `match` on a place (`match h.opt { ... }`) whose arms each either write the place
    /// before anything else reads or writes its root (see `takeable`), or bind nothing:
    /// the scrutinee is moved out of the place, and the second kind of arm puts it back
    /// first. Gives, per arm, whether it puts the value back.
    /// A `match` on an array read from a place, whose arms bind no variable or are
    /// `[x, ..rest]` with `rest` stored back into the place (see `lazy_rest_ok`) on a path
    /// where nothing before the store mentions the place's root or changes its indexes:
    /// the array may be read in place, without a reference.
    fn lazy_borrow(&mut self, s: &TExpr, arms: &[TArm], st: &Ty) -> bool {
        if !self.opts.moves
            || self.no_moves != 0
            || !matches!(st, Ty::Array(_))
            || arms.iter().any(|a| a.guard.is_some())
        {
            return false;
        }
        let Some(place) = expr_place(s) else {
            return false;
        };
        if !matches!(
            self.locals.get(place.root).cloned().flatten(),
            Some(LKind::Owned(_) | LKind::Inout(_))
        ) {
            return false;
        }
        let Some(ix) = self.place_ix_vars(&place) else {
            return false;
        };
        let root: HashSet<LocalId> = [place.root].into_iter().collect();
        let managed_el = matches!(st, Ty::Array(e) if self.managed(e));
        let mut any = false;
        for a in arms {
            match &a.pat {
                TPat::Slice(pre, Some(Some(r)), suf)
                    if suf.is_empty()
                        && !pre.is_empty()
                        && pre.iter().all(|p| {
                            let mut ids = vec![];
                            Self::pat_ids(p, &mut ids);
                            matches!(p, TPat::Bind(_) | TPat::Wild | TPat::Str(_))
                                || (ids.is_empty() && !managed_el)
                        }) =>
                {
                    if !lazy_rest_ok(&a.body, *r, &place) {
                        return false;
                    }
                    let is_store = |st: &TStmt| {
                        matches!(st, TStmt::Assign(p, v) if same_tplace(p, &place)
                            && matches!(v.kind, TExprKind::Local(x) if x == *r))
                    };
                    if !clean_store_expr(&a.body, &is_store, &root, &ix) {
                        return false;
                    }
                    any = true;
                }
                p => {
                    let mut ids = vec![];
                    Self::pat_ids(p, &mut ids);
                    if !ids.is_empty() {
                        return false;
                    }
                }
            }
        }
        any
    }

    fn place_restore(&mut self, s: &TExpr, arms: &[TArm]) -> Option<(TPlace, Vec<bool>)> {
        if !self.opts.moves || self.no_moves != 0 || arms.iter().any(|a| a.guard.is_some()) {
            return None;
        }
        let st = self.sub(&s.ty);
        if !matches!(st, Ty::Str | Ty::Array(_) | Ty::Adt(..)) || !self.managed(&st) {
            return None;
        }
        let place = expr_place(s)?;
        if place.path.is_empty()
            || !matches!(
                self.locals.get(place.root).cloned().flatten(),
                Some(LKind::Owned(_) | LKind::Inout(_))
            )
        {
            return None;
        }
        let ix_vars = self.place_ix_vars(&place)?;
        let root: HashSet<LocalId> = [place.root].into_iter().collect();
        let mut live = vec![];
        for a in arms {
            let stores = match &a.body.kind {
                TExprKind::Block(b) => b.stmts.iter().enumerate().any(|(j, st)| {
                    matches!(st, TStmt::Assign(p2, v) if same_tplace(p2, &place)
                        && !stmts_mention(std::slice::from_ref(&TStmt::Expr(v.clone())), &root))
                        && !stmts_mention(&b.stmts[..j], &root)
                        && !stmts_write(&b.stmts[..j], &ix_vars)
                        && !stmts_exit(&b.stmts[..j])
                }),
                _ => false,
            };
            if !stores {
                let mut ids = vec![];
                Self::pat_ids(&a.pat, &mut ids);
                if !ids.is_empty() {
                    return None;
                }
            }
            live.push(!stores);
        }
        live.iter().any(|l| !l).then_some((place, live))
    }

    /// `var g = m.get_or(k, d)` followed in the same block by `m.set(k, v)`, with nothing in
    /// between that uses `m`, changes `k` or leaves the block: `m.take_or(k, d)` instead,
    /// which leaves `d` in the map in place of the value (the key keeps its place), so `g`
    /// is unique and changing it does not copy it. The map ends up the same.
    fn map_take(&mut self, e: &TExpr, rest: &[TStmt], tail: Option<&TExpr>) -> Option<TExpr> {
        if !self.opts.moves {
            return None;
        }
        let TExprKind::Call { func, targs, args } = &e.kind else {
            return None;
        };
        let prefix = func.strip_suffix(".get_or")?;
        let take = format!("{prefix}.take_or");

        if args.len() != 3 || args[0].inout.is_some() || !self.p.fns.contains_key(&take) {
            return None;
        }
        let t = self.sub(&e.ty);
        if !self.managed(&t) || !pure_ix(&args[1].expr) {
            return None;
        }
        let TExprKind::Local(m) = &args[0].expr.kind else {
            return None;
        };
        if !matches!(
            self.locals.get(*m).cloned().flatten(),
            Some(LKind::Owned(_) | LKind::Inout(_))
        ) {
            return None;
        }
        let mut key_vars = HashSet::new();
        walk_expr(
            &args[1].expr,
            &mut |x| {
                if let TExprKind::Local(id) = &x.kind {
                    key_vars.insert(*id);
                }
            },
            &mut |_| {},
        );
        let root: HashSet<LocalId> = [*m].into_iter().collect();
        let set = format!("{prefix}.set");
        // the block's last expression counts as a statement after the others
        let tail_stmt = tail.map(|t| TStmt::Expr(t.clone()));
        let all: Vec<&TStmt> = rest.iter().chain(tail_stmt.iter()).collect();
        for (j, st) in all.iter().enumerate() {
            let TStmt::Expr(TExpr {
                kind: TExprKind::Call {
                    func: f2, args: a2, ..
                },
                ..
            }) = st
            else {
                continue;
            };
            if *f2 != set
                || a2.len() != 3
                || !a2[0]
                    .inout
                    .as_ref()
                    .is_some_and(|p| p.root == *m && p.path.is_empty())
            {
                continue;
            }
            let between = &rest[..j.min(rest.len())];
            let ok = same_pure(&a2[1].expr, &args[1].expr)
                && !stmts_mention(between, &root)
                && !stmts_write(between, &key_vars)
                && !stmts_exit(between)
                && !stmts_mention(
                    std::slice::from_ref(&TStmt::Expr(a2[2].expr.clone())),
                    &root,
                );
            if !ok {
                return None;
            }
            let recv = &args[0].expr;
            let mut nargs = args.clone();
            nargs[0] = TArg {
                expr: recv.clone(),
                inout: Some(TPlace {
                    root: *m,
                    path: vec![],
                    ty: recv.ty.clone(),
                    span: recv.span,
                }),
            };
            return Some(TExpr {
                kind: TExprKind::Call {
                    func: take,
                    targs: targs.clone(),
                    args: nargs,
                },
                ty: e.ty.clone(),
                span: e.span,
            });
        }
        None
    }

    /// Move the value of `place` into the new variable `id` (see `takeable`).
    fn gen_take(&mut self, id: LocalId, place: &TPlace) {
        let t = self.local_tys[id].clone();
        let c = self.cty(&t);
        let ptr = self.place_ptr(place);
        let p = self.fresh();
        let name = self.local_names[id].clone();
        self.emit(format!("{c} *{p} = {ptr};"));
        self.emit(format!("{c} {name} = *{p}; *{p} = ({c}){{0}};"));
        self.ixc_invalidate(place);
        self.locals[id] = Some(LKind::Owned(name.clone()));
        self.scopes.last_mut().unwrap().push((name, t));
        self.taken_slots.push((place.clone(), p));
    }

    fn gen_block_scoped(&mut self, b: &TBlock, dest: Option<&str>) {
        self.emit("{");
        self.indent += 1;
        self.scopes.push(vec![]);
        let v = self.gen_block_inline(b);
        let bt = self.sub(&b.ty);
        if let Some(v) = v {
            let tail_ty = self.sub(&b.tail.as_ref().unwrap().ty);
            if tail_ty != Ty::Never {
                match dest {
                    Some(d) if !Self::is_unitlike(&bt) => {
                        let o = self.own(v, &bt);
                        self.emit(format!("{} = {};", d, o));
                    }
                    _ => self.discard_val(&v, &tail_ty),
                }
            }
        }
        let n = self.scopes.len() - 1;
        if !matches!(bt, Ty::Never) {
            self.release_scopes_from(n);
        }
        self.scopes.pop();
        self.indent -= 1;
        self.emit("}");
    }

    fn gen_stmt(&mut self, s: &TStmt) {
        // a pending move belongs to the statement whose read made it: one left over by a
        // read that did not consume the value (`"{x}"`) must not turn a later copy of the
        // local into a move
        self.move_cands.clear();
        match s {
            // a loop's condition and body run again after the body: no check made
            // before it holds there
            TStmt::While(..) | TStmt::ForRange { .. } | TStmt::ForArray { .. } => {
                let saved = std::mem::take(&mut self.ixc);
                let log0 = self.ixc_log.len();
                self.gen_stmt_(s);
                self.ixc = self.ixc_survivors(saved, log0);
            }
            TStmt::Assign(place, _) => {
                self.gen_stmt_(s);
                self.ixc_invalidate(place);
            }
            _ => self.gen_stmt_(s),
        }
    }

    fn gen_stmt_(&mut self, s: &TStmt) {
        match s {
            TStmt::Let(id, e) if self.cur_cursors.contains(id) => {
                // a borrowed cursor: a plain copy of the pointer, never counted
                let t = self.local_tys[*id].clone();
                let v = self.gen_expr(e);
                let c = self.cty(&t);
                let name = self.local_names[*id].clone();
                self.emit(format!("{} {} = {};", c, name, v.code));
                self.locals[*id] = Some(LKind::Borrowed(name));
            }
            TStmt::Assign(place, e)
                if place.path.is_empty() && self.cur_cursors.contains(&place.root) =>
            {
                let v = self.gen_expr(e);
                let name = self.local_code(place.root);
                self.emit(format!("{} = {};", name, v.code));
            }
            TStmt::Let(id, e) => {
                let t = self.local_tys[*id].clone();
                let v = self.gen_expr(e);
                if e.ty == Ty::Never {
                    return;
                }
                let o = self.own(v, &t);
                let c = self.cty(&t);
                let name = self.local_names[*id].clone();
                self.emit(format!("{} {} = {};", c, name, o));
                self.locals[*id] = Some(LKind::Owned(name.clone()));
                if self.managed(&t) {
                    self.scopes.last_mut().unwrap().push((name, t));
                }
            }
            TStmt::Assign(place, e) if matches!(&e.kind, TExprKind::Local(id) if self.lazy_rest.contains_key(id)) =>
            {
                let TExprKind::Local(id) = &e.kind else {
                    unreachable!()
                };
                let (sv, k, et, lb) = self.lazy_rest[id].clone();
                let t = self.sub(&place.ty);
                let ptr = match self
                    .taken_slots
                    .iter()
                    .rposition(|(p, _)| same_tplace(p, place))
                {
                    Some(i) => self.taken_slots.remove(i).1,
                    None => self.place_ptr(place),
                };
                let ec = self.cty(&et);
                let mut drop_front = String::new();
                for i in 0..k {
                    if let Some(r) = self.release_stmt(format!("(({ec}*)({sv})->data)[{i}]"), &et) {
                        drop_front.push_str(&format!("{r}; "));
                    }
                }
                let pp = self.fresh();
                let nv = self.fresh();
                let rel = self.release_stmt(format!("*{pp}"), &t).unwrap();
                // the place still holds the array and only the scrutinee shares it: the
                // front elements leave it in place; a unique scrutinee gives its buffer;
                // otherwise `rest` is a copy
                self.emit(format!("PgArr **{pp} = {ptr};"));
                if lb {
                    // borrowed: nothing touched the place since the array was read from it
                    self.emit(format!(
                        "if (PG_GET({sv}->rc) == 1) {{ {drop_front}pg_arr_drop_front_sz({sv}, {k}, sizeof({ec})); }}"
                    ));
                    self.emit(format!(
                        "else {{ PgArr *{nv} = pg_arr_slice({sv}, {k}, ({sv})->len, \"\"); {rel}; *{pp} = {nv}; }}"
                    ));
                    return;
                }
                self.emit(format!(
                    "if (*{pp} == {sv} && PG_GET({sv}->rc) == 2) {{ {drop_front}pg_arr_drop_front_sz({sv}, {k}, sizeof({ec})); pg_arr_release({sv}); {sv} = NULL; }}"
                ));
                self.emit(format!(
                    "else {{ PgArr *{nv}; if (PG_GET({sv}->rc) == 1) {{ {drop_front}{nv} = pg_arr_drop_front_sz({sv}, {k}, sizeof({ec})); {sv} = NULL; }} else {nv} = pg_arr_slice({sv}, {k}, ({sv})->len, \"\"); {rel}; *{pp} = {nv}; }}"
                ));
            }
            TStmt::Assign(place, e)
                if self.opts.moves
                    && matches!(&e.kind, TExprKind::Array(xs) if xs.len() <= 8)
                    && !self.taken_slots.iter().any(|(p, _)| same_tplace(p, place)) =>
            {
                // `xs = [a, b]`: an array that nothing else holds keeps its buffer (its old
                // elements are released), as a constructor reuses a freed cell
                let TExprKind::Array(xs) = &e.kind else {
                    unreachable!()
                };
                let t = self.sub(&place.ty);
                let et = match &t {
                    Ty::Array(e) => (**e).clone(),
                    _ => unreachable!(),
                };
                let ec = self.cty(&et);
                let d = self.desc(&et);
                let mut tmps = vec![];
                for x in xs {
                    let v = self.gen_expr(x);
                    let o = self.own(v, &et);
                    let tmp = self.fresh();
                    self.emit(format!("{ec} {tmp} = {o};"));
                    if self.managed(&et) {
                        self.live.push((tmp.clone(), et.clone()));
                    }
                    tmps.push(tmp);
                }
                let ptr = self.place_ptr(place);
                if self.managed(&et) {
                    self.live.truncate(self.live.len() - tmps.len());
                }
                let k = tmps.len();
                let pp = self.fresh();
                let i = self.fresh();
                self.emit(format!("PgArr **{pp} = {ptr};"));
                self.emit(format!(
                    "if (*{pp} && PG_GET((*{pp})->rc) == 1 && (*{pp})->cap >= {k} && (*{pp})->cap <= 64) {{"
                ));
                if let Some(r) = self.release_stmt(format!("(({ec}*)(*{pp})->data)[{i}]"), &et) {
                    self.emit(format!(
                        "    for (int64_t {i} = 0; {i} < (*{pp})->len; {i}++) {r};"
                    ));
                }
                self.emit(format!("    (*{pp})->len = {k};"));
                for (j, tmp) in tmps.iter().enumerate() {
                    self.emit(format!("    (({ec}*)(*{pp})->data)[{j}] = {tmp};"));
                }
                let n = self.fresh();
                let rel = self.release_stmt(format!("*{pp}"), &t).unwrap();
                self.emit(format!("}} else {{ PgArr *{n} = pg_arr_new(&{d}, {k});"));
                for tmp in &tmps {
                    self.emit(format!("    pg_arr_push(&{n}, &{tmp});"));
                }
                self.emit(format!("    {rel}; *{pp} = {n}; }}"));
            }
            TStmt::Assign(place, e) => {
                let t = self.sub(&place.ty);
                if t == Ty::Str
                    && let TExprKind::Binary(BinOp::Add, l, r) = &e.kind
                    && same_place(l, place)
                    && simple_operand(r)
                {
                    // `x = x + r`: the place gives its reference to `pg_str_append`, which
                    // grows the string in place when nothing else holds it
                    let rv = self.gen_expr(r);
                    let rt = self.materialize(rv.code.clone(), &Ty::Str);
                    let ptr = self.place_ptr(place);
                    let p = self.fresh();
                    self.emit(format!("PgStr **{p} = {ptr};"));
                    self.emit(format!("*{p} = pg_str_append(*{p}, {rt});"));
                    self.drop_val(
                        &Val {
                            code: rt,
                            owned: rv.owned,
                        },
                        &Ty::Str,
                    );
                    return;
                }
                if let Ty::Array(_) = &t
                    && let TExprKind::Binary(BinOp::Add, l, r) = &e.kind
                    && same_place(l, place)
                    && (simple_operand(r)
                        || matches!(&r.kind, TExprKind::Array(xs) if xs.iter().all(simple_operand)))
                {
                    // `xs = xs + r`: as for strings, the place gives its reference to
                    // `pg_arr_append`, which appends in place when nothing else holds it
                    let rv = self.gen_expr(r);
                    let rt = self.materialize(rv.code.clone(), &t);
                    let ptr = self.place_ptr(place);
                    let p = self.fresh();
                    self.emit(format!("PgArr **{p} = {ptr};"));
                    self.emit(format!("*{p} = pg_arr_append(*{p}, {rt});"));
                    self.drop_val(
                        &Val {
                            code: rt,
                            owned: rv.owned,
                        },
                        &t,
                    );
                    return;
                }
                if t == Ty::Int
                    && let TExprKind::Binary(op @ (BinOp::Add | BinOp::Sub), l, r) = &e.kind
                    && let TExprKind::Int(k) = r.kind
                    && same_place(l, place)
                    && k > -(1 << 31)
                    && k < (1 << 31)
                    && matches!(
                        self.locals.get(place.root).cloned().flatten(),
                        Some(LKind::Inout(_))
                    )
                    && place.path.is_empty()
                    && !(self.opts.contracts
                        && self.p.ops_static.contains(&(
                            self.cur_fn.clone(),
                            e.span.file,
                            e.span.line,
                            e.span.col,
                        )))
                {
                    // `x += k` on an `inout` integer: an add in memory and a jump on overflow
                    // (see `PG_ADD_MEM`). Not on a field: the compiler then assumes the asm
                    // may touch the whole struct and reloads its other fields.
                    let ptr = self.place_ptr(place);
                    let loc = self.loc(e.span);
                    let (k, msg) = if *op == BinOp::Add {
                        (k, "+")
                    } else {
                        (-k, "-")
                    };
                    self.emit(format!(
                        "PG_ADD_MEM({ptr}, INT64_C({k}), \"integer overflow in `{msg}`\", {loc});"
                    ));
                    return;
                }
                if matches!(&e.kind, TExprKind::Array(xs) if xs.is_empty())
                    && let Some(k) = self
                        .taken_slots
                        .iter()
                        .rposition(|(p, _)| same_tplace(p, place))
                    && let Some(sv) = self.slot_scr.get(&self.taken_slots[k].1).cloned()
                {
                    // `xs = []` into the slot its array was moved out of: the array, if
                    // nothing else holds it, goes back emptied (its buffer is kept)
                    let (_, ptr) = self.taken_slots.remove(k);
                    let et = match &t {
                        Ty::Array(e) => (**e).clone(),
                        _ => unreachable!(),
                    };
                    let ec = self.cty(&et);
                    let d = self.desc(&et);
                    let i = self.fresh();
                    self.emit(format!(
                        "if ({sv} && PG_GET({sv}->rc) == 1 && {sv}->cap + (int64_t)({sv}->off / sizeof({ec})) <= 64) {{"
                    ));
                    if let Some(r) = self.release_stmt(format!("(({ec}*)({sv})->data)[{i}]"), &et) {
                        self.emit(format!(
                            "    for (int64_t {i} = 0; {i} < {sv}->len; {i}++) {r};"
                        ));
                    }
                    self.emit(format!("    {sv}->len = 0; *{ptr} = {sv}; {sv} = NULL;"));
                    self.emit(format!("}} else *{ptr} = pg_arr_new(&{d}, 0);"));
                    return;
                }
                let v = self.gen_expr(e);
                if e.ty == Ty::Never {
                    return;
                }
                let o = self.own(v, &t);
                if let Some(k) = self
                    .taken_slots
                    .iter()
                    .rposition(|(p, _)| same_tplace(p, place))
                {
                    // the slot was emptied by a move out of it: fill it in place
                    let (_, ptr) = self.taken_slots.remove(k);
                    self.emit(format!("*{} = {};", ptr, o));
                    return;
                }
                let managed = self.managed(&t);
                if managed {
                    self.live.push((o.clone(), t.clone()));
                }
                let ptr = self.place_ptr(place);
                if managed {
                    self.live.pop();
                }
                if self.managed(&t) {
                    let c = self.cty(&t);
                    let p = self.fresh();
                    let old = self.fresh();
                    self.emit(format!("{} *{} = {};", c, p, ptr));
                    self.emit(format!("{} {} = *{};", c, old, p));
                    self.emit(format!("*{} = {};", p, o));
                    let r = self.release_stmt(old, &t).unwrap();
                    self.emit(format!("{};", r));
                } else {
                    self.emit(format!("*({}) = {};", ptr, o));
                }
            }
            TStmt::Expr(e) => {
                let v = self.gen_expr(e);
                let t = self.sub(&e.ty);
                self.discard_val(&v, &t);
            }
            TStmt::While(c, body) => {
                if let Some(TStmt::Expr(TExpr {
                    kind: TExprKind::Assert(_, text),
                    ..
                })) = body.stmts.first()
                {
                    if text.starts_with("loop decreases ") {
                        let (prev, first) = (self.fresh(), self.fresh());
                        self.emit(format!("int64_t {prev} = 0; bool {first} = true;"));
                        self.dec_vars.push((prev, first));
                    }
                }
                let hoisted = self.hoist_unique(crate::uniq::Loop {
                    exprs: vec![c],
                    body,
                });
                self.emit("while (1) {");
                self.indent += 1;
                let cv = self.gen_expr(c);
                self.emit(format!("if (!({})) break;", cv.code));
                self.loop_marks.push((self.scopes.len(), self.live.len()));
                self.gen_block_scoped(body, None);
                self.loop_marks.pop();
                self.indent -= 1;
                self.emit("}");
                self.end_hoist(hoisted);
            }
            TStmt::ForRange {
                var,
                lo,
                hi,
                inclusive,
                inv,
                body,
            } => {
                let mut exprs = vec![lo, hi];
                exprs.extend(inv.iter());
                let hoisted = self.hoist_unique(crate::uniq::Loop { exprs, body });
                let l = self.gen_expr(lo);
                let lt = self.materialize(l.code, &Ty::Int);
                let h = self.gen_expr(hi);
                let ht = self.materialize(h.code, &Ty::Int);
                let v = self.local_names[*var].clone();
                self.locals[*var] = Some(LKind::Borrowed(v.clone()));
                let plan = if *inclusive || !inv.is_empty() {
                    vec![]
                } else {
                    self.version_plan(*var, body)
                };
                if plan.is_empty() {
                    self.gen_range_loop(&v, &lt, &ht, *inclusive, inv, body, lo, hi);
                } else {
                    // loop versioning: every index site checked once, for the first and
                    // last rounds; the unchecked copy runs when all are in bounds
                    let mut conds = vec![];
                    for ((_, _, _, off), pl) in &plan {
                        let ptr = self.place_ptr(pl);
                        let (oc, neg) = match off {
                            VOff::Lit(k) => (format!("INT64_C({k})"), 0),
                            VOff::Local(w, plus) => {
                                let we = TExpr {
                                    kind: TExprKind::Local(*w),
                                    ty: Ty::Int,
                                    span: lo.span,
                                };
                                (self.gen_expr(&we).code, if *plus { 0 } else { 1 })
                            }
                        };
                        conds.push(format!("pg_vin({lt}, {ht}, {oc}, {neg}, (*{ptr})->len)"));
                    }
                    self.emit(format!("if ({lt} >= {ht} || ({})) {{", conds.join(" && ")));
                    self.indent += 1;
                    let ixc0 = self.ixc.clone();
                    let pending0 = self.ixc_pending.clone();
                    self.vfast = plan.into_iter().map(|(k, _)| k).collect();
                    self.gen_range_loop(&v, &lt, &ht, *inclusive, inv, body, lo, hi);
                    self.vfast.clear();
                    self.indent -= 1;
                    self.emit("} else {");
                    self.indent += 1;
                    self.ixc = ixc0;
                    self.ixc_pending = pending0;
                    self.gen_range_loop(&v, &lt, &ht, *inclusive, inv, body, lo, hi);
                    self.indent -= 1;
                    self.emit("}");
                }
                self.end_hoist(hoisted);
                if !inv.is_empty() && !crate::verify::has_jump(body, false) {
                    // once more after the loop (unless it can be left with `break`),
                    // with the variable at its exit value
                    let end = if *inclusive {
                        format!("({ht} == INT64_MAX ? {ht} : {ht} + 1)")
                    } else {
                        ht.clone()
                    };
                    self.emit(format!("{{ int64_t {v} = {lt} < {end} ? {end} : {lt};"));
                    self.indent += 1;
                    for i in inv {
                        self.gen_invariant(i);
                    }
                    self.indent -= 1;
                    self.emit("}");
                }
            }
            TStmt::ForArray { var, arr, body } if Self::streams_lines(arr) => {
                // `for line in s.lines()`: one line string per round instead of an array of
                // all of them; the array would not be visible to the program
                let hoisted = self.hoist_unique(crate::uniq::Loop {
                    exprs: vec![arr],
                    body,
                });
                let TExprKind::Builtin { args, .. } = &arr.kind else {
                    unreachable!()
                };
                let sv = self.gen_expr(&args[0].expr);
                let s = self.own(sv, &Ty::Str);
                let snap = self.fresh();
                self.emit(format!("PgStr *{} = {};", snap, s));
                self.scopes.push(vec![(snap.clone(), Ty::Str)]);
                let pos = self.fresh();
                let v = self.local_names[*var].clone();
                self.emit(format!("int64_t {} = 0;", pos));
                self.emit(format!("PgStr *{};", v));
                self.emit(format!(
                    "while (pg_str_next_line({}, &{}, &{})) {{",
                    snap, pos, v
                ));
                self.indent += 1;
                self.locals[*var] = Some(LKind::Borrowed(v.clone()));
                // `break`, `continue` and `return` release this round's line too
                self.loop_marks.push((self.scopes.len(), self.live.len()));
                self.scopes.push(vec![(v.clone(), Ty::Str)]);
                self.gen_block_scoped(body, None);
                self.scopes.pop();
                self.loop_marks.pop();
                self.emit(format!("pg_str_release({});", v));
                self.indent -= 1;
                self.emit("}");
                self.scopes.pop();
                self.emit(format!("pg_str_release({});", snap));
                self.end_hoist(hoisted);
            }
            TStmt::ForArray { var, arr, body } => {
                let at = self.sub(&arr.ty);
                let et = match &at {
                    Ty::Array(e) => (**e).clone(),
                    _ => unreachable!(),
                };
                let hoisted = self.hoist_unique(crate::uniq::Loop {
                    exprs: vec![arr],
                    body,
                });
                let av = self.gen_expr(arr);
                let a = self.own(av, &at);
                let snap = self.fresh();
                self.emit(format!("PgArr *{} = {};", snap, a));
                // the snapshot lives in its own scope: `return` releases it, `break` does not
                self.scopes.push(vec![(snap.clone(), at.clone())]);
                let k = self.fresh();
                let ec = self.cty(&et);
                self.emit(format!(
                    "for (int64_t {k} = 0; {k} < {snap}->len; {k}++) {{"
                ));
                self.indent += 1;
                let v = self.local_names[*var].clone();
                self.emit(format!("{} {} = (({}*){}->data)[{}];", ec, v, ec, snap, k));
                self.locals[*var] = Some(LKind::Borrowed(v));
                self.loop_marks.push((self.scopes.len(), self.live.len()));
                self.gen_block_scoped(body, None);
                self.loop_marks.pop();
                self.indent -= 1;
                self.emit("}");
                self.scopes.pop();
                self.emit(format!("pg_arr_release({});", snap));
                self.end_hoist(hoisted);
            }
            TStmt::Return(e, _) => {
                let rt = self.ret_ty.clone();
                match e {
                    Some(e) => {
                        let v = self.gen_expr(e);
                        if e.ty == Ty::Never {
                            return;
                        }
                        if Self::is_unitlike(&rt) {
                            let et = self.sub(&e.ty);
                            self.drop_val(&v, &et);
                            self.release_all();
                            self.emit("return 0;");
                        } else {
                            let o = self.own(v, &rt);
                            let c = self.cty(&rt);
                            let r = self.fresh();
                            self.emit(format!("{} {} = {};", c, r, o));
                            self.release_all();
                            self.emit(format!("return {};", r));
                        }
                    }
                    None => {
                        self.release_all();
                        self.emit("return 0;");
                    }
                }
            }
            TStmt::Break | TStmt::Continue => {
                let (mark, live_mark) = *self.loop_marks.last().unwrap();
                self.release_live_from(live_mark);
                self.release_scopes_from(mark);
                self.emit(if matches!(s, TStmt::Break) {
                    "break;"
                } else {
                    "continue;"
                });
            }
        }
    }

    /// An array literal whose elements are all literals (a `const` table, or `[1, 2, 3, 4]`
    /// in a loop) is built once, on first use, and shared: its reference count is pinned
    /// so high that it never reaches zero, and copy-on-write gives anyone who changes it
    /// a copy of their own. Each use costs a load (and a retain if the use keeps it)
    /// instead of an allocation and a push per element.
    fn const_array(&mut self, res: &str, d: &str, et: &Ty, elems: &[TExpr]) -> Val {
        // the elements' code, generated apart (literals: no effects, nothing to release)
        let saved = std::mem::take(&mut self.lines);
        let mut codes = Vec::new();
        for x in elems {
            let v = self.gen_expr(x);
            codes.push(self.own(v, et));
        }
        let body = std::mem::replace(&mut self.lines, saved);
        let ec = self.cty(et);
        // one table per distinct literal, built by a function of its own: a constant used
        // at many places costs one load and one retain at each, not its elements again
        let key = format!(
            "{}\u{1}{}\u{1}{}\u{1}{}",
            d,
            ec,
            codes.join(","),
            body.join("\n")
        );
        let k = match self.karr_keys.get(&key) {
            Some(k) => k.clone(),
            None => {
                let k = format!("pg_karr_{}", self.const_arrays);
                self.const_arrays += 1;
                let scalar = matches!(et, Ty::Int | Ty::Float | Ty::Bool | Ty::IntN(_));
                if scalar && !elems.is_empty() {
                    // a static object, data included: a use is a constant address (no
                    // load, no test, no first-use construction), and a loop over it reads
                    // the table like C reads a `static const` one
                    let n = elems.len();
                    let _ = writeln!(
                        self.helpers,
                        "static {ec} {k}_data[{n}] = {{{}}};\nstatic PgArr {k}_obj = {{ PG_RC_PINNED, {n}, {n}, &{d}, (char *){k}_data, 0 }};",
                        codes.join(", ")
                    );
                    let k = format!("(&{}_obj)", k);
                    self.karr_keys.insert(key, k.clone());
                    self.emit(format!("PgArr *{res} = {k};"));
                    return Val {
                        code: res.to_string(),
                        owned: false,
                    };
                }
                let _ = writeln!(self.helper_protos, "static PgArr *{};", k);
                let mut f = format!(
                    "static PgArr *{k}_make(void) {{\n    PgArr *b = pg_arr_new(&{d}, {});\n",
                    elems.len()
                );
                if scalar {
                    // the elements as static data, copied in one go
                    let _ = writeln!(
                        f,
                        "    static const {ec} data[{}] = {{{}}};\n    memcpy(b->data, data, sizeof data);\n    b->len = {};",
                        elems.len(),
                        codes.join(", "),
                        elems.len()
                    );
                } else {
                    for l in &body {
                        let _ = writeln!(f, "    {}", l.trim_start());
                    }
                    for c in &codes {
                        let _ = writeln!(f, "    {{ {ec} t = {c}; pg_arr_push(&b, &t); }}");
                    }
                }
                let _ = writeln!(
                    f,
                    "    b->rc = PG_RC_PINNED;\n    PgArr *z = NULL;\n    if (__atomic_compare_exchange_n(&{k}, &z, b, 0, __ATOMIC_ACQ_REL, __ATOMIC_ACQUIRE)) return b;\n    b->rc = 1;\n    pg_arr_release(b);\n    return z;\n}}"
                );
                self.helpers.push_str(&f);
                self.karr_keys.insert(key, k.clone());
                k
            }
        };
        if k.starts_with('(') {
            self.emit(format!("PgArr *{res} = {k};"));
        } else {
            self.emit(format!(
                "PgArr *{res} = __atomic_load_n(&{k}, __ATOMIC_ACQUIRE);"
            ));
            self.emit(format!("if (!{res}) {res} = {k}_make();"));
        }
        // borrowed: the table is pinned and never freed, so a use that only reads it
        // (`K[t]` in a loop) costs no retain and release; a use that keeps it retains it
        // as for any borrowed value
        Val {
            code: res.to_string(),
            owned: false,
        }
    }

    /// Make unique, before a loop, the arrays the loop writes element-wise and cannot
    /// share (`uniq.rs`); returns them, for `end_hoist` after the loop.
    fn streams_lines(arr: &TExpr) -> bool {
        matches!(&arr.kind, TExprKind::Builtin { op: crate::tir::Builtin::StrLines, args } if args.len() == 1)
    }

    fn hoist_unique(&mut self, lp: crate::uniq::Loop) -> Vec<LocalId> {
        if !self.opts.moves {
            return vec![];
        }
        let cands: Vec<LocalId> = (0..self.locals.len())
            .filter(|&id| !self.uniq.contains(&(id, vec![])))
            .filter(|&id| matches!(self.local_tys[id], Ty::Array(_)))
            .filter(|&id| matches!(self.locals[id], Some(LKind::Owned(_) | LKind::Inout(_))))
            .collect();
        let ids = crate::uniq::hoistable(&lp, &cands);
        for &id in &ids {
            let slot = match self.locals[id].clone() {
                Some(LKind::Owned(c)) => format!("&{}", c),
                Some(LKind::Inout(c)) => c,
                _ => unreachable!(),
            };
            self.emit(format!("pg_arr_unique({});", slot));
            self.uniq.insert((id, vec![]));
        }
        ids
    }

    /// `ptr` (a `T*` for a value of type `t`) followed through the struct fields `q`.
    fn field_ptr(&self, mut ptr: String, t: &Ty, q: &[usize]) -> String {
        let mut ty = t.clone();
        for &i in q {
            let (fname, ft) = match &ty {
                Ty::Adt(n, args) => self.struct_fields(n, args)[i].clone(),
                _ => unreachable!(),
            };
            ptr = format!("(&({}->f_{}))", ptr, fname);
            ty = ft;
        }
        ptr
    }

    /// An `inout` argument for a parameter that assumes its arrays unique (`uniqfn.rs`):
    /// makes them unique before the call, unless they are known to be already.
    fn ensure_unique_arg(&mut self, p: &TPlace, ptr: String) -> String {
        let t = self.sub(&p.ty);
        let paths = crate::uniqfn::array_paths(self.p, &t);
        if paths.is_empty() {
            return ptr;
        }
        let fp: Option<Vec<usize>> = p
            .path
            .iter()
            .map(|e| {
                if let PlaceElem::Field(i) = e {
                    Some(*i)
                } else {
                    None
                }
            })
            .collect();
        if let Some(fp) = &fp {
            let covered = paths.iter().all(|q| {
                let mut k = fp.clone();
                k.extend(q);
                self.uniq.contains(&(p.root, k))
            });
            if covered {
                return ptr;
            }
        }
        let c = self.cty(&t);
        let tp = self.fresh();
        self.emit(format!("{} *{} = {};", c, tp, ptr));
        for q in paths {
            let fptr = self.field_ptr(tp.clone(), &t, &q);
            self.emit(format!("pg_arr_unique({});", fptr));
        }
        tp
    }

    fn end_hoist(&mut self, ids: Vec<LocalId>) {
        for id in ids {
            self.uniq.remove(&(id, vec![]));
        }
    }

    /// C expression of type `T*` pointing at the place.
    fn place_ptr(&mut self, p: &TPlace) -> String {
        let mut ptr = match self.locals[p.root].clone().expect("place root") {
            LKind::Owned(c) | LKind::Borrowed(c) => format!("(&{})", c),
            LKind::Inout(c) => c,
            LKind::Capture(c) => format!("(&{})", c),
        };
        let mut ty = self.local_tys[p.root].clone();
        // the field path so far, while the place has only gone through struct fields
        let mut fields: Option<Vec<usize>> = Some(vec![]);
        for el in &p.path {
            match el {
                PlaceElem::Field(i) => {
                    if let Some(f) = fields.as_mut() {
                        f.push(*i);
                    }
                    let (fname, ft) = match &ty {
                        Ty::Adt(n, args) => self.struct_fields(n, args)[*i].clone(),
                        _ => unreachable!(),
                    };
                    ptr = format!("(&({}->f_{}))", ptr, fname);
                    ty = ft;
                }
                PlaceElem::TupleField(i) => {
                    let ft = match &ty {
                        Ty::Tuple(ts) => ts[*i].clone(),
                        _ => unreachable!(),
                    };
                    ptr = format!("(&({}->_{}))", ptr, i);
                    fields = None;
                    ty = ft;
                }
                PlaceElem::Index(ix) => {
                    let et = match &ty {
                        Ty::Array(e) => (**e).clone(),
                        _ => unreachable!(),
                    };
                    let fast = match &fields {
                        Some(f) => self.vfast_match(p.root, f, ix),
                        None => None,
                    };
                    let it = match &fast {
                        Some(off) => self.vfast_index(ix, off),
                        None => {
                            let iv = self.gen_expr(ix);
                            self.materialize(iv.code, &Ty::Int)
                        }
                    };
                    let ec = self.cty(&et);
                    let loc = self.loc(ix.span);
                    // the first index, after struct fields only: the verifier checks these
                    let first = fields.is_some();
                    let seen = match (&fields, &ix.kind) {
                        (Some(f), TExprKind::Local(i)) => self.ixc_checked((p.root, f.clone(), *i)),
                        _ => false,
                    };
                    // proved in bounds by the verifier, checked before, or in the fast
                    // copy of a versioned loop: no check (`u`)
                    let u = if seen || fast.is_some() {
                        "u"
                    } else if first
                        && self.opts.contracts
                        && self.p.ix_static.contains(&(
                            self.cur_fn.clone(),
                            ix.span.file,
                            ix.span.line,
                            ix.span.col,
                            true,
                        ))
                    {
                        "u"
                    } else {
                        ""
                    };
                    let known = fields
                        .take()
                        .is_some_and(|f| self.uniq.contains(&(p.root, f)));
                    ptr = if known {
                        // made unique before the loop: no other reference can exist
                        format!(
                            "(({}*)pg_arr_ix{}(*{}, {}, sizeof({}), {}))",
                            ec, u, ptr, it, ec, loc
                        )
                    } else {
                        format!(
                            "(({}*)pg_arr_mut_ix{}({}, {}, sizeof({}), {}))",
                            ec, u, ptr, it, ec, loc
                        )
                    };
                    ty = et;
                }
            }
        }
        ptr
    }

    // ================================================================= expressions

    /// Evaluate expressions left to right. A value whose C code reads a variable
    /// is pinned in a temporary when a later sibling may modify variables or exit
    /// early; owned temporaries are tracked so early exits release them.
    fn gen_seq(&mut self, es: &[&TExpr], pin_all: bool) -> Vec<Val> {
        let effects: Vec<bool> = es.iter().map(|e| may_effect(e)).collect();
        let panics: Vec<bool> = es.iter().map(|e| may_panic(e)).collect();
        let base = self.live.len();
        let mut vals: Vec<Val> = Vec::new();
        for i in 0..es.len() {
            let mut v = self.gen_expr(es[i]);
            let t = self.sub(&es[i].ty);
            let later = effects[i + 1..].iter().any(|&b| b);
            let simple = v.owned
                || v.code.starts_with("INT64_C(")
                || v.code.parse::<f64>().is_ok()
                || v.code == "true"
                || v.code == "false"
                || v.code.starts_with("((PgStr*)&lit");
            if (later || pin_all)
                && !simple
                && self.managed(&t)
                && self.move_cands.contains(&v.code)
            {
                // the last use of an owned local, and its only read in this unit: no later
                // argument can change it, so pin it by moving instead of by a new reference
                let code = self.own(v, &t);
                v = Val { code, owned: true };
            } else if (later || pin_all) && !simple && !Self::is_unitlike(&t) {
                let c = self.cty(&t);
                let tmp = self.fresh();
                self.emit(format!("{} {} = {};", c, tmp, v.code));
                if let Some(r) = self.retain_stmt(tmp.clone(), &t) {
                    self.emit(format!("{};", r));
                    v.owned = true;
                }
                v.code = tmp;
            } else if panics[i]
                && panics[i + 1..].iter().any(|&b| b)
                && !simple
                && !Self::is_unitlike(&t)
                && !v
                    .code
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                // C leaves the order of a call's arguments open: when a later operand can
                // panic too, this one is computed first, so the first failing check is the
                // one reported (tcc and GCC used to differ). Nothing runs in between that
                // could change the value, so no new reference is taken.
                let c = self.cty(&t);
                let tmp = self.fresh();
                self.emit(format!("{} {} = {};", c, tmp, v.code));
                v.code = tmp;
            }
            if v.owned && self.managed(&t) {
                self.live.push((v.code.clone(), t));
            }
            vals.push(v);
        }
        self.live.truncate(base);
        vals
    }

    fn gen_expr(&mut self, e: &TExpr) -> Val {
        let v = self.gen_expr_(e);
        if let TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } = &e.kind {
            for a in args {
                if let Some(p) = &a.inout {
                    self.ixc_invalidate(p);
                }
            }
        }
        v
    }

    fn gen_expr_(&mut self, e: &TExpr) -> Val {
        let ty = self.sub(&e.ty);
        let b = |code: String| Val { code, owned: false };
        match &e.kind {
            TExprKind::Int(i) if matches!(ty, Ty::IntN(_)) => {
                b(format!("(({}){})", self.cty(&ty), i))
            }
            TExprKind::Int(i) => {
                if *i == i64::MIN {
                    b("(-9223372036854775807LL - 1)".into())
                } else {
                    b(format!("INT64_C({})", i))
                }
            }
            TExprKind::Float(f) => {
                let s = format!("{:?}", f);
                b(
                    if s.contains('.') || s.contains('e') || s.contains("inf") || s.contains("NaN")
                    {
                        s
                    } else {
                        format!("{}.0", s)
                    },
                )
            }
            TExprKind::Bool(v) => b(v.to_string()),
            TExprKind::Unit => b("0".into()),
            TExprKind::Str(s) => {
                let l = self.lit(s);
                b(l)
            }
            TExprKind::Local(id) => {
                if let Some(LKind::Owned(c)) = &self.locals[*id] {
                    let c = c.clone();
                    if self.no_moves == 0 && self.cur_moves.contains(&crate::lastuse::key(e, *id)) {
                        self.move_cands.insert(c);
                    } else {
                        self.move_cands.remove(&c);
                    }
                }
                b(self.local_code(*id))
            }
            // a lemma is a proof: its call has no effect and generates no code
            TExprKind::Call { func, .. } if self.p.lemmas.contains(func) => b("0".into()),
            TExprKind::Call { func, targs, args } => self.gen_call(func, targs, args, &ty, e.span),
            TExprKind::Builtin { op, args } => self.gen_builtin(*op, args, &ty, e.span),
            TExprKind::CallValue { callee, args } => {
                let mut es: Vec<&TExpr> = vec![callee];
                es.extend(args.iter());
                let vals = self.gen_seq(&es, false);
                let (ps, r) = match self.sub(&callee.ty) {
                    Ty::Fn(ps, r) => (ps, *r),
                    _ => unreachable!(),
                };
                let rc = self.cty(&r);
                let mut pcs = vec!["PgEnv*".to_string()];
                for p in &ps {
                    pcs.push(self.cty(p));
                }
                let mut f = vals[0].code.clone();
                let mut vals = vals;
                // a parameter the function consumes (bit i of `own`) takes a reference:
                // borrowed arguments are retained for it, and owned ones are released after
                // the call only if it did not take them
                let managed_args: Vec<bool> = ps.iter().map(|p| self.managed(p)).collect();
                let mut handed_if_owned = vec![false; vals.len()];
                if managed_args.iter().any(|m| *m) {
                    let fv = self.fresh();
                    self.emit(format!("PgFn {fv} = {f};"));
                    f = fv;
                    for (i, t) in ps.iter().enumerate() {
                        if !managed_args[i] || i >= 32 {
                            continue;
                        }
                        let v = std::mem::replace(
                            &mut vals[i + 1],
                            Val {
                                code: String::new(),
                                owned: false,
                            },
                        );
                        let v = if !v.owned && self.move_cands.remove(&v.code) {
                            // last use of an owned local: take its reference
                            let c = self.cty(t);
                            let tmp = self.fresh();
                            self.emit(format!(
                                "{} {} = {}; {} = ({}){{0}};",
                                c, tmp, v.code, v.code, c
                            ));
                            Val {
                                code: tmp,
                                owned: true,
                            }
                        } else {
                            v
                        };
                        if v.owned {
                            handed_if_owned[i + 1] = true;
                        } else if let Some(r) = self.retain_if_owned(&f, i, &v.code, t) {
                            self.emit(r);
                        }
                        vals[i + 1] = v;
                    }
                }
                let argv: Vec<String> = vals[1..].iter().map(|v| v.code.clone()).collect();
                let mut call_args = vec![format!("{}.env", f)];
                call_args.extend(argv);
                let call = format!(
                    "(({} (*)({})){}.fn)({})",
                    rc,
                    pcs.join(", "),
                    f,
                    call_args.join(", ")
                );
                let res = self.materialize(call, &r);
                for (i, v) in vals.iter().enumerate() {
                    let t = if i == 0 {
                        self.sub(&callee.ty)
                    } else {
                        ps[i - 1].clone()
                    };
                    if handed_if_owned[i] {
                        if let Some(rel) = self.release_stmt(v.code.clone(), &t) {
                            self.emit(format!(
                                "if (!({f}.own & {}u)) {{ {rel}; }}",
                                1u32 << (i - 1)
                            ));
                        }
                    } else {
                        self.drop_val(v, &t);
                    }
                }
                Val {
                    code: res,
                    owned: true,
                }
            }
            TExprKind::FnRef { func, targs } => {
                let targs: Vec<Ty> = targs.iter().map(|t| self.sub(t)).collect();
                let w = self.fn_wrapper(func, &targs);
                b(format!("((PgFn){{ (void*){}, NULL }})", w))
            }
            TExprKind::Lambda {
                func,
                targs,
                captures,
            } => {
                let targs: Vec<Ty> = targs.iter().map(|t| self.sub(t)).collect();
                let cname = self.request_fn(func, &targs);
                let mask = self.own_mask(func, &targs);
                if captures.is_empty() {
                    return b(format!("((PgFn){{ (void*){}, NULL, {}u }})", cname, mask));
                }
                let env_t = format!("Env_{}", cname);
                let envv = self.fresh();
                self.emit(format!("{env_t} *{envv} = pg_alloc(sizeof({env_t}));"));
                self.emit(format!("{envv}->h.rc = 1; {envv}->h.drop = drop_{env_t};"));
                for (k, &cid) in captures.iter().enumerate() {
                    let t = self.local_tys[cid].clone();
                    let code = self.local_code(cid);
                    // a capture copies the reference: it is never a last-use move (the
                    // analysis does not mark captures), whatever read of the local came
                    // before
                    self.move_cands.remove(&code);
                    let o = self.own(Val { code, owned: false }, &t);
                    self.emit(format!("{envv}->c{k} = {o};"));
                }
                let res = self.fresh();
                self.emit(format!(
                    "PgFn {res} = {{ (void*){cname}, (PgEnv*){envv}, {mask}u }};"
                ));
                Val {
                    code: res,
                    owned: true,
                }
            }
            TExprKind::Variant { index, args } => {
                let m = mangle(&ty);
                let ct = self.cty(&ty);
                if args.is_empty() {
                    let _ = ct;
                    return b(self.nullary(&ty, *index));
                }
                let es: Vec<&TExpr> = args.iter().collect();
                let vals = self.gen_seq(&es, false);
                let mut owned = Vec::new();
                for (v, a) in vals.into_iter().zip(args.iter()) {
                    let at = self.sub(&a.ty);
                    owned.push(self.own(v, &at));
                }
                let sk = (e.span.file, e.span.line, e.span.col);
                let slot = match self.reuse.last() {
                    Some(Some((scr, sm, tails))) if *sm == m && tails.contains(&sk) => {
                        Some(scr.clone())
                    }
                    _ => None,
                };
                if let Some(scr) = slot {
                    // Perceus-style reuse: a unique scrutinee cell becomes the new node
                    let mut args_c = Vec::new();
                    for (o, a) in owned.iter().zip(args.iter()) {
                        let at = self.sub(&a.ty);
                        args_c.push(self.materialize(o.clone(), &at));
                    }
                    let a = args_c.join(", ");
                    let r = self.fresh();
                    self.emit(format!(
                        "{ct} {r} = {scr} && PG_GET({scr}->rc) == 1 ? re_{m}_{index}({scr}, {a}) : mk_{m}_{index}({a}); if ({r} == {scr}) {scr} = NULL;"
                    ));
                    return Val {
                        code: r,
                        owned: true,
                    };
                }
                let res =
                    self.materialize(format!("mk_{}_{}({})", m, index, owned.join(", ")), &ty);
                Val {
                    code: res,
                    owned: true,
                }
            }
            TExprKind::StructLit(args) | TExprKind::Tuple(args) => {
                let ct = self.cty(&ty);
                let es: Vec<&TExpr> = args.iter().collect();
                let vals = self.gen_seq(&es, false);
                let mut owned = Vec::new();
                for (v, a) in vals.into_iter().zip(args.iter()) {
                    let at = self.sub(&a.ty);
                    owned.push(self.own(v, &at));
                }
                let init = if owned.is_empty() {
                    "0".to_string()
                } else {
                    owned.join(", ")
                };
                let res = self.fresh();
                self.emit(format!("{} {} = {{ {} }};", ct, res, init));
                Val {
                    code: res,
                    owned: true,
                }
            }
            TExprKind::Array(elems) => {
                let et = match &ty {
                    Ty::Array(e) => (**e).clone(),
                    _ => unreachable!(),
                };
                let d = self.desc(&et);
                let res = self.fresh();
                if elems.len() >= 4
                    && elems.iter().all(|x| {
                        matches!(
                            x.kind,
                            TExprKind::Int(_)
                                | TExprKind::Float(_)
                                | TExprKind::Bool(_)
                                | TExprKind::Str(_)
                        )
                    })
                {
                    return self.const_array(&res, &d, &et, elems);
                }
                self.emit(format!(
                    "PgArr *{} = pg_arr_new(&{}, {});",
                    res,
                    d,
                    elems.len()
                ));
                let ec = self.cty(&et);
                self.live.push((res.clone(), ty.clone()));
                for x in elems {
                    let v = self.gen_expr(x);
                    let o = self.own(v, &et);
                    let tmp = self.fresh();
                    self.emit(format!("{} {} = {};", ec, tmp, o));
                    self.emit(format!("pg_arr_push(&{}, &{});", res, tmp));
                }
                self.live.pop();
                Val {
                    code: res,
                    owned: true,
                }
            }
            TExprKind::ToDyn(inner) => {
                let it = self.sub(&inner.ty);
                let k = match &ty {
                    Ty::Dyn(k) => k.clone(),
                    _ => unreachable!(),
                };
                if let Ty::Dyn(_) = it {
                    return self.gen_expr(inner);
                }
                let iv = self.gen_expr(inner);
                let o = self.own(iv, &it);
                let ic = self.cty(&it);
                let vt = self.vtable(&k, &it);
                let drop = match self.release_stmt("*(".to_string() + &ic + "*)p", &it) {
                    Some(rl) => {
                        let dn = format!("dropbox_{}", mangle(&it));
                        if self.vtables.insert(dn.clone()) {
                            let _ = writeln!(self.helper_protos, "static void {}(void *p);", dn);
                            let _ =
                                writeln!(self.helpers, "static void {}(void *p) {{ {}; }}", dn, rl);
                        }
                        dn
                    }
                    None => "NULL".into(),
                };
                let b = self.fresh();
                self.emit(format!(
                    "PgBox *{} = (PgBox *)pg_alloc(sizeof(PgBox) + sizeof({}));",
                    b, ic
                ));
                self.emit(format!(
                    "{}->rc = 1; {}->drop = {}; *({}*)pg_box_val({}) = {};",
                    b, b, drop, ic, b, o
                ));
                let r = self.fresh();
                self.emit(format!("PgDyn {} = {{ {}, &{} }};", r, b, vt));
                Val {
                    code: r,
                    owned: true,
                }
            }
            TExprKind::Field(base, i) => {
                let bt = self.sub(&base.ty);
                let fname = match &bt {
                    Ty::Adt(n, args) => self.struct_fields(n, args)[*i].0.clone(),
                    _ => unreachable!(),
                };
                if let Some(v) = self.move_field(base, &format!("f_{}", fname), &ty) {
                    return v;
                }
                let bv = self.gen_expr(base);
                self.project(bv, &bt, format!("f_{}", fname), &ty)
            }
            TExprKind::TupleField(base, i) => {
                let bt = self.sub(&base.ty);
                if let Some(v) = self.move_field(base, &format!("_{}", i), &ty) {
                    return v;
                }
                let bv = self.gen_expr(base);
                self.project(bv, &bt, format!("_{}", i), &ty)
            }
            TExprKind::Index(base, idx) if self.vfast_site(base, idx).is_some() => {
                // in the fast copy of a versioned loop: checked before the loop
                let off = self.vfast_site(base, idx).unwrap();
                let bv = self.gen_expr(base);
                let ic = self.vfast_index(idx, &off);
                let ec = self.cty(&ty);
                let code = format!(
                    "(*({}*)pg_arr_ixu({}, {}, sizeof({}), NULL))",
                    ec, bv.code, ic, ec
                );
                if !self.managed(&ty) {
                    let tmp = self.materialize(code, &ty);
                    return b(tmp);
                }
                b(code)
            }
            TExprKind::Index(base, idx) => {
                let bt = self.sub(&base.ty);
                let vals = self.gen_seq(&[base, idx], false);
                let ec = self.cty(&ty);
                let loc = self.loc(e.span);
                let key = (
                    self.cur_fn.clone(),
                    e.span.file,
                    e.span.line,
                    e.span.col,
                    false,
                );
                // proved in bounds by the verifier, or checked before: no check
                let seen = Self::ixc_key(base, idx).is_some_and(|k| self.ixc_checked(k));
                let u = if seen || (self.opts.contracts && self.p.ix_static.contains(&key)) {
                    "u"
                } else {
                    ""
                };
                let code = format!(
                    "(*({}*)pg_arr_ix{}({}, {}, sizeof({}), {}))",
                    ec, u, vals[0].code, vals[1].code, ec, loc
                );
                if vals[0].owned {
                    let tmp = self.fresh();
                    self.emit(format!("{} {} = {};", ec, tmp, code));
                    if let Some(r) = self.retain_stmt(tmp.clone(), &ty) {
                        self.emit(format!("{};", r));
                    }
                    self.drop_val(&vals[0], &bt);
                    Val {
                        code: tmp,
                        owned: self.managed(&ty),
                    }
                } else {
                    if !self.managed(&ty) {
                        // read eagerly so the bounds check happens here
                        let tmp = self.materialize(code, &ty);
                        return b(tmp);
                    }
                    b(code)
                }
            }
            TExprKind::Binary(op, l, r) => self.gen_binary(*op, l, r, &ty, e.span),
            TExprKind::Unary(op, x) => {
                let v = self.gen_expr(x);
                let loc = self.loc(e.span);
                match op {
                    UnOp::Neg if ty == Ty::Int => b(format!("pg_neg_i({}, {})", v.code, loc)),
                    UnOp::Neg if matches!(ty, Ty::IntN(_)) => {
                        let Ty::IntN(w) = ty else { unreachable!() };
                        b(format!(
                            "pg_fit_{}(-(int64_t)({}), {})",
                            w.short(),
                            v.code,
                            loc
                        ))
                    }
                    UnOp::Neg => b(format!("(-{})", v.code)),
                    UnOp::Not => b(format!("(!{})", v.code)),
                }
            }
            TExprKind::If(c, t, el) => {
                let cv = self.gen_expr(c);
                let dest = if Self::is_unitlike(&ty) {
                    None
                } else {
                    let ct = self.cty(&ty);
                    let r = self.fresh();
                    self.emit(format!("{} {};", ct, r));
                    Some(r)
                };
                self.emit(format!("if ({})", cv.code));
                // each branch starts from the checks made before the `if`
                let pre = self.ixc.clone();
                let log0 = self.ixc_log.len();
                self.gen_block_scoped(t, dest.as_deref());
                if let Some(el) = el {
                    self.emit("else");
                    self.ixc = pre.clone();
                    self.gen_block_scoped(el, dest.as_deref());
                }
                self.ixc = self.ixc_survivors(pre, log0);
                match dest {
                    Some(r) => Val {
                        code: r,
                        owned: true,
                    },
                    None => b("0".into()),
                }
            }
            TExprKind::Match(s, arms) => self.gen_match(s, arms, &ty, e.span),
            TExprKind::Block(blk) => {
                let dest = if Self::is_unitlike(&ty) {
                    None
                } else {
                    let ct = self.cty(&ty);
                    let r = self.fresh();
                    self.emit(format!("{} {};", ct, r));
                    Some(r)
                };
                self.gen_block_scoped(blk, dest.as_deref());
                match dest {
                    Some(r) => Val {
                        code: r,
                        owned: true,
                    },
                    None => b("0".into()),
                }
            }
            TExprKind::Interp(parts) => {
                let exprs: Vec<&TExpr> = parts
                    .iter()
                    .filter_map(|p| match p {
                        TPart::Expr(e) => Some(e),
                        _ => None,
                    })
                    .collect();
                let vals = self.gen_seq(&exprs, false);
                let buf = self.fresh();
                self.emit(format!("PgBuf {}; pg_buf_init(&{});", buf, buf));
                let mut k = 0;
                for p in parts {
                    match p {
                        TPart::Lit(s) => {
                            self.emit(format!(
                                "pg_buf_bytes(&{}, \"{}\", {});",
                                buf,
                                c_escape(s),
                                s.len()
                            ));
                        }
                        TPart::Expr(x) => {
                            let xt = self.sub(&x.ty);
                            let s = self.show_call(&format!("&{}", buf), &vals[k].code, &xt, true);
                            self.emit(format!("{};", s));
                            k += 1;
                        }
                    }
                }
                for (v, x) in vals.iter().zip(exprs.iter()) {
                    let xt = self.sub(&x.ty);
                    self.drop_val(v, &xt);
                }
                let res = self.fresh();
                self.emit(format!("PgStr *{} = pg_buf_finish(&{});", res, buf));
                Val {
                    code: res,
                    owned: true,
                }
            }
            TExprKind::Try(inner, conv) => self.gen_try(inner, &ty, conv.as_ref()),
            TExprKind::Assert(_, text) if text.starts_with("invariant ") => {
                self.gen_invariant(e);
                b("0".into())
            }
            TExprKind::Quant {
                all,
                var,
                lo,
                hi,
                inclusive,
                body,
            } => {
                let l = self.gen_expr(lo);
                let lt = self.materialize(l.code, &Ty::Int);
                let h = self.gen_expr(hi);
                let ht = self.materialize(h.code, &Ty::Int);
                let res = self.fresh();
                self.emit(format!("bool {} = {};", res, all));
                let v = self.local_names[*var].clone();
                self.locals[*var] = Some(LKind::Borrowed(v.clone()));
                if *inclusive {
                    let done = self.fresh();
                    self.emit(format!(
                        "for (int64_t {v} = {lt}, {done} = ({lt} > {ht}); !{done}; {done} = ({v} == {ht}), {v} += !{done}) {{"
                    ));
                } else {
                    self.emit(format!("for (int64_t {v} = {lt}; {v} < {ht}; {v}++) {{"));
                }
                self.indent += 1;
                self.no_moves += 1;
                let bv = self.gen_expr(body);
                self.no_moves -= 1;
                if *all {
                    self.emit(format!("if (!({})) {{ {} = false; break; }}", bv.code, res));
                } else {
                    self.emit(format!("if ({}) {{ {} = true; break; }}", bv.code, res));
                }
                self.indent -= 1;
                self.emit("}");
                b(res)
            }
            TExprKind::Assert(c, text) => {
                let sp = (e.span.file, e.span.line, e.span.col);
                if let Some(rest) = text.strip_prefix("loop decreases ") {
                    let (prev, first) = self.dec_vars.pop().expect("loop measure variables");
                    if self.p.invariants_static.contains(&sp) {
                        return b("0".into());
                    }
                    let loc = self.loc(e.span);
                    let v = self.gen_expr(c);
                    let cur = self.materialize(v.code, &Ty::Int);
                    self.emit(format!(
                        "if ({cur} < 0 || (!{first} && {cur} >= {prev})) pg_panic(\"{}\", {loc});",
                        c_escape(&format!(
                            "termination check failed: loop measure `{}` is negative or did not decrease",
                            rest
                        ))
                    ));
                    self.emit(format!("{prev} = {cur}; {first} = false;"));
                    return b("0".into());
                }
                if (text.starts_with("refine ") || text.starts_with("decreases "))
                    && self.p.invariants_static.contains(&sp)
                {
                    // a refinement or termination measure the verifier proved
                    return b("0".into());
                }
                let loc = self.loc(e.span);
                if let TExprKind::Binary(BinOp::Eq, l, r) = &c.kind {
                    let lt = self.sub(&l.ty);
                    let vals = self.gen_seq(&[l, r], true);
                    let eq = self.eq_expr(&vals[0].code, &vals[1].code, &lt);
                    let sl = self.show_call("&b_", &vals[0].code, &lt, false);
                    let sr = self.show_call("&b_", &vals[1].code, &lt, false);
                    self.emit(format!(
                        "if (!{eq}) {{ PgBuf b_; pg_buf_init(&b_); pg_buf_cstr(&b_, \"assertion failed: {msg}\\n  left:  \"); {sl}; pg_buf_cstr(&b_, \"\\n  right: \"); {sr}; PgStr *m_ = pg_buf_finish(&b_); pg_panic(m_->data, {loc}); }}",
                        msg = c_escape(text)
                    ));
                    self.drop_val(&vals[0], &lt);
                    self.drop_val(&vals[1], &lt);
                } else {
                    let v = self.gen_expr(c);
                    let msg = if let Some(rest) = text.strip_prefix("refine ") {
                        format!("refinement violated: {}", rest)
                    } else if text.starts_with("decreases ") {
                        format!(
                            "termination check failed: `{}` did not decrease below a non-negative value",
                            text
                        )
                    } else {
                        format!("assertion failed: {}", text)
                    };
                    self.emit(format!(
                        "if (!({})) pg_panic(\"{}\", {});",
                        v.code,
                        c_escape(&msg),
                        loc
                    ));
                }
                b("0".into())
            }
        }
    }

    /// A field read from a hidden destructuring / struct-update local takes the field's
    /// reference instead of retaining it (the field is cleared; releases skip it).
    fn move_field(&mut self, base: &TExpr, field: &str, ft: &Ty) -> Option<Val> {
        let TExprKind::Local(id) = &base.kind else {
            return None;
        };
        if !self.opts.moves || self.no_moves > 0 || !self.hidden.get(*id).copied().unwrap_or(false)
        {
            return None;
        }
        let Some(LKind::Owned(c)) = self.locals[*id].clone() else {
            return None;
        };
        if !self.managed(ft) {
            return None;
        }
        let ct = self.cty(ft);
        let tmp = self.fresh();
        self.emit(format!(
            "{ct} {tmp} = {c}.{field}; {c}.{field} = ({ct}){{0}};"
        ));
        Some(Val {
            code: tmp,
            owned: true,
        })
    }

    /// Field projection out of a struct/tuple value.
    fn project(&mut self, bv: Val, bt: &Ty, field: String, ft: &Ty) -> Val {
        let code = format!("({}).{}", bv.code, field);
        if bv.owned {
            let c = self.cty(ft);
            let tmp = self.fresh();
            self.emit(format!("{} {} = {};", c, tmp, code));
            if let Some(r) = self.retain_stmt(tmp.clone(), ft) {
                self.emit(format!("{};", r));
            }
            self.drop_val(&bv, bt);
            Val {
                code: tmp,
                owned: self.managed(ft),
            }
        } else {
            Val { code, owned: false }
        }
    }

    fn fn_wrapper(&mut self, func: &str, targs: &[Ty]) -> String {
        let cname = self.request_fn(func, targs);
        let w = format!("w_{}", cname);
        if self.wrappers.insert(w.clone()) {
            let f = &self.p.fns[func];
            let sub: HashMap<String, Ty> = f
                .type_params
                .iter()
                .cloned()
                .zip(targs.iter().cloned())
                .collect();
            let rt = f.ret.subst(&sub);
            let pts: Vec<Ty> = f
                .params
                .iter()
                .map(|&p| f.locals[p].ty.subst(&sub))
                .collect();
            let rc = self.cty(&rt);
            let mut ps = vec!["PgEnv *env".to_string()];
            let mut args = Vec::new();
            for (i, t) in pts.iter().enumerate() {
                let c = self.cty(t);
                ps.push(format!("{} a{}", c, i));
                args.push(format!("a{}", i));
            }
            let _ = writeln!(
                self.helper_protos,
                "static {} {}({});",
                rc,
                w,
                ps.join(", ")
            );
            let _ = writeln!(
                self.helpers,
                "static {} {}({}) {{ (void)env; return {}({}); }}",
                rc,
                w,
                ps.join(", "),
                cname,
                args.join(", ")
            );
        }
        w
    }

    fn gen_call(&mut self, func: &str, targs: &[Ty], args: &[TArg], ty: &Ty, span: Span) -> Val {
        let has_inout = args.iter().any(|a| a.inout.is_some());
        // evaluate non-inout arguments (pinned if there is an inout argument)
        let plain: Vec<&TExpr> = args
            .iter()
            .filter(|a| a.inout.is_none())
            .map(|a| &a.expr)
            .collect();
        let vals = self.gen_seq(&plain, has_inout);
        let mut codes = Vec::new();
        let mut k = 0;
        for (i, a) in args.iter().enumerate() {
            match &a.inout {
                Some(p) => {
                    let mut ptr = self.place_ptr(p);
                    if self.opts.moves && self.uniqfn.assumes.contains(&(func.to_string(), i)) {
                        ptr = self.ensure_unique_arg(p, ptr);
                    }
                    codes.push(ptr)
                }
                None => {
                    codes.push(vals[k].code.clone());
                    k += 1;
                }
            }
        }
        // consumed parameters are passed owned: the callee releases them
        let direct = !self.p.externs.contains_key(func) && !self.p.trait_methods.contains(func);
        let mut vals = vals;
        let mut handed: Vec<bool> = vec![false; vals.len()];
        // a consumed parameter given a value the caller keeps: a copy of the function that
        // borrows it saves the retain here and the release there (only when no argument
        // can change anything, so the borrowed value outlives the call)
        let may_borrow = direct
            && self.opts.moves
            && !has_inout
            && !self.checks_at_call(func)
            && args.iter().all(|a| !may_effect(&a.expr))
            && self.variant_ok(func);
        let mut bmask = 0u64;
        if direct {
            let mut k = 0;
            for (i, a) in args.iter().enumerate() {
                if a.inout.is_some() {
                    continue;
                }
                let at = self.sub(&a.expr.ty);
                if may_borrow
                    && self.param_owned(func, i)
                    && self.managed(&at)
                    && !vals[k].owned
                    && !self.move_cands.contains(&vals[k].code)
                {
                    bmask |= 1 << i;
                } else if self.param_owned(func, i) {
                    let at = self.sub(&a.expr.ty);
                    let v = std::mem::replace(
                        &mut vals[k],
                        Val {
                            code: String::new(),
                            owned: false,
                        },
                    );
                    let o = self.own(v, &at);
                    codes[i] = o.clone();
                    vals[k] = Val {
                        code: o,
                        owned: true,
                    };
                    handed[k] = true;
                }
                k += 1;
            }
        }
        let call = if let Some(ext) = self.p.externs.get(func) {
            // C views of PG values: strings as NUL-terminated `const char *`, arrays as
            // pointer and length, plain structs by value
            let mut pcs: Vec<String> = Vec::new();
            let inouts = ext.inout.clone();
            for (k, (t, code)) in ext.params.clone().iter().zip(codes.iter_mut()).enumerate() {
                if inouts.get(k).copied().unwrap_or(false) {
                    // a pointer into the variable; arrays are made unique first, and C
                    // may change their elements but not their length
                    match t {
                        Ty::Array(e) => {
                            let ec = self.cty(e);
                            self.emit(format!("pg_arr_unique({});", code));
                            pcs.push(format!("{} *", ec));
                            pcs.push("int64_t".into());
                            *code = format!("(({} *)(*{})->data), (*{})->len", ec, code, code);
                        }
                        _ => pcs.push(format!("{} *", self.cty(t))),
                    }
                    continue;
                }
                match t {
                    Ty::Fn(ps, r) => {
                        // a callback: a trampoline that calls the closure, which C receives
                        // as its context pointer (valid during the call)
                        let m = mangle(t);
                        let rc = if **r == Ty::Unit {
                            "void".to_string()
                        } else {
                            self.cty(r)
                        };
                        let ps_c: Vec<String> = ps.iter().map(|p| self.cty(p)).collect();
                        let tramp = format!("pg_cb_{}", m);
                        if !self.helpers.contains(&format!("{}(void *ctx", tramp)) {
                            let params: String = ps_c
                                .iter()
                                .enumerate()
                                .map(|(i, c)| format!(", {} a{}", c, i))
                                .collect();
                            let args: String = (0..ps.len()).map(|i| format!(", a{}", i)).collect();
                            let fty = format!(
                                "{} (*)(PgEnv *{})",
                                self.cty(r),
                                ps_c.iter().map(|c| format!(", {}", c)).collect::<String>()
                            );
                            let call = format!("(({}) f->fn)(f->env{})", fty, args);
                            // arguments from C are borrowed: retained for a consumed parameter
                            let mut keep = String::new();
                            for (i, p) in ps.iter().enumerate() {
                                if let Some(r) =
                                    self.retain_if_owned("(*f)", i, &format!("a{i}"), p)
                                {
                                    keep.push_str(&r);
                                    keep.push(' ');
                                }
                            }
                            let body = if **r == Ty::Unit {
                                format!("{keep}{};", call)
                            } else {
                                format!("{keep}return {};", call)
                            };
                            let _ = writeln!(
                                self.helpers,
                                "static {rc} {tramp}(void *ctx{params}) {{ PgFn *f = (PgFn *)ctx; {body} }}"
                            );
                        }
                        let cb = self.fresh();
                        self.emit(format!("PgFn {} = {};", cb, code));
                        pcs.push(format!(
                            "{} (*)(void *{})",
                            rc,
                            ps_c.iter().map(|c| format!(", {}", c)).collect::<String>()
                        ));
                        pcs.push("void *".into());
                        *code = format!("{}, (void *)&{}", tramp, cb);
                    }
                    Ty::Str => {
                        pcs.push("const char *".into());
                        *code = format!("((const char *)({})->data)", code);
                    }
                    Ty::Array(e) => {
                        let ec = self.cty(e);
                        pcs.push(format!("const {} *", ec));
                        pcs.push("int64_t".into());
                        let a = self.materialize(code.clone(), t);
                        *code = format!("((const {} *){}->data), {}->len", ec, a, a);
                    }
                    _ => pcs.push(self.cty(t)),
                }
            }
            let ret_str = ext.ret == Ty::Str;
            let rc = if ret_str {
                "const char *".to_string()
            } else {
                self.cty(&ext.ret.clone())
            };
            // declared under a name of our own bound to the C symbol with an asm label:
            // the C library's headers (included by the runtime) may declare the same
            // function with other spellings of the same types (`long long` for `int64_t`)
            let cname: String = format!(
                "pgx_{}",
                func.chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect::<String>()
            );
            let decl = format!(
                "extern {} {}({}) __asm__(PG_SYMBOL(\"{}\"));\n",
                if ext.ret == Ty::Unit {
                    "void".into()
                } else {
                    rc
                },
                cname,
                if pcs.is_empty() {
                    "void".into()
                } else {
                    pcs.join(", ")
                },
                ext.symbol
            );
            if !self.fn_protos.contains(&decl) {
                self.fn_protos.push_str(&decl);
            }
            if ext.ret == Ty::Unit {
                self.emit(format!("{}({});", cname, codes.join(", ")));
                "0".to_string()
            } else if ret_str {
                format!("pg_str_from_c({}({}))", cname, codes.join(", "))
            } else {
                format!("{}({})", cname, codes.join(", "))
            }
        } else if self.p.trait_methods.contains(func) {
            self.trait_call(func, targs, &codes)
        } else {
            let targs: Vec<Ty> = targs.iter().map(|t| self.sub(t)).collect();
            let c = if bmask != 0 {
                self.request_variant(func, &targs, bmask)
            } else {
                self.request_fn(func, &targs)
            };
            if self.checks_at_call(func) {
                let mut cs = codes.clone();
                cs.push(self.loc(span));
                format!("{}__at({})", c, cs.join(", "))
            } else {
                format!("{}({})", c, codes.join(", "))
            }
        };
        let res = if call == "0" {
            call
        } else {
            self.materialize(call, ty)
        };
        for ((v, a), h) in vals.iter().zip(plain.iter()).zip(handed) {
            if !h {
                let at = self.sub(&a.ty);
                self.drop_val(v, &at);
            }
        }
        Val {
            code: res,
            owned: self.managed(ty),
        }
    }

    /// A call through a trait method signature: pick the implementation for the concrete type.
    fn trait_call(&mut self, func: &str, targs: &[Ty], codes: &[String]) -> String {
        let self_t = self.sub(&targs[0]);
        let (tq, m) = func.rsplit_once('.').unwrap();
        let tkey = trait_key(tq);
        if let Ty::Dyn(k) = &self_t {
            let d = self.fresh();
            self.emit(format!("PgDyn {} = {};", d, codes[0]));
            return self.dyn_call(&k.clone(), m, &d, &codes[1..]);
        }
        if let Some(c) = self.user_impl(&tkey, &self_t, m) {
            return format!("{}({})", c, codes.join(", "));
        }
        if let Some(k) = ty_key(&self_t) {
            // default method or a user trait implemented for this type
            if let Some(fq) = self.p.methods.get(&(k, m.to_string())).cloned() {
                if self.impl_applies(&tkey, &self_t) {
                    let ta = match &self_t {
                        Ty::Adt(_, a) => a.clone(),
                        _ => vec![],
                    };
                    let c = self.request_fn(&fq, &ta);
                    return format!("{}({})", c, codes.join(", "));
                }
            }
        }
        match m {
            "eq" => self.eq_expr(&codes[0], &codes[1], &self_t),
            "cmp" => {
                let f = self.cmp_fn(&self_t);
                format!("((int64_t){}({}, {}))", f, codes[0], codes[1])
            }
            "hash" => {
                let f = self.hash_fn(&self_t);
                format!("{}({})", f, codes[0])
            }
            "show" => {
                let b = self.fresh();
                self.emit(format!("PgBuf {}; pg_buf_init(&{});", b, b));
                let sh = self.show_call(&format!("&{}", b), &codes[0], &self_t, true);
                self.emit(format!("{};", sh));
                format!("pg_buf_finish(&{})", b)
            }
            _ => panic!("no implementation of {} for {}", func, self_t),
        }
    }

    fn gen_binary(&mut self, op: BinOp, l: &TExpr, r: &TExpr, ty: &Ty, span: Span) -> Val {
        let lt = self.sub(&l.ty);
        let loc = self.loc(span);
        if matches!(op, BinOp::And | BinOp::Or) {
            let lv = self.gen_expr(l);
            let res = self.fresh();
            self.emit(format!("bool {} = {};", res, lv.code));
            let start = self.lines.len();
            self.indent += 1;
            let rv = self.gen_expr(r);
            self.indent -= 1;
            let rlines = self.lines.split_off(start);
            let cond = if op == BinOp::And {
                res.clone()
            } else {
                format!("!{}", res)
            };
            self.emit(format!("if ({}) {{", cond));
            self.lines.extend(rlines);
            self.emit(format!("    {} = {};", res, rv.code));
            self.emit("}");
            return Val {
                code: res,
                owned: false,
            };
        }
        let vals = self.gen_seq(&[l, r], false);
        let (a, b) = (vals[0].code.clone(), vals[1].code.clone());
        if let Ty::IntN(w) = lt {
            // computed in 64 bits, then checked to fit the width
            let (a, b) = (format!("(int64_t)({})", a), format!("(int64_t)({})", b));
            let wide = match op {
                BinOp::Add => format!("pg_add_i({}, {}, {})", a, b, loc),
                BinOp::Sub => format!("pg_sub_i({}, {}, {})", a, b, loc),
                BinOp::Mul => format!("pg_mul_i({}, {}, {})", a, b, loc),
                BinOp::Div => format!("pg_div_i({}, {}, {})", a, b, loc),
                BinOp::Rem => format!("pg_rem_i({}, {}, {})", a, b, loc),
                BinOp::Shl => format!("pg_shl_i({}, {}, {})", a, b, loc),
                BinOp::Shr => format!("pg_shr_i({}, {}, {})", a, b, loc),
                BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => {
                    format!("({} {} {})", a, op.symbol(), b)
                }
                _ => format!("({} {} {})", a, op.symbol(), b),
            };
            let code = match op {
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => wide,
                // the result of these always fits: `&`, `|` and `^` of two values of the
                // width (sign- or zero-extended) is one, `>>` only moves bits down and the
                // remainder is no larger than the dividend
                BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shr | BinOp::Rem => {
                    format!("(({}){})", w.c_type(), wide)
                }
                _ => format!("pg_fit_{}({}, {})", w.short(), wide, loc),
            };
            return Val { code, owned: false };
        }
        let key = (self.cur_fn.clone(), span.file, span.line, span.col);
        if lt == Ty::Int
            && matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul)
            && self.opts.contracts
            && self.p.ops_static.contains(&key)
        {
            // the verifier proved the result fits in 64 bits
            return Val {
                code: format!("({} {} {})", a, op.symbol(), b),
                owned: false,
            };
        }
        let code = match (op, &lt) {
            (BinOp::Add, Ty::Int) => format!("pg_add_i({}, {}, {})", a, b, loc),
            (BinOp::Sub, Ty::Int) => format!("pg_sub_i({}, {}, {})", a, b, loc),
            (BinOp::Mul, Ty::Int) => format!("pg_mul_i({}, {}, {})", a, b, loc),
            (BinOp::Div, Ty::Int) => format!("pg_div_i({}, {}, {})", a, b, loc),
            (BinOp::Rem, Ty::Int) => format!("pg_rem_i({}, {}, {})", a, b, loc),
            (BinOp::Shl, Ty::Int) => format!("pg_shl_i({}, {}, {})", a, b, loc),
            (BinOp::Shr, Ty::Int) => format!("pg_shr_i({}, {}, {})", a, b, loc),
            (BinOp::Add, Ty::Float) => format!("({} + {})", a, b),
            (BinOp::Sub, Ty::Float) => format!("({} - {})", a, b),
            (BinOp::Mul, Ty::Float) => format!("({} * {})", a, b),
            (BinOp::Div, Ty::Float) => format!("({} / {})", a, b),
            (BinOp::Add, Ty::Str) if vals[0].owned || self.move_cands.contains(&a) => {
                // the left string is ours (a temporary, or a local at its last use, whose
                // reference `own` takes): append in place when no one else holds it, so
                // `let t = s + x` in a loop is linear, as `s = s + x` is
                let a = self.own(vals[0].clone(), &lt);
                let res = self.materialize(format!("pg_str_append({}, {})", a, b), ty);
                self.drop_val(&vals[1], &lt);
                return Val {
                    code: res,
                    owned: true,
                };
            }
            (BinOp::Add, Ty::Str) => {
                let res = self.materialize(format!("pg_str_concat({}, {})", a, b), ty);
                self.drop_val(&vals[0], &lt);
                self.drop_val(&vals[1], &lt);
                return Val {
                    code: res,
                    owned: true,
                };
            }
            (BinOp::Add, Ty::Array(_)) if vals[0].owned || self.move_cands.contains(&a) => {
                // the left array is ours (as for strings above): append in place when no
                // one else holds it
                let a = self.own(vals[0].clone(), &lt);
                let res = self.materialize(format!("pg_arr_append({}, {})", a, b), ty);
                self.drop_val(&vals[1], &lt);
                return Val {
                    code: res,
                    owned: true,
                };
            }
            (BinOp::Add, Ty::Array(_)) => {
                let res = self.materialize(format!("pg_arr_concat({}, {})", a, b), ty);
                self.drop_val(&vals[0], &lt);
                self.drop_val(&vals[1], &lt);
                return Val {
                    code: res,
                    owned: true,
                };
            }
            (BinOp::Eq, _) | (BinOp::Ne, _) => {
                let eq = self.eq_expr(&a, &b, &lt);
                if op == BinOp::Ne {
                    format!("(!{})", eq)
                } else {
                    eq
                }
            }
            (_, Ty::Str) => {
                let sym = op.symbol();
                format!("(pg_str_cmp({}, {}) {} 0)", a, b, sym)
            }
            (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, t)
                if !matches!(t, Ty::Int | Ty::IntN(_) | Ty::Float | Ty::Bool) =>
            {
                let f = self.cmp_fn(&lt);
                format!("({}({}, {}) {} 0)", f, a, b, op.symbol())
            }
            _ => format!("({} {} {})", a, op.symbol(), b),
        };
        let any_owned = vals.iter().any(|v| v.owned && self.managed(&lt));
        if any_owned {
            let res = self.materialize(code, ty);
            self.drop_val(&vals[0], &lt);
            self.drop_val(&vals[1], &lt);
            return Val {
                code: res,
                owned: false,
            };
        }
        Val { code, owned: false }
    }

    fn pat_test(&mut self, p: &TPat, v: &str, t: &Ty) -> String {
        match p {
            TPat::Wild | TPat::Bind(_) => "1".into(),
            TPat::Int(i) => format!("({} == INT64_C({}))", v, i),
            TPat::Bool(b) => format!("({} == {})", v, b),
            TPat::Str(s) => {
                let l = self.lit(s);
                format!("pg_str_eq({}, {})", v, l)
            }
            TPat::Tuple(ps) => {
                let ts = match t {
                    Ty::Tuple(ts) => ts.clone(),
                    _ => unreachable!(),
                };
                let mut conds = vec![];
                for (i, (p, t)) in ps.iter().zip(ts.iter()).enumerate() {
                    let c = self.pat_test(p, &format!("({}).{}", v, format_args!("_{}", i)), t);
                    if c != "1" {
                        conds.push(c);
                    }
                }
                if conds.is_empty() {
                    "1".into()
                } else {
                    conds.join(" && ")
                }
            }
            TPat::Variant(idx, ps) => {
                let fts = match t {
                    Ty::Adt(n, args) => self.enum_variants(n, args)[*idx].1.clone(),
                    _ => unreachable!(),
                };
                let ar = self.enum_arrow(t);
                let mut conds = vec![format!("({}){}tag == {}", v, ar, idx)];
                for (k, (p, ft)) in ps.iter().zip(fts.iter()).enumerate() {
                    let c = self.pat_test(p, &format!("({}){}u.v{}.f{}", v, ar, idx, k), ft);
                    if c != "1" {
                        conds.push(c);
                    }
                }
                format!("({})", conds.join(" && "))
            }
            TPat::Or(alts) => {
                let cs: Vec<String> = alts.iter().map(|a| self.pat_test(a, v, t)).collect();
                if cs.iter().any(|c| c == "1") {
                    "1".into()
                } else {
                    format!("({})", cs.join(" || "))
                }
            }
            TPat::Slice(pre, rest, suf) => {
                let et = match t {
                    Ty::Array(e) => (**e).clone(),
                    _ => unreachable!(),
                };
                let ec = self.cty(&et);
                let fixed = pre.len() + suf.len();
                let mut conds = vec![if rest.is_some() {
                    format!("(({})->len >= {})", v, fixed)
                } else {
                    format!("(({})->len == {})", v, fixed)
                }];
                for (i, p) in pre.iter().enumerate() {
                    let c = self.pat_test(p, &format!("(({}*)({})->data)[{}]", ec, v, i), &et);
                    if c != "1" {
                        conds.push(c);
                    }
                }
                for (j, p) in suf.iter().enumerate() {
                    let idx = format!("({})->len - {}", v, suf.len() - j);
                    let c = self.pat_test(p, &format!("(({}*)({})->data)[{}]", ec, v, idx), &et);
                    if c != "1" {
                        conds.push(c);
                    }
                }
                format!("({})", conds.join(" && "))
            }
        }
    }

    fn pat_ids(p: &TPat, out: &mut Vec<LocalId>) {
        match p {
            TPat::Bind(id) => out.push(*id),
            TPat::Tuple(ps) | TPat::Variant(_, ps) => ps.iter().for_each(|p| Self::pat_ids(p, out)),
            TPat::Or(alts) => Self::pat_ids(&alts[0], out),
            TPat::Slice(pre, rest, suf) => {
                pre.iter()
                    .chain(suf.iter())
                    .for_each(|p| Self::pat_ids(p, out));
                if let Some(Some(id)) = rest {
                    out.push(*id);
                }
            }
            _ => {}
        }
    }

    /// Drop specialization: when the scrutinee cell is unique, the variables bound directly
    /// to its fields take over the field references (the fields are cleared); otherwise they
    /// retain them. Either way the variables become owned and can be moved further.
    /// In an arm chosen without a guard, variables bound directly to managed fields of a
    /// unique scrutinee take the fields' references (else they retain them). When they
    /// take every managed field and the arm reuses no cell (`free_cell`), the unique cell
    /// is freed there and then, without going through its release (drop specialization,
    /// as in Perceus).
    fn take_fields(&mut self, p: &TPat, scr: &str, st: &Ty, free_cell: bool) {
        let TPat::Variant(i, subs) = p else { return };
        let mut direct = vec![];
        for (k, sp) in subs.iter().enumerate() {
            if let TPat::Bind(id) = sp {
                let t = self.local_tys[*id].clone();
                if self.managed(&t) {
                    direct.push((k, *id, t));
                }
            }
        }
        if direct.is_empty() {
            return;
        }
        let all_taken = free_cell
            && match st {
                Ty::Adt(n, a) => {
                    let fts = self
                        .enum_variants(n, a)
                        .get(*i)
                        .map(|v| v.1.clone())
                        .unwrap_or_default();
                    let managed: Vec<usize> = fts
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| self.managed(t))
                        .map(|(k, _)| k)
                        .collect();
                    managed.len() == direct.len()
                        && managed.iter().zip(&direct).all(|(a, b)| *a == b.0)
                }
                _ => false,
            };
        self.emit(format!("if (PG_GET({}->rc) == 1) {{", scr));
        if all_taken {
            let c = self.cty(st);
            self.emit(format!(
                "    pg_node_free({scr}, sizeof(struct {c}_node)); {scr} = NULL;"
            ));
        }
        for (k, _, t) in &direct {
            if all_taken {
                break;
            }
            let c = self.cty(t);
            self.emit(format!("    {}->u.v{}.f{} = ({}){{0}};", scr, i, k, c));
        }
        self.emit("} else {");
        for (_, id, t) in &direct {
            if let Some(r) = self.retain_stmt(self.local_names[*id].clone(), t) {
                self.emit(format!("    {};", r));
            }
        }
        self.emit("}");
        for (_, id, t) in direct {
            let name = self.local_names[id].clone();
            self.locals[id] = Some(LKind::Owned(name.clone()));
            self.scopes.last_mut().unwrap().push((name, t));
        }
    }

    /// Variables bound directly to fields of a tuple scrutinee (an owned temporary) take
    /// over the fields' references.
    fn take_tuple_fields(&mut self, p: &TPat, scr: &str) {
        let TPat::Tuple(subs) = p else { return };
        for (k, sp) in subs.iter().enumerate() {
            if let TPat::Bind(id) = sp {
                let t = self.local_tys[*id].clone();
                if !self.managed(&t) {
                    continue;
                }
                let c = self.cty(&t);
                self.emit(format!("{}._{} = ({}){{0}};", scr, k, c));
                let name = self.local_names[*id].clone();
                self.locals[*id] = Some(LKind::Owned(name.clone()));
                self.scopes.last_mut().unwrap().push((name, t));
            }
        }
    }

    /// Variables bound directly to payload fields of an enum scrutinee held by value (an
    /// owned temporary) take over the fields' references, as for a tuple.
    fn take_variant_fields(&mut self, p: &TPat, scr: &str) {
        let TPat::Variant(i, subs) = p else { return };
        for (k, sp) in subs.iter().enumerate() {
            if let TPat::Bind(id) = sp {
                let t = self.local_tys[*id].clone();
                if !self.managed(&t) {
                    continue;
                }
                let c = self.cty(&t);
                self.emit(format!("{}.u.v{}.f{} = ({}){{0}};", scr, i, k, c));
                let name = self.local_names[*id].clone();
                self.locals[*id] = Some(LKind::Owned(name.clone()));
                self.scopes.last_mut().unwrap().push((name, t));
            }
        }
    }

    fn pat_bind(&mut self, p: &TPat, v: &str, t: &Ty) {
        match p {
            TPat::Bind(id) => {
                let c = self.cty(t);
                let name = self.local_names[*id].clone();
                if self.bind_assign {
                    self.emit(format!("{} = {};", name, v));
                } else {
                    self.emit(format!("{} {} = {}; (void){};", c, name, v, name));
                }
                self.locals[*id] = Some(LKind::Borrowed(name));
            }
            TPat::Or(alts) => {
                let mut ids = vec![];
                Self::pat_ids(&alts[0], &mut ids);
                if ids.is_empty() {
                    return;
                }
                for id in &ids {
                    let lt = self.local_tys[*id].clone();
                    let c = self.cty(&lt);
                    let n = self.local_names[*id].clone();
                    self.emit(format!("{} {}; (void){};", c, n, n));
                }
                let saved = self.bind_assign;
                self.bind_assign = true;
                for (i, a) in alts.iter().enumerate() {
                    let test = self.pat_test(a, v, t);
                    if i + 1 == alts.len() {
                        self.emit(if i == 0 {
                            "{".to_string()
                        } else {
                            "else {".to_string()
                        });
                    } else {
                        self.emit(format!(
                            "{}if ({}) {{",
                            if i == 0 { "" } else { "else " },
                            test
                        ));
                    }
                    self.indent += 1;
                    self.pat_bind(a, v, t);
                    self.indent -= 1;
                    self.emit("}");
                }
                self.bind_assign = saved;
            }
            TPat::Slice(pre, rest, suf) => {
                let et = match t {
                    Ty::Array(e) => (**e).clone(),
                    _ => unreachable!(),
                };
                let ec = self.cty(&et);
                for (i, p) in pre.iter().enumerate() {
                    self.pat_bind(p, &format!("(({}*)({})->data)[{}]", ec, v, i), &et);
                }
                for (j, p) in suf.iter().enumerate() {
                    let idx = format!("({})->len - {}", v, suf.len() - j);
                    self.pat_bind(p, &format!("(({}*)({})->data)[{}]", ec, v, idx), &et);
                }
                let managed_el = self.managed(&et);
                if rest.is_none()
                    && managed_el
                    && !pre.is_empty()
                    && suf.is_empty()
                    && self.take_slice_of.as_deref() == Some(v)
                    && pre
                        .iter()
                        .all(|p| matches!(p, TPat::Bind(_) | TPat::Wild | TPat::Str(_)))
                {
                    // `[x, y]` on a unique scrutinee: the variables take the elements over
                    // and the array, emptied, frees only its buffer
                    self.emit(format!("if (PG_GET({v}->rc) == 1) {{"));
                    for (i, p) in pre.iter().enumerate() {
                        if !matches!(p, TPat::Bind(_)) {
                            let el = format!("(({}*)({})->data)[{}]", ec, v, i);
                            if let Some(r) = self.release_stmt(el, &et) {
                                self.emit(format!("    {};", r));
                            }
                        }
                    }
                    self.emit(format!("    {v}->len = 0;"));
                    self.emit("} else {".to_string());
                    for p in pre {
                        if let TPat::Bind(id) = p {
                            let n = self.local_names[*id].clone();
                            if let Some(r) = self.retain_stmt(n, &et) {
                                self.emit(format!("    {};", r));
                            }
                        }
                    }
                    self.emit("}".to_string());
                    for p in pre {
                        if let TPat::Bind(id) = p {
                            let n = self.local_names[*id].clone();
                            self.locals[*id] = Some(LKind::Owned(n.clone()));
                            self.scopes.last_mut().unwrap().push((n, et.clone()));
                        }
                    }
                }
                let lazy = match (rest, &self.lazy_ctx) {
                    (Some(Some(id)), Some((sv, place, body, _))) => {
                        sv == v
                            && suf.is_empty()
                            && !pre.is_empty()
                            && (!managed_el
                                || pre.iter().all(|p| {
                                    matches!(p, TPat::Bind(_) | TPat::Wild | TPat::Str(_))
                                }))
                            && lazy_rest_ok(body, *id, place)
                    }
                    _ => false,
                };
                if lazy {
                    // `rest` only goes back into the place the array was read from: it is
                    // made there, when it is stored (see `gen_stmt`); the front variables
                    // own their values, since the array may lose them by then
                    let id = match rest {
                        Some(Some(id)) => *id,
                        _ => unreachable!(),
                    };
                    if managed_el {
                        for p in pre {
                            if let TPat::Bind(b) = p {
                                let n = self.local_names[*b].clone();
                                if let Some(r) = self.retain_stmt(n.clone(), &et) {
                                    self.emit(format!("{};", r));
                                }
                                self.locals[*b] = Some(LKind::Owned(n.clone()));
                                self.scopes.last_mut().unwrap().push((n, et.clone()));
                            }
                        }
                    }
                    let lb = self.lazy_ctx.as_ref().is_some_and(|c| c.3);
                    self.lazy_rest
                        .insert(id, (v.to_string(), pre.len(), et.clone(), lb));
                } else if let Some(Some(id)) = rest {
                    let name = self.local_names[*id].clone();
                    let slice = format!(
                        "pg_arr_slice({}, {}, ({})->len - {}, \"\")",
                        v,
                        pre.len(),
                        v,
                        suf.len()
                    );
                    let managed = self.managed(&et);
                    // with managed elements, the front elements must each be a variable
                    // (it takes the element's reference over) or match without binding
                    // (the element is released)
                    let front_ok = suf.is_empty()
                        && !pre.is_empty()
                        && (!managed
                            || pre
                                .iter()
                                .all(|p| matches!(p, TPat::Bind(_) | TPat::Wild | TPat::Str(_))));
                    if pre.is_empty() && !managed && self.take_slice_of.as_deref() == Some(v) {
                        // `[..rest, x]` on a unique scrutinee of scalars: `rest` takes the
                        // buffer, shortened (the elements after it were copied out)
                        self.emit(format!(
                            "PgArr *{name}; if (PG_GET({v}->rc) == 1) {{ {name} = {v}; {name}->len -= {}; {v} = NULL; }} else {name} = {slice};",
                            suf.len()
                        ));
                    } else if front_ok && self.take_slice_of.as_deref() == Some(v) {
                        // `[x, ..rest]` on a unique scrutinee: `rest` takes the buffer from
                        // its second element on (O(1), so a queue popped from the front
                        // is linear); the front elements leave the array
                        self.emit(format!("PgArr *{name}; if (PG_GET({v}->rc) == 1) {{"));
                        if managed {
                            for (i, p) in pre.iter().enumerate() {
                                if !matches!(p, TPat::Bind(_)) {
                                    let el = format!("(({}*)({})->data)[{}]", ec, v, i);
                                    if let Some(r) = self.release_stmt(el, &et) {
                                        self.emit(format!("    {};", r));
                                    }
                                }
                            }
                        }
                        self.emit(format!(
                            "    {name} = pg_arr_drop_front_sz({v}, {}, sizeof({})); {v} = NULL;",
                            pre.len(),
                            ec
                        ));
                        self.emit(format!("}} else {{ {name} = {slice};"));
                        if managed {
                            for p in pre {
                                if let TPat::Bind(id) = p {
                                    let n = self.local_names[*id].clone();
                                    if let Some(r) = self.retain_stmt(n, &et) {
                                        self.emit(format!("    {};", r));
                                    }
                                }
                            }
                        }
                        self.emit("}");
                        if managed {
                            // either way the front variables now own their values
                            for p in pre {
                                if let TPat::Bind(id) = p {
                                    let n = self.local_names[*id].clone();
                                    self.locals[*id] = Some(LKind::Owned(n.clone()));
                                    self.scopes.last_mut().unwrap().push((n, et.clone()));
                                }
                            }
                        }
                    } else {
                        self.emit(format!("PgArr *{} = {};", name, slice));
                    }
                    self.locals[*id] = Some(LKind::Owned(name.clone()));
                    self.scopes.last_mut().unwrap().push((name, t.clone()));
                }
            }
            TPat::Tuple(ps) => {
                let ts = match t {
                    Ty::Tuple(ts) => ts.clone(),
                    _ => unreachable!(),
                };
                for (i, (p, t)) in ps.iter().zip(ts.iter()).enumerate() {
                    self.pat_bind(p, &format!("({})._{}", v, i), t);
                }
            }
            TPat::Variant(idx, ps) => {
                let fts = match t {
                    Ty::Adt(n, args) => self.enum_variants(n, args)[*idx].1.clone(),
                    _ => unreachable!(),
                };
                let ar = self.enum_arrow(t);
                for (k, (p, ft)) in ps.iter().zip(fts.iter()).enumerate() {
                    self.pat_bind(p, &format!("({}){}u.v{}.f{}", v, ar, idx, k), ft);
                }
            }
            _ => {}
        }
    }

    fn gen_match(&mut self, s: &TExpr, arms: &[TArm], ty: &Ty, span: Span) -> Val {
        let st = self.sub(&s.ty);
        // a match on a variable that is dead at the start of some arms (`if let Some(x) =
        // v { ...; v = ... }`): the scrutinee takes the variable's reference, so it can be
        // unique and its fields taken, and the arms in which the variable is still live
        // (binding nothing, so nothing points into it) put it back first. Not with guards,
        // which run before an arm is chosen and may read the variable.
        let restore = match &s.kind {
            TExprKind::Local(id) if self.opts.moves && self.no_moves == 0 => {
                match (
                    self.locals[*id].clone(),
                    self.cur_restores.get(&crate::lastuse::key(s, *id)).cloned(),
                ) {
                    (Some(LKind::Owned(c)), Some(live))
                        if self.managed(&st)
                            && live.len() == arms.len()
                            && live.iter().any(|l| !l)
                            && arms.iter().all(|a| a.guard.is_none())
                            && arms.iter().zip(&live).all(|(a, l)| {
                                let mut ids = vec![];
                                Self::pat_ids(&a.pat, &mut ids);
                                !*l || ids.is_empty()
                            }) =>
                    {
                        Some((c, live))
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        let place_restore = if restore.is_none() {
            self.place_restore(s, arms)
        } else {
            None
        };
        let sc = self.cty(&st);
        let scr = self.fresh();
        // a match that binds only scalars and has no guards reads a borrowed scrutinee in
        // place: nothing points into it once an arm is chosen, so a body that changes the
        // matched variable is harmless, and no reference is taken or released
        let mut borrowed = false;
        let mut slot_ptr: Option<String> = None;
        let mut lazy_borrowed = false;
        if let Some((c, _)) = &restore {
            self.emit(format!("{sc} {scr} = {c}; {c} = ({sc}){{0}};"));
            if let Some(pl) = expr_place(s) {
                self.ixc_invalidate(&pl);
            }
        } else if let Some((place, _)) = &place_restore {
            let ptr = self.place_ptr(place);
            let pp = self.fresh();
            self.emit(format!("{sc} *{pp} = {ptr};"));
            self.emit(format!("{sc} {scr} = *{pp}; *{pp} = ({sc}){{0}};"));
            self.ixc_invalidate(place);
            slot_ptr = Some(pp);
        } else {
            let lazy_borrow = self.lazy_borrow(s, arms, &st);
            let sv = self.gen_expr(s);
            let no_guards = arms.iter().all(|a| a.guard.is_none());
            let scalar_binds = arms.iter().all(|a| {
                let mut ids = vec![];
                Self::pat_ids(&a.pat, &mut ids);
                ids.iter().all(|id| {
                    let t = self.local_tys[*id].clone();
                    !self.managed(&t)
                })
            });
            // a borrowed parameter lives through the call and cannot be reassigned, so
            // bindings may borrow its fields too
            // so does a borrowed cursor: reassigning it frees nothing
            let pinned = matches!(&s.kind, TExprKind::Local(id)
                if self.pinned.contains(id) || self.cur_cursors.contains(id));
            if lazy_borrow && !sv.owned && !self.move_cands.contains(&sv.code) {
                // every arm binds no variable or is `[x, ..rest]` whose `rest` only goes
                // back into the place, before anything else touches it: the array is read
                // in place, and the front variables own their elements
                borrowed = true;
                lazy_borrowed = true;
                self.emit(format!("{} {} = {};", sc, scr, sv.code));
            } else if no_guards
                && (scalar_binds || pinned)
                && self.managed(&st)
                && !sv.owned
                && !self.move_cands.contains(&sv.code)
            {
                borrowed = true;
                self.emit(format!("{} {} = {};", sc, scr, sv.code));
            } else {
                let so = self.own(sv, &st);
                self.emit(format!("{} {} = {};", sc, scr, so));
            }
        }
        // an array read from a place and kept there (see `lazy_rest_ok`)
        let lazy_place = if restore.is_none()
            && place_restore.is_none()
            && (!borrowed || lazy_borrowed)
            && self.opts.moves
            && self.no_moves == 0
            && matches!(st, Ty::Array(_))
        {
            expr_place(s)
        } else {
            None
        };
        let dest = if Self::is_unitlike(ty) {
            None
        } else {
            let ct = self.cty(ty);
            let r = self.fresh();
            self.emit(format!("{} {};", ct, r));
            Some(r)
        };
        let done = self.fresh();
        self.emit(format!("int {} = 0;", done));
        // the scrutinee temp must be released on every exit path out of the match
        self.scopes.push(vec![]);
        if self.managed(&st) && !borrowed {
            self.scopes
                .last_mut()
                .unwrap()
                .push((scr.clone(), st.clone()));
        }
        // a guarded arm with an or-pattern tries the guard with each alternative that
        // matches, in order: one arm per alternative (the body is generated for each)
        let mut expanded = Vec::new();
        for arm in arms {
            let alts = match &arm.guard {
                Some(_) if has_or(&arm.pat) => expand_or(&arm.pat),
                _ => vec![],
            };
            if alts.len() > 1 && alts.len() <= 16 {
                for p in alts {
                    expanded.push(TArm {
                        pat: p,
                        guard: arm.guard.clone(),
                        body: arm.body.clone(),
                    });
                }
            } else {
                expanded.push(arm.clone());
            }
        }
        // without guards the arms are an `if` / `else if` chain, and the last arm needs no
        // test when the earlier ones leave only what it matches (as a `match` lowered to a
        // decision tree would)
        let chain = expanded.iter().all(|a| a.guard.is_none());
        let last_total = chain && {
            let n_variants = match &st {
                Ty::Adt(n, a) if self.is_enum(&st) => Some(self.enum_variants(n, a).len()),
                _ => None,
            };
            let mut covered = HashSet::new();
            let mut total = false;
            for a in &expanded {
                if irrefutable(&a.pat) {
                    total = true;
                }
                if let TPat::Variant(i, ps) = &a.pat {
                    if ps.iter().all(irrefutable) {
                        covered.insert(*i);
                    }
                }
            }
            let last = expanded.last().map(|a| &a.pat);
            let last_ok = last.is_some_and(|p| {
                irrefutable(p) || matches!(p, TPat::Variant(_, ps) if ps.iter().all(irrefutable))
            });
            last_ok && (total || n_variants.is_some_and(|n| covered.len() == n))
        };
        let n_arms = expanded.len();
        // each arm starts from the checks made before the `match`
        let ixc_pre = self.ixc.clone();
        let ixc_log0 = self.ixc_log.len();
        for (ai, arm) in expanded.iter().enumerate() {
            self.ixc = ixc_pre.clone();
            if chain {
                if last_total && ai + 1 == n_arms {
                    self.emit(if ai == 0 { "{" } else { "else {" });
                } else {
                    let test = self.pat_test(&arm.pat, &scr, &st);
                    let kw = if ai == 0 { "if" } else { "else if" };
                    self.emit(format!("{kw} ({test}) {{"));
                }
            } else {
                let test = self.pat_test(&arm.pat, &scr, &st);
                self.emit(format!("if (!{} && {}) {{", done, test));
            }
            self.indent += 1;
            self.scopes.push(vec![]);
            // the variable is live here: it gets its reference back
            let put_back = match (&restore, &place_restore) {
                (Some((c, live)), _) if live[ai] => {
                    self.emit(format!("{c} = {scr}; {scr} = ({sc}){{0}};"));
                    true
                }
                (_, Some((place, live))) if live[ai] => {
                    let ptr = self.place_ptr(place);
                    self.emit(format!("*{ptr} = {scr}; {scr} = ({sc}){{0}};"));
                    true
                }
                _ => false,
            };
            // an arm chosen without a guard may take the scrutinee array (see `pat_bind`)
            self.take_slice_of = if arm.guard.is_none() && self.opts.moves && !borrowed {
                Some(scr.clone())
            } else {
                None
            };
            self.lazy_ctx = match (&lazy_place, &arm.guard) {
                (Some(pl), None) => {
                    Some((scr.clone(), pl.clone(), arm.body.clone(), lazy_borrowed))
                }
                _ => None,
            };
            self.pat_bind(&arm.pat, &scr, &st);
            self.take_slice_of = None;
            self.lazy_ctx = None;
            let slots0 = self.taken_slots.len();
            if let (Some((place, live)), Some(pp)) = (&place_restore, &slot_ptr) {
                if !live[ai] {
                    self.taken_slots.push((place.clone(), pp.clone()));
                    if matches!(st, Ty::Array(_)) {
                        self.slot_scr.insert(pp.clone(), scr.clone());
                    }
                }
            }
            let slot = if put_back || borrowed {
                None
            } else if self.opts.moves && matches!(st, Ty::Adt(..)) && self.boxed(&st) {
                // every constructor in the arm may take the cell (the first one run does)
                let mut tails = HashSet::new();
                walk_expr(
                    &arm.body,
                    &mut |e: &TExpr| {
                        if let TExprKind::Variant { args, .. } = &e.kind
                            && !args.is_empty()
                        {
                            tails.insert((e.span.file, e.span.line, e.span.col));
                        }
                    },
                    &mut |_| {},
                );
                Some((scr.clone(), mangle(&st), tails))
            } else {
                None
            };
            if let (Some((_, _, tails)), None) = (&slot, &arm.guard) {
                let free_cell = tails.is_empty();
                self.take_fields(&arm.pat, &scr, &st, free_cell);
            }
            if self.opts.moves && !borrowed && arm.guard.is_none() && matches!(st, Ty::Tuple(_)) {
                self.take_tuple_fields(&arm.pat, &scr);
            }
            if self.opts.moves
                && !put_back
                && !borrowed
                && arm.guard.is_none()
                && self.is_enum(&st)
                && self.managed(&st)
                && !self.boxed(&st)
            {
                self.take_variant_fields(&arm.pat, &scr);
            }
            self.reuse.push(slot);
            let body_block = TBlock {
                stmts: vec![],
                ty: arm.body.ty.clone(),
                tail: Some(Box::new(arm.body.clone())),
            };
            if let Some(g) = &arm.guard {
                let gv = self.gen_expr(g);
                self.emit(format!("if ({}) {{", gv.code));
                self.indent += 1;
                self.emit(format!("{} = 1;", done));
                self.gen_block_scoped(&body_block, dest.as_deref());
                self.indent -= 1;
                self.emit("}");
            } else {
                if !chain {
                    self.emit(format!("{} = 1;", done));
                }
                self.gen_block_scoped(&body_block, dest.as_deref());
            }
            self.taken_slots.truncate(slots0);
            let n = self.scopes.len() - 1;
            self.release_scopes_from(n);
            self.reuse.pop();
            self.scopes.pop();
            self.indent -= 1;
            self.emit("}");
        }
        self.ixc = self.ixc_survivors(ixc_pre, ixc_log0);
        let loc = self.loc(span);
        if !chain {
            self.emit(format!(
                "if (!{}) pg_panic(\"unreachable: no match arm\", {});",
                done, loc
            ));
        } else if !last_total {
            self.emit(format!(
                "else pg_panic(\"unreachable: no match arm\", {});",
                loc
            ));
        }
        let n = self.scopes.len() - 1;
        self.release_scopes_from(n);
        self.scopes.pop();
        match dest {
            Some(r) => Val {
                code: r,
                owned: true,
            },
            None => Val {
                code: "0".into(),
                owned: false,
            },
        }
    }

    fn gen_try(&mut self, inner: &TExpr, ty: &Ty, conv: Option<&ErrConv>) -> Val {
        let it = self.sub(&inner.ty);
        let iv = self.gen_expr(inner);
        let io = self.own(iv, &it);
        let ic = self.cty(&it);
        let t = self.fresh();
        self.emit(format!("{} {} = {};", ic, t, io));
        let is_option = matches!(&it, Ty::Adt(n, _) if n == "std.Option");
        let (ok_idx, fail_idx) = if is_option {
            (
                self.variant_index(&it, "Some"),
                self.variant_index(&it, "None"),
            )
        } else {
            (
                self.variant_index(&it, "Ok"),
                self.variant_index(&it, "Err"),
            )
        };
        let rt = self.ret_ty.clone();
        let rc = self.cty(&rt);
        let ar = self.enum_arrow(&it);
        self.emit(format!("if ({}{}tag == {}) {{", t, ar, fail_idx));
        self.indent += 1;
        let rv = if is_option {
            let none_idx = self.variant_index(&rt, "None");
            self.nullary(&rt, none_idx)
        } else {
            let err_idx = self.variant_index(&rt, "Err");
            let et = match &it {
                Ty::Adt(_, a) => a[1].clone(),
                _ => unreachable!(),
            };
            let payload = format!("{}{}u.v{}.f0", t, ar, fail_idx);
            let err = match conv {
                None | Some(ErrConv::Wrap(_)) => {
                    if let Some(r) = self.retain_stmt(payload.clone(), &et) {
                        self.emit(format!("{};", r));
                    }
                    payload
                }
                Some(ErrConv::Show) => {
                    let b = self.fresh();
                    self.emit(format!("PgBuf {b}; pg_buf_init(&{b});"));
                    let show = self.show_call(&format!("&{b}"), &payload, &et, false);
                    self.emit(format!("{show};"));
                    format!("pg_buf_finish(&{b})")
                }
            };
            let err = match conv {
                Some(ErrConv::Wrap(v)) => {
                    let target = match &rt {
                        Ty::Adt(_, a) => a[1].clone(),
                        _ => unreachable!(),
                    };
                    self.cty(&target);
                    let vi = self.variant_index(&target, v);
                    format!("mk_{}_{}({})", mangle(&target), vi, err)
                }
                _ => err,
            };
            format!("mk_{}_{}({})", mangle(&rt), err_idx, err)
        };
        let r = self.fresh();
        self.emit(format!("{} {} = {};", rc, r, rv));
        if let Some(rel) = self.release_stmt(t.clone(), &it) {
            self.emit(format!("{};", rel));
        }
        self.release_all();
        self.emit(format!("return {};", r));
        self.indent -= 1;
        self.emit("}");
        if Self::is_unitlike(ty) {
            if let Some(rel) = self.release_stmt(t, &it) {
                self.emit(format!("{};", rel));
            }
            return Val {
                code: "0".into(),
                owned: false,
            };
        }
        let vc = self.cty(ty);
        let v = self.fresh();
        self.emit(format!("{} {} = {}{}u.v{}.f0;", vc, v, t, ar, ok_idx));
        if let Some(r) = self.retain_stmt(v.clone(), ty) {
            self.emit(format!("{};", r));
        }
        if let Some(rel) = self.release_stmt(t, &it) {
            self.emit(format!("{};", rel));
        }
        Val {
            code: v,
            owned: self.managed(ty),
        }
    }

    fn mk_option(&mut self, opt_ty: &Ty, some: Option<String>) -> String {
        let m = mangle(opt_ty);
        let c = self.cty(opt_ty);
        match some {
            Some(payload) => {
                let i = self.variant_index(opt_ty, "Some");
                format!("mk_{}_{}({})", m, i, payload)
            }
            None => {
                let _ = c;
                let i = self.variant_index(opt_ty, "None");
                self.nullary(opt_ty, i)
            }
        }
    }

    fn gen_builtin(&mut self, op: Builtin, args: &[TArg], ty: &Ty, span: Span) -> Val {
        use Builtin::*;
        let loc = self.loc(span);
        if let (ArrRepeat, [a, n]) = (op, args) {
            if let (TExprKind::Array(xs), None, None) = (&a.expr.kind, &a.inout, &n.inout) {
                let et = match self.sub(&a.expr.ty) {
                    Ty::Array(e) => *e,
                    _ => unreachable!(),
                };
                if xs.len() == 1 && !self.managed(&et) {
                    let ec = self.cty(&et);
                    let xv = self.gen_expr(&xs[0]);
                    let x = self.fresh();
                    self.emit(format!("{ec} {x} = {};", xv.code));
                    let nv = self.gen_expr(&n.expr);
                    let d = self.desc(&et);
                    let r = self
                        .materialize(format!("pg_arr_fill(&{d}, &{x}, {}, {loc})", nv.code), ty);
                    return Val {
                        code: r,
                        owned: true,
                    };
                }
            }
        }
        let plain: Vec<&TExpr> = args
            .iter()
            .filter(|a| a.inout.is_none())
            .map(|a| &a.expr)
            .collect();
        let has_inout = args.iter().any(|a| a.inout.is_some());
        let vals = self.gen_seq(&plain, has_inout);
        let tys: Vec<Ty> = plain.iter().map(|e| self.sub(&e.ty)).collect();
        let slot = args
            .iter()
            .find_map(|a| a.inout.as_ref())
            .map(|p| p.clone());
        let slot_code = slot.as_ref().map(|p| self.place_ptr(p));
        let slot_elem = slot.as_ref().map(|p| match self.sub(&p.ty) {
            Ty::Array(e) => *e,
            t => t,
        });
        let v = |i: usize| vals[i].code.clone();
        let owned_result = |s: &mut Self, code: String| -> Val {
            let r = s.materialize(code, ty);
            Val {
                code: r,
                owned: true,
            }
        };
        let result = match op {
            Print | Println | Eprintln => {
                let nl = if op == Print { 0 } else { 1 };
                let stream = if op == Eprintln { "stderr" } else { "stdout" };
                if tys[1] == Ty::Str {
                    self.emit(format!("pg_io_print({}, {}, {});", v(1), nl, stream));
                } else {
                    let buf = self.fresh();
                    self.emit(format!("PgBuf {}; pg_buf_init(&{});", buf, buf));
                    let s = self.show_call(&format!("&{}", buf), &v(1), &tys[1], true);
                    self.emit(format!("{};", s));
                    self.emit(format!(
                        "{{ PgStr *s_ = pg_buf_finish(&{}); pg_io_print(s_, {}, {}); pg_str_release(s_); }}",
                        buf, nl, stream
                    ));
                }
                Val {
                    code: "0".into(),
                    owned: false,
                }
            }
            IoWatchStop => {
                self.emit("pg_watch_stop();".to_string());
                Val {
                    code: "0".into(),
                    owned: false,
                }
            }
            IoStopRequested => Val {
                code: self.materialize("(pg_stop_flag != 0)".into(), &Ty::Bool),
                owned: false,
            },
            ReadLine => {
                let s = self.fresh();
                self.emit(format!("PgStr *{} = pg_io_read_line();", s));
                let some = self.mk_option(ty, Some(s.clone()));
                let none = self.mk_option(ty, None);
                owned_result(self, format!("{} ? {} : {}", s, some, none))
            }
            ReadFile | WriteFile | FsReadBytes | FsWriteBytes => {
                let (ok_i, err_i) = (self.variant_index(ty, "Ok"), self.variant_index(ty, "Err"));
                let m = mangle(ty);
                let c = self.cty(ty);
                let r = self.fresh();
                let errv = self.fresh();
                if op == ReadFile || op == FsReadBytes {
                    self.emit(format!("PgStr *{} = NULL;", errv));
                    let content = self.fresh();
                    let (ct, f) = if op == ReadFile {
                        ("PgStr", "pg_io_read_text")
                    } else {
                        ("PgArr", "pg_io_read_bytes")
                    };
                    self.emit(format!("{} *{} = {}({}, &{});", ct, content, f, v(1), errv));
                    self.emit(format!(
                        "{c} {r} = {errv} ? mk_{m}_{err_i}({errv}) : mk_{m}_{ok_i}({content});"
                    ));
                } else {
                    let f = if op == WriteFile {
                        "pg_io_write_file"
                    } else {
                        "pg_io_write_bytes"
                    };
                    self.emit(format!("PgStr *{} = {}({}, {});", errv, f, v(1), v(2)));
                    self.emit(format!(
                        "{c} {r} = {errv} ? mk_{m}_{err_i}({errv}) : mk_{m}_{ok_i}(0);"
                    ));
                }
                Val {
                    code: r,
                    owned: true,
                }
            }
            Args => owned_result(self, "pg_io_args()".into()),
            BlackBox => {
                if Self::is_unitlike(&tys[0]) {
                    Val {
                        code: v(0),
                        owned: false,
                    }
                } else {
                    let c = self.cty(&tys[0]);
                    let t = self.fresh();
                    self.emit(format!("{c} {t} = {}; pg_black_box(&{t});", v(0)));
                    // the argument is released with the other arguments: the result holds
                    // a reference of its own
                    let owned = match self.retain_stmt(t.clone(), &tys[0]) {
                        Some(r) => {
                            self.emit(format!("{r};"));
                            true
                        }
                        None => false,
                    };
                    Val { code: t, owned }
                }
            }
            Exit => {
                // release what this function owns first, as a `return` would: the values are
                // freed at exit anyway, but a leak checker (`--sanitize`) that finds no pointer
                // to one (held only in a register) reports it as a real leak
                let code = self.fresh();
                self.emit(format!("int {} = (int)({});", code, v(1)));
                self.release_all();
                self.emit(format!("fflush(stdout); exit({});", code));
                Val {
                    code: "0".into(),
                    owned: false,
                }
            }
            ClockMs => Val {
                code: self.materialize("pg_io_clock_ms()".into(), &Ty::Int),
                owned: false,
            },
            ClockNs => Val {
                code: self.materialize("pg_io_clock_ns()".into(), &Ty::Int),
                owned: false,
            },
            ClockUnixMs => Val {
                code: self.materialize("pg_unix_ms()".into(), &Ty::Int),
                owned: false,
            },
            RandomInt => Val {
                code: self.materialize(
                    format!("pg_io_random_int({}, {}, {})", v(1), v(2), loc),
                    &Ty::Int,
                ),
                owned: false,
            },
            ProcRun | ProcRunInput => {
                let (ok_i, err_i) = (self.variant_index(ty, "Ok"), self.variant_index(ty, "Err"));
                let m = mangle(ty);
                let c = self.cty(ty);
                let ok_t = match ty {
                    Ty::Adt(_, a) => a[0].clone(),
                    _ => unreachable!(),
                };
                let okc = self.cty(&ok_t);
                let (errv, code, out, errs) =
                    (self.fresh(), self.fresh(), self.fresh(), self.fresh());
                let input = if op == ProcRunInput {
                    v(3)
                } else {
                    "NULL".into()
                };
                self.emit(format!(
                    "PgStr *{errv} = NULL, *{out} = NULL, *{errs} = NULL; int64_t {code} = 0;"
                ));
                self.emit(format!(
                    "pg_proc_run({}, {}, {input}, &{code}, &{out}, &{errs}, &{errv});",
                    v(1),
                    v(2)
                ));
                let r = self.fresh();
                self.emit(format!(
                    "{c} {r} = {errv} ? mk_{m}_{err_i}({errv}) : mk_{m}_{ok_i}(({okc}){{ {code}, {out}, {errs} }});"
                ));
                Val {
                    code: r,
                    owned: true,
                }
            }
            ProcExec | ChildWait => {
                let (ok_i, err_i) = (self.variant_index(ty, "Ok"), self.variant_index(ty, "Err"));
                let m = mangle(ty);
                let c = self.cty(ty);
                let ok_t = match ty {
                    Ty::Adt(_, a) => a[0].clone(),
                    _ => unreachable!(),
                };
                let okc = self.cty(&ok_t);
                let (errv, code, sig, to, tr, el, out, errs) = (
                    self.fresh(),
                    self.fresh(),
                    self.fresh(),
                    self.fresh(),
                    self.fresh(),
                    self.fresh(),
                    self.fresh(),
                    self.fresh(),
                );
                self.emit(format!(
                    "PgStr *{errv} = NULL; PgArr *{out} = NULL, *{errs} = NULL; int64_t {code} = 0, {sig} = 0, {el} = 0; bool {to} = false, {tr} = false;"
                ));
                if op == ChildWait {
                    self.emit(format!(
                        "pg_child_wait(({}).f_id, {}, &{code}, &{sig}, &{to}, &{tr}, &{el}, &{out}, &{errs}, &{errv});",
                        v(0),
                        v(1)
                    ));
                } else {
                    self.emit(format!(
                        "pg_proc_exec({}, {}, {}, {}, {}, {}, {}, &{code}, &{sig}, &{to}, &{tr}, &{el}, &{out}, &{errs}, &{errv});",
                        v(1),
                        v(2),
                        v(3),
                        v(4),
                        v(5),
                        v(6),
                        v(7)
                    ));
                }
                let r = self.fresh();
                self.emit(format!(
                    "{c} {r} = {errv} ? mk_{m}_{err_i}({errv}) : mk_{m}_{ok_i}(({okc}){{ .f_code = {code}, .f_signal = {sig}, .f_timed_out = {to}, .f_truncated = {tr}, .f_elapsed_ms = {el}, .f_stdout = {out}, .f_stderr = {errs} }});"
                ));
                Val {
                    code: r,
                    owned: true,
                }
            }
            CapFs | CapNet | CapClock | CapRand | CapEnv | CapConsole | CapProc => {
                let c = self.cty(ty);
                let r = self.fresh();
                self.emit(format!("{} {} = {{ 0 }};", c, r));
                Val {
                    code: r,
                    owned: false,
                }
            }
            FsAppend | FsRemove | TcpWrite | TcpWriteBytes | FileWrite => {
                let (ok_i, err_i) = (self.variant_index(ty, "Ok"), self.variant_index(ty, "Err"));
                let m = mangle(ty);
                let c = self.cty(ty);
                let errv = self.fresh();
                let call = match op {
                    FsAppend => format!("pg_fs_append({}, {})", v(1), v(2)),
                    FsRemove => format!("pg_fs_remove({})", v(1)),
                    TcpWriteBytes => format!("pg_tcp_write_bytes(({}).f_fd, {})", v(0), v(1)),
                    FileWrite => format!("pg_file_write(({}).f_fd, {}, {})", v(0), v(1), v(2)),
                    _ => format!("pg_tcp_write(({}).f_fd, {})", v(0), v(1)),
                };
                self.emit(format!("PgStr *{} = {};", errv, call));
                let r = self.fresh();
                self.emit(format!(
                    "{c} {r} = {errv} ? mk_{m}_{err_i}({errv}) : mk_{m}_{ok_i}(0);"
                ));
                Val {
                    code: r,
                    owned: true,
                }
            }
            CPtrIsNull => Val {
                code: self.materialize(format!("({} == NULL)", v(0)), &Ty::Bool),
                owned: false,
            },
            CPtrAddr => Val {
                code: self.materialize(format!("((int64_t)(intptr_t){})", v(0)), &Ty::Int),
                owned: false,
            },
            FsExists => Val {
                code: self.materialize(format!("pg_fs_exists({})", v(1)), &Ty::Bool),
                owned: false,
            },
            FsIsDir => Val {
                code: self.materialize(format!("pg_fs_is_dir({})", v(1)), &Ty::Bool),
                owned: false,
            },
            FsListDir | FsSys | FsReadLink | FsReadRange | NetPoll | TcpWriteSome | TcpRead
            | TcpReadBytes | TcpConnect | TcpListen | TcpAccept | FsOpen | FileRead | FileCtl
            | TcpListenOn | TcpCtl | ChildCtl | ProcSpawn | TcpAcceptNow => {
                let (ok_i, err_i) = (self.variant_index(ty, "Ok"), self.variant_index(ty, "Err"));
                let m = mangle(ty);
                let c = self.cty(ty);
                let errv = self.fresh();
                self.emit(format!("PgStr *{} = NULL;", errv));
                let okv = self.fresh();
                let ok_t = match ty {
                    Ty::Adt(_, a) => a[0].clone(),
                    _ => unreachable!(),
                };
                let okc = self.cty(&ok_t);
                let call = match op {
                    FsListDir => format!("pg_fs_list_dir({}, &{})", v(1), errv),
                    FsSys => format!(
                        "pg_fs_sys({}, {}, {}, {}, &{})",
                        v(1),
                        v(2),
                        v(3),
                        v(4),
                        errv
                    ),
                    FsReadLink => format!("pg_fs_read_link({}, &{})", v(1), errv),
                    NetPoll => format!("pg_net_poll({}, {}, {}, &{})", v(1), v(2), v(3), errv),
                    TcpWriteSome => {
                        format!("pg_tcp_write_some(({}).f_fd, {}, &{})", v(0), v(1), errv)
                    }
                    FsReadRange => {
                        format!("pg_fs_read_range({}, {}, {}, &{})", v(1), v(2), v(3), errv)
                    }
                    TcpRead => format!("pg_tcp_read(({}).f_fd, {}, &{})", v(0), v(1), errv),
                    TcpReadBytes => {
                        format!("pg_tcp_read_bytes(({}).f_fd, {}, &{})", v(0), v(1), errv)
                    }
                    TcpConnect => format!("pg_tcp_connect({}, {}, &{})", v(1), v(2), errv),
                    FsOpen => format!("pg_file_open({}, {}, &{})", v(1), v(2), errv),
                    FileRead => {
                        format!(
                            "pg_file_read(({}).f_fd, {}, {}, &{})",
                            v(0),
                            v(1),
                            v(2),
                            errv
                        )
                    }
                    FileCtl => {
                        format!(
                            "pg_file_ctl(({}).f_fd, {}, {}, &{})",
                            v(0),
                            v(1),
                            v(2),
                            errv
                        )
                    }
                    TcpCtl => {
                        format!("pg_tcp_ctl(({}).f_fd, {}, {}, &{})", v(0), v(1), v(2), errv)
                    }
                    ChildCtl => {
                        format!(
                            "pg_child_ctl(({}).f_id, {}, {}, &{})",
                            v(0),
                            v(1),
                            v(2),
                            errv
                        )
                    }
                    ProcSpawn => format!(
                        "pg_proc_spawn({}, {}, {}, {}, {}, {}, {}, &{})",
                        v(1),
                        v(2),
                        v(3),
                        v(4),
                        v(5),
                        v(6),
                        v(7),
                        errv
                    ),
                    TcpAcceptNow => format!("pg_tcp_accept_now(({}).f_fd, &{})", v(0), errv),
                    TcpListen => format!("pg_tcp_listen({}, &{})", v(1), errv),
                    TcpListenOn => format!("pg_tcp_listen_on({}, {}, &{})", v(1), v(2), errv),
                    _ => format!("pg_tcp_accept(({}).f_fd, &{})", v(0), errv),
                };
                if matches!(
                    op,
                    TcpConnect | TcpListen | TcpAccept | FsOpen | TcpListenOn
                ) {
                    self.emit(format!("{okc} {okv} = {{ {call} }};"));
                } else {
                    self.emit(format!("{okc} {okv} = {call};"));
                }
                let r = self.fresh();
                self.emit(format!(
                    "{c} {r} = {errv} ? mk_{m}_{err_i}({errv}) : mk_{m}_{ok_i}({okv});"
                ));
                Val {
                    code: r,
                    owned: true,
                }
            }
            ClockSleep => {
                self.emit(format!("pg_clock_sleep_ms({});", v(1)));
                Val {
                    code: "0".into(),
                    owned: false,
                }
            }
            RandFloat => Val {
                code: self.materialize("pg_rand_float()".into(), &Ty::Float),
                owned: false,
            },
            CatchPanic => {
                let sv = self.fresh();
                self.emit(format!("PgStr *{} = pg_catch({});", sv, v(0)));
                let some = self.mk_option(ty, Some(sv.clone()));
                let none = self.mk_option(ty, None);
                owned_result(self, format!("{} ? {} : {}", sv, some, none))
            }
            EnvVar => {
                let sv = self.fresh();
                self.emit(format!("PgStr *{} = pg_env_var({});", sv, v(1)));
                let some = self.mk_option(ty, Some(sv.clone()));
                let none = self.mk_option(ty, None);
                owned_result(self, format!("{} ? {} : {}", sv, some, none))
            }
            TcpPeer => owned_result(self, format!("pg_tcp_peer(({}).f_fd)", v(0))),
            TcpPort => Val {
                code: self.materialize(format!("pg_tcp_port(({}).f_fd)", v(0)), &Ty::Int),
                owned: false,
            },
            TcpClose => {
                self.emit(format!("pg_tcp_close(({}).f_fd);", v(0)));
                Val {
                    code: "0".into(),
                    owned: false,
                }
            }
            // a length the verifier proved constant
            ArrLen
                if self.opts.contracts
                    && self.p.len_static.contains_key(&(
                        self.cur_fn.clone(),
                        span.file,
                        span.line,
                        span.col,
                    )) =>
            {
                let k = self.p.len_static[&(self.cur_fn.clone(), span.file, span.line, span.col)];
                Val {
                    code: format!("((void)({}), INT64_C({}))", v(0), k),
                    owned: false,
                }
            }
            ArrLen => Val {
                code: format!("({})->len", v(0)),
                owned: false,
            },
            ArrPush => {
                let et = slot_elem.clone().unwrap();
                let o = self.own(vals[0].clone(), &et);
                let ec = self.cty(&et);
                let tmp = self.fresh();
                self.emit(format!("{} {} = {};", ec, tmp, o));
                self.emit(format!(
                    "*({ec}*)pg_arr_push_at({}, sizeof({ec})) = {};",
                    slot_code.clone().unwrap(),
                    tmp
                ));
                return Val {
                    code: "0".into(),
                    owned: false,
                };
            }
            ArrPop => {
                let et = slot_elem.clone().unwrap();
                let ec = self.cty(&et);
                let e = self.fresh();
                let r = self.fresh();
                let c = self.cty(ty);
                self.emit(format!("{} {};", ec, e));
                let some = self.mk_option(ty, Some(e.clone()));
                let none = self.mk_option(ty, None);
                self.emit(format!(
                    "{} {} = pg_arr_pop({}, &{}, sizeof({})) ? {} : {};",
                    c,
                    r,
                    slot_code.clone().unwrap(),
                    e,
                    ec,
                    some,
                    none
                ));
                return Val {
                    code: r,
                    owned: true,
                };
            }
            ArrInsert => {
                let et = slot_elem.clone().unwrap();
                let o = self.own(vals[1].clone(), &et);
                let ec = self.cty(&et);
                let tmp = self.fresh();
                self.emit(format!("{} {} = {};", ec, tmp, o));
                self.emit(format!(
                    "pg_arr_insert({}, {}, &{}, {});",
                    slot_code.clone().unwrap(),
                    v(0),
                    tmp,
                    loc
                ));
                return Val {
                    code: "0".into(),
                    owned: false,
                };
            }
            ArrRemove => {
                let et = slot_elem.clone().unwrap();
                let ec = self.cty(&et);
                let tmp = self.fresh();
                self.emit(format!("{} {};", ec, tmp));
                self.emit(format!(
                    "pg_arr_remove({}, {}, &{}, {});",
                    slot_code.clone().unwrap(),
                    v(0),
                    tmp,
                    loc
                ));
                return Val {
                    code: tmp,
                    owned: self.managed(&et),
                };
            }
            ArrTruncate => {
                self.emit(format!(
                    "pg_arr_truncate({}, {}, {});",
                    slot_code.clone().unwrap(),
                    v(0),
                    loc
                ));
                return Val {
                    code: "0".into(),
                    owned: false,
                };
            }
            ArrClear => {
                self.emit(format!("pg_arr_clear({});", slot_code.clone().unwrap()));
                return Val {
                    code: "0".into(),
                    owned: false,
                };
            }
            ArrReverse => {
                self.emit(format!("pg_arr_reverse({});", slot_code.clone().unwrap()));
                return Val {
                    code: "0".into(),
                    owned: false,
                };
            }
            ArrSort => {
                let et = slot_elem.clone().unwrap();
                if et == Ty::Int || et == Ty::Float {
                    let f = if et == Ty::Int {
                        "pg_arr_sort_Int"
                    } else {
                        "pg_arr_sort_Float"
                    };
                    self.emit(format!("{}({});", f, slot_code.clone().unwrap()));
                    return Val {
                        code: "0".into(),
                        owned: false,
                    };
                }
                let cmp = match et {
                    Ty::Int => "pg_cmp_Int".to_string(),
                    Ty::Float => "pg_cmp_Float".to_string(),
                    Ty::Str => "pg_cmp_Str".to_string(),
                    Ty::Bool => "pg_cmp_Bool".to_string(),
                    _ => {
                        self.cmp_fn(&et);
                        format!("cmpv_{}", mangle(&et))
                    }
                };
                self.emit(format!(
                    "pg_arr_sort({}, {});",
                    slot_code.clone().unwrap(),
                    cmp
                ));
                return Val {
                    code: "0".into(),
                    owned: false,
                };
            }
            ArrSlice => owned_result(
                self,
                format!("pg_arr_slice({}, {}, {}, {})", v(0), v(1), v(2), loc),
            ),
            ArrConcat => owned_result(self, format!("pg_arr_concat({}, {})", v(0), v(1))),
            ArrRepeat => owned_result(self, format!("pg_arr_repeat({}, {}, {})", v(0), v(1), loc)),
            ArrJoin => owned_result(self, format!("pg_arr_join({}, {})", v(0), v(1))),
            ArrContains => {
                let et = match &tys[0] {
                    Ty::Array(e) => (**e).clone(),
                    _ => unreachable!(),
                };
                let ec = self.cty(&et);
                let r = self.fresh();
                let k = self.fresh();
                let eq = self.eq_expr(&format!("(({}*)({})->data)[{}]", ec, v(0), k), &v(1), &et);
                self.emit(format!("bool {} = false;", r));
                self.emit(format!(
                    "for (int64_t {k} = 0; {k} < ({})->len; {k}++) if ({eq}) {{ {r} = true; break; }}",
                    v(0)
                ));
                Val {
                    code: r,
                    owned: false,
                }
            }
            StrLen => Val {
                code: format!("({})->len", v(0)),
                owned: false,
            },
            StrSlice => owned_result(
                self,
                format!("pg_str_slice({}, {}, {}, {})", v(0), v(1), v(2), loc),
            ),
            StrSplit => owned_result(self, format!("pg_str_split({}, {})", v(0), v(1))),
            StrTrim => owned_result(self, format!("pg_str_trim({})", v(0))),
            StrUpper => owned_result(self, format!("pg_str_case({}, 1)", v(0))),
            StrLower => owned_result(self, format!("pg_str_case({}, 0)", v(0))),
            StrContains => Val {
                code: self.materialize(format!("pg_str_contains({}, {})", v(0), v(1)), &Ty::Bool),
                owned: false,
            },
            StrStartsWith => Val {
                code: self
                    .materialize(format!("pg_str_starts_with({}, {})", v(0), v(1)), &Ty::Bool),
                owned: false,
            },
            StrEndsWith => Val {
                code: self.materialize(format!("pg_str_ends_with({}, {})", v(0), v(1)), &Ty::Bool),
                owned: false,
            },
            StrFind => {
                let i = self.materialize(format!("pg_str_find({}, {})", v(0), v(1)), &Ty::Int);
                let some = self.mk_option(ty, Some(i.clone()));
                let none = self.mk_option(ty, None);
                owned_result(self, format!("{} >= 0 ? {} : {}", i, some, none))
            }
            StrParseInt | StrParseFloat => {
                let ok = self.fresh();
                self.emit(format!("bool {};", ok));
                let (f, t) = if op == StrParseInt {
                    ("pg_str_parse_int", Ty::Int)
                } else {
                    ("pg_str_parse_float", Ty::Float)
                };
                let x = self.materialize(format!("{}({}, &{})", f, v(0), ok), &t);
                let some = self.mk_option(ty, Some(x));
                let none = self.mk_option(ty, None);
                owned_result(self, format!("{} ? {} : {}", ok, some, none))
            }
            StrByteAt => Val {
                code: self.materialize(
                    format!("pg_str_byte_at({}, {}, {})", v(0), v(1), loc),
                    &Ty::Int,
                ),
                owned: false,
            },
            StrChars => owned_result(self, format!("pg_str_chars({})", v(0))),
            StrCodePoints => owned_result(self, format!("pg_str_code_points({})", v(0))),
            StrLines => owned_result(self, format!("pg_str_lines({})", v(0))),
            StrReplace => owned_result(
                self,
                format!("pg_str_replace({}, {}, {})", v(0), v(1), v(2)),
            ),
            StrRepeat => owned_result(self, format!("pg_str_repeat({}, {}, {})", v(0), v(1), loc)),
            StrFromChar => owned_result(self, format!("pg_str_from_char({}, {})", v(0), loc)),
            BytesUtf8Lossy => owned_result(self, format!("pg_bytes_utf8_lossy({})", v(0))),
            IntToFloat => Val {
                code: format!("((double){})", v(0)),
                owned: false,
            },
            IntToW(w) => Val {
                code: format!("pg_fit_{}({}, {})", w.short(), v(0), loc),
                owned: false,
            },
            WToInt => Val {
                code: format!("((int64_t)({}))", v(0)),
                owned: false,
            },
            WToFloat => Val {
                code: format!("((double)({}))", v(0)),
                owned: false,
            },
            IntWrapAdd | IntWrapSub | IntWrapMul => {
                let o = match op {
                    IntWrapAdd => "+",
                    IntWrapSub => "-",
                    _ => "*",
                };
                Val {
                    code: format!(
                        "((int64_t)((uint64_t)({}) {} (uint64_t)({})))",
                        v(0),
                        o,
                        v(1)
                    ),
                    owned: false,
                }
            }
            IntCheckedAdd | IntCheckedSub | IntCheckedMul => {
                let f = match op {
                    IntCheckedAdd => "add",
                    IntCheckedSub => "sub",
                    _ => "mul",
                };
                let r = self.fresh();
                self.emit(format!(
                    "int64_t {r}; bool {r}_o = __builtin_{f}_overflow({}, {}, &{r});",
                    v(0),
                    v(1)
                ));
                let some = self.mk_option(ty, Some(r.clone()));
                let none = self.mk_option(ty, None);
                owned_result(self, format!("({r}_o ? {none} : {some})"))
            }
            IntRotl | IntRotr => Val {
                // the rotate idiom GCC and Clang compile to one instruction
                code: format!(
                    "((int64_t)pg_rot64((uint64_t)({}), (unsigned)(({}) & 63), {}))",
                    v(0),
                    v(1),
                    if matches!(op, IntRotl) { 1 } else { 0 }
                ),
                owned: false,
            },
            WWrapAdd | WWrapSub | WWrapMul => {
                let Ty::IntN(w) = ty else { unreachable!() };
                let o = match op {
                    WWrapAdd => "+",
                    WWrapSub => "-",
                    _ => "*",
                };
                // in uint32_t (no promotion to signed int, no overflow in C), truncated to
                // the unsigned type of the width, then to the type itself
                let u = w.c_type().trim_start_matches('u');
                Val {
                    code: format!(
                        "(({})(u{})((uint32_t)(u{})({}) {} (uint32_t)(u{})({})))",
                        w.c_type(),
                        u,
                        u,
                        v(0),
                        o,
                        u,
                        v(1)
                    ),
                    owned: false,
                }
            }
            WRotl | WRotr => {
                let Ty::IntN(w) = ty else { unreachable!() };
                let bits = match w {
                    IntW::I8 | IntW::U8 => 8,
                    IntW::I16 | IntW::U16 => 16,
                    _ => 32,
                };
                Val {
                    code: format!(
                        "(({})pg_rot{}((uint{}_t)({}), (unsigned)(({}) & {}), {}))",
                        w.c_type(),
                        bits,
                        bits,
                        v(0),
                        v(1),
                        bits - 1,
                        if matches!(op, WRotl) { 1 } else { 0 }
                    ),
                    owned: false,
                }
            }
            IntWrapShl | IntLogicalShr => Val {
                code: format!(
                    "((int64_t)((uint64_t)({}) {} ((uint64_t)({}) & 63)))",
                    v(0),
                    if matches!(op, IntWrapShl) { "<<" } else { ">>" },
                    v(1)
                ),
                owned: false,
            },
            IntCountOnes | IntLeadingZeros | IntTrailingZeros => Val {
                code: format!(
                    "{}({})",
                    match op {
                        IntCountOnes => "pg_count_ones",
                        IntLeadingZeros => "pg_leading_zeros",
                        _ => "pg_trailing_zeros",
                    },
                    v(0)
                ),
                owned: false,
            },
            FloatToBits => Val {
                code: format!("pg_f64_bits({})", v(0)),
                owned: false,
            },
            FloatFromBits => Val {
                code: format!("pg_f64_from_bits({})", v(0)),
                owned: false,
            },
            StrBytes => owned_result(self, format!("pg_str_bytes({})", v(0))),
            BytesUtf8 => {
                let s = self.materialize(format!("pg_bytes_utf8({})", v(0)), &Ty::Str);
                let some = self.mk_option(ty, Some(s.clone()));
                let none = self.mk_option(ty, None);
                owned_result(self, format!("{} ? {} : {}", s, some, none))
            }
            // the verifier proved the argument is not the most negative integer
            IntAbs
                if self.opts.contracts
                    && self.p.ops_static.contains(&(
                        self.cur_fn.clone(),
                        span.file,
                        span.line,
                        span.col,
                    )) =>
            {
                Val {
                    code: format!("pg_abs_u({})", v(0)),
                    owned: false,
                }
            }
            IntAbs => Val {
                code: format!("pg_abs_i({}, {})", v(0), loc),
                owned: false,
            },
            FloatToInt => Val {
                code: format!("pg_f2i({}, {})", v(0), loc),
                owned: false,
            },
            FloatSqrt => Val {
                code: format!("sqrt({})", v(0)),
                owned: false,
            },
            FloatFloor => Val {
                code: format!("floor({})", v(0)),
                owned: false,
            },
            FloatCeil => Val {
                code: format!("ceil({})", v(0)),
                owned: false,
            },
            FloatRound => Val {
                code: format!("round({})", v(0)),
                owned: false,
            },
            FloatSin => Val {
                code: format!("sin({})", v(0)),
                owned: false,
            },
            FloatCos => Val {
                code: format!("cos({})", v(0)),
                owned: false,
            },
            FloatLn => Val {
                code: format!("log({})", v(0)),
                owned: false,
            },
            FloatAbs => Val {
                code: format!("fabs({})", v(0)),
                owned: false,
            },
            FloatPow => Val {
                code: format!("pow({}, {})", v(0), v(1)),
                owned: false,
            },
            FloatIsNan => Val {
                code: format!("(bool)isnan({})", v(0)),
                owned: false,
            },
            FloatIsInf => Val {
                code: format!("(bool)isinf({})", v(0)),
                owned: false,
            },
            FloatIsFinite => Val {
                code: format!("(bool)isfinite({})", v(0)),
                owned: false,
            },
            FloatMath(f) => Val {
                code: format!("{}({})", f, v(0)),
                owned: false,
            },
            FloatMath2(f) => Val {
                code: format!("{}({}, {})", f, v(0), v(1)),
                owned: false,
            },
            FloatToFixed => owned_result(
                self,
                format!("pg_float_to_fixed({}, {}, {})", v(0), v(1), loc),
            ),
            Show => {
                let buf = self.fresh();
                self.emit(format!("PgBuf {}; pg_buf_init(&{});", buf, buf));
                let s = self.show_call(&format!("&{}", buf), &v(0), &tys[0], true);
                self.emit(format!("{};", s));
                owned_result(self, format!("pg_buf_finish(&{})", buf))
            }
            Panic => {
                self.emit(format!("pg_panic(({})->data, {});", v(0), loc));
                Val {
                    code: "0".into(),
                    owned: false,
                }
            }
            Todo => {
                self.emit(format!(
                    "pg_panic(\"not yet implemented (todo)\", {});",
                    loc
                ));
                Val {
                    code: "0".into(),
                    owned: false,
                }
            }
            ParMap | ParMapIo | ThreadsIo => {
                self.uses_threads = true;
                let io = op != ParMap;
                let (xi, fi) = if io { (1, 2) } else { (0, 1) };
                let et = match &tys[xi] {
                    Ty::Array(e) => (**e).clone(),
                    _ => unreachable!(),
                };
                let ut = match ty {
                    Ty::Array(e) => (**e).clone(),
                    _ => unreachable!(),
                };
                let ec = self.cty(&et);
                let uc = self.cty(&ut);
                let ud = self.desc(&ut);
                let m = format!("{}{}", mangle(&tys[fi]), if io { "_io" } else { "" });
                if self.par_done.insert(format!("map_{}", m)) {
                    // the element is borrowed from the input: retained if `f` consumes it
                    let keep = self
                        .retain_if_owned("c->f", if io { 1 } else { 0 }, "x", &et)
                        .unwrap_or_default();
                    let (fsig, farg) = if io {
                        (format!("PgEnv*, pg_unit, {}", ec), "c->f.env, 0, x")
                    } else {
                        (format!("PgEnv*, {}", ec), "c->f.env, x")
                    };
                    let _ = writeln!(
                        self.env_defs,
                        "typedef struct {{ PgArr *xs; PgArr *out; PgFn f; }} ParCtx_{m};"
                    );
                    let _ = writeln!(
                        self.helper_protos,
                        "static void par_body_{m}(void *c_, int64_t i);"
                    );
                    let _ = writeln!(
                        self.helpers,
                        "static void par_body_{m}(void *c_, int64_t i) {{ ParCtx_{m} *c = c_; {ec} x = (({ec}*)c->xs->data)[i]; {keep} (({uc}*)c->out->data)[i] = (({uc} (*)({fsig}))c->f.fn)({farg}); }}"
                    );
                }
                let out = self.fresh();
                let ctx = self.fresh();
                self.emit(format!(
                    "PgArr *{out} = pg_arr_new(&{ud}, {xs}->len); {out}->len = {xs}->len;",
                    xs = v(xi)
                ));
                self.emit(format!(
                    "ParCtx_{m} {ctx} = {{ {}, {out}, {} }};",
                    v(xi),
                    v(fi)
                ));
                let every = if op == ThreadsIo { 1 } else { 0 };
                self.emit(format!(
                    "pg_par_for_n({}->len, par_body_{m}, &{ctx}, {every});",
                    v(xi)
                ));
                Val {
                    code: out,
                    owned: true,
                }
            }
            TasksAll | TasksRace | Timeout => {
                self.uses_threads = true;
                // (io, tasks) or (io, ms, task)
                let (ut, n_code, fs_code, one) = match op {
                    Timeout => {
                        let ut = match ty {
                            Ty::Adt(_, a) => a[0].clone(),
                            _ => unreachable!(),
                        };
                        (ut, "1".to_string(), v(2), true)
                    }
                    _ => {
                        let ut = match (op, ty) {
                            (TasksAll, Ty::Array(e)) => (**e).clone(),
                            (TasksRace, t) => t.clone(),
                            _ => unreachable!(),
                        };
                        (ut, format!("{}->len", v(1)), v(1), false)
                    }
                };
                let uc = self.cty(&ut);
                let m = format!("{}{}", mangle(&ut), if one { "_1" } else { "" });
                if self.par_done.insert(format!("task_{}", m)) {
                    let get_f = if one {
                        "c->one".to_string()
                    } else {
                        "((PgFn*)c->fs->data)[i]".to_string()
                    };
                    let _ = writeln!(
                        self.env_defs,
                        "typedef struct {{ PgArr *fs; PgFn one; {uc} *res; char *done; }} TaskCtx_{m};"
                    );
                    let _ = writeln!(
                        self.helper_protos,
                        "static void task_body_{m}(void *c_, int64_t i);"
                    );
                    let _ = writeln!(
                        self.helpers,
                        "static void task_body_{m}(void *c_, int64_t i) {{ TaskCtx_{m} *c = c_; PgFn f = {get_f}; {uc} r = (({uc} (*)(PgEnv*, pg_unit))f.fn)(f.env, 0); c->res[i] = r; __atomic_store_n(&c->done[i], 1, __ATOMIC_RELEASE); }}"
                    );
                }
                let ctx = self.fresh();
                let n = self.fresh();
                self.emit(format!("int64_t {n} = {n_code};"));
                if one {
                    self.emit(format!(
                        "TaskCtx_{m} {ctx} = {{ NULL, {fs_code}, NULL, NULL }};"
                    ));
                } else {
                    self.emit(format!(
                        "TaskCtx_{m} {ctx} = {{ {fs_code}, {{0}}, NULL, NULL }};"
                    ));
                }
                self.emit(format!("{ctx}.res = pg_alloc(sizeof({uc}) * ({n} ? {n} : 1)); {ctx}.done = calloc({n} ? {n} : 1, 1);"));
                let mode = match op {
                    TasksAll => 0,
                    TasksRace => 1,
                    _ => 2,
                };
                let tmo = if one { v(1) } else { "-1".into() };
                let w = self.fresh();
                let loc2 = loc.clone();
                self.emit(format!(
                    "int64_t {w} = pg_tasks_run({n}, task_body_{m}, &{ctx}, {mode}, {tmo}, {loc2});"
                ));
                // release the results that are not returned
                let rel = |s: &mut Self, keep: &str| {
                    if let Some(r) = s.release_stmt(format!("{ctx}.res[j_]"), &ut) {
                        s.emit(format!("for (int64_t j_ = 0; j_ < {n}; j_++) if ({ctx}.done[j_] && j_ != {keep}) {r};"));
                    }
                };
                let result = match op {
                    TasksAll => {
                        let ud = self.desc(&ut);
                        let out = self.fresh();
                        self.emit(format!("PgArr *{out} = pg_arr_new(&{ud}, {n}); {out}->len = {n}; memcpy({out}->data, {ctx}.res, sizeof({uc}) * {n});"));
                        Val {
                            code: out,
                            owned: true,
                        }
                    }
                    TasksRace => {
                        rel(self, &w);
                        let r = self.fresh();
                        self.emit(format!(
                            "if ({w} < 0) pg_panic(\"race: no task finished\", {loc});"
                        ));
                        self.emit(format!("{uc} {r} = {ctx}.res[{w}];"));
                        Val {
                            code: r,
                            owned: true,
                        }
                    }
                    _ => {
                        rel(self, &w);
                        let some = self.mk_option(ty, Some(format!("{ctx}.res[0]")));
                        let none = self.mk_option(ty, None);
                        let tc = self.cty(ty);
                        let r = self.fresh();
                        self.emit(format!("{tc} {r} = {w} == 0 ? {some} : {none};"));
                        Val {
                            code: r,
                            owned: true,
                        }
                    }
                };
                self.emit(format!("free({ctx}.res); free({ctx}.done);"));
                result
            }
            Cancelled => Val {
                code: self.materialize("pg_io_cancelled()".into(), &Ty::Bool),
                owned: false,
            },
            Par2 => {
                self.uses_threads = true;
                let (at, bt) = match ty {
                    Ty::Tuple(ts) => (ts[0].clone(), ts[1].clone()),
                    _ => unreachable!(),
                };
                let ac = self.cty(&at);
                let bc = self.cty(&bt);
                let tc = self.cty(ty);
                let m = mangle(ty);
                if self.par_done.insert(format!("par2_{}", m)) {
                    let _ = writeln!(
                        self.env_defs,
                        "typedef struct {{ PgFn f, g; {ac} a; {bc} b; }} Par2_{m};"
                    );
                    let _ = writeln!(
                        self.helper_protos,
                        "static void par2_body_{m}(void *c_, int64_t i);"
                    );
                    let _ = writeln!(
                        self.helpers,
                        "static void par2_body_{m}(void *c_, int64_t i) {{ Par2_{m} *c = c_; if (i == 0) c->a = (({ac} (*)(PgEnv*))c->f.fn)(c->f.env); else c->b = (({bc} (*)(PgEnv*))c->g.fn)(c->g.env); }}"
                    );
                }
                let ctx = self.fresh();
                self.emit(format!(
                    "Par2_{m} {ctx}; {ctx}.f = {}; {ctx}.g = {};",
                    v(0),
                    v(1)
                ));
                self.emit(format!("pg_par_for(2, par2_body_{m}, &{ctx});"));
                owned_result(self, format!("(({tc}){{ {ctx}.a, {ctx}.b }})"))
            }
        };
        // pure-expression results that depend on owned args must be computed before releasing them
        let result = if vals
            .iter()
            .zip(tys.iter())
            .any(|(v, t)| v.owned && t != &Ty::Unit)
            && !result.owned
            && !Self::is_unitlike(ty)
            && !result.code.starts_with('t')
        {
            let r = self.materialize(result.code, ty);
            Val {
                code: r,
                owned: false,
            }
        } else {
            result
        };
        for (v, t) in vals.iter().zip(tys.iter()) {
            self.drop_val(v, t);
        }
        result
    }
}

/// Can evaluating `e` modify a local variable or leave the expression early?
/// (Calls without `inout` arguments cannot: PG has no references and no globals.)
fn may_effect(e: &TExpr) -> bool {
    let args_effect = |args: &[TArg]| {
        args.iter()
            .any(|a| a.inout.is_some() || may_effect(&a.expr))
    };
    match &e.kind {
        TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => args_effect(args),
        TExprKind::CallValue { callee, args } => may_effect(callee) || args.iter().any(may_effect),
        TExprKind::Variant { args, .. }
        | TExprKind::StructLit(args)
        | TExprKind::Tuple(args)
        | TExprKind::Array(args) => args.iter().any(may_effect),
        TExprKind::Field(b, _)
        | TExprKind::TupleField(b, _)
        | TExprKind::Unary(_, b)
        | TExprKind::ToDyn(b) => may_effect(b),
        TExprKind::Index(a, b) | TExprKind::Binary(_, a, b) => may_effect(a) || may_effect(b),
        TExprKind::Try(..) | TExprKind::Quant { .. } => true,
        TExprKind::Assert(c, _) => may_effect(c),
        TExprKind::If(c, t, el) => {
            may_effect(c) || block_effect(t) || el.as_ref().is_some_and(block_effect)
        }
        TExprKind::Match(s, arms) => {
            may_effect(s)
                || arms
                    .iter()
                    .any(|a| may_effect(&a.body) || a.guard.as_ref().is_some_and(may_effect))
        }
        TExprKind::Block(b) => block_effect(b),
        TExprKind::Interp(parts) => parts
            .iter()
            .any(|p| matches!(p, TPart::Expr(e) if may_effect(e))),
        _ => false,
    }
}

/// Whether evaluating `e` can panic (conservative: anything but literals, locals, field
/// reads and operators that cannot fail on numbers and booleans).
fn may_panic(e: &TExpr) -> bool {
    let prim = |t: &Ty| matches!(t, Ty::Int | Ty::IntN(_) | Ty::Float | Ty::Bool);
    match &e.kind {
        TExprKind::Int(_)
        | TExprKind::Float(_)
        | TExprKind::Bool(_)
        | TExprKind::Str(_)
        | TExprKind::Unit
        | TExprKind::Local(_)
        | TExprKind::FnRef { .. } => false,
        TExprKind::Field(b, _) | TExprKind::TupleField(b, _) => may_panic(b),
        TExprKind::Unary(UnOp::Not, b) => may_panic(b),
        TExprKind::Unary(UnOp::Neg, b) => !matches!(b.ty, Ty::Float) || may_panic(b),
        TExprKind::Binary(op, a, b) => {
            let safe_op = match op {
                BinOp::And | BinOp::Or | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor => true,
                BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    prim(&a.ty)
                }
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => matches!(a.ty, Ty::Float),
                _ => false,
            };
            !safe_op || may_panic(a) || may_panic(b)
        }
        _ => true,
    }
}

fn block_effect(b: &TBlock) -> bool {
    b.stmts.iter().any(|s| match s {
        TStmt::Let(_, e) | TStmt::Expr(e) => may_effect(e),
        _ => true,
    }) || b.tail.as_ref().is_some_and(|t| may_effect(t))
}

/// `e` reads exactly `p` (a local followed by field projections).
fn same_place(e: &TExpr, p: &TPlace) -> bool {
    let mut e = e;
    let mut path = p.path.iter().rev();
    loop {
        match (&e.kind, path.next()) {
            (TExprKind::Local(id), None) => return *id == p.root,
            (TExprKind::Field(b, i), Some(PlaceElem::Field(j))) if i == j => e = b,
            (TExprKind::TupleField(b, i), Some(PlaceElem::TupleField(j))) if i == j => e = b,
            _ => return false,
        }
    }
}

/// An operand whose evaluation cannot write any local: no blocks (which may assign), no
/// inout arguments, no calls through values.
fn simple_operand(e: &TExpr) -> bool {
    match &e.kind {
        TExprKind::Local(_)
        | TExprKind::Int(_)
        | TExprKind::Float(_)
        | TExprKind::Bool(_)
        | TExprKind::Str(_) => true,
        TExprKind::Field(b, _) | TExprKind::TupleField(b, _) | TExprKind::Unary(_, b) => {
            simple_operand(b)
        }
        TExprKind::Index(a, b) | TExprKind::Binary(_, a, b) => {
            simple_operand(a) && simple_operand(b)
        }
        TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => args
            .iter()
            .all(|a| a.inout.is_none() && simple_operand(&a.expr)),
        TExprKind::Interp(parts) => parts.iter().all(|p| match p {
            TPart::Expr(e) => simple_operand(e),
            _ => true,
        }),
        _ => false,
    }
}

fn has_or(p: &TPat) -> bool {
    match p {
        TPat::Or(_) => true,
        TPat::Tuple(ps) | TPat::Variant(_, ps) => ps.iter().any(has_or),
        TPat::Slice(pre, _, suf) => pre.iter().chain(suf.iter()).any(has_or),
        _ => false,
    }
}

/// The or-free patterns that together match what `p` matches, in the order an
/// or-pattern tries its alternatives (left to right, outermost first). Capped at 17, so
/// a caller can tell an expansion that is too large.
fn expand_or(p: &TPat) -> Vec<TPat> {
    // every combination of the expansions of `ps`, the leftmost varying slowest
    fn product(ps: &[TPat]) -> Vec<Vec<TPat>> {
        let mut out: Vec<Vec<TPat>> = vec![vec![]];
        for p in ps {
            let alts = expand_or(p);
            let mut next = Vec::new();
            for prefix in &out {
                for a in &alts {
                    let mut v = prefix.clone();
                    v.push(a.clone());
                    next.push(v);
                    if next.len() > 16 {
                        return next;
                    }
                }
            }
            out = next;
        }
        out
    }
    match p {
        TPat::Or(alts) => {
            let mut out = Vec::new();
            for a in alts {
                out.extend(expand_or(a));
                if out.len() > 16 {
                    break;
                }
            }
            out
        }
        TPat::Tuple(ps) => product(ps).into_iter().map(TPat::Tuple).collect(),
        TPat::Variant(i, ps) => product(ps)
            .into_iter()
            .map(|v| TPat::Variant(*i, v))
            .collect(),
        TPat::Slice(pre, rest, suf) => {
            let all: Vec<TPat> = pre.iter().chain(suf.iter()).cloned().collect();
            product(&all)
                .into_iter()
                .map(|v| {
                    let (a, b) = v.split_at(pre.len());
                    TPat::Slice(a.to_vec(), rest.clone(), b.to_vec())
                })
                .collect()
        }
        p => vec![p.clone()],
    }
}

/// `main.main.lambda0.lambda1` -> `<closure main.main:12>`, so that profiles and stack
/// traces tell the closures of a program apart.
fn closure_name(name: &str, line: u32) -> String {
    let mut owner = name;
    while let Some(i) = owner.rfind(".lambda") {
        if owner[i + 7..].chars().all(|c| c.is_ascii_digit()) {
            owner = &owner[..i];
        } else {
            break;
        }
    }
    format!("<closure {}:{}>", owner, line)
}

/// The place an expression reads: a local followed by fields, tuple fields and indexes.
pub(crate) fn expr_place(e: &TExpr) -> Option<TPlace> {
    let mut path = vec![];
    let mut cur = e;
    loop {
        match &cur.kind {
            TExprKind::Local(id) => {
                path.reverse();
                return Some(TPlace {
                    root: *id,
                    path,
                    ty: e.ty.clone(),
                    span: e.span,
                });
            }
            TExprKind::Field(b, i) => {
                path.push(PlaceElem::Field(*i));
                cur = b;
            }
            TExprKind::TupleField(b, i) => {
                path.push(PlaceElem::TupleField(*i));
                cur = b;
            }
            TExprKind::Index(a, i) => {
                path.push(PlaceElem::Index((**i).clone()));
                cur = a;
            }
            _ => return None,
        }
    }
}

/// The same place: same root, fields and index variables or constants.
fn same_tplace(a: &TPlace, b: &TPlace) -> bool {
    a.root == b.root
        && a.path.len() == b.path.len()
        && a.path.iter().zip(&b.path).all(|(x, y)| match (x, y) {
            (PlaceElem::Field(i), PlaceElem::Field(j))
            | (PlaceElem::TupleField(i), PlaceElem::TupleField(j)) => i == j,
            (PlaceElem::Index(i), PlaceElem::Index(j)) => same_pure(i, j),
            _ => false,
        })
}

/// `rest`, bound by `[x, ..rest]` in an arm whose scrutinee was read from `place`, is used
/// only as `place = rest`, at least once, never in a loop inside the arm: the store may
/// then drop the front elements of the array in place (see `gen_stmt`).
fn lazy_rest_ok(body: &TExpr, id: LocalId, place: &TPlace) -> bool {
    use std::cell::Cell;
    let (uses, stores, bad) = (Cell::new(0usize), Cell::new(0usize), Cell::new(false));
    let is_store = |st: &TStmt| {
        matches!(st, TStmt::Assign(p, v) if same_tplace(p, place)
            && matches!(v.kind, TExprKind::Local(x) if x == id))
    };
    let mentions = |p: &TPlace| {
        let mut ids = vec![];
        place_ids(p, &mut ids);
        ids.contains(&id)
    };
    walk_expr(
        body,
        &mut |e| match &e.kind {
            TExprKind::Local(x) if *x == id => uses.set(uses.get() + 1),
            TExprKind::Lambda { captures, .. } if captures.contains(&id) => bad.set(true),
            TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => {
                if args.iter().any(|a| a.inout.as_ref().is_some_and(&mentions)) {
                    bad.set(true)
                }
            }
            _ => {}
        },
        &mut |st| {
            if is_store(st) {
                stores.set(stores.get() + 1);
            }
            match st {
                TStmt::Assign(p, _) if mentions(p) => bad.set(true),
                TStmt::While(_, b)
                | TStmt::ForRange { body: b, .. }
                | TStmt::ForArray { body: b, .. } => walk_block(b, &mut |_| {}, &mut |s2| {
                    if is_store(s2) {
                        bad.set(true)
                    }
                }),
                _ => {}
            }
        },
    );
    !bad.get() && stores.get() == 1 && uses.get() == 1
}

/// Whether `b` holds a `break` or `continue` (outside closures).
fn breaks(b: &TBlock) -> bool {
    let found = std::cell::Cell::new(false);
    walk_block(b, &mut |_| {}, &mut |s| {
        if matches!(s, TStmt::Break | TStmt::Continue) {
            found.set(true)
        }
    });
    found.get()
}

/// Whether a change of the place `root`.`fields` invalidates the check `k`: the place
/// holds the checked array, or is the index variable.
/// The offset of `idx` from the loop variable `var`, for loop versioning.
fn vmatch(idx: &TExpr, var: LocalId) -> Option<VOff> {
    use TExprKind::{Binary, Int, Local};
    if idx.ty != Ty::Int {
        return None;
    }
    match &idx.kind {
        Local(v) if *v == var => Some(VOff::Lit(0)),
        Binary(op, l, r) => match (op, &l.kind, &r.kind) {
            (BinOp::Add, Local(v), Int(k)) | (BinOp::Add, Int(k), Local(v)) if *v == var => {
                Some(VOff::Lit(*k))
            }
            (BinOp::Sub, Local(v), Int(k)) if *v == var && *k != i64::MIN => Some(VOff::Lit(-*k)),
            (BinOp::Add, Local(v), Local(w)) | (BinOp::Add, Local(w), Local(v))
                if *v == var && *w != var && l.ty == Ty::Int && r.ty == Ty::Int =>
            {
                Some(VOff::Local(*w, true))
            }
            (BinOp::Sub, Local(v), Local(w)) if *v == var && *w != var && r.ty == Ty::Int => {
                Some(VOff::Local(*w, false))
            }
            _ => None,
        },
        _ => None,
    }
}

/// The field path of a place made only of struct fields.
fn fields_only(p: &TPlace) -> Option<Vec<usize>> {
    p.path
        .iter()
        .map(|el| match el {
            PlaceElem::Field(i) => Some(*i),
            _ => None,
        })
        .collect()
}

fn ixc_hits(k: &IxcKey, root: LocalId, fields: &[usize]) -> bool {
    (k.0 == root && k.1.starts_with(fields)) || (fields.is_empty() && k.2 == root)
}

/// A statement that evaluates all of its subexpressions whenever it runs (no branch, loop,
/// closure or short-circuit inside), so the checks it makes hold after it.
fn straight_stmt(s: &TStmt) -> bool {
    let mut es = vec![];
    match s {
        TStmt::Let(_, e) | TStmt::Expr(e) => es.push(e),
        TStmt::Assign(p, e) => {
            es.push(e);
            for el in &p.path {
                if let PlaceElem::Index(i) = el {
                    es.push(i);
                }
            }
        }
        _ => return false,
    };
    let ok = std::cell::Cell::new(true);
    for e in es {
        walk_expr(
            e,
            &mut |x| {
                if matches!(
                    x.kind,
                    TExprKind::If(..)
                        | TExprKind::Match(..)
                        | TExprKind::Block(..)
                        | TExprKind::Quant { .. }
                        | TExprKind::Lambda { .. }
                        | TExprKind::Binary(BinOp::And | BinOp::Or, ..)
                ) {
                    ok.set(false)
                }
            },
            &mut |_| ok.set(false),
        );
    }
    ok.get()
}

/// Whether `st` holds a statement that `is_store` picks.
fn has_store(st: &TStmt, is_store: &dyn Fn(&TStmt) -> bool) -> bool {
    let found = std::cell::Cell::new(false);
    let b = TBlock {
        stmts: vec![st.clone()],
        tail: None,
        ty: Ty::Unit,
    };
    walk_block(&b, &mut |_| {}, &mut |s| {
        if is_store(s) {
            found.set(true)
        }
    });
    found.get()
}

/// The one store `is_store` picks in `e` is reached only through blocks and `if`s, after
/// statements and conditions that do not mention `root` or write `ix`.
fn clean_store_expr(
    e: &TExpr,
    is_store: &dyn Fn(&TStmt) -> bool,
    root: &HashSet<LocalId>,
    ix: &HashSet<LocalId>,
) -> bool {
    match &e.kind {
        TExprKind::Block(b) => clean_store_block(b, is_store, root, ix),
        TExprKind::If(c, t, f) => {
            let cs = [TStmt::Expr((**c).clone())];
            if stmts_mention(&cs, root) || stmts_write(&cs, ix) {
                return false;
            }
            let in_t = t.stmts.iter().any(|s| has_store(s, is_store))
                || t.tail
                    .as_ref()
                    .is_some_and(|x| has_store(&TStmt::Expr((**x).clone()), is_store));
            if in_t {
                clean_store_block(t, is_store, root, ix)
            } else {
                f.as_ref()
                    .is_some_and(|f| clean_store_block(f, is_store, root, ix))
            }
        }
        _ => false,
    }
}

fn clean_store_block(
    b: &TBlock,
    is_store: &dyn Fn(&TStmt) -> bool,
    root: &HashSet<LocalId>,
    ix: &HashSet<LocalId>,
) -> bool {
    for (j, st) in b.stmts.iter().enumerate() {
        if !has_store(st, is_store) {
            continue;
        }
        let pre = &b.stmts[..j];
        if stmts_mention(pre, root) || stmts_write(pre, ix) {
            return false;
        }
        return match st {
            _ if is_store(st) => true,
            TStmt::Expr(e) => clean_store_expr(e, is_store, root, ix),
            _ => false,
        };
    }
    match &b.tail {
        Some(t) if has_store(&TStmt::Expr((**t).clone()), is_store) => {
            !stmts_mention(&b.stmts, root)
                && !stmts_write(&b.stmts, ix)
                && clean_store_expr(t, is_store, root, ix)
        }
        _ => false,
    }
}

fn place_ids(p: &TPlace, out: &mut Vec<LocalId>) {
    out.push(p.root);
    for el in &p.path {
        if let PlaceElem::Index(i) = el {
            walk_expr(
                i,
                &mut |e| {
                    if let TExprKind::Local(id) = &e.kind {
                        out.push(*id);
                    }
                },
                &mut |_| {},
            );
        }
    }
}

/// Whether the statements read or write any of `ids` (also through closures' captures,
/// `inout` arguments and assigned places).
/// For each statement of `b`, the variables mentioned by it, the statements after it and
/// the tail (index `stmts.len()`: the tail alone); and the variables any closure in `b`
/// captures.
fn later_mentions(b: &TBlock) -> (Vec<HashSet<LocalId>>, HashSet<LocalId>) {
    let captured: std::cell::RefCell<HashSet<LocalId>> = Default::default();
    let mention = |ss: Vec<TStmt>| -> HashSet<LocalId> {
        let seen: std::cell::RefCell<Vec<LocalId>> = Default::default();
        let places: std::cell::RefCell<Vec<TPlace>> = Default::default();
        let blk = TBlock {
            stmts: ss,
            tail: None,
            ty: Ty::Unit,
        };
        walk_block(
            &blk,
            &mut |e| match &e.kind {
                TExprKind::Local(id) => seen.borrow_mut().push(*id),
                TExprKind::Lambda { captures, .. } => {
                    seen.borrow_mut().extend(captures.iter().copied());
                    captured.borrow_mut().extend(captures.iter().copied());
                }
                TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => {
                    for a in args {
                        if let Some(p) = &a.inout {
                            places.borrow_mut().push(p.clone());
                        }
                    }
                }
                _ => {}
            },
            &mut |s| match s {
                TStmt::Assign(p, _) => places.borrow_mut().push(p.clone()),
                TStmt::ForRange { var, .. } | TStmt::ForArray { var, .. } => {
                    seen.borrow_mut().push(*var)
                }
                _ => {}
            },
        );
        let mut seen = seen.into_inner();
        for p in places.borrow().iter() {
            place_ids(p, &mut seen);
        }
        seen.into_iter().collect()
    };
    let n = b.stmts.len();
    let mut out = vec![HashSet::new(); n + 1];
    if let Some(t) = &b.tail {
        out[n] = mention(vec![TStmt::Expr((**t).clone())]);
    }
    for k in (0..n).rev() {
        let mut m = mention(vec![b.stmts[k].clone()]);
        m.extend(out[k + 1].iter().copied());
        out[k] = m;
    }
    (out, captured.into_inner())
}

fn stmts_mention(ss: &[TStmt], ids: &HashSet<LocalId>) -> bool {
    let seen: std::cell::RefCell<Vec<LocalId>> = Default::default();
    let b = TBlock {
        stmts: ss.to_vec(),
        tail: None,
        ty: Ty::Unit,
    };
    let places: std::cell::RefCell<Vec<TPlace>> = Default::default();
    walk_block(
        &b,
        &mut |e| match &e.kind {
            TExprKind::Local(id) => seen.borrow_mut().push(*id),
            TExprKind::Lambda { captures, .. } => {
                seen.borrow_mut().extend(captures.iter().copied())
            }
            TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => {
                for a in args {
                    if let Some(p) = &a.inout {
                        places.borrow_mut().push(p.clone());
                    }
                }
            }
            _ => {}
        },
        &mut |s| match s {
            TStmt::Assign(p, _) => places.borrow_mut().push(p.clone()),
            TStmt::ForRange { var, .. } | TStmt::ForArray { var, .. } => {
                seen.borrow_mut().push(*var)
            }
            _ => {}
        },
    );
    let mut seen = seen.into_inner();
    for p in places.borrow().iter() {
        place_ids(p, &mut seen);
    }
    seen.iter().any(|i| ids.contains(i))
}

/// Whether the statements assign any of `ids` (directly or as an `inout` argument).
fn stmts_write(ss: &[TStmt], ids: &HashSet<LocalId>) -> bool {
    if ids.is_empty() {
        return false;
    }
    let b = TBlock {
        stmts: ss.to_vec(),
        tail: None,
        ty: Ty::Unit,
    };
    let hit = std::cell::Cell::new(false);
    walk_block(
        &b,
        &mut |e| {
            if let TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } = &e.kind {
                for a in args {
                    if a.inout.as_ref().is_some_and(|p| ids.contains(&p.root)) {
                        hit.set(true);
                    }
                }
            }
            if let TExprKind::Lambda { captures, .. } = &e.kind {
                // a closure cannot change a capture, but be conservative
                if captures.iter().any(|c| ids.contains(c)) {
                    hit.set(true);
                }
            }
        },
        &mut |s| {
            if let TStmt::Assign(p, _) = s
                && ids.contains(&p.root)
            {
                hit.set(true);
            }
        },
    );
    hit.get()
}

/// Whether control may leave the statements other than by falling through (a `return`,
/// `?`, `break` or `continue`; conservatively also inside nested loops and closures).
fn stmts_exit(ss: &[TStmt]) -> bool {
    let b = TBlock {
        stmts: ss.to_vec(),
        tail: None,
        ty: Ty::Unit,
    };
    let hit = std::cell::Cell::new(false);
    walk_block(
        &b,
        &mut |e| {
            if matches!(e.kind, TExprKind::Try(..) | TExprKind::Lambda { .. }) {
                hit.set(true);
            }
        },
        &mut |s| {
            if matches!(s, TStmt::Return(..) | TStmt::Break | TStmt::Continue) {
                hit.set(true);
            }
        },
    );
    hit.get()
}

/// An index expression with no effect but a possible panic, which it would raise at the
/// first evaluation already: variables, integer constants and arithmetic on them.
fn pure_ix(e: &TExpr) -> bool {
    match &e.kind {
        TExprKind::Local(_) | TExprKind::Int(_) => true,
        TExprKind::Unary(_, a) | TExprKind::Field(a, _) | TExprKind::TupleField(a, _) => pure_ix(a),
        TExprKind::Binary(_, a, b) => pure_ix(a) && pure_ix(b),
        _ => false,
    }
}

/// Structural equality of two `pure_ix` expressions.
fn same_pure(a: &TExpr, b: &TExpr) -> bool {
    match (&a.kind, &b.kind) {
        (TExprKind::Local(x), TExprKind::Local(y)) => x == y,
        (TExprKind::Int(x), TExprKind::Int(y)) => x == y,
        (TExprKind::Unary(o, x), TExprKind::Unary(p, y)) => o == p && same_pure(x, y),
        (TExprKind::Field(x, i), TExprKind::Field(y, j))
        | (TExprKind::TupleField(x, i), TExprKind::TupleField(y, j)) => i == j && same_pure(x, y),
        (TExprKind::Binary(o, x1, x2), TExprKind::Binary(p, y1, y2)) => {
            o == p && same_pure(x1, y1) && same_pure(x2, y2)
        }
        _ => false,
    }
}

/// A pattern that matches every value of its type.
fn irrefutable(p: &TPat) -> bool {
    match p {
        TPat::Wild | TPat::Bind(_) => true,
        TPat::Tuple(ps) => ps.iter().all(irrefutable),
        TPat::Or(alts) => alts.iter().any(irrefutable),
        _ => false,
    }
}
