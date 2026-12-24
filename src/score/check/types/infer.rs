// Inferring `Ty` from expressions, and validating operator / builtin call signatures.
use std::collections::BTreeMap;

use crate::score::schema::SourceExpr;
use crate::score::syntax::expr::{BinOp, CallArg, Expr, UnaryOp};
use crate::score::syntax::lexicon::{self as keyword, OpId};

use super::edit_distance::closest_match;
use super::env::TypeEnv;
use super::path::{check_path_exists, lookup_path};
use super::Ty;

pub(super) fn infer_source_elem(
    src: &SourceExpr,
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    loc: &str,
    errors: &mut Vec<String>,
) -> Ty {
    match src {
        SourceExpr::Path(p) => {
            if let Ok(ast) = crate::score::syntax::expr::parse_expr(p) {
                match infer_expr(&ast, env, locals, loc, errors) {
                    Ty::List(elem) => *elem,
                    Ty::Dict(val) => *val,
                    _ => Ty::Unknown,
                }
            } else {
                Ty::Unknown
            }
        }
        SourceExpr::Filter { 筛选, .. } => {
            if 筛选 == "roles" {
                Ty::Str
            } else {
                match lookup_path(筛选, env, locals) {
                    Ty::List(elem) => *elem,
                    Ty::Dict(val) => *val,
                    _ => Ty::Unknown,
                }
            }
        }
    }
}

pub(super) fn infer_expr(
    expr: &Expr,
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    loc: &str,
    errors: &mut Vec<String>,
) -> Ty {
    let report = !loc.is_empty();
    match expr {
        Expr::Null => Ty::Null,
        Expr::Bool(_) => Ty::Bool,
        Expr::Num(n) => {
            if n.is_finite() && n.fract() == 0.0 {
                Ty::Int
            } else {
                Ty::Float
            }
        }
        Expr::Str(_) => Ty::Str,
        Expr::Path(p) => {
            if report {
                check_path_exists(p, env, locals, loc, errors);
            }
            lookup_path(p, env, locals)
        }
        Expr::List(items) => {
            let mut elem: Option<Ty> = None;
            for item in items {
                let t = infer_expr(item, env, locals, loc, errors);
                elem = Some(match elem {
                    Some(prev) => Ty::join(prev, t),
                    None => t,
                });
            }
            Ty::List(Box::new(elem.unwrap_or(Ty::Unknown)))
        }
        Expr::Unary { op, rhs } => {
            let rt = infer_expr(rhs, env, locals, loc, errors);
            match op {
                UnaryOp::Not => Ty::Bool,
                UnaryOp::Neg => {
                    if report && !matches!(rt, Ty::Unknown) && !rt.is_numeric_exact() {
                        errors.push(format!(
                            "{loc}: 一元负号 `-` 需要数字类型，实际为 `{}`{}",
                            rt.display(),
                            hint_for_numeric(&rt)
                        ));
                    }
                    rt
                }
            }
        }
        Expr::Binary { op, lhs, rhs } => {
            let lt = infer_expr(lhs, env, locals, loc, errors);
            let rt = infer_expr(rhs, env, locals, loc, errors);
            match op {
                BinOp::Or | BinOp::And => Ty::Bool,
                BinOp::Eq | BinOp::Ne | BinOp::In | BinOp::NotIn => Ty::Bool,
                BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                    if report {
                        check_numeric_operand(loc, "大小比较左侧", &lt, errors);
                        check_numeric_operand(loc, "大小比较右侧", &rt, errors);
                    }
                    Ty::Bool
                }
                BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => {
                    if report {
                        if matches!(op, BinOp::Div | BinOp::Mod) && is_literal_zero(rhs) {
                            errors.push(format!("{loc}: 除数不能为字面量 `0`"));
                        }
                        check_numeric_operand(loc, "算术运算左侧", &lt, errors);
                        check_numeric_operand(loc, "算术运算右侧", &rt, errors);
                    }
                    if matches!(op, BinOp::Mod) {
                        Ty::Int
                    } else if matches!(lt, Ty::Float)
                        || matches!(rt, Ty::Float)
                        || matches!(op, BinOp::Div | BinOp::Pow)
                    {
                        Ty::Float
                    } else if matches!(lt, Ty::Int) && matches!(rt, Ty::Int) {
                        Ty::Int
                    } else {
                        Ty::Unknown
                    }
                }
            }
        }
        Expr::Call { name, args } => {
            let arg_tys: Vec<Ty> = args
                .iter()
                .map(|a| match a {
                    CallArg::Expr(e) | CallArg::Named { value: e, .. } => {
                        infer_expr(e, env, locals, loc, errors)
                    }
                })
                .collect();
            check_builtin_call(
                name,
                keyword::resolve_op(name),
                args,
                &arg_tys,
                env,
                locals,
                loc,
                report,
                errors,
            )
        }
    }
}

