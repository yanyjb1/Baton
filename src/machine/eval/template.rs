// Template rendering: expand placeholders, nested `{{模板.*}}` calls, and `{{遍历}}/{{如果}}` blocks.
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::machine::eval::expr::{eval_expr_str, truthy};
use crate::machine::eval::path::read_path;
use crate::machine::eval::source::{eval_call, resolve_source, resolve_value, Scope};
use crate::machine::ops::value::value_to_display;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::{parse_source_str, TemplateSpec};
use crate::score::syntax::brace;
use crate::score::syntax::expr::split_args;
use crate::score::syntax::template::{parse, Node};

const MAX_TEMPLATE_DEPTH: usize = 8;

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
    let Ok(nodes) = parse(body) else {
        return String::new();
    };
    render_nodes(templates, cp, &nodes, scope, depth)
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
                elif_branches,
                else_nodes,
            } => {
                let branch = if eval_cond_str(cp, cond, scope) {
                    then_nodes
                } else {
                    elif_branches
                        .iter()
                        .find(|(c, _)| eval_cond_str(cp, c, scope))
                        .map(|(_, nodes)| nodes)
                        .unwrap_or(else_nodes)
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
    let rendered = render_with_depth(templates, cp, &tpl.唱词, &inner, depth + 1);
    Some(rendered.trim_end_matches('\n').to_string())
}

// Evaluate an inline template condition string via the shared expression parser.
fn eval_cond_str(cp: &Checkpoint, cond: &str, scope: &Scope) -> bool {
    truthy(&eval_expr_str(cp, cond, scope))
}
