// Expression AST: node types produced by the parser, plus the pre-order visitor every analyser shares.

#[derive(Debug, Clone)]
pub enum Expr {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Path(String),
    List(Vec<Expr>),
    Call {
        name: String,
        args: Vec<CallArg>,
    },
    Unary {
        op: UnaryOp,
        rhs: Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
}

#[derive(Debug, Clone)]
pub enum CallArg {
    Expr(Expr),
    Named { key: String, value: Expr },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnaryOp {
    Not,
    Neg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    In,
    NotIn,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
}

impl CallArg {
    pub fn expr(&self) -> &Expr {
        match self {
            CallArg::Expr(e) | CallArg::Named { value: e, .. } => e,
        }
    }
}

impl Expr {
    // Pre-order walk over every node, so analysers never repeat the recursion skeleton.
    pub fn visit(&self, f: &mut impl FnMut(&Expr)) {
        f(self);
        match self {
            Expr::List(items) => items.iter().for_each(|e| e.visit(f)),
            Expr::Call { args, .. } => args.iter().for_each(|a| a.expr().visit(f)),
            Expr::Unary { rhs, .. } => rhs.visit(f),
            Expr::Binary { lhs, rhs, .. } => {
                lhs.visit(f);
                rhs.visit(f);
            }
            _ => {}
        }
    }
}
