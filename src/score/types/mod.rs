// Static type inference and checking for `.score.yml`: split into the type lattice, environment, path
// navigation, expression inference, and the two-pass step walker that produces a `TypeReport`.
mod edit_distance;
mod env;
mod infer;
mod narrowing;
mod path;
mod report;
mod ty;
mod value;
mod walk;

use std::collections::BTreeMap;

pub use report::TypeReport;
pub use ty::Ty;

use crate::score::schema::Score;

use env::TypeEnv;
use walk::{check_steps_types, collect_env_steps};

pub fn typecheck_score(score: &Score) -> TypeReport {
    let (mut env, mut errors) = TypeEnv::from_score(score);

    // Multi-pass fixed-point inference so writes in one flow are visible in another.
    for _ in 0..4 {
        let mut dummy = Vec::new();
        collect_env_steps(&score.outline, &mut env, &mut BTreeMap::new(), &mut dummy);
        for steps in score.segments.values() {
            collect_env_steps(steps, &mut env, &mut BTreeMap::new(), &mut dummy);
        }
        for func in score.funcs.values() {
            let mut locals = BTreeMap::new();
            for p in &func.参数 {
                locals.insert(p.clone(), Ty::Unknown);
            }
            collect_env_steps(&func.步骤, &mut env, &mut locals, &mut dummy);
        }
        for (act_name, act) in &score.actions {
            let mut locals = env.action_slots.get(act_name).cloned().unwrap_or_default();
            locals.insert("role".to_string(), Ty::Str);
            collect_env_steps(&act.执行, &mut env, &mut locals, &mut dummy);
        }
    }

    // Verification pass with populated environment.
    check_steps_types(
        "大纲",
        &score.outline,
        &env,
        &mut BTreeMap::new(),
        &mut errors,
    );
    for (seg_name, steps) in &score.segments {
        check_steps_types(
            &format!("流程.{seg_name}"),
            steps,
            &env,
            &mut BTreeMap::new(),
            &mut errors,
        );
    }
    for (func_name, func) in &score.funcs {
        let mut locals = BTreeMap::new();
        for p in &func.参数 {
            locals.insert(p.clone(), Ty::Unknown);
        }
        check_steps_types(
            &format!("函数.{func_name}"),
            &func.步骤,
            &env,
            &mut locals,
            &mut errors,
        );
        if let Some(ret) = &func.返回 {
            if let Ok(ast) = crate::lang::core::parser::parse_expr(ret) {
                let _ = infer::infer_expr(
                    &ast,
                    &env,
                    &locals,
                    &format!("函数.{func_name}.返回"),
                    &mut errors,
                );
            }
        }
    }
    for (act_name, act) in &score.actions {
        let mut locals = env.action_slots.get(act_name).cloned().unwrap_or_default();
        locals.insert("role".to_string(), Ty::Str);
        check_steps_types(
            &format!("动作.{act_name}"),
            &act.执行,
            &env,
            &mut locals,
            &mut errors,
        );
    }

    TypeReport {
        errors,
        globals: env.to_globals(),
        action_slots: env.action_slots,
    }
}
