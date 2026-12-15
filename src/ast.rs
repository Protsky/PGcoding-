//! Abstract syntax tree produced by the parser.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Span {
    pub file: u32,
    pub line: u32,
    pub col: u32,
}

#[derive(Debug, Clone)]
pub struct Module {
    pub items: Vec<Item>,
}

#[derive(Debug, Clone)]
pub enum Item {
    Fn(FnDecl),
    Struct(StructDecl),
    Enum(EnumDecl),
    Alias(AliasDecl),
    Const(ConstDecl),
    Impl(ImplDecl),
    Trait(TraitDecl),
    Test(TestDecl),
    Import(ImportDecl),
    Extern(ExternDecl),
}

#[derive(Debug, Clone)]
pub struct TypeParam {
    pub name: String,
    pub bounds: Vec<String>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Option<TypeExpr>, // None only for `self`
    pub inout: bool,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FnDecl {
    pub name: String,
    pub public: bool,
    pub type_params: Vec<TypeParam>,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub requires: Vec<Expr>,
    pub ensures: Vec<Expr>,
    /// `decreases m, ...`: a (lexicographic) measure that every recursive call makes smaller
    pub decreases: Vec<Expr>,
    /// `lemma name(...)`: a proof, checked statically and erased from the program
    pub lemma: bool,
    pub body: Block,
    pub span: Span,
    pub doc: String,
}

#[derive(Debug, Clone)]
pub struct StructDecl {
    pub name: String,
    pub public: bool,
    pub type_params: Vec<TypeParam>,
    pub fields: Vec<(String, TypeExpr, Span)>,
    pub span: Span,
    pub doc: String,
    /// `@derive(Json, Ord)`
    pub derives: Vec<(String, Span)>,
}

#[derive(Debug, Clone)]
pub struct Variant {
    pub name: String,
    pub fields: Vec<TypeExpr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct EnumDecl {
    pub name: String,
    pub public: bool,
    pub type_params: Vec<TypeParam>,
    pub variants: Vec<Variant>,
    pub span: Span,
    pub doc: String,
    pub derives: Vec<(String, Span)>,
}

#[derive(Debug, Clone)]
pub struct ImplDecl {
    /// `impl Trait for Type`
    pub trait_name: Option<String>,
    pub type_name: String,
    pub type_params: Vec<TypeParam>,
    pub fns: Vec<FnDecl>,
    pub span: Span,
}

/// `trait Name { fn m(self) -> T; fn d(self) -> U { default } }`
#[derive(Debug, Clone)]
pub struct TraitDecl {
    pub name: String,
    pub public: bool,
    /// methods with a flag telling whether they have a default body
    pub methods: Vec<(FnDecl, bool)>,
    pub span: Span,
    pub doc: String,
}

/// `type Name = T` or the refinement `type Name = T where PRED` (PRED uses `self`).
#[derive(Debug, Clone)]
pub struct AliasDecl {
    pub name: String,
    pub public: bool,
    pub ty: TypeExpr,
    pub pred: Option<Expr>,
    pub span: Span,
    pub doc: String,
}

/// `const NAME: T = expr`, evaluated at compile time.
#[derive(Debug, Clone)]
pub struct ConstDecl {
    pub name: String,
    pub public: bool,
    pub ty: TypeExpr,
    pub value: Expr,
    pub span: Span,
    pub doc: String,
}

#[derive(Debug, Clone)]
pub struct TestDecl {
    pub name: String,
    /// `test "name" (io: Io) { ... }`: a test may take the program's `Io`
    pub params: Vec<Param>,
    /// `bench "name" { ... }`: a benchmark, run by `pg bench` (not by `pg test`)
    pub bench: bool,
    pub body: Block,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ImportDecl {
    pub path: Vec<String>,
    pub alias: String,
    pub span: Span,
}

/// `unsafe extern fn name(params) -> ret = "c_symbol"`
#[derive(Debug, Clone)]
pub struct ExternDecl {
    pub name: String,
    pub public: bool,
    pub params: Vec<Param>,
    pub ret: Option<TypeExpr>,
    pub symbol: String,
    pub span: Span,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum TypeExpr {
    Name(String, Vec<TypeExpr>, Span),
    Array(Box<TypeExpr>, Span),
    Fn(Vec<TypeExpr>, Box<TypeExpr>, Span),
    Tuple(Vec<TypeExpr>, Span),
    /// `dyn Trait`
    Dyn(String, Span),
}

#[allow(dead_code)]
impl TypeExpr {
    pub fn span(&self) -> Span {
        match self {
            TypeExpr::Name(_, _, s)
            | TypeExpr::Array(_, s)
            | TypeExpr::Fn(_, _, s)
            | TypeExpr::Tuple(_, s)
            | TypeExpr::Dyn(_, s) => *s,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Stmt {
    Let {
        name: String,
        mutable: bool,
        ty: Option<TypeExpr>,
        value: Expr,
        span: Span,
    },
    Assign {
        target: Expr,
        op: Option<BinOp>,
        value: Expr,
        span: Span,
    },
    Expr(Expr),
    While {
        cond: Expr,
        /// `invariant` clauses, checked before every evaluation of the condition
        invariants: Vec<Expr>,
        /// `decreases m`: non-negative and smaller at the start of every iteration
        decreases: Option<Expr>,
        body: Block,
        span: Span,
    },
    For {
        var: String,
        iter: Expr,
        /// `invariant` clauses (range loops), checked at the start of every iteration
        /// and once more after the loop
        invariants: Vec<Expr>,
        body: Block,
        span: Span,
    },
    Return(Option<Expr>, Span),
    Break(Span),
    Continue(Span),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        match self {
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Rem => "%",
            BinOp::BitAnd => "&",
            BinOp::BitOr => "|",
            BinOp::BitXor => "^",
            BinOp::Shl => "<<",
            BinOp::Shr => ">>",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::And => "&&",
            BinOp::Or => "||",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
}

#[derive(Debug, Clone)]
pub struct Arg {
    pub expr: Expr,
    pub inout: bool,
}

#[derive(Debug, Clone)]
pub enum StrPart {
    Lit(String),
    Expr(Expr),
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Arm {
    pub pat: Pattern,
    pub guard: Option<Expr>,
    pub body: Expr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum Pattern {
    Wild(Span),
    Bind(String, Span),
    Int(i64, Span),
    Str(String, Span),
    Bool(bool, Span),
    Variant(String, Vec<Pattern>, Span),
    Tuple(Vec<Pattern>, Span),
    /// `p1 | p2 | ...`
    Or(Vec<Pattern>, Span),
    /// `[a, b]`, `[first, ..rest]`, `[.., last]`: prefix, optional rest (binding name), suffix
    Slice(Vec<Pattern>, Option<Option<String>>, Vec<Pattern>, Span),
}

impl Pattern {
    pub fn span(&self) -> Span {
        match self {
            Pattern::Wild(s)
            | Pattern::Bind(_, s)
            | Pattern::Int(_, s)
            | Pattern::Str(_, s)
            | Pattern::Bool(_, s)
            | Pattern::Variant(_, _, s)
            | Pattern::Tuple(_, s)
            | Pattern::Or(_, s)
            | Pattern::Slice(_, _, _, s) => *s,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(i64),
    Float(f64),
    Str(Vec<StrPart>),
    Bool(bool),
    Unit,
    Ident(String),
    Call {
        callee: Box<Expr>,
        args: Vec<Arg>,
    },
    Method {
        recv: Box<Expr>,
        name: String,
        args: Vec<Arg>,
    },
    Field {
        base: Box<Expr>,
        name: String,
    },
    TupleField {
        base: Box<Expr>,
        index: usize,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Unary(UnOp, Box<Expr>),
    /// `Type[Args]` before a static call: `Page[User].from_json(j)`
    TypeApp {
        name: String,
        args: Vec<TypeExpr>,
    },
    If {
        cond: Box<Expr>,
        then: Block,
        else_: Option<Box<Expr>>,
    },
    Match {
        scrut: Box<Expr>,
        arms: Vec<Arm>,
        /// written `if let` / `while let`: the last arm is the synthetic `_` (else) arm
        if_let: bool,
    },
    Block(Block),
    Array(Vec<Expr>),
    Tuple(Vec<Expr>),
    StructLit {
        name: String,
        fields: Vec<(String, Expr, Span)>,
        /// struct update: `Point { x: 1, ..base }`
        base: Option<Box<Expr>>,
    },
    Lambda {
        params: Vec<Param>,
        ret: Option<TypeExpr>,
        body: Block,
    },
    Try(Box<Expr>),
    Range {
        lo: Box<Expr>,
        hi: Box<Expr>,
        inclusive: bool,
    },
    /// `forall i in lo..hi: body` / `exists i in lo..hi: body`
    Quant {
        all: bool,
        var: String,
        lo: Box<Expr>,
        hi: Box<Expr>,
        inclusive: bool,
        body: Box<Expr>,
    },
}
