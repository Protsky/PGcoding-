//! Typed intermediate representation produced by the checker and consumed by codegen.

use crate::ast::{BinOp, Span, UnOp};
use std::collections::{HashMap, HashSet};
use std::fmt;

/// Fixed-width integers: stored in their C width, checked on every operation.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum IntW {
    I8,
    I16,
    I32,
    U8,
    U16,
    U32,
}

impl IntW {
    pub const ALL: [IntW; 6] = [
        IntW::I8,
        IntW::I16,
        IntW::I32,
        IntW::U8,
        IntW::U16,
        IntW::U32,
    ];

    pub fn name(self) -> &'static str {
        match self {
            IntW::I8 => "Int8",
            IntW::I16 => "Int16",
            IntW::I32 => "Int32",
            IntW::U8 => "UInt8",
            IntW::U16 => "UInt16",
            IntW::U32 => "UInt32",
        }
    }

    pub fn from_name(s: &str) -> Option<IntW> {
        IntW::ALL.into_iter().find(|w| w.name() == s)
    }

    /// short form used in C names: `i8`, `u32`
    pub fn short(self) -> &'static str {
        match self {
            IntW::I8 => "i8",
            IntW::I16 => "i16",
            IntW::I32 => "i32",
            IntW::U8 => "u8",
            IntW::U16 => "u16",
            IntW::U32 => "u32",
        }
    }

    pub fn c_type(self) -> &'static str {
        match self {
            IntW::I8 => "int8_t",
            IntW::I16 => "int16_t",
            IntW::I32 => "int32_t",
            IntW::U8 => "uint8_t",
            IntW::U16 => "uint16_t",
            IntW::U32 => "uint32_t",
        }
    }

    pub fn signed(self) -> bool {
        matches!(self, IntW::I8 | IntW::I16 | IntW::I32)
    }

    pub fn range(self) -> (i64, i64) {
        match self {
            IntW::I8 => (i8::MIN as i64, i8::MAX as i64),
            IntW::I16 => (i16::MIN as i64, i16::MAX as i64),
            IntW::I32 => (i32::MIN as i64, i32::MAX as i64),
            IntW::U8 => (0, u8::MAX as i64),
            IntW::U16 => (0, u16::MAX as i64),
            IntW::U32 => (0, u32::MAX as i64),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Ty {
    Int,
    IntN(IntW),
    Float,
    Bool,
    Str,
    Unit,
    Never,
    Io,
    Array(Box<Ty>),
    Tuple(Vec<Ty>),
    Adt(String, Vec<Ty>),
    Fn(Vec<Ty>, Box<Ty>),
    Param(String),
    Var(u32),
    /// a trait object; the string is the trait key (`Show`, `main.Shape`)
    Dyn(String),
}

impl fmt::Display for Ty {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Ty::Int => write!(f, "Int"),
            Ty::IntN(w) => write!(f, "{}", w.name()),
            Ty::Float => write!(f, "Float"),
            Ty::Bool => write!(f, "Bool"),
            Ty::Str => write!(f, "Str"),
            Ty::Unit => write!(f, "()"),
            Ty::Never => write!(f, "Never"),
            Ty::Io => write!(f, "Io"),
            Ty::Array(t) => write!(f, "[{}]", t),
            Ty::Tuple(ts) => {
                write!(f, "(")?;
                for (i, t) in ts.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", t)?;
                }
                write!(f, ")")
            }
            Ty::Adt(n, args) => {
                // a std module's internal prefix (`std_cli`) is shown as it is imported
                match n.strip_prefix("std_") {
                    Some(rest) => write!(f, "std.{}", rest)?,
                    None => write!(f, "{}", n)?,
                }
                if !args.is_empty() {
                    write!(f, "[")?;
                    for (i, t) in args.iter().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{}", t)?;
                    }
                    write!(f, "]")?;
                }
                Ok(())
            }
            Ty::Fn(ps, r) => {
                write!(f, "fn(")?;
                for (i, t) in ps.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", t)?;
                }
                write!(f, ") -> {}", r)
            }
            Ty::Param(n) => write!(f, "{}", n),
            Ty::Var(_) => write!(f, "_"),
            Ty::Dyn(k) => write!(f, "dyn {}", k),
        }
    }
}

