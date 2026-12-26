// Inferring `Ty` from expressions, and validating operator / builtin call signatures.
use std::collections::BTreeMap;

use crate::score::syntax::expr::{BinOp, CallArg, Expr, UnaryOp};
use crate::score::syntax::lexicon::{self as keyword, OpId};
use crate::score::syntax::path::{Path, Root};

use super::edit_distance::closest_match;
use super::env::TypeEnv;
use super::path::{check_path_exists, lookup_path};
use super::Ty;

pub(super) fn infer_source_elem(
    src: &Expr,
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    loc: &str,
    errors: &mut Vec<String>,
) -> Ty {
    let ty = infer_expr(src, env, locals, loc, errors);
    match ty {
        Ty::List(elem) => *elem,
        Ty::Dict(val) => *val,
        Ty::Unknown => Ty::Unknown,
        other => {
            if !loc.is_empty() {
                errors.push(format!(
                    "{loc}: 集合来源 `{src}` 必须是列表或映射，实际为 `{}`",
                    other.display()
                ));
            }
            Ty::Unknown
        }
    }
}

// Element type of a namespace path; `roles` yields role-name strings.
fn elem_of_path(path: &Path, env: &TypeEnv, locals: &BTreeMap<String, Ty>) -> Ty {
    if path.root == Root::Roles && path.segs.is_empty() {
        return Ty::Str;
    }
    match lookup_path(path, env, locals) {
        Ty::List(elem) => *elem,
        Ty::Dict(val) => *val,
        _ => Ty::Unknown,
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
        Expr::List(items) => Ty::List(Box::new(
            items
                .iter()
                .fold(None, |acc, item| {
                    let t = infer_expr(item, env, locals, loc, errors);
                    Some(match acc {
                        Some(prev) => Ty::join(prev, t),
                        None => t,
                    })
                })
                .unwrap_or(Ty::Unknown),
        )),
        Expr::Unary { op, rhs } => {
            let rt = infer_expr(rhs, env, locals, loc, errors);
            if matches!(op, UnaryOp::Neg)
                && report
                && !matches!(rt, Ty::Unknown)
                && !rt.is_numeric_exact()
            {
                errors.push(format!(
                    "{loc}: 一元负号 `-` 需要数字类型，实际为 `{}`{}",
                    rt.display(),
                    hint_for_numeric(&rt)
                ));
            }
            if matches!(op, UnaryOp::Not) {
                Ty::Bool
            } else {
                rt
            }
        }
        Expr::Binary { op, lhs, rhs } => {
            let lt = infer_expr(lhs, env, locals, loc, errors);
            let rt = infer_expr(rhs, env, locals, loc, errors);
            infer_binary(*op, lhs, rhs, &lt, &rt, loc, report, errors)
        }
        Expr::Call { name, args } => {
            let arg_locals = filter_locals(name, args, env, locals);
            let scope: &BTreeMap<String, Ty> = arg_locals.as_ref().unwrap_or(locals);
            let arg_tys: Vec<Ty> = args
                .iter()
                .map(|a| infer_expr(a.expr(), env, scope, loc, errors))
                .collect();
            check_builtin_call(
                name,
                keyword::resolve_op(name),
                &arg_tys,
                env,
                loc,
                report,
                errors,
            )
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn infer_binary(
    op: BinOp,
    lhs: &Expr,
    _rhs: &Expr,
    lt: &Ty,
    rt: &Ty,
    loc: &str,
    report: bool,
    errors: &mut Vec<String>,
) -> Ty {
    match op {
        BinOp::Or | BinOp::And | BinOp::Eq | BinOp::Ne | BinOp::In | BinOp::NotIn => Ty::Bool,
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            if report {
                check_numeric_operand(loc, "大小比较左侧", lt, errors);
                check_numeric_operand(loc, "大小比较右侧", rt, errors);
            }
            Ty::Bool
        }
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => {
            if report {
                if matches!(op, BinOp::Div | BinOp::Mod) && is_literal_zero(lhs) {
                    errors.push(format!("{loc}: 除数不能为字面量 `0`"));
                }
                check_numeric_operand(loc, "算术运算左侧", lt, errors);
                check_numeric_operand(loc, "算术运算右侧", rt, errors);
            }
            infer_arith_ty(op, lt, rt)
        }
    }
}

fn infer_arith_ty(op: BinOp, lt: &Ty, rt: &Ty) -> Ty {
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

// How a built-in's result type is derived beyond the fixed cases.
#[derive(Clone)]
enum Ret {
    Fixed(Ty),
    MaybeInt,
    MaybeFloat,
    MaybeBool,
    ListStr,
    SameAsArg0,
    FilterList,
    FindNullable,
    ChooseNullable,
    AllocateList,
    DefaultJoin,
}

// Signature of one built-in: arity bounds, numeric-arg checking, and result type.
struct Sig {
    op: OpId,
    min: usize,
    max: Option<usize>,
    numeric: NumericArgs,
    ret: Ret,
}

#[derive(Clone, Copy)]
enum NumericArgs {
    None,
    All,
    First,
    Second,
}

const fn sig(op: OpId, min: usize, max: Option<usize>, numeric: NumericArgs, ret: Ret) -> Sig {
    Sig {
        op,
        min,
        max,
        numeric,
        ret,
    }
}

const fn fixed(ret: Ty) -> Ret {
    Ret::Fixed(ret)
}

const SIGS: &[Sig] = &[
    sig(OpId::Exists, 1, Some(1), NumericArgs::None, fixed(Ty::Bool)),
    sig(OpId::Filter, 1, None, NumericArgs::None, Ret::FilterList),
    sig(OpId::Find, 1, None, NumericArgs::None, Ret::FindNullable),
    sig(
        OpId::Default,
        2,
        Some(2),
        NumericArgs::None,
        Ret::DefaultJoin,
    ),
    sig(OpId::ToInt, 1, Some(1), NumericArgs::None, Ret::MaybeInt),
    sig(
        OpId::ToFloat,
        1,
        Some(1),
        NumericArgs::None,
        Ret::MaybeFloat,
    ),
    sig(OpId::ToBool, 1, Some(1), NumericArgs::None, Ret::MaybeBool),
    sig(OpId::Index, 2, Some(2), NumericArgs::None, fixed(Ty::Int)),
    sig(OpId::Clamp, 3, Some(3), NumericArgs::All, fixed(Ty::Float)),
    sig(OpId::Max, 1, None, NumericArgs::All, fixed(Ty::Float)),
    sig(OpId::Min, 1, None, NumericArgs::All, fixed(Ty::Float)),
    sig(OpId::Floor, 1, Some(1), NumericArgs::First, fixed(Ty::Int)),
    sig(
        OpId::Chance,
        1,
        Some(1),
        NumericArgs::First,
        fixed(Ty::Bool),
    ),
    sig(
        OpId::RandFloat,
        2,
        Some(2),
        NumericArgs::None,
        fixed(Ty::Float),
    ),
    sig(OpId::RandInt, 2, Some(2), NumericArgs::None, fixed(Ty::Int)),
    sig(
        OpId::Choose,
        1,
        Some(2),
        NumericArgs::Second,
        Ret::ChooseNullable,
    ),
    sig(
        OpId::Shuffle,
        1,
        Some(1),
        NumericArgs::None,
        Ret::SameAsArg0,
    ),
    sig(OpId::Count, 1, Some(1), NumericArgs::None, fixed(Ty::Int)),
    sig(OpId::Take, 2, Some(2), NumericArgs::Second, Ret::SameAsArg0),
    sig(
        OpId::TakeLast,
        2,
        Some(2),
        NumericArgs::Second,
        Ret::SameAsArg0,
    ),
    sig(OpId::Sort, 1, Some(3), NumericArgs::None, Ret::SameAsArg0),
    sig(
        OpId::Contains,
        2,
        Some(2),
        NumericArgs::None,
        fixed(Ty::Bool),
    ),
    sig(
        OpId::Difference,
        2,
        None,
        NumericArgs::None,
        Ret::SameAsArg0,
    ),
    sig(
        OpId::Allocate,
        2,
        Some(3),
        NumericArgs::None,
        Ret::AllocateList,
    ),
    sig(OpId::Concat, 1, None, NumericArgs::None, fixed(Ty::Str)),
    sig(OpId::Reverse, 2, Some(2), NumericArgs::None, Ret::ListStr),
    sig(OpId::Mutual, 2, Some(2), NumericArgs::None, Ret::ListStr),
    sig(OpId::Common, 3, Some(3), NumericArgs::None, Ret::ListStr),
    sig(OpId::Reachable, 3, Some(3), NumericArgs::None, Ret::ListStr),
    sig(
        OpId::OutDegree,
        2,
        Some(2),
        NumericArgs::None,
        fixed(Ty::Int),
    ),
    sig(
        OpId::InDegree,
        2,
        Some(2),
        NumericArgs::None,
        fixed(Ty::Int),
    ),
    sig(
        OpId::Distance,
        3,
        Some(3),
        NumericArgs::None,
        fixed(Ty::Int),
    ),
    sig(
        OpId::Symmetrize,
        1,
        Some(1),
        NumericArgs::None,
        fixed(Ty::Graph),
    ),
    sig(
        OpId::Transpose,
        1,
        Some(1),
        NumericArgs::None,
        fixed(Ty::Graph),
    ),
    sig(OpId::Merge, 2, Some(2), NumericArgs::None, fixed(Ty::Graph)),
    sig(
        OpId::Intersect,
        2,
        Some(2),
        NumericArgs::None,
        fixed(Ty::Graph),
    ),
    sig(
        OpId::Subtract,
        2,
        Some(2),
        NumericArgs::None,
        fixed(Ty::Graph),
    ),
    sig(
        OpId::Rewire,
        3,
        Some(3),
        NumericArgs::None,
        fixed(Ty::Graph),
    ),
    sig(
        OpId::ConnectByProb,
        3,
        Some(3),
        NumericArgs::None,
        fixed(Ty::Graph),
    ),
];

fn arity_err(
    report: bool,
    name: &str,
    n: usize,
    min: usize,
    max: Option<usize>,
    loc: &str,
    errors: &mut Vec<String>,
) {
    if !report || (n >= min && max.is_none_or(|m| n <= m)) {
        return;
    }
    let exp = match max {
        Some(m) if m == min => format!("{min}"),
        Some(m) => format!("{min}..={m}"),
        None => format!(">={min}"),
    };
    errors.push(format!(
        "{loc}: 函数 `{name}` 期望 {exp} 个参数，实际传了 {n} 个"
    ));
}

#[allow(clippy::too_many_arguments)]
fn check_builtin_call(
    name: &str,
    op: Option<OpId>,
    arg_tys: &[Ty],
    env: &TypeEnv,
    loc: &str,
    report: bool,
    errors: &mut Vec<String>,
) -> Ty {
    let n = arg_tys.len();
    let Some(op) = op else {
        return check_unknown_call(name, n, env, loc, report, errors);
    };
    let Some(sig) = SIGS.iter().find(|s| s.op == op) else {
        return Ty::Unknown;
    };
    arity_err(report, name, n, sig.min, sig.max, loc, errors);
    if report {
        check_numeric_args(sig.numeric, name, arg_tys, loc, errors);
    }
    match sig.ret.clone() {
        Ret::Fixed(ty) => ty.clone(),
        Ret::MaybeInt => Ty::nullable(Ty::Int),
        Ret::MaybeFloat => Ty::nullable(Ty::Float),
        Ret::MaybeBool => Ty::nullable(Ty::Bool),
        Ret::ListStr => Ty::List(Box::new(Ty::Str)),
        Ret::SameAsArg0 => arg_tys
            .first()
            .cloned()
            .unwrap_or(Ty::List(Box::new(Ty::Unknown))),
        Ret::FilterList => Ty::List(Box::new(
            arg_tys.first().cloned().map_or(Ty::Unknown, list_elem),
        )),
        Ret::FindNullable => Ty::nullable(
            arg_tys.first().cloned().map_or(Ty::Unknown, list_elem),
        ),
        Ret::ChooseNullable => {
            if arg_tys.len() >= 2 {
                arg_tys
                    .first()
                    .cloned()
                    .unwrap_or(Ty::List(Box::new(Ty::Unknown)))
            } else {
                match arg_tys.first() {
                    Some(Ty::List(e)) => Ty::nullable(*e.clone()),
                    _ => Ty::Unknown,
                }
            }
        }
        Ret::AllocateList => Ty::List(Box::new(allocate_elem(arg_tys.get(1)))),
        Ret::DefaultJoin => match (arg_tys.first(), arg_tys.get(1)) {
            (Some(a), Some(b)) => Ty::join(a.non_null(), b.clone()),
            _ => Ty::Unknown,
        },
    }
}

// Report unknown callees: a user function checks its arity, anything else gets a misspelling hint.
fn check_unknown_call(
    name: &str,
    n: usize,
    env: &TypeEnv,
    loc: &str,
    report: bool,
    errors: &mut Vec<String>,
) -> Ty {
    if let Some(params) = env.func_params.get(name) {
        arity_err(
            report,
            name,
            n,
            params.len(),
            Some(params.len()),
            loc,
            errors,
        );
        return Ty::Unknown;
    }
    if report {
        let mut candidates: Vec<&str> = Vec::new();
        for k in keyword::OPERATORS
            .iter()
            .chain(keyword::GRAPH_OPS.iter())
            .chain(keyword::QUERY_FUNCS.iter())
        {
            candidates.extend(k.aliases());
        }
        let hint = closest_match(name, &candidates)
            .map(|s| format!("（你是不是想写 `{s}`？）"))
            .unwrap_or_default();
        errors.push(format!("{loc}: 未知函数 `{name}`{hint}"));
    }
    Ty::Unknown
}

fn check_numeric_args(
    kind: NumericArgs,
    name: &str,
    arg_tys: &[Ty],
    loc: &str,
    errors: &mut Vec<String>,
) {
    let mut check = |idx: usize, side: String| {
        if let Some(t) = arg_tys.get(idx) {
            check_numeric_operand(loc, &side, t, errors);
        }
    };
    match kind {
        NumericArgs::None => {}
        NumericArgs::All => {
            for idx in 0..arg_tys.len() {
                check(idx, format!("`{name}` 第 {} 个参数", idx + 1));
            }
        }
        NumericArgs::First => {
            let side = if arg_tys.len() == 1 {
                format!("`{name}` 参数")
            } else {
                format!("`{name}` 第 1 个参数")
            };
            check(0, side);
        }
        NumericArgs::Second => check(1, format!("`{name}` 第 2 个参数")),
    }
}

// Extend locals with a filter/find item's fields so positional predicates type-check against the entry.
fn filter_locals(
    name: &str,
    args: &[CallArg],
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
) -> Option<BTreeMap<String, Ty>> {
    match keyword::resolve_op(name) {
        Some(OpId::Filter | OpId::Find) => {}
        _ => return None,
    }
    let CallArg::Expr(Expr::Path(p)) = args.first()? else {
        return None;
    };
    let fields = if p.root == Root::Roles && p.segs.is_empty() {
        env.role_fields.clone()
    } else {
        match elem_of_path(p, env, locals) {
            Ty::Record(fields) => fields,
            _ => return None,
        }
    };
    let mut scope = locals.clone();
    scope.extend(fields);
    Some(scope)
}

// Element type of a query function's list argument, `Unknown` when it is not shaped as a list.
fn list_elem(ty: Ty) -> Ty {
    match ty {
        Ty::List(elem) => *elem,
        _ => Ty::Unknown,
    }
}

// Element type of an `allocate` weight map: group keys guess the item type.
fn allocate_elem(arg: Option<&Ty>) -> Ty {
    match arg {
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
    }
}
