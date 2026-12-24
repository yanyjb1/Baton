// Function-call steps: expression-call dispatch, non-suspending inline execution, and mutating eval.
use serde_json::{json, Value};

use crate::machine::eval::expr::{
    compare_bin, eval_filter_args, parse_expr, truthy, BinOp, CallArg, Expr, UnaryOp,
};
use crate::machine::eval::path::{read_path, Scope};
use crate::machine::eval::source::{resolve_source, resolve_value};
use crate::machine::exec::step::cond::eval_cond;
use crate::machine::exec::step::mutate::{exec_mut_step, RelationDelta};
use crate::machine::ops::dispatch::call_op;
use crate::machine::ops::value::{as_num, num_json};
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::Score;

// If `target` is a function call expression like `foo(a, b)`, execute it and return Ok(true).
pub fn exec_func_call_step(
    score: &Score,
    cp: &mut Checkpoint,
    target: &str,
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<bool, String> {
    let t = target.trim();
    if !t.contains('(') || !t.ends_with(')') {
        return Ok(false);
    }
    let expr = parse_expr(t)?;
    let Expr::Call { name, args } = expr else {
        return Ok(false);
    };
    if !score.funcs.contains_key(&name) {
        return Err(format!("未知函数 `{name}`"));
    }
    let mut vals = Vec::with_capacity(args.len());
    for a in &args {
        let e = match a {
            CallArg::Expr(e) | CallArg::Named { value: e, .. } => e,
        };
        vals.push(eval_expr_mut_score(score, cp, e, scope, rel_log)?);
    }
    let _ = exec_func_call(score, cp, &name, &vals, rel_log)?;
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
    exec_inline_steps(score, cp, &func.步骤, &mut local_scope, rel_log)?;
    if let Some(ret_expr) = &func.返回 {
        eval_expr_str_mut_score(score, cp, ret_expr, &local_scope, rel_log)
    } else {
        Ok(Value::Null)
    }
}

fn exec_inline_steps(
    score: &Score,
    cp: &mut Checkpoint,
    steps: &[crate::score::schema::Step],
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<(), String> {
    for step in steps {
        match step {
            crate::score::schema::Step::如果(s) => {
                if eval_cond(cp, &s.条件, scope)? {
                    exec_inline_steps(score, cp, &s.那么, scope, rel_log)?;
                } else if !s.否则.is_empty() {
                    exec_inline_steps(score, cp, &s.否则, scope, rel_log)?;
                }
            }
            crate::score::schema::Step::重复(s) => {
                let max = as_num(&resolve_value(cp, &s.次数, scope))
                    .unwrap_or(0.0)
                    .max(0.0) as usize;
                for idx in 0..max {
                    scope.insert("序号".into(), json!(idx));
                    exec_inline_steps(score, cp, &s.步骤, scope, rel_log)?;
                }
            }
            crate::score::schema::Step::遍历(s) => {
                let items = resolve_source(cp, &s.来源, scope);
                let bind = s.记为.clone().unwrap_or_else(|| "项".into());
                for (idx, item) in items.into_iter().enumerate() {
                    scope.insert("序号".into(), json!(idx));
                    scope.insert(bind.clone(), item);
                    exec_inline_steps(score, cp, &s.步骤, scope, rel_log)?;
                }
            }
            crate::score::schema::Step::调用(target) => {
                if !exec_func_call_step(score, cp, target, scope, rel_log)? {
                    return Err(format!("函数内不能调用流程 `{target}`"));
                }
            }
            other => exec_mut_step(score, cp, other, scope, rel_log)?,
        }
    }
    Ok(())
}

pub(crate) fn eval_expr_str_mut_score(
    score: &Score,
    cp: &mut Checkpoint,
    input: &str,
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<Value, String> {
    let expr = parse_expr(input)?;
    eval_expr_mut_score(score, cp, &expr, scope, rel_log)
}

fn eval_expr_mut_score(
    score: &Score,
    cp: &mut Checkpoint,
    expr: &Expr,
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<Value, String> {
    match expr {
        Expr::Null => Ok(Value::Null),
        Expr::Bool(b) => Ok(json!(b)),
        Expr::Num(n) => Ok(num_json(*n)),
        Expr::Str(s) => Ok(json!(s)),
        Expr::Path(p) => Ok(read_path(cp, p, scope)),
        Expr::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for e in items {
                out.push(eval_expr_mut_score(score, cp, e, scope, rel_log)?);
            }
            Ok(Value::Array(out))
        }
        Expr::Call { name, args } => {
            match crate::score::syntax::lexicon::resolve_op(name) {
                Some(crate::score::syntax::lexicon::OpId::Exists) => {
                    let mut hit = false;
                    if let Some(a) = args.first() {
                        let e = match a {
                            CallArg::Expr(e) | CallArg::Named { value: e, .. } => e,
                        };
                        let v = eval_expr_mut_score(score, cp, e, scope, rel_log)?;
                        hit = !v.is_null();
                    }
                    Ok(json!(hit))
                }
                Some(crate::score::syntax::lexicon::OpId::Filter) => {
                    let mut rng = cp.rng.clone();
                    let val = eval_filter_args(cp, args, scope, &mut rng)?;
                    cp.rng = rng;
                    Ok(val)
                }
                Some(crate::score::syntax::lexicon::OpId::Find) => {
                    let mut rng = cp.rng.clone();
                    let val = eval_filter_args(cp, args, scope, &mut rng)?
                        .as_array()
                        .and_then(|a| a.first().cloned())
                        .unwrap_or(Value::Null);
                    cp.rng = rng;
                    Ok(val)
                }
                _ => {
                    let mut vals = Vec::with_capacity(args.len());
                    for a in args {
                        let e = match a {
                            CallArg::Expr(e) | CallArg::Named { value: e, .. } => e,
                        };
                        vals.push(eval_expr_mut_score(score, cp, e, scope, rel_log)?);
                    }
                    if score.funcs.contains_key(name) {
                        return exec_func_call(score, cp, name, &vals, rel_log);
                    }
                    let mut rng = cp.rng.clone();
                    let val = match crate::score::syntax::lexicon::resolve_op(name) {
                        Some(op) => call_op(op, &vals, &mut rng),
                        None => Value::Null,
                    };
                    cp.rng = rng;
                    Ok(val)
                }
            }
        }
        Expr::Unary { op, rhs } => {
            let v = eval_expr_mut_score(score, cp, rhs, scope, rel_log)?;
            match op {
                UnaryOp::Not => Ok(json!(!truthy(&v))),
                UnaryOp::Neg => {
                    let n = as_num(&v).ok_or_else(|| format!("一元负号需要数字，实际为: {v}"))?;
                    Ok(num_json(-n))
                }
            }
        }
        Expr::Binary { op, lhs, rhs } => match op {
            BinOp::Or => {
                let lv = eval_expr_mut_score(score, cp, lhs, scope, rel_log)?;
                if truthy(&lv) {
                    Ok(json!(true))
                } else {
                    Ok(json!(truthy(&eval_expr_mut_score(
                        score, cp, rhs, scope, rel_log
                    )?)))
                }
            }
            BinOp::And => {
                let lv = eval_expr_mut_score(score, cp, lhs, scope, rel_log)?;
                if !truthy(&lv) {
                    Ok(json!(false))
                } else {
                    Ok(json!(truthy(&eval_expr_mut_score(
                        score, cp, rhs, scope, rel_log
                    )?)))
                }
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let lv = eval_expr_mut_score(score, cp, lhs, scope, rel_log)?;
                let rv = eval_expr_mut_score(score, cp, rhs, scope, rel_log)?;
                Ok(json!(compare_bin(*op, &lv, &rv)?))
            }
            BinOp::In | BinOp::NotIn => {
                let lv = eval_expr_mut_score(score, cp, lhs, scope, rel_log)?;
                let rv = eval_expr_mut_score(score, cp, rhs, scope, rel_log)?;
                let hit = rv.as_array().is_some_and(|a| a.contains(&lv))
                    || rv
                        .as_object()
                        .is_some_and(|m| m.contains_key(lv.as_str().unwrap_or("")));
                Ok(json!(if *op == BinOp::In { hit } else { !hit }))
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => {
                let lv = eval_expr_mut_score(score, cp, lhs, scope, rel_log)?;
                let rv = eval_expr_mut_score(score, cp, rhs, scope, rel_log)?;
                let la =
                    as_num(&lv).ok_or_else(|| format!("算术运算左侧需要数字，实际为: {lv}"))?;
                let rb =
                    as_num(&rv).ok_or_else(|| format!("算术运算右侧需要数字，实际为: {rv}"))?;
                match op {
                    BinOp::Add => Ok(num_json(la + rb)),
                    BinOp::Sub => Ok(num_json(la - rb)),
                    BinOp::Mul => Ok(num_json(la * rb)),
                    BinOp::Div => {
                        if rb == 0.0 {
                            Err("运行时错误: 除以 0".to_string())
                        } else {
                            Ok(num_json(la / rb))
                        }
                    }
                    BinOp::Mod => {
                        let b = rb as i64;
                        if b == 0 {
                            Err("运行时错误: 取模除数为 0".to_string())
                        } else {
                            Ok(json!((la as i64).rem_euclid(b)))
                        }
                    }
                    BinOp::Pow => {
                        let v = la.powf(rb);
                        if !v.is_finite() {
                            Err("运行时错误: 幂运算结果不是有限数".to_string())
                        } else {
                            Ok(num_json(v))
                        }
                    }
                    _ => unreachable!(),
                }
            }
        },
    }
}