/// The name methods and trait impls are registered under, for types that can have them.
pub fn ty_key(t: &Ty) -> Option<String> {
    match t {
        Ty::Int => Some("Int".into()),
        Ty::IntN(w) => Some(w.name().into()),
        Ty::Float => Some("Float".into()),
        Ty::Bool => Some("Bool".into()),
        Ty::Str => Some("Str".into()),
        Ty::Adt(n, _) => Some(n.clone()),
        _ => None,
    }
}

/// Bare names of the built-in traits, which the compiler can derive structurally.
pub const BUILTIN_TRAITS: [&str; 4] = ["Eq", "Ord", "Show", "Hash"];

/// Map a trait's qualified name to the key used in bounds (`std.Eq` -> `Eq`).
pub fn trait_key(q: &str) -> String {
    match q.strip_prefix("std.") {
        Some(b) if BUILTIN_TRAITS.contains(&b) => b.to_string(),
        _ => q.to_string(),
    }
}

/// Inverse of `trait_key`.
pub fn trait_qname(key: &str) -> String {
    if BUILTIN_TRAITS.contains(&key) {
        format!("std.{}", key)
    } else {
        key.to_string()
    }
}

impl Ty {
    pub fn subst(&self, s: &HashMap<String, Ty>) -> Ty {
        if s.is_empty() {
            return self.clone();
        }
        match self {
            Ty::Param(n) => s.get(n).cloned().unwrap_or_else(|| self.clone()),
            Ty::Array(t) => Ty::Array(Box::new(t.subst(s))),
            Ty::Tuple(ts) => Ty::Tuple(ts.iter().map(|t| t.subst(s)).collect()),
            Ty::Adt(n, a) => Ty::Adt(n.clone(), a.iter().map(|t| t.subst(s)).collect()),
            Ty::Fn(p, r) => Ty::Fn(p.iter().map(|t| t.subst(s)).collect(), Box::new(r.subst(s))),
            _ => self.clone(),
        }
    }
}

pub type LocalId = usize;

