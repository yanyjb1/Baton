use std::collections::BTreeSet;

use serde_json::Value;

use crate::exec::text::brace::{self, Block};
use crate::lang::core::eval::{collect_expr_calls, parse_expr};
use crate::score::lexicon::keyword;
use crate::score::schema::{Cond, Score, Step};
use crate::score::types::{typecheck_score, TypeReport};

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

    // Every `{{动作.x}}` a template advertises must resolve to a declared action.
    for (tpl_name, tpl) in &score.templates {
        for act_name in extract_action_refs(&tpl.正文) {
            if !score.actions.contains_key(&act_name) {
                errors.push(format!(
                    "模板 `{tpl_name}` 引用了不存在的动作 `动作.{act_name}`"
                ));
            }
        }
        check_template_blocks(tpl_name, &tpl.正文, &mut errors);
        check_template_inline_rng(tpl_name, &tpl.正文, &mut errors);
    }

    for (func_name, func) in &score.funcs {
        let mut seen = BTreeSet::new();
        for p in &func.参数 {
            if p.trim().is_empty() {
                errors.push(format!("函数 `{func_name}` 的参数名不能为空"));
            } else if !seen.insert(p.as_str()) {
                errors.push(format!("函数 `{func_name}` 的参数 `{p}` 重复"));
            }
        }
        check_steps(&format!("函数.{func_name}"), &func.步骤, score, &mut errors);
        check_func_no_suspend(&format!("函数.{func_name}"), &func.步骤, &mut errors);
        if let Some(ret) = &func.返回 {
            check_expr_str(&format!("函数.{func_name}.返回"), ret, &mut errors);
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
    for (i, step) in steps.iter().enumerate() {
        let loc = format!("{ctx}[{i}]");
        match step {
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
                    check_inline_rng(&loc, v, errors);
                }
            }
            Step::加入(s) => check_inline_rng(&loc, &s.值, errors),
            Step::移除(s) => {
                if let Some(v) = &s.值 {
                    check_inline_rng(&loc, v, errors);
                }
                if let Some(cond) = &s.条件 {
                    check_cond(&loc, cond, errors);
                }
            }
            Step::记录(v) => check_inline_rng(&loc, v, errors),
            Step::新建(s) => {
                if s.集合.trim().is_empty() {
                    errors.push(format!("{loc}: `新建.集合` 不能为空"));
                }
                for v in s.字段.values() {
                    check_inline_rng(&loc, v, errors);
                }
            }
            Step::如果(s) => {
                check_cond(&loc, &s.条件, errors);
                check_steps(&format!("{loc}.那么"), &s.那么, score, errors);
                check_steps(&format!("{loc}.否则"), &s.否则, score, errors);
            }
            Step::重复(s) => {
                if let Some(n) = s.次数.as_i64() {
                    if n < 0 {
                        errors.push(format!("{loc}: `重复.次数` 不能为负数"));
                    }
                }
                check_steps(&format!("{loc}.步骤"), &s.步骤, score, errors);
            }
            Step::遍历(s) => {
                check_steps(&format!("{loc}.步骤"), &s.步骤, score, errors);
            }
            Step::调用(target) => {
                if let Some((fname, arg_count)) = parse_func_call_step(target) {
                    match score.funcs.get(&fname) {
                        None => {
                            errors.push(format!("{loc}: 调用了不存在的函数 `{fname}`"));
                        }
                        Some(spec) if spec.参数.len() != arg_count => {
                            errors.push(format!(
                                "{loc}: 函数 `{fname}` 期望 {} 个参数，实际传了 {arg_count} 个",
                                spec.参数.len()
                            ));
                        }
                        Some(_) => {}
                    }
                } else if !score.segments.contains_key(target) {
                    errors.push(format!("{loc}: 调用了不存在的流程 `{target}`"));
                }
            }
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
                if s.对象.trim().is_empty() {
                    errors.push(format!("{loc}: `说.对象` 不能为空"));
                }
                if s.内容.trim().is_empty() {
                    errors.push(format!("{loc}: `说.内容` 不能为空"));
                }
            }
            Step::探针(p) => {
                if p.次数 == 0 {
                    errors.push(format!("{loc}: `探针.次数` 必须 >= 1"));
                }
            }
            Step::重问(s) => {
                if s.角色.trim().is_empty() {
                    errors.push(format!("{loc}: `重问.角色` 不能为空"));
                }
            }
            Step::推进回合(_) | Step::结束(_) => {}
        }
    }
}

