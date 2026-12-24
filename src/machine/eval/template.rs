use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::machine::eval::expr::{eval_expr_str, truthy};
use crate::machine::eval::path::read_path;
use crate::machine::eval::source::{eval_call, resolve_source, resolve_value, Scope};
use crate::machine::ops::value::value_to_display;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::{parse_source_str, TemplateSpec};
use crate::score::syntax::brace::{self, Block, Piece};
use crate::score::syntax::expr::split_args;

const MAX_TEMPLATE_DEPTH: usize = 8;

#[derive(Debug)]
enum Node {
    Text(String),
    Placeholder(String),
    If {
        cond: String,
        then_nodes: Vec<Node>,
        else_nodes: Vec<Node>,
    },
    Each {
        source: String,
        bind: String,
        body: Vec<Node>,
    },
}

enum Stop {
    Close,
    Else,
    End,
}

// Render a template body by expanding placeholders, nested `{{模板.*}}` calls, and `{{遍历}}/{{如果}}` blocks.
pub fn render_template(
    templates: &BTreeMap<String, TemplateSpec>,
    cp: &Checkpoint,
    body: &str,
    scope: &Scope,
) -> String {
    render_with_depth(templates, cp, body, scope, 0)
}

fn render_with_depth(
    templates: &BTreeMap<String, TemplateSpec>,
    cp: &Checkpoint,
    body: &str,
    scope: &Scope,
    depth: usize,
) -> String {
    if depth > MAX_TEMPLATE_DEPTH {
        return String::new();
    }
    let (nodes, _) = parse_nodes(&mut brace::pieces(body));
    render_nodes(templates, cp, &nodes, scope, depth)
}

// Recursively build nodes from scanned pieces; block openers recurse until their closer marks a Stop.
fn parse_nodes<'a>(pieces: &mut impl Iterator<Item = Piece<'a>>) -> (Vec<Node>, Stop) {
    let mut nodes = Vec::new();
    while let Some(piece) = pieces.next() {
        if !piece.text.is_empty() {
            nodes.push(Node::Text(piece.text.to_string()));
        }
        let Some(tag) = piece.tag else {
            break;
        };
        match brace::block(tag) {
            Some(Block::Close(_)) => return (nodes, Stop::Close),
            Some(Block::Else) => return (nodes, Stop::Else),
            Some(Block::If(cond)) => {
                let (then_nodes, stop) = parse_nodes(pieces);
                let else_nodes = match stop {
                    Stop::Else => parse_nodes(pieces).0,
                    _ => Vec::new(),
                };
                nodes.push(Node::If {
                    cond: cond.to_string(),
                    then_nodes,
                    else_nodes,
                });
            }
            Some(Block::Each(header)) => {
                let (source, bind) = parse_each_header(header);
                let (body, _) = parse_nodes(pieces);
                nodes.push(Node::Each { source, bind, body });
            }
            None => nodes.push(Node::Placeholder(tag.to_string())),
        }
    }
    (nodes, Stop::End)
}

fn parse_each_header(rest: &str) -> (String, String) {
    let rest = rest.trim();
    if let Some((bind, src)) = rest.split_once(" in ") {
        (src.trim().to_string(), bind.trim().to_string())
    } else {
        (rest.to_string(), "项".to_string())
    }
}

fn render_nodes(
    templates: &BTreeMap<String, TemplateSpec>,
    cp: &Checkpoint,
    nodes: &[Node],
    scope: &Scope,
    depth: usize,
) -> String {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Text(t) => out.push_str(t),
            Node::Placeholder(k) => out.push_str(&resolve_token(templates, cp, k, scope, depth)),
            Node::If {
                cond,
                then_nodes,
                else_nodes,
            } => {
                let branch = if eval_cond_str(cp, cond, scope) {
                    then_nodes
                } else {
                    else_nodes
                };
                out.push_str(&render_nodes(templates, cp, branch, scope, depth));
            }
            Node::Each { source, bind, body } => {
                let items = resolve_source(cp, &parse_source_str(source), scope);
                for (i, item) in items.into_iter().enumerate() {
                    let mut inner = scope.clone();
                    inner.insert("序号".to_string(), json!(i));
                    inner.insert(bind.clone(), item);
                    out.push_str(&render_nodes(templates, cp, body, &inner, depth));
                }
            }
        }
    }
    out
}

fn resolve_token(
    templates: &BTreeMap<String, TemplateSpec>,
    cp: &Checkpoint,
    key: &str,
    scope: &Scope,
    depth: usize,
) -> String {
    // `{{动作.*}}` stays verbatim so `expand_action_menus` substitutes it after variable expansion.
    if brace::action_name(key).is_some() {
        return format!("{{{{{key}}}}}");
    }
    if let Some(rest) = brace::template_name(key) {
        if let Some(rendered) = eval_template_call(templates, cp, rest, scope, depth) {
            return rendered;
        }
    }
    if let Some(v) = eval_call(cp, key, scope) {
        return value_to_display(&v);
    }
    value_to_display(&read_path(cp, key, scope))
}

fn eval_template_call(
    templates: &BTreeMap<String, TemplateSpec>,
    cp: &Checkpoint,
    expr: &str,
    scope: &Scope,
    depth: usize,
) -> Option<String> {
    let (name, args_raw) = match expr.find('(') {
        Some(open) if expr.ends_with(')') => (expr[..open].trim(), &expr[open + 1..expr.len() - 1]),
        _ => (expr.trim(), ""),
    };
    let tpl = templates.get(name)?;
    let mut inner = scope.clone();
    for (param, raw_arg) in tpl.参数.iter().zip(split_args(args_raw)) {
        let val = resolve_value(cp, &Value::String(raw_arg.trim().to_string()), scope);
        inner.insert(param.clone(), val);
    }
    let rendered = render_with_depth(templates, cp, &tpl.正文, &inner, depth + 1);
    Some(rendered.trim_end_matches('\n').to_string())
}

// Evaluate an inline template condition string via the shared expression parser.
fn eval_cond_str(cp: &Checkpoint, cond: &str, scope: &Scope) -> bool {
    truthy(&eval_expr_str(cp, cond, scope))
}