#[derive(Clone, Debug)]
pub struct Local {
    pub name: String,
    pub ty: Ty,
    pub mutable: bool,
    pub inout: bool,
    pub is_param: bool,
    pub is_capture: bool,
    /// where the variable is declared (for editors)
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct TFn {
    pub name: String,
    pub type_params: Vec<String>,
    pub params: Vec<LocalId>,
    pub ret: Ty,
    pub locals: Vec<Local>,
    pub body: TBlock,
    pub requires: Vec<TExpr>,
    pub ensures: Vec<TExpr>,
    pub result_local: Option<LocalId>,
    /// For lifted lambdas: the locals that hold captured values (in env order).
    pub captures: Vec<LocalId>,
    pub is_lambda: bool,
    pub test_name: Option<String>,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct TBlock {
    pub stmts: Vec<TStmt>,
    pub tail: Option<Box<TExpr>>,
    pub ty: Ty,
}

#[derive(Clone, Debug)]
pub enum PlaceElem {
    Field(usize),
    TupleField(usize),
    Index(TExpr),
}

#[derive(Clone, Debug)]
pub struct TPlace {
    pub root: LocalId,
    pub path: Vec<PlaceElem>,
    /// Type of the place itself (after the path).
    pub ty: Ty,
    pub span: Span,
}

#[derive(Clone, Debug)]
#[allow(dead_code)] // spans kept for future diagnostics
pub enum TStmt {
    Let(LocalId, TExpr),
    Assign(TPlace, TExpr),
    Expr(TExpr),
    While(TExpr, TBlock),
    ForRange {
        var: LocalId,
        lo: TExpr,
        hi: TExpr,
        inclusive: bool,
        /// `invariant` clauses (asserts whose text starts with `invariant `): checked at
        /// the start of every iteration and, with `var` set to the exit value, after the loop
        inv: Vec<TExpr>,
        body: TBlock,
    },
    ForArray {
        var: LocalId,
        arr: TExpr,
        body: TBlock,
    },
    Return(Option<TExpr>, Span),
    Break,
    Continue,
}

#[derive(Clone, Debug)]
pub struct TArg {
    pub expr: TExpr,
    pub inout: Option<TPlace>,
}

#[derive(Clone, Debug)]
pub enum TPat {
    Wild,
    Bind(LocalId),
    Int(i64),
    Str(String),
    Bool(bool),
    Variant(usize, Vec<TPat>),
    Tuple(Vec<TPat>),
    Or(Vec<TPat>),
    /// prefix, rest (`None`: fixed length; `Some(None)`: `..`; `Some(Some(id))`: `..name`), suffix
    Slice(Vec<TPat>, Option<Option<LocalId>>, Vec<TPat>),
}

#[derive(Clone, Debug)]
pub struct TArm {
    pub pat: TPat,
    pub guard: Option<TExpr>,
    pub body: TExpr,
}

#[derive(Clone, Debug)]
pub enum TPart {
    Lit(String),
    Expr(TExpr),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    // Io capability
    Print,
    Println,
    Eprintln,
    ReadLine,
    ReadFile,
    WriteFile,
    Args,
    Exit,
    ClockMs,
    /// `clock.now_ns()`: monotonic nanoseconds
    ClockNs,
    /// wall-clock time: milliseconds since 1970-01-01 UTC
    ClockUnixMs,
    RandomInt,
    // finer capabilities (Io -> Fs, Net, ...) and their operations
    TasksAll,
    TasksRace,
    Timeout,
    Cancelled,
    CapFs,
    CapNet,
    CapClock,
    CapRand,
    CapEnv,
    CapConsole,
    CapProc,
    CatchPanic,
    ProcRun,
    ProcRunInput,
    FsAppend,
    FsExists,
    FsIsDir,
    BlackBox,
    CPtrIsNull,
    CPtrAddr,
    FsRemove,
    FsListDir,
    /// `fs.__sys(op, a, b, n)`: the calls behind the prelude's `Fs.create_dir`, `stat`, ...
    FsSys,
    /// `net.__poll(fds, events, timeout_ms)`: behind the prelude's `Net.poll`
    NetPoll,
    TcpWriteSome,
    /// `net.tcp_listen_on(host, port)`, `conn.peer()`
    TcpListenOn,
    TcpPeer,
    TcpCtl,
    /// `Proc.__exec`: run a program with options (`Proc.exec`)
    ProcExec,
    /// `Proc.__spawn`: start a program, returning a Child id (`Proc.spawn`)
    ProcSpawn,
    /// `Child.__wait(ms)`: wait for a spawned program (elapsed_ms -1: still running)
    ChildWait,
    /// `Child.__ctl(op, n)`: 0 its process id, 1 kill it
    ChildCtl,
    /// `io.watch_stop()`, `io.stop_requested()`: SIGINT / SIGTERM as a flag
    IoWatchStop,
    IoStopRequested,
    /// `fs.__open(path, mode)`: behind the prelude's `Fs.open`, `create`, `append_to`, `open_rw`
    FsOpen,
    /// `file.__read(max, at)`, `file.__write(bs, at)`, `file.__ctl(op, n)`: behind `File`'s methods
    FileRead,
    FileWrite,
    FileCtl,
    FsReadLink,
    FsReadRange,
    ClockSleep,
    RandFloat,
    EnvVar,
    TcpConnect,
    TcpListen,
    TcpAccept,
    /// `listener.__accept_now()`: a waiting connection's handle, 0 when none (`accept_now`)
    TcpAcceptNow,
    TcpPort,
    TcpRead,
    TcpWrite,
    TcpReadBytes,
    TcpWriteBytes,
    TcpClose,
    // arrays
    ArrLen,
    ArrPush,
    ArrPop,
    ArrInsert,
    ArrRemove,
    ArrSlice,
    ArrConcat,
    ArrContains,
    ArrReverse,
    ArrSort,
    ArrJoin,
    ArrRepeat,
    ArrClear,
    /// `xs.truncate(n)`: keep the first n elements
    ArrTruncate,
    // strings
    StrLen,
    StrSlice,
    StrSplit,
    StrTrim,
    StrContains,
    StrStartsWith,
    StrEndsWith,
    StrFind,
    StrUpper,
    StrLower,
    StrParseInt,
    StrParseFloat,
    StrByteAt,
    StrChars,
    /// `s.code_points()`: the Unicode scalar values of `s` (the inverse of `chr`)
    StrCodePoints,
    StrReplace,
    StrRepeat,
    StrLines,
    StrFromChar,
    // numbers
    IntToFloat,
    FloatToInt,
    FloatSqrt,
    FloatFloor,
    FloatCeil,
    FloatRound,
    FloatPow,
    FloatSin,
    FloatCos,
    FloatLn,
    FloatIsNan,
    FloatAbs,
    /// `x.tan()`, `x.exp()`, ...: a one-argument C math function (its name)
    FloatMath(&'static str),
    /// `y.atan2(x)`, `x.hypot(y)`: two-argument C math functions
    FloatMath2(&'static str),
    /// `x.to_fixed(digits)`: decimal text with a fixed number of digits after the point
    FloatToFixed,
    FloatIsInf,
    FloatIsFinite,
    IntAbs,
    /// `n.to_uint8()` etc.: checked narrowing
    IntToW(IntW),
    /// `x.to_int()` / `x.to_float()` on a fixed-width integer
    WToInt,
    WToFloat,
    IntWrapAdd,
    IntWrapSub,
    IntWrapMul,
    /// `x.rotate_left(n)`, `x.rotate_right(n)` on `Int` (64 bits), `n` taken modulo 64
    IntRotl,
    IntRotr,
    /// `x.wrapping_add(y)` (and `_sub`, `_mul`), `x.rotate_left(n)`, `x.rotate_right(n)` on
    /// a fixed-width integer: modulo 2^width (two's complement for the signed ones), the
    /// rotation count modulo the width
    WWrapAdd,
    WWrapSub,
    WWrapMul,
    WRotl,
    WRotr,
    // `checked_add(a, b)` and the like: the prelude's functions, inlined
    IntCheckedAdd,
    IntCheckedSub,
    IntCheckedMul,
    /// `a.wrapping_shl(n)`, `a.logical_shr(n)`: shifts that drop bits / fill with zeros
    IntWrapShl,
    IntLogicalShr,
    IntCountOnes,
    IntLeadingZeros,
    IntTrailingZeros,
    /// `x.to_bits()`, `Float.from_bits(n)`: the 64 bits of an IEEE 754 double
    FloatToBits,
    FloatFromBits,
    /// `s.bytes()`: the UTF-8 bytes of a string
    StrBytes,
    FsReadBytes,
    FsWriteBytes,
    /// `bs.utf8()`: a string from UTF-8 bytes, `None` if they are not valid UTF-8
    BytesUtf8,
    BytesUtf8Lossy,
    // generic
    Show,
    Panic,
    Todo,
    // structured parallelism
    ParMap,
    ParMapIo,
    /// `threads_io`: like ParMapIo, with a thread per element whatever the core count
    ThreadsIo,
    Par2,
}

#[derive(Clone, Debug)]
pub enum TExprKind {
    /// `forall var in lo..hi: body` (`all`) or `exists ...`
    Quant {
        all: bool,
        var: LocalId,
        lo: Box<TExpr>,
        hi: Box<TExpr>,
        inclusive: bool,
        body: Box<TExpr>,
    },
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Unit,
    Local(LocalId),
    Call {
        func: String,
        targs: Vec<Ty>,
        args: Vec<TArg>,
    },
    Builtin {
        op: Builtin,
        args: Vec<TArg>,
    },
    CallValue {
        callee: Box<TExpr>,
        args: Vec<TExpr>,
    },
    FnRef {
        func: String,
        targs: Vec<Ty>,
    },
    Lambda {
        func: String,
        targs: Vec<Ty>,
        captures: Vec<LocalId>,
    },
    Variant {
        index: usize,
        args: Vec<TExpr>,
    },
    StructLit(Vec<TExpr>),
    Tuple(Vec<TExpr>),
    Array(Vec<TExpr>),
    Field(Box<TExpr>, usize),
    /// box a value of a concrete type as a trait object (the expression's type is `Ty::Dyn`)
    ToDyn(Box<TExpr>),
    TupleField(Box<TExpr>, usize),
    Index(Box<TExpr>, Box<TExpr>),
    Binary(BinOp, Box<TExpr>, Box<TExpr>),
    Unary(UnOp, Box<TExpr>),
    If(Box<TExpr>, TBlock, Option<TBlock>),
    Match(Box<TExpr>, Vec<TArm>),
    Block(TBlock),
    Interp(Vec<TPart>),
    /// `e?` on Option or Result; the function returns the same family.
    /// `e?`; the conversion applies to the error before it is returned
    Try(Box<TExpr>, Option<ErrConv>),
    /// assert(cond) with source text; for `a == b` both sides are shown on failure.
    Assert(Box<TExpr>, String),
}

#[derive(Clone, Debug)]
pub struct TExpr {
    pub kind: TExprKind,
    pub ty: Ty,
    pub span: Span,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct StructInfo {
    pub name: String,
    pub type_params: Vec<String>,
    pub fields: Vec<(String, Ty)>,
}

/// How `?` turns the error of its operand into the function's error type.
#[derive(Clone, Debug, PartialEq)]
pub enum ErrConv {
    /// wrap it in this variant of the function's error enum
    Wrap(String),
    /// the function's errors are `Str`: the error's `show()`
    Show,
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct EnumInfo {
    pub name: String,
    pub type_params: Vec<String>,
    pub variants: Vec<(String, Vec<Ty>)>,
}

#[derive(Clone, Debug)]
pub struct ExternInfo {
    pub symbol: String,
    pub params: Vec<Ty>,
    pub inout: Vec<bool>,
    pub ret: Ty,
}

/// The whole checked program.
#[derive(Debug, Default)]
pub struct Program {
    /// `lemma` functions: proved statically, calls to them generate no code
    pub lemmas: HashSet<String>,
    pub structs: HashMap<String, StructInfo>,
    pub enums: HashMap<String, EnumInfo>,
    pub fns: HashMap<String, TFn>,
    pub externs: HashMap<String, ExternInfo>,
    pub tests: Vec<String>,
    /// `bench` blocks, run by `pg bench`
    pub benches: Vec<String>,
    pub main: Option<String>,
    pub main_takes_io: bool,
    pub main_returns_result: bool,
    /// Source files (for panic locations).
    pub file_names: Vec<String>,
    /// Qualified names of trait method signatures (`main.Shape.area`), resolved per type in codegen.
    pub trait_methods: HashSet<String>,
    /// (type key, method name) -> function
    pub methods: HashMap<(String, String), String>,
    /// (trait key, type key) pairs with a user `impl Trait for Type`
    /// (trait, type) -> the bounds of each of the impl's type parameters
    pub trait_impls: HashMap<(String, String), Vec<Vec<String>>>,
    /// trait key -> methods in declaration order: (name, parameter types after `self`, return type)
    pub trait_sigs: HashMap<String, Vec<(String, Vec<Ty>, Ty)>>,
    /// functions whose `requires` / `ensures` were proved statically (no run-time check)
    pub requires_static: HashSet<String>,
    pub ensures_static: HashSet<String>,
    /// loop invariants (by the position of their clause) proved statically
    pub invariants_static: HashSet<(u32, u32, u32)>,
    /// `Int` `+ - *` (by function and position) proved not to overflow: no run-time check
    pub ops_static: HashSet<(String, u32, u32, u32)>,
    /// array indexes (see `verify::IxKey`) proved in bounds: no run-time bounds check
    pub ix_static: HashSet<crate::verify::IxKey>,
    /// `a.len()` calls (function, position) proved to give the same constant on every
    /// path: the constant replaces the load
    pub len_static: HashMap<(String, u32, u32, u32), i128>,
    /// every use of a struct field by name (access, assignment, literal): (span of the
    /// name, struct, field index), for references and rename
    pub field_uses: Vec<(crate::ast::Span, String, usize)>,
    /// every contract obligation and its static outcome (for `pg verify`)
    pub contracts: Vec<crate::verify::Obligation>,
}

/// Visit every expression of a block (pre-order), and every statement with `s`.
pub fn walk_block(b: &TBlock, v: &mut dyn FnMut(&TExpr), s: &mut dyn FnMut(&TStmt)) {
    for st in &b.stmts {
        s(st);
        match st {
            TStmt::Let(_, e) | TStmt::Expr(e) => walk_expr(e, v, s),
            TStmt::Assign(_, e) => walk_expr(e, v, s),
            TStmt::While(c, body) => {
                walk_expr(c, v, s);
                walk_block(body, v, s);
            }
            TStmt::ForRange {
                lo, hi, inv, body, ..
            } => {
                walk_expr(lo, v, s);
                walk_expr(hi, v, s);
                inv.iter().for_each(|i| walk_expr(i, v, s));
                walk_block(body, v, s);
            }
            TStmt::ForArray { arr, body, .. } => {
                walk_expr(arr, v, s);
                walk_block(body, v, s);
            }
            TStmt::Return(Some(e), _) => walk_expr(e, v, s),
            _ => {}
        }
    }
    if let Some(t) = &b.tail {
        walk_expr(t, v, s);
    }
}

/// Visit every expression under `e` (pre-order), and every statement with `s`.
pub fn walk_expr(e: &TExpr, v: &mut dyn FnMut(&TExpr), s: &mut dyn FnMut(&TStmt)) {
    v(e);
    match &e.kind {
        TExprKind::Call { args, .. } | TExprKind::Builtin { args, .. } => {
            for a in args {
                walk_expr(&a.expr, v, s);
            }
        }
        TExprKind::CallValue { callee, args } => {
            walk_expr(callee, v, s);
            for a in args {
                walk_expr(a, v, s);
            }
        }
        TExprKind::Variant { args, .. }
        | TExprKind::StructLit(args)
        | TExprKind::Tuple(args)
        | TExprKind::Array(args) => {
            for a in args {
                walk_expr(a, v, s);
            }
        }
        TExprKind::Field(b, _)
        | TExprKind::TupleField(b, _)
        | TExprKind::Unary(_, b)
        | TExprKind::Try(b, _)
        | TExprKind::Assert(b, _)
        | TExprKind::ToDyn(b) => walk_expr(b, v, s),
        TExprKind::Index(a, b) | TExprKind::Binary(_, a, b) => {
            walk_expr(a, v, s);
            walk_expr(b, v, s);
        }
        TExprKind::Quant { lo, hi, body, .. } => {
            walk_expr(lo, v, s);
            walk_expr(hi, v, s);
            walk_expr(body, v, s);
        }
        TExprKind::If(c, t, f) => {
            walk_expr(c, v, s);
            walk_block(t, v, s);
            if let Some(f) = f {
                walk_block(f, v, s);
            }
        }
        TExprKind::Match(scrut, arms) => {
            walk_expr(scrut, v, s);
            for a in arms {
                if let Some(g) = &a.guard {
                    walk_expr(g, v, s);
                }
                walk_expr(&a.body, v, s);
            }
        }
        TExprKind::Block(b) => walk_block(b, v, s),
        TExprKind::Interp(parts) => {
            for p in parts {
                if let TPart::Expr(e) = p {
                    walk_expr(e, v, s);
                }
            }
        }
        _ => {}
    }
}

/// Whether enum `t` contains itself by value (through struct fields, tuple elements and
/// enum payloads; arrays, strings and closures hold references): such an enum has no
/// finite size and lives in a reference-counted cell. Other enums are passed by value.
pub fn recursive_enum(p: &Program, t: &Ty) -> bool {
    fn fields(p: &Program, t: &Ty) -> Vec<Ty> {
        let sub = |tps: &[String], args: &[Ty]| -> HashMap<String, Ty> {
            tps.iter().cloned().zip(args.iter().cloned()).collect()
        };
        match t {
            Ty::Tuple(ts) => ts.clone(),
            Ty::Adt(n, args) => {
                if let Some(e) = p.enums.get(n) {
                    let s = sub(&e.type_params, args);
                    e.variants
                        .iter()
                        .flat_map(|(_, fs)| fs.iter().map(|f| f.subst(&s)))
                        .collect()
                } else if let Some(st) = p.structs.get(n) {
                    let s = sub(&st.type_params, args);
                    st.fields.iter().map(|(_, f)| f.subst(&s)).collect()
                } else {
                    vec![]
                }
            }
            _ => vec![],
        }
    }
    if !matches!(t, Ty::Adt(n, _) if p.enums.contains_key(n)) {
        return false;
    }
    let mut seen: HashSet<Ty> = HashSet::new();
    let mut todo = fields(p, t);
    while let Some(ft) = todo.pop() {
        if ft == *t {
            return true;
        }
        if seen.insert(ft.clone()) {
            todo.extend(fields(p, &ft));
        }
    }
    false
}
