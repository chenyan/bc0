#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecialVar {
    Scale,
    Ibase,
    Obase,
    Last,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnaryOp {
    Neg,
    Not,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
    RemAssign,
    PowAssign,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LValue {
    Var(String),
    ArrayElem { name: String, index: Box<Expr> },
    Special(SpecialVar),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallArg {
    Expr(Expr),
    Array(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    /// Raw numeric literal string; converted using current `ibase` at evaluation time.
    Number(String),
    Var(String),
    ArrayElem {
        name: String,
        index: Box<Expr>,
    },
    Special(SpecialVar),
    /// Parenthesized expression; kept distinct so `(a = 5)` prints its value per POSIX `bc`.
    Grouped(Box<Expr>),
    Unary {
        op: UnaryOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    Assign {
        op: AssignOp,
        target: LValue,
        value: Box<Expr>,
    },
    PreInc(LValue),
    PreDec(LValue),
    PostInc(LValue),
    PostDec(LValue),
    Call {
        name: String,
        args: Vec<CallArg>,
    },
    Length(Box<Expr>),
    ScaleFn(Box<Expr>),
    Sqrt(Box<Expr>),
}

impl Expr {
    /// Returns true if this top-level expression is a bare assignment (POSIX suppresses auto-print).
    pub fn is_bare_assignment(&self) -> bool {
        matches!(self, Expr::Assign { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Param {
    Scalar(String),
    ArrayByVal(String),
    ArrayByRef(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoVar {
    Scalar(String),
    Array(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintItem {
    String(String),
    Expr(Expr),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stmt {
    Empty,
    Expr(Expr),
    StringLit(String),
    Print(Vec<PrintItem>),
    Block(Vec<Stmt>),
    If {
        cond: Expr,
        then_branch: Box<Stmt>,
        else_branch: Option<Box<Stmt>>,
    },
    While {
        cond: Expr,
        body: Box<Stmt>,
    },
    For {
        init: Option<Expr>,
        cond: Option<Expr>,
        step: Option<Expr>,
        body: Box<Stmt>,
    },
    Break,
    Continue,
    Quit,
    Return(Option<Expr>),
    FuncDef {
        name: String,
        is_void: bool,
        params: Vec<Param>,
        autos: Vec<AutoVar>,
        body: Vec<Stmt>,
        source_preview: String,
    },
}
