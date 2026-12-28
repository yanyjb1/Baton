// Function-call steps: the mutating expression host and user-function dispatch with outer scope inheritance.
use serde_json::Value;

use crate::machine::eval::expr::{eval_expr, CallArg, Expr, Host};
use crate::machine::eval::path::Scope;
use crate::machine::exec::step::mutate::{exec_inline_steps, RelationDelta};
use crate::machine::ops::rng::Rng;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::Score;

struct Mut<'a> {
    score: &'a Score,
    cp: &'a mut Checkpoint,
    rel_log: &'a mut Vec<RelationDelta>,
}

impl Host for Mut<'_> {
    fn cp(&self) -> &Checkpoint {
        self.cp
    }
    fn rng(&mut self) -> &mut Rng {
        &mut self.cp.rng
    }
    fn call_func(&mut self, name: &str, args: &[Value], scope: &Scope) -> Option<Result<Value, String>> {
        if !self.score.funcs.contains_key(name) {
            return None;
        }
        Some(exec_func_call(
            self.score,
            self.cp,
            name,
            args,
            scope,
            self.rel_log,
        ))
    }
}

pub(crate) fn eval_expr_mut_score(
    score: &Score,
    cp: &mut Checkpoint,
    expr: &Expr,
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<Value, String> {
    let mut host = Mut { score, cp, rel_log };
    eval_expr(&mut host, expr, scope)
}

pub fn exec_func_call_step(
    score: &Score,
    cp: &mut Checkpoint,
    name: &str,
    args: &[CallArg],
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<(), String> {
    if !score.funcs.contains_key(name) {
        return Err(format!("未知函数 `{name}`"));
    }
    let mut host = Mut { score, cp, rel_log };
    let mut vals = Vec::with_capacity(args.len());
    for a in args {
        vals.push(eval_expr(&mut host, a.expr(), scope)?);
    }
    let _ = exec_func_call(host.score, host.cp, name, &vals, scope, host.rel_log)?;
    Ok(())
}

// Inherit caller's context (`role`, action slots, etc.) into the function's local scope;
// declared parameters shadow outer keys, and local mutations stay private to the call.
fn exec_func_call(
    score: &Score,
    cp: &mut Checkpoint,
    name: &str,
    args: &[Value],
    caller_scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<Value, String> {
    let func = score
        .funcs
        .get(name)
        .ok_or_else(|| format!("未知函数 `{name}`"))?;
    if args.len() != func.参数.len() {
        return Err(format!(
            "函数 `{name}` 期望 {} 个参数，实际传了 {} 个",
            func.参数.len(),
            args.len()
        ));
    }
    let mut local_scope = caller_scope.clone();
    for (param, val) in func.参数.iter().zip(args.iter()) {
        local_scope.insert(param.clone(), val.clone());
    }
    exec_inline_steps(score, cp, &func.步骤, &mut local_scope, rel_log, false)?;
    if let Some(ret_expr) = &func.返回 {
        eval_expr_mut_score(score, cp, ret_expr, &local_scope, rel_log)
    } else {
        Ok(Value::Null)
    }
}
