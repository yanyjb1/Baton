// One expression evaluator parameterized by host (read-only vs mutating), plus query helpers.
use std::collections::BTreeMap;

use serde_json::{json, Value};

pub use crate::machine::ops::value::truthy;
pub use crate::score::syntax::expr::{parse_call, parse_expr, BinOp, CallArg, Expr, UnaryOp};

use crate::machine::eval::path::{read_path, Scope};
use crate::machine::ops::dispatch::call_op;
use crate::machine::ops::rng::Rng;
use crate::machine::ops::value::{as_num, num_json};
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::syntax::lexicon::{resolve_op, OpId};

// Evaluation host: checkpoint reads, the RNG sink, and optional user-function dispatch.
pub(crate) trait Host {
    fn cp(&self) -> &Checkpoint;
    fn rng(&mut self) -> &mut Rng;
    fn call_func(&mut self, name: &str, args: &[Value]) -> Option<Result<Value, String>>;
}

// Read-only host: a borrowed checkpoint plus a scratch RNG that never advances seed state.
pub(crate) struct Pure<'a> {
    pub cp: &'a Checkpoint,
    pub rng: &'a mut Rng,
}

impl Host for Pure<'_> {
    fn cp(&self) -> &Checkpoint {
        self.cp
    }
    fn rng(&mut self) -> &mut Rng {
        self.rng
    }
    fn call_func(&mut self, _: &str, _: &[Value]) -> Option<Result<Value, String>> {
        None
    }
}

// Evaluate a read-only expression string (conditions, templates); RNG stays untouched.
pub fn eval_expr_str(cp: &Checkpoint, input: &str, scope: &Scope) -> Value {
    eval_expr_str_checked(cp, input, scope).unwrap_or(Value::Null)
}

// Evaluate a read-only expression string, returning runtime errors (e.g. division by zero).
pub fn eval_expr_str_checked(cp: &Checkpoint, input: &str, scope: &Scope) -> Result<Value, String> {
    let expr = parse_expr(input)?;
    let mut rng = cp.rng.clone();
    let mut host = Pure { cp, rng: &mut rng };
    eval_expr(&mut host, &expr, scope)
}

pub(crate) fn eval_expr<H: Host>(
    host: &mut H,
    expr: &Expr,
    scope: &Scope,
) -> Result<Value, String> {
    match expr {
        Expr::Null => Ok(Value::Null),
        Expr::Bool(b) => Ok(json!(b)),
        Expr::Num(n) => Ok(num_json(*n)),
        Expr::Str(s) => Ok(json!(s)),
        Expr::Path(p) => Ok(read_path(host.cp(), p, scope)),
        Expr::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for e in items {
                out.push(eval_expr(host, e, scope)?);
            }
            Ok(Value::Array(out))
        }
        Expr::Call { name, args } => eval_call(host, name, args, scope),
        Expr::Unary { op, rhs } => {
            let v = eval_expr(host, rhs, scope)?;
            match op {
                UnaryOp::Not => Ok(json!(!truthy(&v))),
                UnaryOp::Neg => {
                    let n = as_num(&v).ok_or_else(|| format!("一元负号需要数字，实际为: {v}"))?;
                    Ok(num_json(-n))
                }
            }
        }
        Expr::Binary { op, lhs, rhs } => eval_binary(host, *op, lhs, rhs, scope),
    }
}

fn eval_binary<H: Host>(
    host: &mut H,
    op: BinOp,
    lhs: &Expr,
    rhs: &Expr,
    scope: &Scope,
) -> Result<Value, String> {
    match op {
        BinOp::Or => {
            let lv = eval_expr(host, lhs, scope)?;
            if truthy(&lv) {
                Ok(json!(true))
            } else {
                Ok(json!(truthy(&eval_expr(host, rhs, scope)?)))
            }
        }
        BinOp::And => {
            let lv = eval_expr(host, lhs, scope)?;
            if !truthy(&lv) {
                Ok(json!(false))
            } else {
                Ok(json!(truthy(&eval_expr(host, rhs, scope)?)))
            }
        }
        BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            let lv = eval_expr(host, lhs, scope)?;
            let rv = eval_expr(host, rhs, scope)?;
            Ok(json!(compare_bin(op, &lv, &rv)?))
        }
        BinOp::In | BinOp::NotIn => {
            let lv = eval_expr(host, lhs, scope)?;
            let rv = eval_expr(host, rhs, scope)?;
            let hit = rv.as_array().is_some_and(|a| a.contains(&lv))
                || rv
                    .as_object()
                    .is_some_and(|m| m.contains_key(lv.as_str().unwrap_or("")));
            Ok(json!(if op == BinOp::In { hit } else { !hit }))
        }
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => {
            let lv = eval_expr(host, lhs, scope)?;
            let rv = eval_expr(host, rhs, scope)?;
            let la = as_num(&lv).ok_or_else(|| format!("算术运算左侧需要数字，实际为: {lv}"))?;
            let rb = as_num(&rv).ok_or_else(|| format!("算术运算右侧需要数字，实际为: {rv}"))?;
            apply_arith(op, la, rb)
        }
    }
}

