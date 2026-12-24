use std::collections::BTreeMap;

use serde_json::{json, Value};

pub use crate::score::syntax::expr::{parse_expr, BinOp, CallArg, Expr, UnaryOp};

use crate::machine::eval::path::{read_path, Scope};
use crate::machine::ops::dispatch::call_op;
use crate::machine::ops::rng::Rng;
use crate::machine::ops::value::as_num;
use crate::machine::ops::value::num_json;
pub use crate::machine::ops::value::truthy;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::syntax::lexicon::{resolve_op, OpId};

// Evaluate a read-only expression string (conditions, templates); RNG stays untouched.
pub fn eval_expr_str(cp: &Checkpoint, input: &str, scope: &Scope) -> Value {
    eval_expr_str_checked(cp, input, scope).unwrap_or(Value::Null)
}

// Evaluate a read-only expression string, returning runtime errors (e.g. division by zero).
pub fn eval_expr_str_checked(cp: &Checkpoint, input: &str, scope: &Scope) -> Result<Value, String> {
    let expr = parse_expr(input)?;
    let mut rng = cp.rng.clone();
    eval_expr_checked(cp, &expr, scope, &mut rng)
}

pub fn eval_expr_checked(
    cp: &Checkpoint,
    expr: &Expr,
    scope: &Scope,
    rng: &mut Rng,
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
                out.push(eval_expr_checked(cp, e, scope, rng)?);
            }
            Ok(Value::Array(out))
        }
        Expr::Call { name, args } => eval_call_expr(cp, name, args, scope, rng),
        Expr::Unary { op, rhs } => {
            let v = eval_expr_checked(cp, rhs, scope, rng)?;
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
                let lv = eval_expr_checked(cp, lhs, scope, rng)?;
                if truthy(&lv) {
                    Ok(json!(true))
                } else {
                    Ok(json!(truthy(&eval_expr_checked(cp, rhs, scope, rng)?)))
                }
            }
            BinOp::And => {
                let lv = eval_expr_checked(cp, lhs, scope, rng)?;
                if !truthy(&lv) {
                    Ok(json!(false))
                } else {
                    Ok(json!(truthy(&eval_expr_checked(cp, rhs, scope, rng)?)))
                }
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let lv = eval_expr_checked(cp, lhs, scope, rng)?;
                let rv = eval_expr_checked(cp, rhs, scope, rng)?;
                Ok(json!(compare_bin(*op, &lv, &rv)?))
            }
            BinOp::In | BinOp::NotIn => {
                let lv = eval_expr_checked(cp, lhs, scope, rng)?;
                let rv = eval_expr_checked(cp, rhs, scope, rng)?;
                let hit = rv.as_array().is_some_and(|a| a.contains(&lv))
                    || rv
                        .as_object()
                        .is_some_and(|m| m.contains_key(lv.as_str().unwrap_or("")));
                Ok(json!(if *op == BinOp::In { hit } else { !hit }))
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => {
                let lv = eval_expr_checked(cp, lhs, scope, rng)?;
                let rv = eval_expr_checked(cp, rhs, scope, rng)?;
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

fn eval_call_expr(
    cp: &Checkpoint,
    name: &str,
    args: &[CallArg],
    scope: &Scope,
    rng: &mut Rng,
) -> Result<Value, String> {
    match resolve_op(name) {
        Some(OpId::Exists) => {
            let mut hit = false;
            if let Some(a) = args.first() {
                let v = match a {
                    CallArg::Expr(e) | CallArg::Named { value: e, .. } => {
                        eval_expr_checked(cp, e, scope, rng)?
                    }
                };
                hit = !v.is_null();
            }
            Ok(json!(hit))
        }
        Some(OpId::Filter) => eval_filter_args(cp, args, scope, rng),
        Some(OpId::Find) => Ok(eval_filter_args(cp, args, scope, rng)?
            .as_array()
            .and_then(|a| a.first().cloned())
            .unwrap_or(Value::Null)),
        _ => {
            let mut vals = Vec::with_capacity(args.len());
            for a in args {
                let v = match a {
                    CallArg::Expr(e) | CallArg::Named { value: e, .. } => {
                        eval_expr_checked(cp, e, scope, rng)?
                    }
                };
                vals.push(v);
            }
            match resolve_op(name) {
                Some(op) => Ok(call_op(op, &vals, rng)),
                None => Ok(Value::Null),
            }
        }
    }
}

pub(crate) fn eval_filter_args(
    cp: &Checkpoint,
    args: &[CallArg],
    scope: &Scope,
    rng: &mut Rng,
) -> Result<Value, String> {
    let base_name = match args.first() {
        Some(CallArg::Expr(Expr::Path(p))) => p.as_str(),
        _ => return Ok(Value::Array(vec![])),
    };
    let mut conds: BTreeMap<String, Value> = BTreeMap::new();
    for a in args.iter().skip(1) {
        if let CallArg::Named { key, value } = a {
            let v = match value {
                Expr::Path(p) => {
                    let resolved = read_path(cp, p, scope);
                    if resolved.is_null() {
                        Value::String(p.clone())
                    } else {
                        resolved
                    }
                }
                other => eval_expr_checked(cp, other, scope, rng)?,
            };
            conds.insert(key.clone(), v);
        }
    }
    Ok(crate::machine::eval::source::apply_filter(
        cp, base_name, &conds, scope, true,
    ))
}

pub(crate) fn compare_bin(op: BinOp, lv: &Value, rv: &Value) -> Result<bool, String> {
    let eq = lv == rv || as_num(lv).zip(as_num(rv)).is_some_and(|(a, b)| a == b);
    match op {
        BinOp::Eq => Ok(eq),
        BinOp::Ne => Ok(!eq),
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            let la = as_num(lv).ok_or_else(|| format!("大小比较左侧需要数字，实际为: {lv}"))?;
            let rb = as_num(rv).ok_or_else(|| format!("大小比较右侧需要数字，实际为: {rv}"))?;
            Ok(match op {
                BinOp::Lt => la < rb,
                BinOp::Le => la <= rb,
                BinOp::Gt => la > rb,
                BinOp::Ge => la >= rb,
                _ => unreachable!(),
            })
        }
        _ => Ok(false),
    }
}
