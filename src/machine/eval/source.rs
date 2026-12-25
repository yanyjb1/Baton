// String and source evaluation: call sugar over the operator layer, plus expression expansion used by
// templates, data positions, and collection sources. Reads the state, computes.
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::machine::eval::expr::{eval_expr, parse_expr, Host, Pure};
use crate::machine::eval::path::read_path;
pub use crate::machine::eval::path::Scope;
use crate::machine::ops::rng::Rng;
use crate::machine::ops::value::value_to_display;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::syntax::brace;

// Evaluate a `函数(参数, ...)` call through the shared expression evaluator; None when not a call.
pub fn eval_call(cp: &Checkpoint, text: &str, scope: &Scope) -> Option<Value> {
    let ast = parse_expr(text).ok()?;
    let crate::score::syntax::expr::Expr::Call { name, .. } = &ast else {
        return None;
    };
    if name.contains('.') || name.contains('[') {
        return None;
    }
    let mut rng = cp.rng.clone();
    let mut host = Pure { cp, rng: &mut rng };
    eval_expr(&mut host, &ast, scope).ok()
}

// Source-step host whose operators advance the real checkpoint RNG.
struct SourceHost<'a> {
    cp: &'a mut Checkpoint,
}

impl Host for SourceHost<'_> {
    fn cp(&self) -> &Checkpoint {
        self.cp
    }

    fn rng(&mut self) -> &mut Rng {
        &mut self.cp.rng
    }

    fn call_func(&mut self, _: &str, _: &[Value]) -> Option<Result<Value, String>> {
        None
    }
}

// Apply `on_string` to every string leaf of a JSON value, rebuilding arrays and objects.
fn map_strings(v: &Value, on_string: &mut impl FnMut(&str) -> Value) -> Value {
    match v {
        Value::String(s) => on_string(s),
        Value::Array(items) => {
            Value::Array(items.iter().map(|x| map_strings(x, on_string)).collect())
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, x)| (k.clone(), map_strings(x, on_string)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

// Resolve a literal that may be a function call, path/local reference, array, or object.
pub fn resolve_value(cp: &Checkpoint, v: &Value, scope: &Scope) -> Value {
    map_strings(v, &mut |s| {
        let trimmed = s.trim();
        if let Some(val) = eval_call(cp, trimmed, scope) {
            return val;
        }
        let pathish = trimmed.contains('.')
            || trimmed.contains('[')
            || trimmed == "roles"
            || trimmed == "self"
            || scope.contains_key(trimmed);
        if pathish {
            let resolved = read_path(cp, trimmed, scope);
            if !resolved.is_null() {
                return resolved;
            }
        }
        Value::String(s.to_string())
    })
}

// Resolve a data-position value (`记录`, `新建.字段`, `加入.值`, `移除.值`, `设.值`):
// only `{{...}}` is evaluated; bare or quoted strings without braces are always literals.
pub fn resolve_data_value(cp: &Checkpoint, v: &Value, scope: &Scope) -> Value {
    map_strings(v, &mut |s| resolve_data_string(cp, s, scope))
}

fn resolve_data_string(cp: &Checkpoint, s: &str, scope: &Scope) -> Value {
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
        return Value::String(s.to_string());
    }
    let mut out = String::with_capacity(s.len());
    for piece in brace::pieces(s) {
        out.push_str(piece.text);
        if let Some(tag) = piece.tag {
            let val = eval_call(cp, tag, scope).unwrap_or_else(|| read_path(cp, tag, scope));
            out.push_str(&value_to_display(&val));
        }
    }
    Value::String(out)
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
) -> Value {
    if base_name == "roles" {
        let out: Vec<Value> = cp
            .ordered_roles()
            .into_iter()
            .filter(|n| {
                cp.roles
                    .get(n)
                    .is_some_and(|props| conds_match(props, conds))
            })
            .map(|n| json!(n))
            .collect();
        return Value::Array(out);
    }
    let items = source_items(read_path(cp, base_name, scope), true);
    Value::Array(
        items
            .into_iter()
            .filter(|item| conds_match(item, conds))
            .collect(),
    )
}

// Expand a source expression through `host` into a flat item list.
fn eval_source<H: Host>(host: &mut H, src: &str, scope: &Scope) -> Vec<Value> {
    let Ok(ast) = parse_expr(src.trim()) else {
        return Vec::new();
    };
    match eval_expr(host, &ast, scope) {
        Ok(v) => source_items(v, false),
        Err(_) => Vec::new(),
    }
}

// Expand a source expression into a list of items for `遍历` / `唤醒` / `探针`; operators advance the real RNG.
pub fn resolve_source(cp: &mut Checkpoint, src: &str, scope: &Scope) -> Vec<Value> {
    eval_source(&mut SourceHost { cp }, src, scope)
}

// Read-only source expansion for templates: keeps RNG frozen.
pub fn resolve_source_read(cp: &Checkpoint, src: &str, scope: &Scope) -> Vec<Value> {
    let mut rng = cp.rng.clone();
    eval_source(&mut Pure { cp, rng: &mut rng }, src, scope)
}

fn conds_match(props: &Value, conds: &BTreeMap<String, Value>) -> bool {
    conds
        .iter()
        .all(|(k, want)| props.get(k).unwrap_or(&Value::Null) == want)
}
