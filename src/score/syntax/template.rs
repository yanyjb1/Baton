// Typed Template and DataVal ASTs: parsed once from `{{...}}` text or JSON payloads, shared by
// static checks, runtime rendering/evaluation, and dialect-aware formatting.
use std::collections::BTreeMap;

use serde_json::Value;

use crate::score::syntax::brace::{self, Block, Piece};
use crate::score::syntax::expr::{parse_expr, split_args, Expr};
use crate::score::syntax::lexicon::{kw_name, Style, TEMPLATE_PREFIXES, TEMPLATE_TAGS};

#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    Text(String),
    Expr(Expr),
    Action(String),
    TemplateCall {
        name: String,
        args: Vec<Expr>,
    },
    If {
        cond: Expr,
        then_nodes: Vec<Node>,
        elif_branches: Vec<(Expr, Vec<Node>)>,
        else_nodes: Vec<Node>,
    },
    Each {
        source: Expr,
        bind: String,
        body: Vec<Node>,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Template(pub Vec<Node>);

impl serde::Serialize for Template {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.fmt_style(crate::score::syntax::lexicon::current_style()))
    }
}

impl<'de> serde::Deserialize<'de> for Template {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Template::parse(&String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

// A data-position payload (`加入.值`, `移除.值`, `记录`, `新建.字段`) with expressions and templates pre-parsed.
#[derive(Debug, Clone, PartialEq)]
pub enum DataVal {
    Null,
    Bool(bool),
    Num(serde_json::Number),
    Expr(Expr),
    Text(Template),
    Array(Vec<DataVal>),
    Object(BTreeMap<String, DataVal>),
}

impl serde::Serialize for DataVal {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        match self {
            DataVal::Null => s.serialize_unit(),
            DataVal::Bool(b) => s.serialize_bool(*b),
            DataVal::Num(n) => n.serialize(s),
            DataVal::Expr(e) => s.serialize_str(&format!(
                "{{{{{}}}}}",
                e.fmt_style(crate::score::syntax::lexicon::current_style())
            )),
            DataVal::Text(t) => t.serialize(s),
            DataVal::Array(arr) => arr.serialize(s),
            DataVal::Object(map) => {
                let mut m = s.serialize_map(Some(map.len()))?;
                for (k, v) in map {
                    m.serialize_entry(k, v)?;
                }
                m.end()
            }
        }
    }
}

impl<'de> serde::Deserialize<'de> for DataVal {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        DataVal::from_json(&Value::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

enum Stop {
    End,
    ElseIf(Expr),
    Else,
    Close(&'static str),
}

impl Template {
    pub fn parse(body: &str) -> Result<Self, String> {
        let mut pieces = brace::pieces(body);
        let (nodes, _) = parse_nodes(&mut pieces, None)?;
        Ok(Template(nodes))
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(|n| matches!(n, Node::Text(t) if t.trim().is_empty()))
    }

    // Collect every unique `{{动作.NAME}}` reference in declaration order.
    pub fn action_refs(&self) -> Vec<String> {
        let mut out = Vec::new();
        collect_actions(&self.0, &mut out);
        out
    }

    // Visit every expression embedded in this template (placeholders, conditions, loop sources, call args).
    pub fn visit_exprs(&self, f: &mut impl FnMut(&Expr)) {
        visit_nodes_exprs(&self.0, f);
    }

    pub fn fmt_style(&self, style: Style) -> String {
        let mut out = String::new();
        fmt_nodes(&self.0, style, &mut out);
        out
    }
}

impl DataVal {
    pub fn from_json(v: &Value) -> Result<Self, String> {
        match v {
            Value::Null => Ok(DataVal::Null),
            Value::Bool(b) => Ok(DataVal::Bool(*b)),
            Value::Number(n) => Ok(DataVal::Num(n.clone())),
            Value::String(s) => {
                let trimmed = s.trim();
                if let Some(inner) = trimmed
                    .strip_prefix("{{")
                    .and_then(|r| r.strip_suffix("}}"))
                {
                    if !inner.contains("{{") && !inner.contains("}}") {
                        let tag = inner.trim();
                        if brace::action_name(tag).is_none()
                            && brace::template_name(tag).is_none()
                            && brace::block(tag).is_none()
                        {
                            return Ok(DataVal::Expr(parse_expr(tag)?));
                        }
                    }
                }
                if s.contains("{{") {
                    Ok(DataVal::Text(Template::parse(s)?))
                } else {
                    Ok(DataVal::Text(Template(vec![Node::Text(s.clone())])))
                }
            }
            Value::Array(arr) => Ok(DataVal::Array(
                arr.iter()
                    .map(DataVal::from_json)
                    .collect::<Result<_, _>>()?,
            )),
            Value::Object(map) => {
                let mut out = BTreeMap::new();
                for (k, val) in map {
                    out.insert(k.clone(), DataVal::from_json(val)?);
                }
                Ok(DataVal::Object(out))
            }
        }
    }

    pub fn visit_exprs(&self, f: &mut impl FnMut(&Expr)) {
        match self {
            DataVal::Expr(e) => e.visit(f),
            DataVal::Text(t) => t.visit_exprs(f),
            DataVal::Array(arr) => arr.iter().for_each(|x| x.visit_exprs(f)),
            DataVal::Object(map) => map.values().for_each(|x| x.visit_exprs(f)),
            _ => {}
        }
    }
}

fn parse_nodes<'a, I: Iterator<Item = Piece<'a>>>(
    pieces: &mut I,
    open: Option<&'static str>,
) -> Result<(Vec<Node>, Stop), String> {
    let mut nodes = Vec::new();
    while let Some(piece) = pieces.next() {
        if !piece.text.is_empty() {
            nodes.push(Node::Text(piece.text.to_string()));
        }
        let Some(tag) = piece.tag else {
            return Ok((nodes, Stop::End));
        };
        if let Some(act) = brace::action_name(tag).map(str::trim) {
            nodes.push(Node::Action(act.to_string()));
            continue;
        }
        if let Some(rest) = brace::template_name(tag) {
            nodes.push(parse_template_call(rest)?);
            continue;
        }
        match brace::block(tag) {
            Some(Block::Close(kind)) => match open {
                None => return Err(format!("`{{{{{tag}}}}}` 多余")),
                Some(o) if o != kind => {
                    return Err(format!("`{{{{{tag}}}}}` 与未闭合的 `{o}` 不匹配"));
                }
                Some(_) => return Ok((nodes, Stop::Close(kind))),
            },
            Some(Block::ElseIf(cond)) => {
                if open == Some("如果") {
                    return Ok((nodes, Stop::ElseIf(parse_expr(cond)?)));
                }
                return Err(format!("`{{{{{tag}}}}}` 多余"));
            }
            Some(Block::Else) => {
                if open == Some("如果") {
                    return Ok((nodes, Stop::Else));
                }
                return Err(format!("`{{{{{tag}}}}}` 多余"));
            }
            Some(Block::If(cond)) => {
                let cond = parse_expr(cond)?;
                let (then_nodes, mut stop) = parse_nodes(pieces, Some("如果"))?;
                let mut elif_branches = Vec::new();
                while let Stop::ElseIf(next_cond) = stop {
                    let (arm_nodes, next_stop) = parse_nodes(pieces, Some("如果"))?;
                    elif_branches.push((next_cond, arm_nodes));
                    stop = next_stop;
                }
                let else_nodes = match stop {
                    Stop::Else => {
                        let (else_nodes, close) = parse_nodes(pieces, Some("如果"))?;
                        if !matches!(close, Stop::Close("如果")) {
                            return Err("有未闭合的 `如果` 块".to_string());
                        }
                        else_nodes
                    }
                    Stop::Close("如果") => Vec::new(),
                    _ => return Err("有未闭合的 `如果` 块".to_string()),
                };
                nodes.push(Node::If {
                    cond,
                    then_nodes,
                    elif_branches,
                    else_nodes,
                });
            }
            Some(Block::Each(header)) => {
                let (source, bind) = parse_each_header(header)?;
                let (body, stop) = parse_nodes(pieces, Some("遍历"))?;
                if !matches!(stop, Stop::Close("遍历")) {
                    return Err("有未闭合的 `遍历` 块".to_string());
                }
                nodes.push(Node::Each { source, bind, body });
            }
            None => nodes.push(Node::Expr(parse_expr(tag)?)),
        }
    }
    Ok((nodes, Stop::End))
}

fn parse_template_call(rest: &str) -> Result<Node, String> {
    let rest = rest.trim();
    let (name, args_raw) = match rest.find('(') {
        Some(open) if rest.ends_with(')') => (rest[..open].trim(), &rest[open + 1..rest.len() - 1]),
        _ => (rest, ""),
    };
    let mut args = Vec::new();
    for raw in split_args(args_raw) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            args.push(parse_expr(trimmed)?);
        }
    }
    Ok(Node::TemplateCall {
        name: name.to_string(),
        args,
    })
}

fn parse_each_header(rest: &str) -> Result<(Expr, String), String> {
    let rest = rest.trim();
    if let Some((bind, src)) = rest.split_once(" in ") {
        Ok((parse_expr(src.trim())?, bind.trim().to_string()))
    } else {
        Ok((parse_expr(rest)?, "项".to_string()))
    }
}

fn collect_actions(nodes: &[Node], out: &mut Vec<String>) {
    for node in nodes {
        match node {
            Node::Action(name) if !name.is_empty() && !out.iter().any(|s| s == name) => {
                out.push(name.clone());
            }
            Node::If {
                then_nodes,
                elif_branches,
                else_nodes,
                ..
            } => {
                collect_actions(then_nodes, out);
                for (_, branch) in elif_branches {
                    collect_actions(branch, out);
                }
                collect_actions(else_nodes, out);
            }
            Node::Each { body, .. } => collect_actions(body, out),
            _ => {}
        }
    }
}

fn visit_nodes_exprs(nodes: &[Node], f: &mut impl FnMut(&Expr)) {
    for node in nodes {
        match node {
            Node::Expr(e) => e.visit(f),
            Node::TemplateCall { args, .. } => args.iter().for_each(|e| e.visit(f)),
            Node::If {
                cond,
                then_nodes,
                elif_branches,
                else_nodes,
            } => {
                cond.visit(f);
                visit_nodes_exprs(then_nodes, f);
                for (c, branch) in elif_branches {
                    c.visit(f);
                    visit_nodes_exprs(branch, f);
                }
                visit_nodes_exprs(else_nodes, f);
            }
            Node::Each { source, body, .. } => {
                source.visit(f);
                visit_nodes_exprs(body, f);
            }
            _ => {}
        }
    }
}

fn fmt_nodes(nodes: &[Node], style: Style, out: &mut String) {
    for node in nodes {
        match node {
            Node::Text(t) => out.push_str(t),
            Node::Expr(e) => {
                out.push_str("{{");
                out.push_str(&e.fmt_style(style));
                out.push_str("}}");
            }
            Node::Action(name) => {
                out.push_str(&format!(
                    "{{{{{}.{name}}}}}",
                    kw_name(TEMPLATE_PREFIXES, "动作", style)
                ));
            }
            Node::TemplateCall { name, args } => {
                let prefix = kw_name(TEMPLATE_PREFIXES, "模板", style);
                if args.is_empty() {
                    out.push_str(&format!("{{{{{prefix}.{name}}}}}"));
                } else {
                    let rendered: Vec<String> = args.iter().map(|a| a.fmt_style(style)).collect();
                    out.push_str(&format!("{{{{{prefix}.{name}({})}}}}", rendered.join(", ")));
                }
            }
            Node::If {
                cond,
                then_nodes,
                elif_branches,
                else_nodes,
            } => {
                let if_kw = kw_name(TEMPLATE_TAGS, "如果", style);
                out.push_str(&format!("{{{{{if_kw} {}}}}}", cond.fmt_style(style)));
                fmt_nodes(then_nodes, style, out);
                for (c, branch) in elif_branches {
                    let elif_kw = kw_name(TEMPLATE_TAGS, "否则如果", style);
                    out.push_str(&format!("{{{{{elif_kw} {}}}}}", c.fmt_style(style)));
                    fmt_nodes(branch, style, out);
                }
                if !else_nodes.is_empty() {
                    out.push_str(&format!(
                        "{{{{{}}}}}",
                        kw_name(TEMPLATE_TAGS, "否则", style)
                    ));
                    fmt_nodes(else_nodes, style, out);
                }
                out.push_str(&format!("{{{{/{if_kw}}}}}"));
            }
            Node::Each { source, bind, body } => {
                let each_kw = kw_name(TEMPLATE_TAGS, "遍历", style);
                if bind == "项" {
                    out.push_str(&format!("{{{{{each_kw} {}}}}}", source.fmt_style(style)));
                } else {
                    out.push_str(&format!(
                        "{{{{{each_kw} {bind} in {}}}}}",
                        source.fmt_style(style)
                    ));
                }
                fmt_nodes(body, style, out);
                out.push_str(&format!("{{{{/{each_kw}}}}}"));
            }
        }
    }
}
