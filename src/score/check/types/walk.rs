// Walking step trees twice: first to accumulate writes into the environment, then to verify with it.
use std::collections::BTreeMap;

use crate::score::schema::{Cond, Step};

use super::env::TypeEnv;
use super::infer::{infer_expr, infer_source_elem};
use super::narrowing::apply_narrowing;
use super::path::lookup_path;
use super::value::infer_data_json_env;
use super::Ty;

pub(super) fn collect_env_steps(
    steps: &[Step],
    env: &mut TypeEnv,
    locals: &mut BTreeMap<String, Ty>,
    errors: &mut Vec<String>,
) {
    for step in steps {
        match step {
            Step::设(s) => {
                let ty = if let Some(expr) = &s.算 {
                    crate::score::syntax::expr::parse_expr(expr)
                        .map(|e| infer_expr(&e, env, locals, "", errors))
                        .unwrap_or(Ty::Unknown)
                } else {
                    s.值
                        .as_ref()
                        .map(|v| infer_data_json_env(v, env, locals, errors))
                        .unwrap_or(Ty::Null)
                };
                if !s.目标.contains('.') && !s.目标.contains('[') {
                    locals.insert(s.目标.clone(), ty);
                } else {
                    env.record_write(&s.目标, ty);
                }
            }
            Step::加入(s) => {
                let elem = infer_data_json_env(&s.值, env, locals, errors);
                if !s.目标.contains('.') && !s.目标.contains('[') {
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
                let mut fields = BTreeMap::new();
                for (k, v) in &s.字段 {
                    fields.insert(k.clone(), infer_data_json_env(v, env, locals, errors));
                }
                env.record_new(&s.集合, &fields);
                if let Some(bind) = &s.记为 {
                    locals.insert(bind.clone(), Ty::Str);
                }
            }
            Step::遍历(s) => {
                let elem = infer_source_elem(&s.来源, env, locals, "", errors);
                let mut sub = locals.clone();
                sub.insert("序号".to_string(), Ty::Int);
                if let Some(bind) = &s.记为 {
                    sub.insert(bind.clone(), elem);
                }
                collect_env_steps(&s.步骤, env, &mut sub, errors);
            }
            Step::重复(s) => {
                let mut sub = locals.clone();
                sub.insert("序号".to_string(), Ty::Int);
                collect_env_steps(&s.步骤, env, &mut sub, errors);
            }
            Step::如果(s) => {
                collect_env_steps(&s.那么, env, &mut locals.clone(), errors);
                collect_env_steps(&s.否则, env, &mut locals.clone(), errors);
            }
            _ => {}
        }
    }
}

pub(super) fn check_steps_types(
    ctx: &str,
    steps: &[Step],
    env: &TypeEnv,
    locals: &mut BTreeMap<String, Ty>,
    errors: &mut Vec<String>,
) {
    for (i, step) in steps.iter().enumerate() {
        let loc = format!("{ctx}[{i}]");
        match step {
            Step::设(s) => {
                let rhs_ty = if let Some(expr) = &s.算 {
                    match crate::score::syntax::expr::parse_expr(expr) {
                        Ok(ast) => infer_expr(&ast, env, locals, &loc, errors),
                        Err(_) => Ty::Unknown,
                    }
                } else {
                    s.值
                        .as_ref()
                        .map(|v| infer_data_json_env(v, env, locals, errors))
                        .unwrap_or(Ty::Null)
                };
                if !s.目标.contains('.') && !s.目标.contains('[') {
                    locals.insert(s.目标.clone(), rhs_ty);
                }
            }
            Step::如果(s) => {
                let (mut then_locals, mut else_locals) = (locals.clone(), locals.clone());
                if let Cond::Expr(expr_str) = &s.条件 {
                    if let Ok(ast) = crate::score::syntax::expr::parse_expr(expr_str) {
                        let _ = infer_expr(&ast, env, locals, &loc, errors);
                        apply_narrowing(&ast, env, &mut then_locals, &mut else_locals);
                    }
                }
                check_steps_types(
                    &format!("{loc}.那么"),
                    &s.那么,
                    env,
                    &mut then_locals,
                    errors,
                );
                check_steps_types(
                    &format!("{loc}.否则"),
                    &s.否则,
                    env,
                    &mut else_locals,
                    errors,
                );
            }
            Step::移除(s) => {
                if let Some(Cond::Expr(expr_str)) = &s.条件 {
                    if let Ok(ast) = crate::score::syntax::expr::parse_expr(expr_str) {
                        let elem = match lookup_path(&s.目标, env, locals) {
                            Ty::List(e) => *e,
                            _ => Ty::Unknown,
                        };
                        let mut sub = locals.clone();
                        sub.insert("项".to_string(), elem);
                        let _ = infer_expr(&ast, env, &sub, &loc, errors);
                    }
                }
            }
            Step::重复(s) => {
                let mut sub = locals.clone();
                sub.insert("序号".to_string(), Ty::Int);
                check_steps_types(&format!("{loc}.步骤"), &s.步骤, env, &mut sub, errors);
            }
            Step::遍历(s) => {
                let elem = infer_source_elem(&s.来源, env, locals, &loc, errors);
                let mut sub = locals.clone();
                sub.insert("序号".to_string(), Ty::Int);
                if let Some(bind) = &s.记为 {
                    sub.insert(bind.clone(), elem);
                }
                check_steps_types(&format!("{loc}.步骤"), &s.步骤, env, &mut sub, errors);
            }
            Step::新建(s) => {
                if let Some(bind) = &s.记为 {
                    locals.insert(bind.clone(), Ty::Str);
                }
            }
            Step::调用(target) => {
                let t = target.trim();
                if t.contains('(') && t.ends_with(')') {
                    if let Ok(ast) = crate::score::syntax::expr::parse_expr(t) {
                        let _ = infer_expr(&ast, env, locals, &loc, errors);
                    }
                }
            }
            _ => {}
        }
    }
}
