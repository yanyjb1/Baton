// Unified data-payload and collection-source evaluation over typed `DataVal` / `Expr` / `Path` ASTs.
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::machine::eval::expr::{eval_expr_cp, eval_expr_read, Expr};
use crate::machine::eval::path::read_path;
pub use crate::machine::eval::path::Scope;
use crate::machine::eval::template::render_template;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::TemplateSpec;
use crate::score::syntax::path::{Path, Root};
use crate::score::syntax::template::DataVal;

// Evaluate a pre-parsed `DataVal` (`记录`, `新建.字段`, `加入.值`, `移除.值`).
pub fn eval_data(
    templates: &BTreeMap<String, TemplateSpec>,
    cp: &Checkpoint,
    val: &DataVal,
    scope: &Scope,
) -> Result<Value, String> {
    Ok(match val {
        DataVal::Null => Value::Null,
        DataVal::Bool(b) => Value::Bool(*b),
        DataVal::Num(n) => Value::Number(n.clone()),
        DataVal::Expr(e) => eval_expr_read(cp, e, scope)?,
        DataVal::Text(t) => Value::String(render_template(templates, cp, t, scope)?),
        DataVal::Array(items) => Value::Array(
            items
                .iter()
                .map(|x| eval_data(templates, cp, x, scope))
                .collect::<Result<_, _>>()?,
        ),
        DataVal::Object(map) => Value::Object(
            map.iter()
                .map(|(k, x)| Ok((k.clone(), eval_data(templates, cp, x, scope)?)))
                .collect::<Result<_, String>>()?,
        ),
    })
}

fn source_items(base: Value, inject_id: bool) -> Vec<Value> {
    match base {
        Value::Array(arr) => arr,
        Value::Object(map) => map
            .into_iter()
            .map(|(k, mut v)| {
                if inject_id {
                    if let Value::Object(o) = &mut v {
                        o.entry("id".to_string()).or_insert_with(|| json!(k));
                    }
                }
                v
            })
            .collect(),
        _ => Vec::new(),
    }
}

// Enumerate `筛选` candidates as `(props, item)`.
pub(crate) fn filter_candidates(
    cp: &Checkpoint,
    base: &Path,
    scope: &Scope,
) -> Vec<(Value, Value)> {
    if base.root == Root::Roles && base.segs.is_empty() {
        cp.ordered_roles()
            .into_iter()
            .filter_map(|n| cp.roles.get(&n).cloned().map(|props| (props, json!(n))))
            .collect()
    } else {
        source_items(read_path(cp, base, scope), true)
            .into_iter()
            .map(|item| (item.clone(), item))
            .collect()
    }
}

// Expand a source expression for `遍历` / `唤醒` / `探针`; operators advance the real RNG.
pub fn resolve_source(cp: &mut Checkpoint, src: &Expr, scope: &Scope) -> Result<Vec<Value>, String> {
    Ok(source_items(eval_expr_cp(cp, src, scope)?, false))
}

// Read-only source expansion for templates: keeps RNG frozen.
pub fn resolve_source_read(
    cp: &Checkpoint,
    src: &Expr,
    scope: &Scope,
) -> Result<Vec<Value>, String> {
    Ok(source_items(eval_expr_read(cp, src, scope)?, false))
}
