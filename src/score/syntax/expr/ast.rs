// Expression AST: node types, pre-order visitor, and style-aware pretty printer.
use crate::score::syntax::lexicon::{format_op_name, Style};
use crate::score::syntax::path::Path;

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Path(Path),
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

#[derive(Debug, Clone, PartialEq)]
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

impl BinOp {
    fn prec(self) -> u8 {
        match self {
            BinOp::Or => 1,
            BinOp::And => 2,
            BinOp::Eq
            | BinOp::Ne
            | BinOp::Lt
            | BinOp::Le
            | BinOp::Gt
            | BinOp::Ge
            | BinOp::In
            | BinOp::NotIn => 3,
            BinOp::Add | BinOp::Sub => 4,
            BinOp::Mul | BinOp::Div | BinOp::Mod => 5,
            BinOp::Pow => 7,
        }
    }

    fn symbol(self) -> &'static str {
        match self {
            BinOp::Or => "or",
            BinOp::And => "and",
            BinOp::Eq => "==",
            BinOp::Ne => "!=",
            BinOp::Lt => "<",
            BinOp::Le => "<=",
            BinOp::Gt => ">",
            BinOp::Ge => ">=",
            BinOp::In => "in",
            BinOp::NotIn => "not in",
            BinOp::Add => "+",
            BinOp::Sub => "-",
            BinOp::Mul => "*",
            BinOp::Div => "/",
            BinOp::Mod => "%",
            BinOp::Pow => "**",
        }
    }
}

impl Expr {
    // Pre-order walk over every node (including dynamic path brackets), so analysers never repeat recursion.
    pub fn visit(&self, f: &mut impl FnMut(&Expr)) {
        f(self);
        match self {
            Expr::Path(p) => p.visit_exprs(f),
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

    // Pretty-print this expression in `style` with minimal parentheses.
    pub fn fmt_style(&self, style: Style) -> String {
        self.fmt_prec(style, 0)
    }

    fn fmt_prec(&self, style: Style, min_prec: u8) -> String {
        match self {
            Expr::Null => "null".to_string(),
            Expr::Bool(b) => b.to_string(),
            Expr::Num(n) => {
                if n.is_finite() && n.fract() == 0.0 && *n >= i64::MIN as f64 && *n <= i64::MAX as f64
                {
                    format!("{}", *n as i64)
                } else {
                    n.to_string()
                }
            }
            Expr::Str(s) => format_str_lit(s),
            Expr::Path(p) => p.fmt_style(style),
            Expr::List(items) => {
                let inner: Vec<String> = items.iter().map(|e| e.fmt_style(style)).collect();
                format!("[{}]", inner.join(", "))
            }
            Expr::Call { name, args } => {
                let fname = format_op_name(name, style).unwrap_or(name.as_str());
                let parts: Vec<String> = args
                    .iter()
                    .map(|a| match a {
                        CallArg::Expr(e) => e.fmt_style(style),
                        CallArg::Named { key, value } => {
                            format!("{key}={}", value.fmt_style(style))
                        }
                    })
                    .collect();
                format!("{fname}({})", parts.join(", "))
            }
            Expr::Unary { op, rhs } => {
                let prec = 6;
                let s = match op {
                    UnaryOp::Not => format!("not {}", rhs.fmt_prec(style, prec)),
                    UnaryOp::Neg => format!("-{}", rhs.fmt_prec(style, prec)),
                };
                if prec < min_prec {
                    format!("({s})")
                } else {
                    s
                }
            }
            Expr::Binary { op, lhs, rhs } => {
                let prec = op.prec();
                let r_prec = if *op == BinOp::Pow { prec } else { prec + 1 };
                let s = format!(
                    "{} {} {}",
                    lhs.fmt_prec(style, prec),
                    op.symbol(),
                    rhs.fmt_prec(style, r_prec)
                );
                if prec < min_prec {
                    format!("({s})")
                } else {
                    s
                }
            }
        }
    }
}

impl std::fmt::Display for Expr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.fmt_style(Style::Zh))
    }
}

impl serde::Serialize for Expr {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.fmt_style(crate::score::syntax::lexicon::current_style()))
    }
}

impl<'de> serde::Deserialize<'de> for Expr {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = match serde_json::Value::deserialize(d)? {
            serde_json::Value::String(s) => s,
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::Bool(b) => b.to_string(),
            _ => return Err(serde::de::Error::custom("表达式必须是字符串、数字或布尔")),
        };
        super::parse_expr(&s).map_err(serde::de::Error::custom)
    }
}

fn format_str_lit(s: &str) -> String {
    if !s.contains('\'') {
        format!("'{s}'")
    } else {
        format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
    }
}
