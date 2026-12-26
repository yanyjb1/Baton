// Runtime path resolution over typed `Path` ASTs: evaluate dynamic `[expr]` keys, then delegate
// read/write/clamp/reset to `state::access::ResolvedPath`.
use std::cell::RefCell;
use std::collections::HashSet;

use serde_json::Value;

use crate::machine::eval::expr::eval_expr_read;
use crate::machine::state::access::{read_resolved, write_resolved, ResolvedPath};
use crate::machine::state::checkpoint::{reset_on_path_change, Checkpoint, ReadField};
use crate::score::schema::{clamp_field, Score};
use crate::score::syntax::path::{Path, Seg};

pub use crate::machine::state::access::Scope;

thread_local! {
    static READ_TRACKER: RefCell<Option<HashSet<ReadField>>> = const { RefCell::new(None) };
}

// Track every static field read during template rendering so `重置: 取用` can reset them afterward.
pub fn with_read_tracker<R>(f: impl FnOnce() -> R) -> (R, HashSet<ReadField>) {
    let prev = READ_TRACKER.with(|cell| cell.borrow_mut().replace(HashSet::new()));
    let out = f();
    let reads = READ_TRACKER
        .with(|cell| cell.replace(prev))
        .unwrap_or_default();
    (out, reads)
}

// Evaluate all dynamic `[expr]` segments of `path` and canonicalize local role-ID indirection.
pub fn resolve_path(cp: &Checkpoint, path: &Path, scope: &Scope) -> ResolvedPath {
    let segs = path
        .segs
        .iter()
        .map(|seg| match seg {
            Seg::Lit(k) => k.clone(),
            Seg::Dyn(expr) => match eval_expr_read(cp, expr, scope).unwrap_or(Value::Null) {
                Value::String(s) => s,
                Value::Number(n) => n.to_string(),
                _ => expr.to_string(),
            },
        })
        .collect();
    ResolvedPath::canonicalize(cp, path.root.clone(), segs, scope)
}

pub fn read_path(cp: &Checkpoint, path: &Path, scope: &Scope) -> Value {
    let resolved = resolve_path(cp, path, scope);
    READ_TRACKER.with(|cell| {
        if let Some(set) = cell.borrow_mut().as_mut() {
            if let Some(target) = resolved.static_field() {
                let role_opt = match target.role {
                    Some(r) => Some(r.to_string()),
                    None if target.section == "角色" => {
                        scope.get("role").and_then(Value::as_str).map(String::from)
                    }
                    None => None,
                };
                set.insert((target.section, role_opt, target.field.to_string()));
            }
        }
    });
    read_resolved(cp, &resolved, scope)
}

pub fn write_path(
    score: &Score,
    cp: &mut Checkpoint,
    path: &Path,
    value: Value,
    scope: &mut Scope,
) {
    let resolved = resolve_path(cp, path, scope);
    let target = resolved.static_field();
    let old = target.as_ref().map(|_| read_resolved(cp, &resolved, scope));
    let value = match &target {
        Some(t) => clamp_field(score, t.section, t.field, value),
        None => value,
    };
    write_resolved(cp, &resolved, value, scope);
    let Some(target) = target else {
        return;
    };
    if old.as_ref() == Some(&read_resolved(cp, &resolved, scope)) {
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
