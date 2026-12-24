// Step-level condition evaluation (probability or expression) and frame-local merging.
use std::collections::BTreeMap;

use serde_json::Value;

use crate::machine::eval::expr::{eval_expr_str_checked, truthy};
use crate::machine::eval::path::Scope;
use crate::machine::eval::source::resolve_value;
use crate::machine::state::checkpoint::{Checkpoint, Frame};
use crate::score::schema::Cond;

// Evaluate a step-level `Cond`: probability check (advances RNG) or expression string.
pub fn eval_cond(cp: &mut Checkpoint, cond: &Cond, scope: &Scope) -> Result<bool, String> {
    match cond {
        Cond::Prob { 概率 } => {
            let p = resolve_value(cp, 概率, scope)
                .as_f64()
                .ok_or_else(|| "概率条件需要数字".to_string())?;
            Ok(cp.rng.chance(p))
        }
        Cond::Expr(expr) => Ok(truthy(&eval_expr_str_checked(cp, expr, scope)?)),
    }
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