// Verify block tags balance so the renderer never hits an unclosed or mismatched 如果/遍历.
fn check_template_blocks(name: &str, body: &str, errors: &mut Vec<String>) {
    let mut stack: Vec<&str> = Vec::new();
    for piece in brace::pieces(body) {
        let Some(tag) = piece.tag else {
            break;
        };
        match brace::block(tag) {
            Some(Block::If(_)) => stack.push("如果"),
            Some(Block::Each(_)) => stack.push("遍历"),
            Some(Block::Close(open)) => match stack.pop() {
                Some(o) if o == open => {}
                Some(o) => errors.push(format!(
                    "模板 `{name}`: `{{{{{tag}}}}}` 与未闭合的 `{o}` 不匹配"
                )),
                None => errors.push(format!("模板 `{name}`: `{{{{{tag}}}}}` 多余")),
            },
            _ => {}
        }
    }
    for open in stack {
        errors.push(format!("模板 `{name}`: 有未闭合的 `{open}` 块"));
    }
}

fn check_cond(loc: &str, cond: &Cond, errors: &mut Vec<String>) {
    match cond {
        Cond::Prob { .. } => {}
        Cond::Expr(expr) => check_expr_str(loc, expr, errors),
    }
}

fn check_expr_str(loc: &str, expr_str: &str, errors: &mut Vec<String>) {
    match parse_expr(expr_str) {
        Ok(ast) => {
            let mut calls = Vec::new();
            collect_expr_calls(&ast, &mut calls);
            for func in calls {
                if keyword::is_rng_op(&func) {
                    errors.push(format!(
                        "{loc}: 随机算子 `{func}(...)` 只能写在 `设` 算式里（不会推进随机种子）"
                    ));
                }
            }
        }
        Err(e) => errors.push(format!("{loc}: 算式 `{expr_str}` 语法错误: {e}")),
    }
}

// Inline calls run on a cloned RNG and never advance seed state; require `设.调用` or `条件.概率`.
fn check_inline_rng(loc: &str, v: &Value, errors: &mut Vec<String>) {
    match v {
        Value::String(s) => {
            let t = s.trim();
            if let Some(open) = t.find('(') {
                if t.ends_with(')') {
                    let func = t[..open].trim();
                    if keyword::is_rng_op(func) {
                        errors.push(format!(
                            "{loc}: 随机算子 `{func}(...)` 只能写在 `设` 算式里（不会推进随机种子）"
                        ));
                    }
                }
            }
        }
        Value::Array(arr) => arr.iter().for_each(|x| check_inline_rng(loc, x, errors)),
        Value::Object(map) => map.values().for_each(|x| check_inline_rng(loc, x, errors)),
        _ => {}
    }
}

fn check_template_inline_rng(tpl_name: &str, body: &str, errors: &mut Vec<String>) {
    for piece in brace::pieces(body) {
        let Some(tag) = piece.tag else {
            break;
        };
        for k in keyword::OPERATORS.iter().chain(keyword::GRAPH_OPS.iter()) {
            if !k.rng {
                continue;
            }
            let op = k.zh;
            if tag.contains(&format!("{op}(")) {
                errors.push(format!("模板 `{tpl_name}`: 随机算子 `{op}(...)` 不能在模板里内联调用，请先在步骤里用 `设.调用: {op}`"));
            }
        }
    }
}

fn parse_func_call_step(target: &str) -> Option<(String, usize)> {
    let t = target.trim();
    if !t.contains('(') || !t.ends_with(')') {
        return None;
    }
    match parse_expr(t) {
        Ok(crate::lang::core::parser::Expr::Call { name, args }) => Some((name, args.len())),
        _ => None,
    }
}

