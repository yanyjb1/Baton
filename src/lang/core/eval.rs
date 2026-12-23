use std::collections::BTreeMap;

use serde_json::{json, Value};

pub use crate::lang::core::parser::{parse_expr, BinOp, CallArg, Expr, UnaryOp};
use crate::lang::operator::builtin::{call_builtin, num_json};
use crate::state::rng::Rng;
use crate::state::checkpoint::Checkpoint;
use crate::lang::operator::builtin::as_num;
use crate::state::paths::{read_path, Scope};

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

// Evaluate an assignment expression string, advancing `cp.rng` when calling random operators.
#[allow(dead_code)]
pub fn eval_expr_str_mut(cp: &mut Checkpoint, input: &str, scope: &Scope) -> Value {
    eval_expr_str_mut_checked(cp, input, scope).unwrap_or(Value::Null)
}

// Evaluate an assignment expression string, advancing `cp.rng` and surfacing runtime errors.
pub fn eval_expr_str_mut_checked(
    cp: &mut Checkpoint,
    input: &str,
    scope: &Scope,
) -> Result<Value, String> {
    let expr = parse_expr(input)?;
    let mut rng = cp.rng.clone();
    let val = eval_expr_checked(cp, &expr, scope, &mut rng)?;
    cp.rng = rng;
    Ok(val)
}

#[allow(dead_code)]
pub fn eval_expr(cp: &Checkpoint, expr: &Expr, scope: &Scope, rng: &mut Rng) -> Value {
    eval_expr_checked(cp, expr, scope, rng).unwrap_or(Value::Null)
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
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod => {
                let lv = eval_expr_checked(cp, lhs, scope, rng)?;
                let rv = eval_expr_checked(cp, rhs, scope, rng)?;
                let la = as_num(&lv).ok_or_else(|| format!("算术运算左侧需要数字，实际为: {lv}"))?;
                let rb = as_num(&rv).ok_or_else(|| format!("算术运算右侧需要数字，实际为: {rv}"))?;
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
                    _ => unreachable!(),
                }
            }
        },
    }
}

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

// Collect all called function names so `baton check` can reject inline RNG ops.
pub fn collect_expr_calls(expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::Call { name, args } => {
            out.push(name.clone());
            for arg in args {
                match arg {
                    CallArg::Expr(e) | CallArg::Named { value: e, .. } => {
                        collect_expr_calls(e, out)
                    }
                }
            }
        }
        Expr::List(items) => {
            for e in items {
                collect_expr_calls(e, out);
            }
        }
        Expr::Unary { rhs, .. } => collect_expr_calls(rhs, out),
        Expr::Binary { lhs, rhs, .. } => {
            collect_expr_calls(lhs, out);
            collect_expr_calls(rhs, out);
        }
        _ => {}
    }
}

fn eval_call_expr(
    cp: &Checkpoint,
    name: &str,
    args: &[CallArg],
    scope: &Scope,
    rng: &mut Rng,
) -> Result<Value, String> {
    if name == "存在" || name == "exists" {
        let mut hit = false;
        if let Some(a) = args.first() {
            let v = match a {
                CallArg::Expr(e) | CallArg::Named { value: e, .. } => {
                    eval_expr_checked(cp, e, scope, rng)?
                }
            };
            hit = !v.is_null();
        }
        return Ok(json!(hit));
    }
    if name == "筛选" || name == "filter" {
        return eval_filter_args(cp, args, scope, rng);
    }
    if name == "查找" || name == "find" {
        return Ok(eval_filter_args(cp, args, scope, rng)?
            .as_array()
            .and_then(|a| a.first().cloned())
            .unwrap_or(Value::Null));
    }
    let mut vals = Vec::with_capacity(args.len());
    for a in args {
        let v = match a {
            CallArg::Expr(e) | CallArg::Named { value: e, .. } => {
                eval_expr_checked(cp, e, scope, rng)?
            }
        };
        vals.push(v);
    }
    Ok(call_builtin(name, &vals, rng))
}

fn eval_filter_args(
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
    Ok(crate::lang::source::apply_filter(cp, base_name, &conds, scope, true))
}

fn compare_bin(op: BinOp, lv: &Value, rv: &Value) -> Result<bool, String> {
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
