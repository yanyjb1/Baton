// String and source evaluation: function-call sugar over the operator layer, plus `筛选` and
// source-expression expansion used by templates and data positions. Reads the state, computes.
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::lang::core::parser::split_args;
use crate::lang::operator::builtin::{call_builtin, value_to_display};
use crate::score::schema::SourceExpr;
use crate::state::checkpoint::Checkpoint;
use crate::state::paths::read_path;
pub use crate::state::paths::Scope;

// Evaluate a `函数(参数, ...)` call as a pure query or builtin operator; returns None when not a call.
pub fn eval_call(cp: &Checkpoint, text: &str, scope: &Scope) -> Option<Value> {
    let open = text.find('(')?;
    if !text.ends_with(')') {
        return None;
    }
    let func = text[..open].trim();
    if func.is_empty() || func.chars().any(|c| c == '.' || c == '[') {
        return None;
    }
    let inner = &text[open + 1..text.len() - 1];
    let raw_args = split_args(inner);
    if func == "筛选" || func == "filter" {
        return Some(eval_filter(cp, &raw_args, scope));
    }
    if func == "查找" || func == "find" {
        return Some(
            eval_filter(cp, &raw_args, scope)
                .as_array()
                .and_then(|a| a.first().cloned())
                .unwrap_or(Value::Null),
        );
    }
    let args: Vec<Value> = raw_args
        .iter()
        .map(|a| resolve_value(cp, &Value::String(a.trim().to_string()), scope))
        .collect();
    let mut rng = cp.rng.clone();
    Some(call_builtin(func, &args, &mut rng))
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
            let mut rest = s.as_str();
            while let Some(start) = rest.find("{{") {
                out.push_str(&rest[..start]);
                let after = &rest[start + 2..];
                let Some(end) = after.find("}}") else {
                    out.push_str(&rest[start..]);
                    return Value::String(out);
                };
                let expr = after[..end].trim();
                let val = eval_call(cp, expr, scope).unwrap_or_else(|| read_path(cp, expr, scope));
                out.push_str(&value_to_display(&val));
                rest = &after[end + 2..];
            }
            out.push_str(rest);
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
            .filter(|n| cp.roles.get(n).is_some_and(|props| conds_match_resolved(props, conds)))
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

// Parse `筛选(base, k = v, ...)` string args into resolved conditions, then filter.
fn eval_filter(cp: &Checkpoint, raw_args: &[&str], scope: &Scope) -> Value {
    let base_name = raw_args.first().map(|s| s.trim()).unwrap_or("");
    let mut conds: BTreeMap<String, Value> = BTreeMap::new();
    for pair in raw_args.iter().skip(1) {
        if let Some((k, v)) = pair.split_once('=') {
            let parsed = crate::lang::core::parser::parse_literal(v.trim());
            conds.insert(k.trim().to_string(), resolve_value(cp, &parsed, scope));
        }
    }
    apply_filter(cp, base_name, &conds, scope, true)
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
