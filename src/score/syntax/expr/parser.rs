// Recursive-descent parser turning a token stream into an `Expr`, plus the top-level `parse_expr` entry.
// The entry is memoized so every caller shares one parsed tree per distinct expression string.
use std::cell::RefCell;
use std::collections::HashMap;

use super::ast::{BinOp, CallArg, Expr, UnaryOp};
use super::lexer::{tokenize, Tok};

thread_local! {
    static EXPR_CACHE: RefCell<HashMap<String, Expr>> = RefCell::new(HashMap::new());
}

pub fn parse_expr(input: &str) -> Result<Expr, String> {
    if let Some(hit) = EXPR_CACHE.with(|c| c.borrow().get(input).cloned()) {
        return Ok(hit);
    }
    let expr = parse_expr_uncached(input)?;
    EXPR_CACHE.with(|c| c.borrow_mut().insert(input.to_string(), expr.clone()));
    Ok(expr)
}

fn parse_expr_uncached(input: &str) -> Result<Expr, String> {
    let toks = tokenize(input)?;
    if toks.is_empty() {
        return Err("算式不能为空".to_string());
    }
    let mut p = Parser { toks, pos: 0 };
    let expr = p.parse_or()?;
    if p.pos < p.toks.len() {
        return Err(format!("算式有多余内容: `{}`", input.trim()));
    }
    Ok(expr)
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    // Left-associative binary level: parse operands with `sub` while `op` recognizes the token.
    fn parse_level(
        &mut self,
        sub: fn(&mut Self) -> Result<Expr, String>,
        op: fn(&Tok) -> Option<BinOp>,
    ) -> Result<Expr, String> {
        let mut lhs = sub(self)?;
        while let Some(bin) = self.peek().and_then(op) {
            self.next();
            let rhs = sub(self)?;
            lhs = Expr::Binary {
                op: bin,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_or(&mut self) -> Result<Expr, String> {
        self.parse_level(Self::parse_and, |t| match t {
            Tok::Or => Some(BinOp::Or),
            _ => None,
        })
    }

    fn parse_and(&mut self) -> Result<Expr, String> {
        self.parse_level(Self::parse_cmp, |t| match t {
            Tok::And => Some(BinOp::And),
            _ => None,
        })
    }

    fn parse_cmp(&mut self) -> Result<Expr, String> {
        self.parse_level(Self::parse_add, |t| match t {
            Tok::Eq | Tok::Assign => Some(BinOp::Eq),
            Tok::Ne => Some(BinOp::Ne),
            Tok::Lt => Some(BinOp::Lt),
            Tok::Le => Some(BinOp::Le),
            Tok::Gt => Some(BinOp::Gt),
            Tok::Ge => Some(BinOp::Ge),
            Tok::In => Some(BinOp::In),
            Tok::NotIn => Some(BinOp::NotIn),
            _ => None,
        })
    }

    fn parse_add(&mut self) -> Result<Expr, String> {
        self.parse_level(Self::parse_mul, |t| match t {
            Tok::Plus => Some(BinOp::Add),
            Tok::Minus => Some(BinOp::Sub),
            _ => None,
        })
    }

    fn parse_mul(&mut self) -> Result<Expr, String> {
        self.parse_level(Self::parse_unary, |t| match t {
            Tok::Star => Some(BinOp::Mul),
            Tok::Slash => Some(BinOp::Div),
            Tok::Percent => Some(BinOp::Mod),
            _ => None,
        })
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        let op = match self.peek() {
            Some(Tok::Not) => UnaryOp::Not,
            Some(Tok::Minus) => UnaryOp::Neg,
            _ => return self.parse_pow(),
        };
        self.next();
        Ok(Expr::Unary {
            op,
            rhs: Box::new(self.parse_unary()?),
        })
    }

    fn parse_pow(&mut self) -> Result<Expr, String> {
        let lhs = self.parse_primary()?;
        if self.peek() == Some(&Tok::Pow) {
            self.next();
            let rhs = self.parse_unary()?;
            return Ok(Expr::Binary {
                op: BinOp::Pow,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            });
        }
        Ok(lhs)
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Tok::LParen) => {
                let inner = self.parse_or()?;
                if self.next() != Some(Tok::RParen) {
                    return Err("缺少右括号 `)`".to_string());
                }
                Ok(inner)
            }
            Some(Tok::LBracket) => {
                let mut items = Vec::new();
                if self.peek() == Some(&Tok::RBracket) {
                    self.next();
                    return Ok(Expr::List(items));
                }
                loop {
                    items.push(self.parse_or()?);
                    match self.next() {
                        Some(Tok::Comma) => continue,
                        Some(Tok::RBracket) => break,
                        other => return Err(format!("列表缺少 `,` 或 `]`，实际: `{other:?}`")),
                    }
                }
                Ok(Expr::List(items))
            }
            Some(Tok::Num(n)) => Ok(Expr::Num(n)),
            Some(Tok::Str(s)) => Ok(Expr::Str(s)),
            Some(Tok::Ident(name)) => {
                if self.peek() == Some(&Tok::LParen) {
                    self.next();
                    let args = self.parse_call_args()?;
                    return Ok(Expr::Call { name, args });
                }
                match name.as_str() {
                    "true" => Ok(Expr::Bool(true)),
                    "false" => Ok(Expr::Bool(false)),
                    "null" => Ok(Expr::Null),
                    _ => Ok(Expr::Path(name)),
                }
            }
            other => Err(format!("算式语法错误，意外符号: `{other:?}`")),
        }
    }

    fn parse_call_args(&mut self) -> Result<Vec<CallArg>, String> {
        let mut args = Vec::new();
        if self.peek() == Some(&Tok::RParen) {
            self.next();
            return Ok(args);
        }
        loop {
            if let (Some(Tok::Ident(k)), Some(Tok::Assign)) =
                (self.toks.get(self.pos), self.toks.get(self.pos + 1))
            {
                let key = k.clone();
                self.pos += 2;
                let value = self.parse_or()?;
                args.push(CallArg::Named { key, value });
            } else {
                args.push(CallArg::Expr(self.parse_or()?));
            }
            match self.next() {
                Some(Tok::Comma) => continue,
                Some(Tok::RParen) => break,
                other => return Err(format!("函数参数缺少 `,` 或 `)`，实际: `{other:?}`")),
            }
        }
        Ok(args)
    }
}

// Parse a bare call expression `name(args)`, yielding None when `target` is not call-shaped.
pub fn parse_call(target: &str) -> Result<Option<(String, Vec<CallArg>)>, String> {
    let t = target.trim();
    if !t.contains('(') || !t.ends_with(')') {
        return Ok(None);
    }
    match parse_expr(t)? {
        Expr::Call { name, args } => Ok(Some((name, args))),
        _ => Ok(None),
    }
}
