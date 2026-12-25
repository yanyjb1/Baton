// Walking step trees twice: first to accumulate writes into the environment, then to verify with it.
use std::collections::BTreeMap;

use crate::score::ast::step;
use crate::score::schema::{Cond, Step};
use crate::score::syntax::expr::{parse_call, parse_expr};
use crate::score::syntax::path::is_local;

use super::env::TypeEnv;
use super::infer::{infer_expr, infer_source_elem};
use super::narrowing::apply_narrowing;
use super::path::lookup_path;
use super::value::infer_data_json_env;
use super::Ty;

// Locals each nested branch block runs under; unused branches mirror the current locals.
struct Branches {
    then: BTreeMap<String, Ty>,
    elif: Vec<BTreeMap<String, Ty>>,
    else_: BTreeMap<String, Ty>,
    body: BTreeMap<String, Ty>,
}

fn infer_set_rhs(
    expr: &str,
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    loc: &str,
    errors: &mut Vec<String>,
) -> Ty {
    parse_expr(expr)
        .map(|ast| infer_expr(&ast, env, locals, loc, errors))
        .unwrap_or(Ty::Unknown)
}

// Bind one assignment target from a set: local, recorded field write, or ranged-field value check.
fn bind_set_target(
    env: &mut TypeEnv,
    locals: &mut BTreeMap<String, Ty>,
    collect: bool,
    loc: &str,
    target: &str,
    ty: Ty,
    errors: &mut Vec<String>,
) {
    if is_local(target) {
        locals.insert(target.to_string(), ty);
    } else if collect {
        env.record_write(target, ty);
    } else if env.is_ranged_path(target) {
        check_ranged_value(loc, target, &ty, errors);
    }
}

// Bind `序号` plus an optional loop variable into a copy of the current locals.
fn loop_locals(
    locals: &BTreeMap<String, Ty>,
    bind: Option<&String>,
    elem: Ty,
) -> BTreeMap<String, Ty> {
    let mut sub = locals.clone();
    sub.insert("序号".to_string(), Ty::Int);
    if let Some(b) = bind {
        sub.insert(b.clone(), elem);
    }
    sub
}

// `collect` selects the env-accumulating first pass; otherwise the verification pass runs.
fn walk(
    env: &mut TypeEnv,
    collect: bool,
    ctx: &str,
    steps: &[Step],
    locals: &mut BTreeMap<String, Ty>,
    errors: &mut Vec<String>,
) {
    for (i, step) in steps.iter().enumerate() {
        let loc = format!("{ctx}[{i}]");
        let branches = visit_step(env, collect, step, &loc, locals, errors);
        for (branch, kids) in step::children(step) {
            let mut sub = match branch {
                step::Branch::Then => branches.then.clone(),
                step::Branch::ElseIf(idx) => branches.elif.get(idx).cloned().unwrap_or_default(),
                step::Branch::Else => branches.else_.clone(),
                step::Branch::Body => branches.body.clone(),
            };
            walk(
                env,
                collect,
                &format!("{loc}.{}", branch.loc()),
                kids,
                &mut sub,
                errors,
            );
        }
    }
}