fn apply_arith(op: BinOp, la: f64, rb: f64) -> Result<Value, String> {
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

fn eval_call<H: Host>(
    host: &mut H,
    name: &str,
    args: &[CallArg],
    scope: &Scope,
) -> Result<Value, String> {
    match resolve_op(name) {
        Some(OpId::Exists) => {
            let hit = match args.first() {
                Some(CallArg::Expr(e)) | Some(CallArg::Named { value: e, .. }) => {
                    !eval_expr(host, e, scope)?.is_null()
                }
                None => false,
            };
            Ok(json!(hit))
        }
        Some(OpId::Filter) => eval_filter_args(host, args, scope),
        Some(OpId::Find) => Ok(eval_filter_args(host, args, scope)?
            .as_array()
            .and_then(|a| a.first().cloned())
            .unwrap_or(Value::Null)),
        _ => {
            let mut vals = Vec::with_capacity(args.len());
            for a in args {
                let e = match a {
                    CallArg::Expr(e) | CallArg::Named { value: e, .. } => e,
                };
                vals.push(eval_expr(host, e, scope)?);
            }
            if let Some(res) = host.call_func(name, &vals) {
                return res;
            }
            let val = match resolve_op(name) {
                Some(op) => call_op(op, &vals, host.rng()),
                None => Value::Null,
            };
            Ok(val)
        }
    }
}

pub(crate) fn eval_filter_args<H: Host>(
    host: &mut H,
    args: &[CallArg],
    scope: &Scope,
) -> Result<Value, String> {
    let base_name = match args.first() {
        Some(CallArg::Expr(Expr::Path(p))) => p.as_str(),
        _ => return Ok(Value::Array(vec![])),
    };
    let mut conds: BTreeMap<String, Value> = BTreeMap::new();
    let mut preds: Vec<&Expr> = Vec::new();
    for a in args.iter().skip(1) {
        match a {
            CallArg::Named { key, value } => {
                let v = match value {
                    Expr::Path(p) => {
                        let resolved = read_path(host.cp(), p, scope);
                        if resolved.is_null() {
                            Value::String(p.clone())
                        } else {
                            resolved
                        }
                    }
                    other => eval_expr(host, other, scope)?,
                };
                conds.insert(key.clone(), v);
            }
            CallArg::Expr(e) => preds.push(e),
        }
    }
    let mut out = Vec::new();
    for (props, item) in crate::machine::eval::source::filter_candidates(host.cp(), base_name, scope)
    {
        if conds_match(&props, &conds) && preds_match(host, &props, &preds, scope) {
            out.push(item);
        }
    }
    Ok(Value::Array(out))
}

fn conds_match(props: &Value, conds: &BTreeMap<String, Value>) -> bool {
    conds.iter().all(|(k, want)| value_matches(props, k, want))
}

// One named condition: object fields match by key, else the whole role-name value matches.
fn value_matches(props: &Value, key: &str, want: &Value) -> bool {
    match props.as_object() {
        Some(map) => map.get(key).unwrap_or(&Value::Null) == want,
        None => props == want,
    }
}

// Positional predicates run against a temp scope holding the current entry's fields.
fn preds_match<H: Host>(host: &mut H, props: &Value, preds: &[&Expr], scope: &Scope) -> bool {
    if preds.is_empty() {
        return true;
    }
    let Some(obj) = props.as_object() else {
        return false;
    };
    let mut sub = scope.clone();
    for (k, v) in obj {
        sub.insert(k.clone(), v.clone());
    }
    preds
        .iter()
        .all(|e| eval_expr(host, e, &sub).map(|v| truthy(&v)).unwrap_or(false))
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
