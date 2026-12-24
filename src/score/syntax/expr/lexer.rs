// Expression tokenizer plus low-level source splitters (assignment, call args, bare literals).

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tok {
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

// Characters that terminate an identifier token.
fn is_delim(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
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
        )
}

// Two-character operators; matched before single-character ones.
fn two_char(a: char, b: char) -> Option<Tok> {
    match (a, b) {
        ('*', '*') => Some(Tok::Pow),
        ('=', '=') => Some(Tok::Eq),
        ('!', '=') => Some(Tok::Ne),
        ('<', '=') => Some(Tok::Le),
        ('>', '=') => Some(Tok::Ge),
        ('&', '&') => Some(Tok::And),
        ('|', '|') => Some(Tok::Or),
        _ => None,
    }
}

fn one_char(c: char) -> Option<Tok> {
    match c {
        '(' => Some(Tok::LParen),
        ')' => Some(Tok::RParen),
        '[' => Some(Tok::LBracket),
        ']' => Some(Tok::RBracket),
        ',' => Some(Tok::Comma),
        '+' => Some(Tok::Plus),
        '-' => Some(Tok::Minus),
        '*' => Some(Tok::Star),
        '/' => Some(Tok::Slash),
        '%' => Some(Tok::Percent),
        '=' => Some(Tok::Assign),
        '!' => Some(Tok::Not),
        '<' => Some(Tok::Lt),
        '>' => Some(Tok::Gt),
        _ => None,
    }
}

pub(crate) fn tokenize(input: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if let Some(tok) = chars.get(i + 1).and_then(|next| two_char(c, *next)) {
            out.push(tok);
            i += 2;
            continue;
        }
        if let Some(tok) = one_char(c) {
            out.push(tok);
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            i += 1;
            let mut s = String::new();
            while i < chars.len() {
                let ch = chars[i];
                if ch == '\\' && i + 1 < chars.len() {
                    s.push(chars[i + 1]);
                    i += 2;
                    continue;
                }
                if ch == c {
                    i += 1;
                    break;
                }
                s.push(ch);
                i += 1;
            }
            out.push(Tok::Str(s));
            continue;
        }
        if c.is_ascii_digit() {
            let mut s = String::new();
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                s.push(chars[i]);
                i += 1;
            }
            let n = s
                .parse::<f64>()
                .map_err(|_| format!("数字格式错误: `{s}`"))?;
            out.push(Tok::Num(n));
            continue;
        }
        let mut s = String::new();
        let mut bracket = 0i32;
        while i < chars.len() {
            let ch = chars[i];
            if ch == '[' {
                bracket += 1;
            } else if ch == ']' && bracket > 0 {
                bracket -= 1;
            } else if bracket == 0 && is_delim(ch) {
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
                let is_not_in = chars.get(j) == Some(&'i')
                    && chars.get(j + 1) == Some(&'n')
                    && chars
                        .get(j + 2)
                        .is_none_or(|c| c.is_whitespace() || *c == '(');
                if is_not_in {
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
    Ok(out)
}
