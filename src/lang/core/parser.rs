// Expression lexer and parser: the pure leaf that turns text into an AST, plus brace-scanning helpers.
use serde_json::Value;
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

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    Star,
    Pow,
    Slash,
    Percent,
    And,
    Or,
    Not,
    In,
    NotIn,
    Assign,
    Num(f64),
    Str(String),
    Ident(String),
}

// Split an assignment string like `左边 = (我的序号 - 步长) % 总人数` on the first top-level `=`.
pub fn split_assign(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut depth = 0i32;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            if b == b'\\' && i + 1 < bytes.len() {
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' | b'\'' => quote = Some(b),
            b'(' => depth += 1,
            b')' => depth -= 1,
            b'=' if depth == 0 => {
                let prev = if i > 0 { bytes[i - 1] } else { 0 };
                let next = bytes.get(i + 1).copied().unwrap_or(0);
                if matches!(prev, b'!' | b'<' | b'>' | b'=') || next == b'=' {
                    i += 1;
                    continue;
                }
                let lhs = s[..i].trim();
                let rhs = s[i + 1..].trim();
                if lhs.is_empty() || rhs.is_empty() {
                    return None;
                }
                return Some((lhs, rhs));
            }
            _ => {}
        }
        i += 1;
    }
    None
}

pub fn parse_expr(input: &str) -> Result<Expr, String> {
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

fn tokenize(input: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let next = chars.get(i + 1).copied();
        match (c, next) {
            ('(', _) => {
                out.push(Tok::LParen);
                i += 1;
            }
            (')', _) => {
                out.push(Tok::RParen);
                i += 1;
            }
            ('[', _) => {
                out.push(Tok::LBracket);
                i += 1;
            }
            (']', _) => {
                out.push(Tok::RBracket);
                i += 1;
            }
            (',', _) => {
                out.push(Tok::Comma);
                i += 1;
            }
            ('+', _) => {
                out.push(Tok::Plus);
                i += 1;
            }
            ('-', _) => {
                out.push(Tok::Minus);
                i += 1;
            }
            ('*', Some('*')) => {
                out.push(Tok::Pow);
                i += 2;
            }
            ('*', _) => {
                out.push(Tok::Star);
                i += 1;
            }
            ('/', _) => {
                out.push(Tok::Slash);
                i += 1;
            }
            ('%', _) => {
                out.push(Tok::Percent);
                i += 1;
            }
            ('=', Some('=')) => {
                out.push(Tok::Eq);
                i += 2;
            }
            ('=', _) => {
                out.push(Tok::Assign);
                i += 1;
            }
            ('!', Some('=')) => {
                out.push(Tok::Ne);
                i += 2;
            }
            ('!', _) => {
                out.push(Tok::Not);
                i += 1;
            }
            ('<', Some('=')) => {
                out.push(Tok::Le);
                i += 2;
            }
            ('<', _) => {
                out.push(Tok::Lt);
                i += 1;
            }
            ('>', Some('=')) => {
                out.push(Tok::Ge);
                i += 2;
            }
            ('>', _) => {
                out.push(Tok::Gt);
                i += 1;
            }
            ('&', Some('&')) => {
                out.push(Tok::And);
                i += 2;
            }
            ('|', Some('|')) => {
                out.push(Tok::Or);
                i += 2;
            }
            ('"' | '\'', _) => {
                let q = c;
                i += 1;
                let mut s = String::new();
                while i < chars.len() {
                    let ch = chars[i];
                    if ch == '\\' && i + 1 < chars.len() {
                        s.push(chars[i + 1]);
                        i += 2;
                        continue;
                    }
                    if ch == q {
                        i += 1;
                        break;
                    }
                    s.push(ch);
                    i += 1;
                }
                out.push(Tok::Str(s));
            }
            (ch, _) if ch.is_ascii_digit() => {
                let mut s = String::new();
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    s.push(chars[i]);
                    i += 1;
                }
                let n = s
                    .parse::<f64>()
                    .map_err(|_| format!("数字格式错误: `{s}`"))?;
                out.push(Tok::Num(n));
            }
            _ => {
                let mut s = String::new();
                let mut bracket = 0i32;
                while i < chars.len() {
                    let ch = chars[i];
                    if ch == '[' {
                        bracket += 1;
                        s.push(ch);
                        i += 1;
                        continue;
                    }
                    if ch == ']' && bracket > 0 {
                        bracket -= 1;
                        s.push(ch);
                        i += 1;
                        continue;
                    }
                    if bracket == 0
                        && (ch.is_whitespace()
                            || matches!(
                                ch,
                                '(' | ')'
                                    | ']'
                                    | ','
                                    | '+'
                                    | '-'
                                    | '*'
                                    | '/'
                                    | '%'
                                    | '='
                                    | '!'
                                    | '<'
                                    | '>'
                                    | '&'
                                    | '|'
                                    | '"'
                                    | '\''
                            ))
                    {
                        break;
                    }
                    s.push(ch);
                    i += 1;
                }
                if s.is_empty() {
                    return Err(format!("无法识别的字符: `{c}`"));
                }
                match s.as_str() {
                    "in" => out.push(Tok::In),
                    "not" => {
                        let mut j = i;
                        while j < chars.len() && chars[j].is_whitespace() {
                            j += 1;
                        }
                        if chars.get(j) == Some(&'i')
                            && chars.get(j + 1) == Some(&'n')
                            && chars
                                .get(j + 2)
                                .is_none_or(|c| c.is_whitespace() || *c == '(')
                        {
                            out.push(Tok::NotIn);
                            i = j + 2;
                        } else {
                            out.push(Tok::Not);
                        }
                    }
                    "and" => out.push(Tok::And),
                    "or" => out.push(Tok::Or),
                    _ => out.push(Tok::Ident(s)),
                }
            }
        }
    }
    Ok(out)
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

    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_and()?;
        while self.peek() == Some(&Tok::Or) {
            self.next();
            let rhs = self.parse_and()?;
            lhs = Expr::Binary {
                op: BinOp::Or,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_cmp()?;
        while self.peek() == Some(&Tok::And) {
            self.next();
            let rhs = self.parse_cmp()?;
            lhs = Expr::Binary {
                op: BinOp::And,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_cmp(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_add()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Eq) | Some(Tok::Assign) => BinOp::Eq,
                Some(Tok::Ne) => BinOp::Ne,
                Some(Tok::Lt) => BinOp::Lt,
                Some(Tok::Le) => BinOp::Le,
                Some(Tok::Gt) => BinOp::Gt,
                Some(Tok::Ge) => BinOp::Ge,
                Some(Tok::In) => BinOp::In,
                Some(Tok::NotIn) => BinOp::NotIn,
                _ => break,
            };
            self.next();
            let rhs = self.parse_add()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_add(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Plus) => BinOp::Add,
                Some(Tok::Minus) => BinOp::Sub,
                _ => break,
            };
            self.next();
            let rhs = self.parse_mul()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Expr, String> {
        let mut lhs = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Star) => BinOp::Mul,
                Some(Tok::Slash) => BinOp::Div,
                Some(Tok::Percent) => BinOp::Mod,
                _ => break,
            };
            self.next();
            let rhs = self.parse_unary()?;
            lhs = Expr::Binary {
                op,
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        match self.peek() {
            Some(Tok::Not) => {
                self.next();
                Ok(Expr::Unary {
                    op: UnaryOp::Not,
                    rhs: Box::new(self.parse_unary()?),
                })
            }
            Some(Tok::Minus) => {
                self.next();
                Ok(Expr::Unary {
                    op: UnaryOp::Neg,
                    rhs: Box::new(self.parse_unary()?),
                })
            }
            _ => self.parse_pow(),
        }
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
                if self.peek() != Some(&Tok::RBracket) {
                    loop {
                        items.push(self.parse_or()?);
                        match self.next() {
                            Some(Tok::Comma) => continue,
                            Some(Tok::RBracket) => break,
                            other => {
                                return Err(format!("列表缺少 `,` 或 `]`，实际: `{other:?}`"));
                            }
                        }
                    }
                } else {
                    self.next();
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

// Split a call's arguments on top-level commas only so nested calls remain intact.
pub fn split_args(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    if s.trim().is_empty() {
        return out;
    }
    let mut depth = 0i32;
    let mut start = 0usize;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
}

// Parse a bare scalar into a JSON literal: 是/true, 否/false, integer, else the raw string.
pub fn parse_literal(s: &str) -> Value {
    match s {
        "是" | "true" => Value::Bool(true),
        "否" | "false" => Value::Bool(false),
        _ => s
            .parse::<i64>()
            .map(Value::from)
            .unwrap_or_else(|_| Value::String(s.to_string())),
    }
}
