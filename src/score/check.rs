use std::collections::BTreeSet;

use serde_json::Value;

use crate::exec::expr::{collect_expr_calls, parse_expr};
use crate::score::schema::{Cond, Score, Step};

const RNG_OPS: &[&str] = &[
    "概率",
    "选一个",
    "洗牌",
    "随机小数",
    "随机整数",
    "按比例分配",
    "按概率连边",
    "随机重连",
];

// Validate a parsed `.score.yml` statically before running.
pub fn check_score(score: &Score) -> Vec<String> {
    let mut errors = Vec::new();

    if !score.flows.contains_key("主流程") {
        errors.push("缺少必需的流程入口: 流程.主流程".to_string());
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

    for (act_name, act) in &score.actions {
        if act.格式.trim().is_empty() {
            errors.push(format!("动作 `{act_name}` 的 `格式` 不能为空"));
        }
        check_steps(&format!("动作.{act_name}"), &act.执行, score, &mut errors);
    }

    for (seg_name, steps) in &score.segments {
        check_steps(&format!("乐段.{seg_name}"), steps, score, &mut errors);
    }
    check_segment_cycles(score, &mut errors);

    for (flow_name, steps) in &score.flows {
        check_steps(&format!("流程.{flow_name}"), steps, score, &mut errors);
    }

    errors
}

fn check_steps(ctx: &str, steps: &[Step], score: &Score, errors: &mut Vec<String>) {
    for (i, step) in steps.iter().enumerate() {
        let loc = format!("{ctx}[{i}]");
        match step {
            Step::设(s) => {
                if s.值.is_none() && s.调用.is_none() && s.算.is_none() {
                    errors.push(format!("{loc}: `设` 必须提供 `值`、`算` 或 `调用`"));
                }
                if let Some(expr) = &s.算 {
                    check_expr_str(&loc, expr, errors);
                }
                if let Some(v) = &s.值 {
                    check_inline_rng(&loc, v, errors);
                }
                for a in &s.参数 {
                    check_inline_rng(&loc, a, errors);
                }
            }
            Step::加(s) | Step::减(s) | Step::乘(s) | Step::除(s) | Step::取模(s) => {
                check_inline_rng(&loc, &s.值, errors);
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
            Step::调用(seg) => {
                if !score.segments.contains_key(seg) {
                    errors.push(format!("{loc}: 调用了不存在的乐段 `{seg}`"));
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
            Step::探针(p) => {
                if p.次数 == 0 {
                    errors.push(format!("{loc}: `探针.次数` 必须 >= 1"));
                }
            }
            Step::推进回合(_) | Step::结束(_) => {}
        }
    }
}

// Verify block tags balance so the renderer never hits an unclosed 如果/遍历.
fn check_template_blocks(name: &str, body: &str, errors: &mut Vec<String>) {
    let mut depth = 0i32;
    let mut rest = body;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        let tag = after[..end].trim();
        if tag.starts_with("如果") || tag.starts_with("遍历") {
            depth += 1;
        } else if tag == "结束" {
            depth -= 1;
            if depth < 0 {
                errors.push(format!("模板 `{name}`: `结束` 多余"));
                depth = 0;
            }
        }
        rest = &after[end + 2..];
    }
    if depth != 0 {
        errors.push(format!("模板 `{name}`: 有 {depth} 个未闭合的 如果/遍历 块"));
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
                if RNG_OPS.contains(&func.as_str()) {
                    errors.push(format!(
                        "{loc}: 随机算子 `{func}(...)` 不能在算式里内联调用（不会推进随机种子），请改用 `设.调用: {func}`"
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
                    if RNG_OPS.contains(&func) {
                        errors.push(format!(
                            "{loc}: 随机算子 `{func}(...)` 不能内联求值（不会推进随机种子），请改用 `设.调用: {func}`"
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
    let mut rest = body;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        let tag = after[..end].trim();
        for op in RNG_OPS {
            if tag.contains(&format!("{op}(")) {
                errors.push(format!(
                    "模板 `{tpl_name}`: 随机算子 `{op}(...)` 不能在模板里内联调用，请先在步骤里用 `设.调用: {op}`"
                ));
            }
        }
        rest = &after[end + 2..];
    }
}

fn check_segment_cycles(score: &Score, errors: &mut Vec<String>) {
    for name in score.segments.keys() {
        let mut stack = BTreeSet::new();
        let mut visited = BTreeSet::new();
        if dfs_cycle(name, score, &mut stack, &mut visited) {
            errors.push(format!("乐段 `{name}` 存在递归调用，禁止递归"));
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

// Extract all action names from `{{动作.NAME}}` placeholders inside a template.
pub fn extract_action_refs(template: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = template;
    while let Some(start) = rest.find("{{动作.") {
        let after = &rest[start + "{{动作.".len()..];
        if let Some(end) = after.find("}}") {
            let name = after[..end].trim();
            if !name.is_empty() && !out.iter().any(|s| s == name) {
                out.push(name.to_string());
            }
            rest = &after[end + 2..];
        } else {
            break;
        }
    }
    out
}
