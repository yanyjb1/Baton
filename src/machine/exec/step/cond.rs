// Step-level condition evaluation and frame-local merging.
use std::collections::BTreeMap;

use serde_json::Value;

use crate::machine::eval::expr::{eval_expr_cp, truthy, Expr};
use crate::machine::eval::path::Scope;
use crate::machine::state::checkpoint::{Checkpoint, Frame};

pub fn eval_cond(cp: &mut Checkpoint, cond: &Expr, scope: &Scope) -> Result<bool, String> {
    Ok(truthy(&eval_expr_cp(cp, cond, scope)?))
}

pub fn eval_step_expr(cp: &mut Checkpoint, expr: &Expr, scope: &Scope) -> Result<Value, String> {
    eval_expr_cp(cp, expr, scope)
}

// Merge every frame's locals, innermost overriding outermost, as the visible scope.
pub fn merged_locals(stack: &[Frame]) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for frame in stack {
        for (k, v) in &frame.locals {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}
