// Walking typed step trees twice: first to accumulate writes into the environment, then to verify.
use std::collections::BTreeMap;

use crate::score::ast::step;
use crate::score::schema::{CallTarget, Step};
use crate::score::syntax::expr::Expr;
use crate::score::syntax::path::Path;

use super::env::TypeEnv;
use super::infer::{infer_expr, infer_source_elem};
use super::narrowing::apply_narrowing;
use super::path::lookup_path;
use super::value::infer_data_val;
use super::Ty;

struct Branches {
    then: BTreeMap<String, Ty>,
    elif: Vec<BTreeMap<String, Ty>>,
    else_: BTreeMap<String, Ty>,
    body: BTreeMap<String, Ty>,
}

fn bind_set_target(
    env: &mut TypeEnv,
    locals: &mut BTreeMap<String, Ty>,
    collect: bool,
    loc: &str,
    target: &Path,
    ty: Ty,
    errors: &mut Vec<String>,
) {
    if let Some(name) = target.as_local() {
        locals.insert(name.to_string(), ty);
    } else if collect {
        env.record_write(target, ty);
    } else if env.is_ranged_path(target) {
        check_ranged_value(loc, target, &ty, errors);
    }
}

fn loop_locals(
    locals: &BTreeMap<String, Ty>,
    bind: Option<&String>,
    elem: Ty,
) -> BTreeMap<String, Ty> {
    let mut sub = locals.clone();
    sub.insert("序号".to_string(), Ty::Int);
    if let Some(b) = bind {
        sub.insert(
            crate::score::syntax::lexicon::normalize_bind(b).to_string(),
            elem,
        );
    }
    sub
}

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
                step::Branch::Body | step::Branch::Picked | step::Branch::Rest => {
                    branches.body.clone()
                }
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
            let ty = infer_expr(&s.表达式, env, locals, report_loc, errors);
            if s.目标.len() <= 1 {
                if let Some(target) = s.目标.first() {
                    bind_set_target(env, locals, collect, loc, target, ty, errors);
                }
            } else {
                let elem = match &ty {
                    Ty::List(inner) => (**inner).clone(),
                    _ => Ty::Unknown,
                };
                for target in &s.目标 {
                    bind_set_target(env, locals, collect, loc, target, elem.clone(), errors);
                }
            }
        }
        Step::加入(s) if collect => {
            let elem = infer_data_val(&s.值, env, locals, errors);
            if let Some(name) = s.目标.as_local() {
                if let Some(Ty::List(inner)) = locals.get_mut(name) {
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
                    .map(|(k, v)| (k.clone(), infer_data_val(v, env, locals, errors)))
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
        Step::抽卡(s) => {
            let elem = infer_source_elem(&s.来源, env, locals, report_loc, errors);
            if !collect {
                if let Some(cnt) = &s.数量 {
                    let _ = infer_expr(cnt, env, locals, loc, errors);
                }
            }
            let bind = s.记为.clone().unwrap_or_else(|| "项".to_string());
            branches.body = loop_locals(&same, Some(&bind), elem);
        }
        Step::唤醒(w) if !collect => {
            let _ = infer_source_elem(&w.对象, env, locals, loc, errors);
        }
        Step::探针(p) if !collect => {
            let _ = infer_source_elem(&p.对象, env, locals, loc, errors);
        }
        Step::重复(s) => {
            if !collect {
                let _ = infer_expr(&s.次数, env, locals, loc, errors);
            }
            branches.body = loop_locals(&same, None, Ty::Unknown);
        }
        Step::如果(s) if !collect => {
            let mut neg = same.clone();
            let _ = infer_expr(&s.条件, env, locals, loc, errors);
            let (mut t, mut e) = (neg.clone(), neg.clone());
            apply_narrowing(&s.条件, env, &mut t, &mut e);
            branches.then = t;
            neg = e;
            branches.elif.reserve(s.否则如果.len());
            for (i, arm) in s.否则如果.iter().enumerate() {
                let arm_loc = format!("{loc}.否则如果[{i}]");
                let _ = infer_expr(&arm.条件, env, &neg, &arm_loc, errors);
                let (mut t, mut e) = (neg.clone(), neg.clone());
                apply_narrowing(&arm.条件, env, &mut t, &mut e);
                branches.elif.push(t);
                neg = e;
            }
            branches.else_ = neg;
        }
        Step::移除(s) if !collect => {
            if let Some(cond) = &s.条件 {
                let elem = match lookup_path(&s.目标, env, locals) {
                    Ty::List(e) => *e,
                    _ => Ty::Unknown,
                };
                let mut sub = locals.clone();
                sub.insert("项".to_string(), elem);
                let _ = infer_expr(cond, env, &sub, loc, errors);
            }
        }
        Step::调用(CallTarget::Func { name, args }) if !collect => {
            let call = Expr::Call {
                name: name.clone(),
                args: args.clone(),
            };
            let _ = infer_expr(&call, env, locals, loc, errors);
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
        Step::加入(s) if !s.目标.is_local() && env.is_ranged_path(&s.目标) => {
            errors.push(format!(
                "{loc}: 字段 `{}` 声明了 `范围`，不能加入列表元素",
                s.目标
            ));
        }
        Step::移除(s) if !s.目标.is_local() && env.is_ranged_path(&s.目标) => {
            errors.push(format!(
                "{loc}: 字段 `{}` 声明了 `范围`，不能移除列表元素",
                s.目标
            ));
        }
        _ => {}
    }
}

fn check_ranged_value(loc: &str, target: &Path, ty: &Ty, errors: &mut Vec<String>) {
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
