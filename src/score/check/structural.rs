// Structural validation over the typed Score AST: step rules, cycles, RNG placement, plus type report.
use std::collections::BTreeSet;

use serde_json::Value;

use crate::score::ast::step;
use crate::score::check::types::{typecheck_score, TypeReport};
use crate::score::schema::{
    parse_field_decl, parse_reset_trigger, CallTarget, ResetTrigger, Score, Step,
};
use crate::score::syntax::expr::{collect_expr_calls, Expr};
use crate::score::syntax::lexicon as keyword;

// Structural plus type validation in one pass, returning the type report for callers that print it.
pub fn check_score_full(score: &Score) -> (Vec<String>, TypeReport) {
    let mut errors = check_score(score);
    let report = typecheck_score(score);
    errors.extend(report.errors.iter().cloned());
    (errors, report)
}

// Validate a parsed `.score.yml` statically before running.
pub fn check_score(score: &Score) -> Vec<String> {
    let mut errors = Vec::new();

    if score.outline.is_empty() {
        errors.push("缺少必需的大纲入口（大纲 / outline / movement 不能为空）".to_string());
    }

    for (section, map) in [
        ("角色", &score.role),
        ("回合", &score.round),
        ("物", &score.objects),
    ] {
        for (field, val) in map {
            let Some(decl) = parse_field_decl(val) else {
                continue;
            };
            let decl = match decl {
                Ok(parsed) => parsed,
                Err(msg) => {
                    errors.push(format!("{section}.{field} 声明无效：{msg}"));
                    continue;
                }
            };
            if decl.range.is_some() && !matches!(decl.default, Value::Null | Value::Number(_)) {
                errors.push(format!(
                    "{section}.{field} 声明了 `范围`，但 `默认` 不是数字或 null"
                ));
            }
            if let Some(on) = decl.reset {
                let Some(trigger) = parse_reset_trigger(on) else {
                    errors.push(format!(
                        "{section}.{field}.重置 取值 `{on}` 无效：仅支持 `唤醒`、`推进回合`、`取用` 或 `回合.<字段>` / `物.<字段>` / `角色.<字段>`"
                    ));
                    continue;
                };
                if let ResetTrigger::Field {
                    section: target,
                    field: target_field,
                } = &trigger
                {
                    let declared = score
                        .section_map(target)
                        .is_some_and(|m| m.contains_key(target_field));
                    if !declared {
                        errors.push(format!(
                            "{section}.{field}.重置 引用了未声明的 {target}.{target_field}"
                        ));
                    }
                }
            }
        }
    }

    // Every `{{动作.x}}` a template advertises must resolve to a declared action; templates cannot use RNG.
    for (tpl_name, tpl) in &score.templates {
        for act_name in tpl.唱词.action_refs() {
            if !score.actions.contains_key(&act_name) {
                errors.push(format!(
                    "模板 `{tpl_name}` 引用了不存在的动作 `动作.{act_name}`"
                ));
            }
        }
        let tpl_loc = format!("模板 `{tpl_name}`");
        tpl.唱词
            .visit_exprs(&mut |e| check_rng_ops(&tpl_loc, e, &mut errors));
    }

    for (func_name, func) in &score.funcs {
        let ctx = format!("函数.{func_name}");
        let mut seen = BTreeSet::new();
        for p in &func.参数 {
            if p.trim().is_empty() {
                errors.push(format!("函数 `{func_name}` 的参数名不能为空"));
            } else if !seen.insert(p.as_str()) {
                errors.push(format!("函数 `{func_name}` 的参数 `{p}` 重复"));
            }
        }
        check_steps(&ctx, &func.步骤, score, &mut errors);
        check_func_no_suspend(&ctx, &func.步骤, &mut errors);
    }
    check_func_cycles(score, &mut errors);

    for (act_name, act) in &score.actions {
        if act.格式.trim().is_empty() {
            errors.push(format!("动作 `{act_name}` 的 `格式` 不能为空"));
        }
        check_steps(&format!("动作.{act_name}"), &act.执行, score, &mut errors);
    }

    for (seg_name, steps) in &score.segments {
        check_steps(&format!("流程.{seg_name}"), steps, score, &mut errors);
    }
    check_segment_cycles(score, &mut errors);

    check_steps("大纲", &score.outline, score, &mut errors);

    errors
}

