use std::collections::BTreeMap;

use serde_json::{json, Value};

pub use crate::exec::expr_parse::{parse_expr, split_assign, BinOp, CallArg, Expr, UnaryOp};
use crate::exec::ops::{call_builtin, num_json, Rng};
use crate::state::checkpoint::Checkpoint;
use crate::state::paths::{as_num, read_path, resolve_value, Scope};

// Evaluate a read-only expression string (conditions, templates); RNG stays untouched.
pub fn eval_expr_str(cp: &Checkpoint, input: &str, scope: &Scope) -> Value {
    match parse_expr(input) {
        Ok(expr) => {
            let mut rng = cp.rng.clone();
            eval_expr(cp, &expr, scope, &mut rng)
        }
        Err(_) => Value::Null,
    }
}

// Evaluate an assignment expression string, advancing `cp.rng` when calling random operators.
pub fn eval_expr_str_mut(cp: &mut Checkpoint, input: &str, scope: &Scope) -> Value {
    match parse_expr(input) {
        Ok(expr) => {
            let mut rng = cp.rng.clone();
            let val = eval_expr(cp, &expr, scope, &mut rng);
            cp.rng = rng;
            val
        }
        Err(_) => Value::Null,
    }
}

pub fn eval_expr(cp: &Checkpoint, expr: &Expr, scope: &Scope, rng: &mut Rng) -> Value {
    match expr {
        Expr::Null => Value::Null,
        Expr::Bool(b) => json!(b),
        Expr::Num(n) => num_json(*n),
        Expr::Str(s) => json!(s),
        Expr::Path(p) => read_path(cp, p, scope),
        Expr::List(items) => {
            Value::Array(items.iter().map(|e| eval_expr(cp, e, scope, rng)).collect())
        }
        Expr::Call { name, args } => eval_call_expr(cp, name, args, scope, rng),
        Expr::Unary { op, rhs } => {
            let v = eval_expr(cp, rhs, scope, rng);
            match op {
                UnaryOp::Not => json!(!truthy(&v)),
                UnaryOp::Neg => num_json(-as_num(&v).unwrap_or(0.0)),
            }
        }
        Expr::Binary { op, lhs, rhs } => match op {
            BinOp::Or => {
                let lv = eval_expr(cp, lhs, scope, rng);
                if truthy(&lv) {
                    json!(true)
                } else {
                    json!(truthy(&eval_expr(cp, rhs, scope, rng)))
                }
            }
            BinOp::And => {
                let lv = eval_expr(cp, lhs, scope, rng);
                if !truthy(&lv) {
                    json!(false)
                } else {
                    json!(truthy(&eval_expr(cp, rhs, scope, rng)))
                }
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let lv = eval_expr(cp, lhs, scope, rng);
                let rv = eval_expr(cp, rhs, scope, rng);
                json!(compare_bin(*op, &lv, &rv))
            }
            BinOp::In | BinOp::NotIn => {
                let lv = eval_expr(cp, lhs, scope, rng);
                let rv = eval_expr(cp, rhs, scope, rng);
                let hit = rv.as_array().is_some_and(|a| a.contains(&lv))
                    || rv
                        .as_object()
                        .is_some_and(|m| m.contains_key(lv.as_str().unwrap_or("")));
                json!(if *op == BinOp::In { hit } else { !hit })
            }
            BinOp::Add => {
                let lv = eval_expr(cp, lhs, scope, rng);
                let rv = eval_expr(cp, rhs, scope, rng);
                num_json(as_num(&lv).unwrap_or(0.0) + as_num(&rv).unwrap_or(0.0))
            }
            BinOp::Sub => {
                let lv = eval_expr(cp, lhs, scope, rng);
                let rv = eval_expr(cp, rhs, scope, rng);
                num_json(as_num(&lv).unwrap_or(0.0) - as_num(&rv).unwrap_or(0.0))
            }
            BinOp::Mul => {
                let lv = eval_expr(cp, lhs, scope, rng);
                let rv = eval_expr(cp, rhs, scope, rng);
                num_json(as_num(&lv).unwrap_or(0.0) * as_num(&rv).unwrap_or(0.0))
            }
            BinOp::Div => {
                let lv = eval_expr(cp, lhs, scope, rng);
                let rv = eval_expr(cp, rhs, scope, rng);
                let d = as_num(&rv).unwrap_or(0.0);
                num_json(if d == 0.0 { 0.0 } else { as_num(&lv).unwrap_or(0.0) / d })
            }
            BinOp::Mod => {
                let a = as_num(&eval_expr(cp, lhs, scope, rng)).unwrap_or(0.0) as i64;
                let b = as_num(&eval_expr(cp, rhs, scope, rng)).unwrap_or(0.0) as i64;
                json!(if b == 0 { 0 } else { a.rem_euclid(b) })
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
) -> Value {
    if name == "存在" || name == "exists" {
        return json!(args.first().is_some_and(|a| match a {
            CallArg::Expr(e) => !eval_expr(cp, e, scope, rng).is_null(),
            CallArg::Named { value, .. } => !eval_expr(cp, value, scope, rng).is_null(),
        }));
    }
    if name == "筛选" {
        return eval_filter_args(cp, args, scope, rng);
    }
    let vals: Vec<Value> = args
        .iter()
        .map(|a| match a {
            CallArg::Expr(e) => eval_expr(cp, e, scope, rng),
            CallArg::Named { value, .. } => eval_expr(cp, value, scope, rng),
        })
        .collect();
    call_builtin(name, &vals, rng)
}

fn eval_filter_args(cp: &Checkpoint, args: &[CallArg], scope: &Scope, rng: &mut Rng) -> Value {
    let base_name = match args.first() {
        Some(CallArg::Expr(Expr::Path(p))) => p.as_str(),
        _ => return Value::Array(vec![]),
    };
    let mut conds: BTreeMap<String, Value> = BTreeMap::new();
    for a in args.iter().skip(1) {
        if let CallArg::Named { key, value } = a {
            let v = match value {
                Expr::Path(p) => resolve_value(cp, &Value::String(p.clone()), scope),
                other => eval_expr(cp, other, scope, rng),
            };
            conds.insert(key.clone(), v);
        }
    }
    if base_name == "roles" {
        let out: Vec<Value> = cp
            .ordered_roles()
            .into_iter()
            .filter(|n| {
                cp.roles.get(n).is_some_and(|props| {
                    conds
                        .iter()
                        .all(|(k, w)| props.get(k).unwrap_or(&Value::Null) == w)
                })
            })
            .map(|n| json!(n))
            .collect();
        return Value::Array(out);
    }
    let base = read_path(cp, base_name, scope);
    let items: Vec<Value> = match base {
        Value::Array(arr) => arr,
        Value::Object(map) => map
            .into_iter()
            .map(|(k, mut v)| {
                if let Value::Object(o) = &mut v {
                    o.entry("id".to_string()).or_insert_with(|| json!(k));
                }
                v
            })
            .collect(),
        _ => Vec::new(),
    };
    Value::Array(
        items
            .into_iter()
            .filter(|item| {
                conds
                    .iter()
                    .all(|(k, w)| item.get(k).unwrap_or(&Value::Null) == w)
            })
            .collect(),
    )
}

fn compare_bin(op: BinOp, lv: &Value, rv: &Value) -> bool {
    let eq = lv == rv || as_num(lv).zip(as_num(rv)).is_some_and(|(a, b)| a == b);
    match op {
        BinOp::Eq => eq,
        BinOp::Ne => !eq,
        BinOp::Lt => as_num(lv).zip(as_num(rv)).is_some_and(|(a, b)| a < b),
        BinOp::Le => as_num(lv).zip(as_num(rv)).is_some_and(|(a, b)| a <= b),
        BinOp::Gt => as_num(lv).zip(as_num(rv)).is_some_and(|(a, b)| a > b),
        BinOp::Ge => as_num(lv).zip(as_num(rv)).is_some_and(|(a, b)| a >= b),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::score::schema::Score;
    use crate::state::checkpoint::init_checkpoint;

    fn sample_cp() -> Checkpoint {
        let score: Score = serde_yaml::from_str(
            "role: { handle: '' }\n流程:\n  主流程: []\n",
        )
        .unwrap();
        init_checkpoint(&score, 1, &["a".into(), "b".into()], BTreeMap::new())
    }

    #[test]
    fn arithmetic_and_euclid_mod_work() {
        let cp = sample_cp();
        let mut scope = Scope::new();
        scope.insert("我的序号".into(), json!(0));
        scope.insert("步长".into(), json!(1));
        scope.insert("总人数".into(), json!(6));
        assert_eq!(eval_expr_str(&cp, "(我的序号 - 步长) % 总人数", &scope), json!(5));
        assert_eq!(eval_expr_str(&cp, "1 + 2 * 3", &scope), json!(7));
        assert_eq!(eval_expr_str(&cp, "-(2 + 3)", &scope), json!(-5));
    }

    #[test]
    fn comparisons_logic_and_membership_work() {
        let cp = sample_cp();
        let mut scope = Scope::new();
        scope.insert("x".into(), json!("a"));
        scope.insert("list".into(), json!(["a", "b"]));
        assert_eq!(eval_expr_str(&cp, "x != null && x in list", &scope), json!(true));
        assert_eq!(eval_expr_str(&cp, "x not in list || 2 > 1", &scope), json!(true));
        assert_eq!(eval_expr_str(&cp, "!(x in list)", &scope), json!(false));
    }

    #[test]
    fn list_literals_and_bracket_paths_work() {
        let cp = sample_cp();
        let mut scope = Scope::new();
        scope.insert("名单".into(), json!(["r0", "r1", "r2"]));
        scope.insert("左边".into(), json!(2));
        scope.insert("右边".into(), json!(1));
        assert_eq!(eval_expr_str(&cp, "[]", &scope), json!([]));
        assert_eq!(
            eval_expr_str(&cp, "[名单[左边], 名单[右边]]", &scope),
            json!(["r2", "r1"])
        );
    }

    #[test]
    fn split_assign_ignores_equality_and_parens() {
        assert_eq!(
            split_assign("左边 = (我的序号 - 步长) % 总人数"),
            Some(("左边", "(我的序号 - 步长) % 总人数"))
        );
        assert_eq!(
            split_assign("命中 = 筛选(roles, handle = handle)"),
            Some(("命中", "筛选(roles, handle = handle)"))
        );
        assert_eq!(split_assign("a == b"), None);
    }
}