fn check_func_no_suspend(ctx: &str, steps: &[Step], errors: &mut Vec<String>) {
    for (i, step) in steps.iter().enumerate() {
        let loc = format!("{ctx}[{i}]");
        match step {
            Step::唤醒(_)
            | Step::说(_)
            | Step::探针(_)
            | Step::推进回合(_)
            | Step::重问(_)
            | Step::结束(_) => {
                errors.push(format!("{loc}: 函数内禁止使用挂起或结束步骤"));
            }
            Step::如果(s) => {
                check_func_no_suspend(&format!("{loc}.那么"), &s.那么, errors);
                check_func_no_suspend(&format!("{loc}.否则"), &s.否则, errors);
            }
            Step::重复(s) => check_func_no_suspend(&format!("{loc}.步骤"), &s.步骤, errors),
            Step::遍历(s) => check_func_no_suspend(&format!("{loc}.步骤"), &s.步骤, errors),
            Step::调用(target) if parse_func_call_step(target).is_none() => {
                errors.push(format!(
                    "{loc}: 函数内不能调用流程 `{target}`，只能调用其他函数"
                ));
            }
            _ => {}
        }
    }
}

fn check_func_cycles(score: &Score, errors: &mut Vec<String>) {
    for name in score.funcs.keys() {
        let mut stack = BTreeSet::new();
        let mut visited = BTreeSet::new();
        if dfs_func_cycle(name, score, &mut stack, &mut visited) {
            errors.push(format!("函数 `{name}` 存在递归调用，禁止递归"));
        }
    }
}

fn dfs_func_cycle(
    name: &str,
    score: &Score,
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
    if let Some(func) = score.funcs.get(name) {
        let mut callees = collect_func_calls(&func.步骤);
        if let Some(ret) = &func.返回 {
            if let Ok(ast) = parse_expr(ret) {
                collect_expr_calls(&ast, &mut callees);
            }
        }
        for callee in callees {
            if score.funcs.contains_key(&callee) && dfs_func_cycle(&callee, score, stack, visited) {
                return true;
            }
        }
    }
    stack.remove(name);
    false
}

fn collect_func_calls(steps: &[Step]) -> Vec<String> {
    let mut out = Vec::new();
    for step in steps {
        match step {
            Step::调用(target) => {
                if let Some((fname, _)) = parse_func_call_step(target) {
                    out.push(fname);
                }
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
                out.extend(collect_func_calls(&s.那么));
                out.extend(collect_func_calls(&s.否则));
            }
            Step::重复(s) => out.extend(collect_func_calls(&s.步骤)),
            Step::遍历(s) => out.extend(collect_func_calls(&s.步骤)),
            _ => {}
        }
    }
    out
}

fn check_segment_cycles(score: &Score, errors: &mut Vec<String>) {
    for name in score.segments.keys() {
        let mut stack = BTreeSet::new();
        let mut visited = BTreeSet::new();
        if dfs_cycle(name, score, &mut stack, &mut visited) {
            errors.push(format!("流程 `{name}` 存在递归调用，禁止递归"));
        }
    }
}

fn dfs_cycle(
    name: &str,
    score: &Score,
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
    if let Some(steps) = score.segments.get(name) {
        for callee in collect_calls(steps) {
            if score.segments.contains_key(&callee) && dfs_cycle(&callee, score, stack, visited) {
                return true;
            }
        }
    }
    stack.remove(name);
    false
}

fn collect_calls(steps: &[Step]) -> Vec<String> {
    let mut out = Vec::new();
    for step in steps {
        match step {
            Step::调用(seg) => out.push(seg.clone()),
            Step::如果(s) => {
                out.extend(collect_calls(&s.那么));
                out.extend(collect_calls(&s.否则));
            }
            Step::重复(s) => out.extend(collect_calls(&s.步骤)),
            Step::遍历(s) => out.extend(collect_calls(&s.步骤)),
            _ => {}
        }
    }
    out
}

// Extract all action names from `{{动作.NAME}}`, `{{action.NAME}}`, or `{{cue.NAME}}` placeholders inside a template.
pub fn extract_action_refs(template: &str) -> Vec<String> {
    let mut out = Vec::new();
    for piece in brace::pieces(template) {
        let Some(tag) = piece.tag else {
            break;
        };
        if let Some(name) = brace::action_name(tag) {
            let name = name.trim();
            if !name.is_empty() && !out.iter().any(|s| s == name) {
                out.push(name.to_string());
            }
        }
    }
    out
}