// Type one step in place and return the locals for its nested blocks.
fn visit_step(
    env: &mut TypeEnv,
    collect: bool,
    step: &Step,
    loc: &str,
    locals: &mut BTreeMap<String, Ty>,
    errors: &mut Vec<String>,
) -> Branches {
    let same = locals.clone();
    let report_loc = if collect { "" } else { loc };
    let mut branches = Branches {
        then: same.clone(),
        elif: Vec::new(),
        else_: same.clone(),
        body: same.clone(),
    };
    match step {
        Step::设(s) => {
            let expr = s.算.as_deref().unwrap_or("null");
            let ty = infer_set_rhs(expr, env, locals, report_loc, errors);
            let targets = crate::score::syntax::expr::parse_specs(&s.目标);
            if targets.len() <= 1 {
                let target = targets.first().map(String::as_str).unwrap_or(&s.目标);
                bind_set_target(env, locals, collect, loc, target, ty, errors);
            } else {
                let elem = match &ty {
                    Ty::List(inner) => (**inner).clone(),
                    _ => Ty::Unknown,
                };
                for target in &targets {
                    bind_set_target(env, locals, collect, loc, target, elem.clone(), errors);
                }
            }
        }
        Step::加入(s) if collect => {
            let elem = infer_data_json_env(&s.值, env, locals, errors);
            if is_local(&s.目标) {
                if let Some(Ty::List(inner)) = locals.get_mut(&s.目标) {
                    if matches!(**inner, Ty::Unknown) {
                        *inner = Box::new(elem);
                    } else if !matches!(elem, Ty::Unknown) {
                        *inner = Box::new(Ty::join((**inner).clone(), elem));
                    }
                }
            } else {
                env.record_push(&s.目标, elem);
            }
        }
        Step::新建(s) => {
            if collect {
                let fields: BTreeMap<String, Ty> = s
                    .字段
                    .iter()
                    .map(|(k, v)| (k.clone(), infer_data_json_env(v, env, locals, errors)))
                    .collect();
                env.record_new(&s.集合, &fields);
            }
            if let Some(bind) = &s.记为 {
                locals.insert(bind.clone(), Ty::Str);
            }
        }
        Step::遍历(s) => {
            let elem = infer_source_elem(&s.来源, env, locals, report_loc, errors);
            branches.body = loop_locals(&same, s.记为.as_ref(), elem);
        }
        Step::唤醒(w) if !collect => {
            let _ = infer_source_elem(&w.对象, env, locals, loc, errors);
        }
        Step::探针(p) if !collect => {
            let _ = infer_source_elem(&p.对象, env, locals, loc, errors);
        }
        Step::重复(_) => {
            branches.body = loop_locals(&same, None, Ty::Unknown);
        }
        Step::如果(s) if !collect => {
            let mut neg = same.clone();
            if let Cond::Expr(expr_str) = &s.条件 {
                if let Ok(ast) = parse_expr(expr_str) {
                    let _ = infer_expr(&ast, env, locals, loc, errors);
                    let (mut t, mut e) = (neg.clone(), neg.clone());
                    apply_narrowing(&ast, env, &mut t, &mut e);
                    branches.then = t;
                    neg = e;
                }
            }
            branches.elif.reserve(s.否则如果.len());
            for (i, arm) in s.否则如果.iter().enumerate() {
                let mut arm_then = neg.clone();
                if let Cond::Expr(expr_str) = &arm.条件 {
                    if let Ok(ast) = parse_expr(expr_str) {
                        let arm_loc = format!("{loc}.否则如果[{i}]");
                        let _ = infer_expr(&ast, env, &neg, &arm_loc, errors);
                        let (mut t, mut e) = (neg.clone(), neg.clone());
                        apply_narrowing(&ast, env, &mut t, &mut e);
                        arm_then = t;
                        neg = e;
                    }
                }
                branches.elif.push(arm_then);
            }
            branches.else_ = neg;
        }
        Step::移除(s) if !collect => {
            if let Some(Cond::Expr(expr_str)) = &s.条件 {
                if let Ok(ast) = parse_expr(expr_str) {
                    let elem = match lookup_path(&s.目标, env, locals) {
                        Ty::List(e) => *e,
                        _ => Ty::Unknown,
                    };
                    let mut sub = locals.clone();
                    sub.insert("项".to_string(), elem);
                    let _ = infer_expr(&ast, env, &sub, loc, errors);
                }
            }
        }
        Step::调用(target) if !collect => {
            if parse_call(target).ok().flatten().is_some() {
                if let Ok(ast) = parse_expr(target) {
                    let _ = infer_expr(&ast, env, locals, loc, errors);
                }
            }
        }
        _ => {}
    }
    if !collect {
        check_ranged_push_remove(step, env, loc, errors);
    }
    branches
}

fn check_ranged_push_remove(step: &Step, env: &TypeEnv, loc: &str, errors: &mut Vec<String>) {
    match step {
        Step::加入(s) if !is_local(&s.目标) && env.is_ranged_path(&s.目标) => {
            errors.push(format!(
                "{loc}: 字段 `{}` 声明了 `范围`，不能加入列表元素",
                s.目标
            ));
        }
        Step::移除(s) if !is_local(&s.目标) && env.is_ranged_path(&s.目标) => {
            errors.push(format!(
                "{loc}: 字段 `{}` 声明了 `范围`，不能移除列表元素",
                s.目标
            ));
        }
        _ => {}
    }
}

fn check_ranged_value(loc: &str, target: &str, ty: &Ty, errors: &mut Vec<String>) {
    if !matches!(ty, Ty::Unknown | Ty::Int | Ty::Float) {
        errors.push(format!(
            "{loc}: 字段 `{target}` 声明了 `范围`，只能写入数字，实际为 `{}`",
            ty.display()
        ));
    }
}

pub(super) fn collect_env_steps(
    steps: &[Step],
    env: &mut TypeEnv,
    locals: &mut BTreeMap<String, Ty>,
    errors: &mut Vec<String>,
) {
    walk(env, true, "", steps, locals, errors);
}

pub(super) fn check_steps_types(
    ctx: &str,
    steps: &[Step],
    env: &TypeEnv,
    locals: &mut BTreeMap<String, Ty>,
    errors: &mut Vec<String>,
) {
    let mut scratch = env.clone();
    walk(&mut scratch, false, ctx, steps, locals, errors);
}
