// Function-call steps: the mutating expression host, user-function dispatch, and call-step detection.
use serde_json::Value;

use crate::machine::eval::expr::{eval_expr, parse_call, parse_expr, CallArg, Host};
use crate::machine::eval::path::Scope;
use crate::machine::exec::step::mutate::RelationDelta;
use crate::machine::ops::rng::Rng;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::Score;

// Mutating evaluation host: ops advance the checkpoint RNG and calls may reach user functions.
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

    fn call_func(&mut self, name: &str, args: &[Value]) -> Option<Result<Value, String>> {
        if !self.score.funcs.contains_key(name) {
            return None;
        }
        Some(exec_func_call(
            self.score,
            self.cp,
            name,
            args,
            self.rel_log,
        ))
    }
}

pub(crate) fn eval_expr_str_mut_score(
    score: &Score,
    cp: &mut Checkpoint,
    input: &str,
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<Value, String> {
    let expr = parse_expr(input)?;
    let mut host = Mut { score, cp, rel_log };
    eval_expr(&mut host, &expr, scope)
}

// If `target` is a function call expression like `foo(a, b)`, execute it and return Ok(true).
pub fn exec_func_call_step(
    score: &Score,
    cp: &mut Checkpoint,
    target: &str,
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<bool, String> {
    let Some((name, args)) = parse_call(target)? else {
        return Ok(false);
    };
    if !score.funcs.contains_key(&name) {
        return Err(format!("未知函数 `{name}`"));
    }
    let mut host = Mut { score, cp, rel_log };
    let mut vals = Vec::with_capacity(args.len());
    for a in &args {
        let e = match a {
            CallArg::Expr(e) | CallArg::Named { value: e, .. } => e,
        };
        vals.push(eval_expr(&mut host, e, scope)?);
    }
    let _ = exec_func_call(host.score, host.cp, &name, &vals, host.rel_log)?;
    Ok(true)
}

fn exec_func_call(
    score: &Score,
    cp: &mut Checkpoint,
    name: &str,
    args: &[Value],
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
    let mut local_scope = Scope::new();
    for (param, val) in func.参数.iter().zip(args.iter()) {
        local_scope.insert(param.clone(), val.clone());
    }
    exec_inline_steps(score, cp, &func.步骤, &mut local_scope, rel_log, false)?;
    if let Some(ret_expr) = &func.返回 {
        eval_expr_str_mut_score(score, cp, ret_expr, &local_scope, rel_log)
    } else {
        Ok(Value::Null)
    }
}

use crate::machine::exec::step::mutate::exec_inline_steps;
