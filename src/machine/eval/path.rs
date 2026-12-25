// Runtime path resolution: expand a raw path's dynamic `[...]` keys through the evaluator, then hand
// concrete segments to `state::access` for reading and writing.

use serde_json::Value;

use crate::machine::eval::expr::eval_expr_str;
use crate::machine::state::access::{read_segs, write_segs};
use crate::machine::state::checkpoint::{reset_on_path_change, Checkpoint};
use crate::score::schema::{clamp_field, Score};
use crate::score::syntax::path::{split, static_field, Seg};

pub use crate::machine::state::access::Scope;

// Resolve a raw path into concrete segment strings, evaluating dynamic bracket keys against the scope.
pub fn segments(cp: &Checkpoint, path: &str, scope: &Scope) -> Vec<String> {
    split(path)
        .into_iter()
        .map(|seg| match seg {
            Seg::Lit(k) => k,
            Seg::Dyn(key) => resolve_dyn(cp, &key, scope),
        })
        .collect()
}

// Resolve one dynamic bracket key: scope local, `self`, a small arithmetic expression, or a nested path.
fn resolve_dyn(cp: &Checkpoint, key: &str, scope: &Scope) -> String {
    match scope.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ if key == "self" => scope
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or(key)
            .to_string(),
        _ if key.contains(|c: char| matches!(c, '+' | '-' | '*' | '/' | '%' | '(' | ')')) => {
            match eval_expr_str(cp, key, scope) {
                Value::String(s) => s,
                Value::Number(n) => n.to_string(),
                _ => key.to_string(),
            }
        }
        _ if key.contains('.') => match read_path(cp, key, scope) {
            Value::String(s) => s,
            Value::Number(n) => n.to_string(),
            _ => key.to_string(),
        },
        _ => key.to_string(),
    }
}

// Read a value by path across every namespace, resolving dynamic keys first.
pub fn read_path(cp: &Checkpoint, path: &str, scope: &Scope) -> Value {
    read_segs(cp, &segments(cp, path, scope), scope)
}

// Write a value by path across every namespace; a change to a lifecycle-tracked static field fires its `重置`.
pub fn write_path(score: &Score, cp: &mut Checkpoint, path: &str, value: Value, scope: &mut Scope) {
    let segs = segments(cp, path, scope);
    let target = static_field(&segs);
    let old = target.as_ref().map(|_| read_segs(cp, &segs, scope));
    let value = match &target {
        Some(t) => clamp_field(score, &t.section, &t.field, value),
        None => value,
    };
    write_segs(cp, &segs, value, scope);
    let Some(target) = target else {
        return;
    };
    if old.as_ref() == Some(&read_segs(cp, &segs, scope)) {
        return;
    }
    let role_opt = match target.role {
        Some(r) => Some(r.to_string()),
        None if target.section == "角色" => {
            scope.get("role").and_then(Value::as_str).map(String::from)
        }
        None => None,
    };
    reset_on_path_change(score, cp, &target, role_opt.as_deref());
}