fn check_numeric_operand(loc: &str, side: &str, ty: &Ty, errors: &mut Vec<String>) {
    if matches!(ty, Ty::Unknown) || ty.is_numeric_exact() {
        return;
    }
    errors.push(format!(
        "{loc}: {side}需要数字类型（int / float），实际为 `{}`{}",
        ty.display(),
        hint_for_numeric(ty)
    ));
}

fn hint_for_numeric(ty: &Ty) -> String {
    if *ty == Ty::Str {
        "（请先用 `转整数(...)` / `转小数(...)` 显式转换）".to_string()
    } else if ty.is_nullable() {
        "（可能为 null，请先用 `缺省(x, 0)` 或 `如果 存在(x)` 收窄）".to_string()
    } else {
        String::new()
    }
}

fn is_literal_zero(expr: &Expr) -> bool {
    matches!(expr, Expr::Num(n) if *n == 0.0)
}

fn check_builtin_call(
    name: &str,
    op: Option<OpId>,
    raw_args: &[CallArg],
    arg_tys: &[Ty],
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    loc: &str,
    report: bool,
    errors: &mut Vec<String>,
) -> Ty {
    let arity_err = |min: usize, max: Option<usize>, errors: &mut Vec<String>| {
        if !report {
            return;
        }
        let n = arg_tys.len();
        let ok = n >= min && max.is_none_or(|m| n <= m);
        if !ok {
            let exp = match max {
                Some(m) if m == min => format!("{min}"),
                Some(m) => format!("{min}..={m}"),
                None => format!(">={min}"),
            };
            errors.push(format!(
                "{loc}: 函数 `{name}` 期望 {exp} 个参数，实际传了 {n} 个"
            ));
        }
    };

    match op {
        Some(OpId::Exists) => {
            arity_err(1, Some(1), errors);
            Ty::Bool
        }
        Some(OpId::Filter) => {
            arity_err(1, None, errors);
            let elem = match raw_args.first() {
                Some(CallArg::Expr(Expr::Path(p))) => {
                    if p == "roles" {
                        Ty::Str
                    } else {
                        match lookup_path(p, env, locals) {
                            Ty::List(e) => *e,
                            Ty::Dict(v) => *v,
                            _ => Ty::Unknown,
                        }
                    }
                }
                _ => Ty::Unknown,
            };
            Ty::List(Box::new(elem))
        }
        Some(OpId::Find) => {
            arity_err(1, None, errors);
            let elem = match raw_args.first() {
                Some(CallArg::Expr(Expr::Path(p))) => {
                    if p == "roles" {
                        Ty::Str
                    } else {
                        match lookup_path(p, env, locals) {
                            Ty::List(e) => *e,
                            Ty::Dict(v) => *v,
                            _ => Ty::Unknown,
                        }
                    }
                }
                _ => Ty::Unknown,
            };
            Ty::nullable(elem)
        }
        Some(OpId::Default) => {
            arity_err(2, Some(2), errors);
            match (arg_tys.first(), arg_tys.get(1)) {
                (Some(a), Some(b)) => Ty::join(a.non_null(), b.clone()),
                _ => Ty::Unknown,
            }
        }
        Some(OpId::ToInt) => {
            arity_err(1, Some(1), errors);
            Ty::nullable(Ty::Int)
        }
        Some(OpId::ToFloat) => {
            arity_err(1, Some(1), errors);
            Ty::nullable(Ty::Float)
        }
        Some(OpId::ToBool) => {
            arity_err(1, Some(1), errors);
            Ty::nullable(Ty::Bool)
        }
        Some(OpId::Clamp) => {
            arity_err(3, Some(3), errors);
            if report {
                for (idx, t) in arg_tys.iter().enumerate() {
                    check_numeric_operand(
                        loc,
                        &format!("`{name}` 第 {} 个参数", idx + 1),
                        t,
                        errors,
                    );
                }
            }
            Ty::Float
        }
        Some(OpId::Max | OpId::Min) => {
            arity_err(1, None, errors);
            if report {
                for (idx, t) in arg_tys.iter().enumerate() {
                    check_numeric_operand(
                        loc,
                        &format!("`{name}` 第 {} 个参数", idx + 1),
                        t,
                        errors,
                    );
                }
            }
            Ty::Float
        }
        Some(OpId::Floor) => {
            arity_err(1, Some(1), errors);
            if report {
                if let Some(t) = arg_tys.first() {
                    check_numeric_operand(loc, &format!("`{name}` 参数"), t, errors);
                }
            }
            Ty::Int
        }
        Some(OpId::Chance) => {
            arity_err(1, Some(1), errors);
            if report {
                if let Some(t) = arg_tys.first() {
                    check_numeric_operand(loc, &format!("`{name}` 参数"), t, errors);
                }
            }
            Ty::Bool
        }
        Some(OpId::RandFloat) => {
            arity_err(2, Some(2), errors);
            Ty::Float
        }
        Some(OpId::RandInt) => {
            arity_err(2, Some(2), errors);
            Ty::Int
        }
        Some(OpId::Choose) => {
            arity_err(1, Some(1), errors);
            match arg_tys.first() {
                Some(Ty::List(e)) => Ty::nullable(*e.clone()),
                _ => Ty::Unknown,
            }
        }
        Some(OpId::Shuffle) => {
            arity_err(1, Some(1), errors);
            arg_tys
                .first()
                .cloned()
                .unwrap_or(Ty::List(Box::new(Ty::Unknown)))
        }
        Some(OpId::Count) => {
            arity_err(1, Some(1), errors);
            Ty::Int
        }
        Some(OpId::Take) => {
            arity_err(2, Some(2), errors);
            if report {
                if let Some(t) = arg_tys.get(1) {
                    check_numeric_operand(loc, &format!("`{name}` 第 2 个参数"), t, errors);
                }
            }
            arg_tys
                .first()
                .cloned()
                .unwrap_or(Ty::List(Box::new(Ty::Unknown)))
        }
        Some(OpId::Sort) => {
            arity_err(1, Some(3), errors);
            arg_tys
                .first()
                .cloned()
                .unwrap_or(Ty::List(Box::new(Ty::Unknown)))
        }
        Some(OpId::Contains) => {
            arity_err(2, Some(2), errors);
            Ty::Bool
        }
        Some(OpId::Difference) => {
            arity_err(2, None, errors);
            arg_tys
                .first()
                .cloned()
                .unwrap_or(Ty::List(Box::new(Ty::Unknown)))
        }
        Some(OpId::Allocate) => {
            arity_err(2, Some(3), errors);
            let elem = match arg_tys.get(1) {
                Some(Ty::Record(fields)) if !fields.is_empty() => {
                    if fields.keys().all(|k| k.parse::<i64>().is_ok()) {
                        Ty::Int
                    } else if fields.keys().all(|k| k.parse::<f64>().is_ok()) {
                        Ty::Float
                    } else if fields.keys().all(|k| k == "true" || k == "false") {
                        Ty::Bool
                    } else {
                        Ty::Str
                    }
                }
                _ => Ty::Unknown,
            };
            Ty::List(Box::new(elem))
        }
        Some(OpId::Concat) => {
            arity_err(1, None, errors);
            Ty::Str
        }
        Some(OpId::Reverse | OpId::Mutual) => {
            arity_err(2, Some(2), errors);
            Ty::List(Box::new(Ty::Str))
        }
        Some(OpId::Common | OpId::Reachable) => {
            arity_err(3, Some(3), errors);
            Ty::List(Box::new(Ty::Str))
        }
        Some(OpId::OutDegree | OpId::InDegree) => {
            arity_err(2, Some(2), errors);
            Ty::Int
        }
        Some(OpId::Distance) => {
            arity_err(3, Some(3), errors);
            Ty::Int
        }
        Some(OpId::Symmetrize | OpId::Transpose) => {
            arity_err(1, Some(1), errors);
            Ty::Graph
        }
        Some(OpId::Merge | OpId::Intersect | OpId::Subtract) => {
            arity_err(2, Some(2), errors);
            Ty::Graph
        }
        Some(OpId::Rewire | OpId::ConnectByProb) => {
            arity_err(3, Some(3), errors);
            Ty::Graph
        }
        None => {
            if let Some(params) = env.func_params.get(name) {
                arity_err(params.len(), Some(params.len()), errors);
                return Ty::Unknown;
            }
            if report {
                let mut candidates = Vec::new();
                for k in keyword::OPERATORS
                    .iter()
                    .chain(keyword::GRAPH_OPS.iter())
                    .chain(keyword::QUERY_FUNCS.iter())
                {
                    candidates.push(k.zh);
                    candidates.extend(k.en.split('|'));
                }
                let hint = closest_match(name, &candidates)
                    .map(|s| format!("（你是不是想写 `{s}`？）"))
                    .unwrap_or_default();
                errors.push(format!("{loc}: 未知函数 `{name}`{hint}"));
            }
            Ty::Unknown
        }
    }
}
