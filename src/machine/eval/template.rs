// Typed template renderer: evaluate `Node::Expr`, `Node::Action`, `Node::TemplateCall`, and blocks.
use std::collections::BTreeMap;

use serde_json::json;

use crate::machine::eval::expr::{eval_expr_read, truthy};
use crate::machine::eval::reply::format_action_menu;
use crate::machine::eval::source::{resolve_source_read, Scope};
use crate::machine::ops::value::value_to_display;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::{ActionSpec, TemplateSpec};
use crate::score::syntax::template::{Node, Template};

const MAX_TEMPLATE_DEPTH: usize = 8;

pub fn render_template(
    templates: &BTreeMap<String, TemplateSpec>,
    cp: &Checkpoint,
    tpl: &Template,
    scope: &Scope,
) -> Result<String, String> {
    render_with_actions(templates, None, cp, tpl, scope, 0)
}

pub fn render_wake_template(
    templates: &BTreeMap<String, TemplateSpec>,
    actions: &BTreeMap<String, ActionSpec>,
    cp: &Checkpoint,
    tpl: &Template,
    scope: &Scope,
) -> Result<String, String> {
    render_with_actions(templates, Some(actions), cp, tpl, scope, 0)
}

fn render_with_actions(
    templates: &BTreeMap<String, TemplateSpec>,
    actions: Option<&BTreeMap<String, ActionSpec>>,
    cp: &Checkpoint,
    tpl: &Template,
    scope: &Scope,
    depth: usize,
) -> Result<String, String> {
    if depth > MAX_TEMPLATE_DEPTH {
        return Ok(String::new());
    }
    render_nodes(templates, actions, cp, &tpl.0, scope, depth)
}

fn render_nodes(
    templates: &BTreeMap<String, TemplateSpec>,
    actions: Option<&BTreeMap<String, ActionSpec>>,
    cp: &Checkpoint,
    nodes: &[Node],
    scope: &Scope,
    depth: usize,
) -> Result<String, String> {
    let mut out = String::new();
    for node in nodes {
        match node {
            Node::Text(t) => out.push_str(t),
            Node::Expr(e) => {
                let val = eval_expr_read(cp, e, scope)?;
                out.push_str(&value_to_display(&val));
            }
            Node::Action(name) => {
                if let Some(spec) = actions.and_then(|m| m.get(name)) {
                    let desc = if spec.说明.is_empty() {
                        String::new()
                    } else {
                        render_with_actions(templates, actions, cp, &spec.说明, scope, depth + 1)?
                    };
                    out.push_str(&format_action_menu(&spec.格式, &desc));
                } else {
                    out.push_str(&format!("{{{{动作.{name}}}}}"));
                }
            }
            Node::TemplateCall { name, args } => {
                if let Some(tpl) = templates.get(name) {
                    let mut inner = scope.clone();
                    for (param, arg_expr) in tpl.参数.iter().zip(args.iter()) {
                        inner.insert(param.clone(), eval_expr_read(cp, arg_expr, scope)?);
                    }
                    let rendered =
                        render_with_actions(templates, actions, cp, &tpl.唱词, &inner, depth + 1)?;
                    out.push_str(rendered.trim_end_matches('\n'));
                }
            }
            Node::If {
                cond,
                then_nodes,
                elif_branches,
                else_nodes,
            } => {
                let branch = if truthy(&eval_expr_read(cp, cond, scope)?) {
                    then_nodes
                } else {
                    let mut picked = None;
                    for (c, b) in elif_branches {
                        if truthy(&eval_expr_read(cp, c, scope)?) {
                            picked = Some(b);
                            break;
                        }
                    }
                    picked.unwrap_or(else_nodes)
                };
                out.push_str(&render_nodes(templates, actions, cp, branch, scope, depth)?);
            }
            Node::Each { source, bind, body } => {
                let items = resolve_source_read(cp, source, scope)?;
                let key = crate::score::syntax::lexicon::normalize_bind(bind);
                for (i, item) in items.into_iter().enumerate() {
                    let mut inner = scope.clone();
                    inner.insert("序号".to_string(), json!(i));
                    inner.insert(key.to_string(), item);
                    out.push_str(&render_nodes(templates, actions, cp, body, &inner, depth)?);
                }
            }
        }
    }
    Ok(out)
}
