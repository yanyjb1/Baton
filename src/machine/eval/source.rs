// String and source evaluation: function-call sugar over the operator layer, plus `筛选` and
// source-expression expansion used by templates and data positions. Reads the state, computes.
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::machine::eval::path::read_path;
use crate::machine::eval::expr::{eval_expr_checked, parse_expr};
use crate::machine::ops::value::value_to_display;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::SourceExpr;
use crate::score::syntax::brace;
pub use crate::machine::eval::path::Scope;

// Evaluate a `函数(参数, ...)` call through the shared expression evaluator; None when not a call.
pub fn eval_call(cp: &Checkpoint, text: &str, scope: &Scope) -> Option<Value> {
    let open = text.find('(')?;
    if !text.ends_with(')') {
        return None;
    }
    let func = text[..open].trim();
    if func.is_empty() || func.chars().any(|c| c == '.' || c == '[') {
        return None;
    }
    let ast = parse_expr(text).ok()?;
    let mut rng = cp.rng.clone();
    eval_expr_checked(cp, &ast, scope, &mut rng).ok()
}

// Resolve a literal that may be a function call, path/local reference, array, or object.
pub fn resolve_value(cp: &Checkpoint, v: &Value, scope: &Scope) -> Value {
    match v {
        Value::String(s) => {
            let trimmed = s.trim();
            if let Some(val) = eval_call(cp, trimmed, scope) {
                return val;
            }
            if trimmed.contains('.')
                || trimmed.contains('[')
                || trimmed == "roles"
                || trimmed == "self"
                || scope.contains_key(trimmed)
            {
                let resolved = read_path(cp, trimmed, scope);
                if !resolved.is_null() {
                    return resolved;
                }
            }
            v.clone()
        }
        Value::Array(items) => {
            Value::Array(items.iter().map(|x| resolve_value(cp, x, scope)).collect())
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, x)| (k.clone(), resolve_value(cp, x, scope)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

// Resolve a data-position value (`记录`, `新建.字段`, `加入.值`, `移除.值`, `设.值`):
// only `{{...}}` is evaluated; bare or quoted strings without braces are always literals.
pub fn resolve_data_value(cp: &Checkpoint, v: &Value, scope: &Scope) -> Value {
    match v {
        Value::String(s) => {
            let trimmed = s.trim();
            if let Some(inner) = trimmed
                .strip_prefix("{{")
                .and_then(|r| r.strip_suffix("}}"))
            {
                if !inner.contains("{{") && !inner.contains("}}") {
                    let expr = inner.trim();
                    if let Some(val) = eval_call(cp, expr, scope) {
                        return val;
                    }
                    return read_path(cp, expr, scope);
                }
            }
            if !s.contains("{{") {
                return v.clone();
            }
            let mut out = String::with_capacity(s.len());
            for piece in brace::pieces(s) {
                out.push_str(piece.text);
                if let Some(tag) = piece.tag {
                    let val =
                        eval_call(cp, tag, scope).unwrap_or_else(|| read_path(cp, tag, scope));
                    out.push_str(&value_to_display(&val));
                }
            }
            Value::String(out)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|x| resolve_data_value(cp, x, scope))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, x)| (k.clone(), resolve_data_value(cp, x, scope)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

// Turn a namespace value into candidate items; `inject_id` fills a missing `id` from the object key.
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

// The one `筛选` core: role names when base is `roles`, otherwise items of the named namespace filtered by resolved conds.
pub fn apply_filter(
    cp: &Checkpoint,
    base_name: &str,
    conds: &BTreeMap<String, Value>,
    scope: &Scope,
    inject_id: bool,
) -> Value {
    if base_name == "roles" {
        let out: Vec<Value> = cp
            .ordered_roles()
            .into_iter()
            .filter(|n| {
                cp.roles
                    .get(n)
                    .is_some_and(|props| conds_match_resolved(props, conds))
            })
            .map(|n| json!(n))
            .collect();
        return Value::Array(out);
    }
    let items = source_items(read_path(cp, base_name, scope), inject_id);
    Value::Array(
        items
            .into_iter()
            .filter(|item| conds_match_resolved(item, conds))
            .collect(),
    )
}


// Expand a source expression into a list of items for `遍历` / `唤醒` / `探针`.
pub fn resolve_source(cp: &Checkpoint, src: &SourceExpr, scope: &Scope) -> Vec<Value> {
    match src {
        SourceExpr::Path(p) => {
            if let Some(v) = eval_call(cp, p, scope) {
                return v.as_array().cloned().unwrap_or_default();
            }
            if p == "roles" {
                cp.role_order.iter().map(|k| json!(k)).collect()
            } else {
                source_items(read_path(cp, p, scope), false)
            }
        }
        SourceExpr::Filter { 筛选, 条件 } => {
            let resolved: BTreeMap<String, Value> = 条件
                .iter()
                .map(|(k, v)| (k.clone(), resolve_value(cp, v, scope)))
                .collect();
            apply_filter(cp, 筛选, &resolved, scope, false)
                .as_array()
                .cloned()
                .unwrap_or_default()
        }
    }
}

fn conds_match_resolved(props: &Value, conds: &BTreeMap<String, Value>) -> bool {
    conds
        .iter()
        .all(|(k, want)| props.get(k).unwrap_or(&Value::Null) == want)
}
