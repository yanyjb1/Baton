use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::lang::core::eval::{eval_expr_str, truthy};
use crate::lang::operator::builtin::value_to_display;
use crate::score::schema::TemplateSpec;
use crate::state::checkpoint::Checkpoint;
use crate::lang::core::parser::split_args;
use crate::lang::source::{eval_call, resolve_source, resolve_value, Scope};
use crate::score::schema::parse_source_str;
use crate::state::paths::read_path;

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
    let tokens = tokenize(body);
    let mut idx = 0;
    let (nodes, _) = parse_nodes(&tokens, &mut idx);
    render_nodes(templates, cp, &nodes, scope, depth)
}

fn tokenize(body: &str) -> Vec<Node> {
    let mut out = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find("{{") {
        if start > 0 {
            out.push(Node::Text(rest[..start].to_string()));
        }
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            out.push(Node::Placeholder(after[..end].trim().to_string()));
            rest = &after[end + 2..];
        } else {
            out.push(Node::Text(rest[start..].to_string()));
            return out;
        }
    }
    if !rest.is_empty() {
        out.push(Node::Text(rest.to_string()));
    }
    out
}

// Recursively consume token nodes, treating block tags as open and close markers.
fn parse_nodes(tokens: &[Node], idx: &mut usize) -> (Vec<Node>, bool) {
    let mut nodes = Vec::new();
    while *idx < tokens.len() {
        let Node::Placeholder(tag) = &tokens[*idx] else {
            nodes.push(clone_leaf(&tokens[*idx]));
            *idx += 1;
            continue;
        };
        let tag = tag.clone();
        *idx += 1;
        if tag == "/如果" || tag == "/遍历" || tag == "/if" || tag == "/each" {
            return (nodes, false);
        }
        if tag == "否则" || tag == "else" {
            return (nodes, true);
        }
        if let Some(cond) = tag.strip_prefix("如果").or_else(|| tag.strip_prefix("if")) {
            let (then_nodes, hit_else) = parse_nodes(tokens, idx);
            let else_nodes = if hit_else {
                parse_nodes(tokens, idx).0
            } else {
                Vec::new()
            };
            nodes.push(Node::If {
                cond: cond.trim().to_string(),
                then_nodes,
                else_nodes,
            });
            continue;
        }
        if let Some(rest) = tag.strip_prefix("遍历").or_else(|| tag.strip_prefix("each")) {
            let (source, bind) = parse_each_header(rest);
            let (body, _) = parse_nodes(tokens, idx);
            nodes.push(Node::Each { source, bind, body });
            continue;
        }
        nodes.push(Node::Placeholder(tag));
    }
    (nodes, false)
}

fn clone_leaf(n: &Node) -> Node {
    match n {
        Node::Text(t) => Node::Text(t.clone()),
        Node::Placeholder(p) => Node::Placeholder(p.clone()),
        _ => Node::Text(String::new()),
    }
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
                if eval_cond_str(cp, cond, scope) {
                    out.push_str(&render_nodes(templates, cp, then_nodes, scope, depth));
                } else {
                    out.push_str(&render_nodes(templates, cp, else_nodes, scope, depth));
                }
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
    // Preserve `{{动作.*}}` / `{{action.*}}` / `{{cue.*}}` placeholders so `expand_action_menus` runs after variable substitution.
    if key.starts_with("动作.") || key.starts_with("action.") || key.starts_with("cue.") {
        return format!("{{{{{key}}}}}");
    }
    // Expand `{{模板.<name>(arg1, arg2, ...)}}` / `{{template.*}}` / `{{sheet.*}}` sub-templates cleanly.
    if let Some(rest) = key
        .strip_prefix("模板.")
        .or_else(|| key.strip_prefix("template."))
        .or_else(|| key.strip_prefix("sheet."))
    {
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
