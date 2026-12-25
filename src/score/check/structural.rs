// Structural validation of a parsed `.score.yml`: step rules, template blocks, cycles, plus the type report.
use std::collections::BTreeSet;

use serde_json::Value;

use crate::score::ast::step;
use crate::score::check::types::{typecheck_score, TypeReport};
use crate::score::schema::{
    parse_field_decl, parse_reset_trigger, Cond, ResetTrigger, Score, Step,
};
use crate::score::syntax::brace;
use crate::score::syntax::expr::{collect_expr_calls, parse_call, parse_expr};
use crate::score::syntax::lexicon as keyword;
use crate::score::syntax::template;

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
            if decl.range.is_some() {
                let ok = match decl.default {
                    Value::Null => true,
                    Value::Number(_) => true,
                    _ => false,
                };
                if !ok {
                    errors.push(format!(
                        "{section}.{field} 声明了 `范围`，但 `默认` 不是数字或 null"
                    ));
                }
            }
            if let Some(on) = decl.reset {
                let Some(trigger) = parse_reset_trigger(on) else {
                    errors.push(format!(
                        "{section}.{field}.重置 取值 `{on}` 无效：仅支持 `唤醒`、`推进回合` 或 `回合.<字段>` / `物.<字段>` / `角色.<字段>`"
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

    // Every `{{动作.x}}` a template advertises must resolve to a declared action.
    for (tpl_name, tpl) in &score.templates {
        for act_name in brace::action_refs(&tpl.唱词) {
            if !score.actions.contains_key(&act_name) {
                errors.push(format!(
                    "模板 `{tpl_name}` 引用了不存在的动作 `动作.{act_name}`"
                ));
            }
        }
        check_template_blocks(tpl_name, &tpl.唱词, &mut errors);
        let tpl_loc = format!("模板 `{tpl_name}`");
        check_inline_string(&tpl_loc, &tpl.唱词, &mut errors);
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
        if let Some(ret) = &func.返回 {
            check_expr_str(&format!("{ctx}.返回"), ret, &mut errors);
        }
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
    step::walk(steps, ctx, &mut |step, loc| match step {
        Step::设(s) => {
            if s.值.is_none() && s.算.is_none() {
                errors.push(format!("{loc}: `设` 必须提供 `算` 或 `值`"));
            }
            if let Some(expr) = &s.算 {
                if let Err(e) = parse_expr(expr) {
                    errors.push(format!("{loc}: 算式 `{expr}` 语法错误: {e}"));
                }
            }
            if let Some(v) = &s.值 {
                check_inline_rng(loc, v, errors);
            }
        }
        Step::加入(s) => check_inline_rng(loc, &s.值, errors),
        Step::移除(s) => {
            if let Some(v) = &s.值 {
                check_inline_rng(loc, v, errors);
            }
            if let Some(cond) = &s.条件 {
                check_cond(loc, cond, errors);
            }
        }
        Step::记录(v) => check_inline_rng(loc, v, errors),
        Step::新建(s) => {
            if s.集合.trim().is_empty() {
                errors.push(format!("{loc}: `新建.集合` 不能为空"));
            }
            for v in s.字段.values() {
                check_inline_rng(loc, v, errors);
            }
        }
        Step::如果(s) => {
            check_cond(loc, &s.条件, errors);
            for (i, arm) in s.否则如果.iter().enumerate() {
                check_cond(&format!("{loc}.否则如果[{i}]"), &arm.条件, errors);
            }
        }
        Step::重复(s) => {
            check_inline_rng(loc, &s.次数, errors);
            if let Some(n) = s.次数.as_i64() {
                if n < 0 {
                    errors.push(format!("{loc}: `重复.次数` 不能为负数"));
                }
            }
        }
        Step::调用(target) => check_call_target(loc, target, score, errors),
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
            check_inline_string(loc, &s.对象, errors);
            check_inline_string(loc, &s.内容, errors);
            if s.对象.trim().is_empty() {
                errors.push(format!("{loc}: `说.对象` 不能为空"));
            }
            if s.内容.trim().is_empty() {
                errors.push(format!("{loc}: `说.内容` 不能为空"));
            }
        }
        Step::探针(p) => {
            check_inline_string(loc, &p.话术, errors);
            if p.次数 == 0 {
                errors.push(format!("{loc}: `探针.次数` 必须 >= 1"));
            }
        }
        Step::重问(s) => {
            if s.角色.trim().is_empty() {
                errors.push(format!("{loc}: `重问.角色` 不能为空"));
            }
        }
        Step::遍历(_) | Step::推进回合(_) | Step::结束(_) => {}
    });
}

fn check_call_target(loc: &str, target: &str, score: &Score, errors: &mut Vec<String>) {
    let Ok(called) = parse_call(target) else {
        return;
    };
    if let Some((fname, args)) = called {
        match score.funcs.get(&fname) {
            None => errors.push(format!("{loc}: 调用了不存在的函数 `{fname}`")),
            Some(spec) if spec.参数.len() != args.len() => errors.push(format!(
                "{loc}: 函数 `{fname}` 期望 {} 个参数，实际传了 {} 个",
                spec.参数.len(),
                args.len()
            )),
            Some(_) => {}
        }
    } else if !score.segments.contains_key(target) {
        errors.push(format!("{loc}: 调用了不存在的流程 `{target}`"));
    }
}

// Verify block tags balance so the renderer never hits an unclosed or mismatched 如果/遍历.
fn check_template_blocks(name: &str, body: &str, errors: &mut Vec<String>) {
    if let Err(e) = template::parse(body) {
        errors.push(format!("模板 `{name}`: {e}"));
    }
}

// Report every RNG operator called inside one expression string, using `loc` as the message prefix.
fn check_rng_ops(loc: &str, expr_str: &str, errors: &mut Vec<String>) {
    let Ok(ast) = parse_expr(expr_str) else {
        return;
    };
    let mut calls = Vec::new();
    collect_expr_calls(&ast, &mut calls);
    for func in calls {
        if keyword::is_rng_op(&func) {
            errors.push(format!(
                "{loc}: 随机算子 `{func}(...)` 只能写在 `设` 算式或集合来源里，此处不会推进随机种子"
            ));
        }
    }
}

fn check_cond(loc: &str, cond: &Cond, errors: &mut Vec<String>) {
    match cond {
        Cond::Prob { 概率 } => check_inline_rng(loc, 概率, errors),
        Cond::Expr(expr) => check_expr_str(loc, expr, errors),
    }
}

fn check_expr_str(loc: &str, expr_str: &str, errors: &mut Vec<String>) {
    match parse_expr(expr_str) {
        Ok(_) => check_rng_ops(loc, expr_str, errors),
        Err(e) => errors.push(format!("{loc}: 算式 `{expr_str}` 语法错误: {e}")),
    }
}

// Inline calls run on a cloned RNG and never advance seed state; require `设` expressions or source positions.
fn check_inline_rng(loc: &str, v: &Value, errors: &mut Vec<String>) {
    match v {
        Value::String(s) => check_inline_string(loc, s, errors),
        Value::Array(arr) => arr.iter().for_each(|x| check_inline_rng(loc, x, errors)),
        Value::Object(map) => map.values().for_each(|x| check_inline_rng(loc, x, errors)),
        _ => {}
    }
}

// Scan `{{...}}` tags (including 如果/遍历 block bodies) and the whole trimmed string.
fn check_inline_string(loc: &str, s: &str, errors: &mut Vec<String>) {
    for piece in brace::pieces(s) {
        let Some(tag) = piece.tag else {
            break;
        };
        let inner = match brace::block(tag) {
            Some(brace::Block::If(cond)) | Some(brace::Block::Each(cond)) => cond,
            Some(brace::Block::ElseIf(cond)) => cond,
            _ => tag,
        };
        check_rng_ops(loc, inner, errors);
    }
    check_rng_ops(loc, s.trim(), errors);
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
        Step::调用(target) if !matches!(parse_call(target), Ok(Some(_))) => {
            errors.push(format!(
                "{loc}: 函数内不能调用流程 `{target}`，只能调用其他函数"
            ));
        }
        _ => {}
    });
}

// Every callee reachable from a step tree: call targets plus calls embedded in step expressions.
fn collect_step_calls(steps: &[Step]) -> Vec<String> {
    let mut out = Vec::new();
    step::walk(steps, "", &mut |step, _| match step {
        Step::调用(target) => {
            let name = match parse_call(target) {
                Ok(Some((fname, _))) => fname,
                _ => target.clone(),
            };
            out.push(name);
        }
        Step::设(s) => {
            if let Some(expr) = &s.算 {
                if let Ok(ast) = parse_expr(expr) {
                    collect_expr_calls(&ast, &mut out);
                }
            }
        }
        Step::如果(s) => {
            if let Cond::Expr(expr) = &s.条件 {
                if let Ok(ast) = parse_expr(expr) {
                    collect_expr_calls(&ast, &mut out);
                }
            }
            for arm in &s.否则如果 {
                if let Cond::Expr(expr) = &arm.条件 {
                    if let Ok(ast) = parse_expr(expr) {
                        collect_expr_calls(&ast, &mut out);
                    }
                }
            }
        }
        _ => {}
    });
    out
}

// Detect direct or indirect recursion in the named graph, reporting every cyclic root once.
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
            if let Ok(ast) = parse_expr(ret) {
                collect_expr_calls(&ast, &mut callees);
            }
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