fn check_steps(ctx: &str, steps: &[Step], score: &Score, errors: &mut Vec<String>) {
    step::walk(steps, ctx, &mut |step, loc| {
        step::visit_inline_exprs(step, &mut |e| check_rng_ops(loc, e, errors));
        match step {
            Step::新建(s) if s.集合.trim().is_empty() => {
                errors.push(format!("{loc}: `新建.集合` 不能为空"));
            }
            Step::调用(target) => match target {
                CallTarget::Func { name, args } => match score.funcs.get(name) {
                    None => errors.push(format!("{loc}: 调用了不存在的函数 `{name}`")),
                    Some(spec) if spec.参数.len() != args.len() => errors.push(format!(
                        "{loc}: 函数 `{name}` 期望 {} 个参数，实际传了 {} 个",
                        spec.参数.len(),
                        args.len()
                    )),
                    Some(_) => {}
                },
                CallTarget::Segment(name) => {
                    if !score.segments.contains_key(name) {
                        errors.push(format!("{loc}: 调用了不存在的流程 `{name}`"));
                    }
                }
            },
            Step::唤醒(w) => {
                if !score.templates.contains_key(&w.模板) {
                    errors.push(format!("{loc}: 唤醒引用了不存在的模板 `{}`", w.模板));
                }
                for act in &w.结算顺序 {
                    if !score.actions.contains_key(act) {
                        errors.push(format!("{loc}: 结算顺序引用了不存在的动作 `{act}`"));
                    }
                }
            }
            Step::说(s) => {
                if s.对象.is_empty() {
                    errors.push(format!("{loc}: `说.对象` 不能为空"));
                }
                if s.内容.is_empty() {
                    errors.push(format!("{loc}: `说.内容` 不能为空"));
                }
            }
            Step::探针(p) if p.次数 == 0 => {
                errors.push(format!("{loc}: `探针.次数` 必须 >= 1"));
            }
            Step::重问(s) if s.角色.is_empty() => {
                errors.push(format!("{loc}: `重问.角色` 不能为空"));
            }
            _ => {}
        }
    });
}

// Report every RNG operator called inside a read-only expression position.
fn check_rng_ops(loc: &str, expr: &Expr, errors: &mut Vec<String>) {
    let mut calls = Vec::new();
    collect_expr_calls(expr, &mut calls);
    for func in calls {
        if keyword::is_rng_op(&func) {
            errors.push(format!(
                "{loc}: 随机算子 `{func}(...)` 只能写在 `设` / `如果` / 集合来源里，此处不会推进随机种子"
            ));
        }
    }
}

fn check_func_no_suspend(ctx: &str, steps: &[Step], errors: &mut Vec<String>) {
    step::walk(steps, ctx, &mut |step, loc| match step {
        Step::唤醒(_)
        | Step::说(_)
        | Step::探针(_)
        | Step::推进回合(_)
        | Step::重问(_)
        | Step::结束(_) => {
            errors.push(format!("{loc}: 函数内禁止使用挂起或结束步骤"));
        }
        Step::调用(CallTarget::Segment(target)) => {
            errors.push(format!(
                "{loc}: 函数内不能调用流程 `{target}`，只能调用其他函数"
            ));
        }
        _ => {}
    });
}

fn collect_step_calls(steps: &[Step]) -> Vec<String> {
    let mut out = Vec::new();
    step::walk(steps, "", &mut |step, _| match step {
        Step::调用(CallTarget::Func { name, args }) => {
            out.push(name.clone());
            args.iter().for_each(|a| collect_expr_calls(a.expr(), &mut out));
        }
        Step::调用(CallTarget::Segment(name)) => out.push(name.clone()),
        Step::设(s) => collect_expr_calls(&s.表达式, &mut out),
        Step::如果(s) => {
            collect_expr_calls(&s.条件, &mut out);
            for arm in &s.否则如果 {
                collect_expr_calls(&arm.条件, &mut out);
            }
        }
        Step::抽卡(s) => {
            collect_expr_calls(&s.来源, &mut out);
            if let Some(cnt) = &s.数量 {
                collect_expr_calls(cnt, &mut out);
            }
        }
        _ => {}
    });
    out
}

fn find_cycles(
    names: impl Iterator<Item = String>,
    callees: impl Fn(&str) -> Vec<String>,
) -> Vec<String> {
    let mut cyclic = Vec::new();
    for name in names {
        let mut stack = BTreeSet::new();
        let mut visited = BTreeSet::new();
        if dfs_cycle(&name, &callees, &mut stack, &mut visited) {
            cyclic.push(name);
        }
    }
    cyclic
}

fn dfs_cycle(
    name: &str,
    callees: &impl Fn(&str) -> Vec<String>,
    stack: &mut BTreeSet<String>,
    visited: &mut BTreeSet<String>,
) -> bool {
    if stack.contains(name) {
        return true;
    }
    if visited.contains(name) {
        return false;
    }
    visited.insert(name.to_string());
    stack.insert(name.to_string());
    for callee in callees(name) {
        if dfs_cycle(&callee, callees, stack, visited) {
            return true;
        }
    }
    stack.remove(name);
    false
}

fn check_func_cycles(score: &Score, errors: &mut Vec<String>) {
    let cyclic = find_cycles(score.funcs.keys().cloned(), |name| {
        let Some(func) = score.funcs.get(name) else {
            return Vec::new();
        };
        let mut callees = collect_step_calls(&func.步骤);
        if let Some(ret) = &func.返回 {
            collect_expr_calls(ret, &mut callees);
        }
        callees
    });
    for name in cyclic {
        errors.push(format!("函数 `{name}` 存在递归调用，禁止递归"));
    }
}

fn check_segment_cycles(score: &Score, errors: &mut Vec<String>) {
    let cyclic = find_cycles(score.segments.keys().cloned(), |name| {
        score
            .segments
            .get(name)
            .map(|steps| collect_step_calls(steps))
            .unwrap_or_default()
    });
    for name in cyclic {
        errors.push(format!("流程 `{name}` 存在递归调用，禁止递归"));
    }
}
