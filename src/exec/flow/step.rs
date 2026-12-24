use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::exec::flow::block::BlockTable;
use crate::lang::core::eval::{
    compare_bin, eval_expr_str_checked, eval_filter_args, parse_expr, truthy, BinOp, CallArg, Expr,
    UnaryOp,
};
use crate::lang::operator::builtin::{as_num, call_builtin, num_json, str_list};
use crate::lang::source::{resolve_data_value, resolve_source, resolve_value, Scope};
use crate::score::schema::{Cond, NewRecordStep, Score, Step};
use crate::state::checkpoint::Checkpoint;
use crate::state::paths::{parse_segments, read_path, write_path};

// One actual edge addition or removal emitted to events.jsonl without entering checkpoint state.
#[derive(Debug, Clone)]
pub struct RelationDelta {
    pub relation: String,
    pub op: &'static str,
    pub from: String,
    pub to: Value,
}

// Execute a non-suspending step: assignment, arithmetic, list/relation edit, or record creation.
pub fn exec_mut_step(
    score: &Score,
    cp: &mut Checkpoint,
    step: &Step,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<(), String> {
    match step {
        Step::设(s) => {
            let val = if let Some(expr) = &s.算 {
                eval_expr_str_mut_score(score, cp, expr, scope, rel_log)?
            } else {
                s.值
                    .as_ref()
                    .map(|v| resolve_data_value(cp, v, scope))
                    .unwrap_or(Value::Null)
            };
            if is_rel_path(&s.目标) {
                let segs = parse_segments(cp, &s.目标, scope);
                if segs.len() == 2 {
                    diff_rel_graph(cp, &segs[1], &val, rel_log);
                } else if segs.len() == 3 {
                    let old_tos = cp
                        .relations
                        .get(&segs[1])
                        .and_then(|g| g.get(&segs[2]))
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    let new_tos = str_list(&val);
                    diff_adj(&segs[1], &segs[2], old_tos, &new_tos, rel_log);
                }
            }
            write_path(cp, &s.目标, val, scope);
        }
        Step::加入(s) => {
            let item = resolve_data_value(cp, &s.值, scope);
            let mut arr = read_path(cp, &s.目标, scope)
                .as_array()
                .cloned()
                .unwrap_or_default();
            // Deduplicate edges automatically when pushing into a `关系.*` adjacency list.
            if is_rel_path(&s.目标) {
                if !arr.contains(&item) {
                    arr.push(item.clone());
                    push_rel_delta(cp, &s.目标, "add", item, scope, rel_log);
                }
            } else {
                arr.push(item);
            }
            write_path(cp, &s.目标, Value::Array(arr), scope);
        }
        Step::移除(s) => {
            let mut arr = read_path(cp, &s.目标, scope)
                .as_array()
                .cloned()
                .unwrap_or_default();
            let mut removed = Vec::new();
            if let Some(cond) = &s.条件 {
                let mut kept = Vec::new();
                for item in arr {
                    let mut sub = scope.clone();
                    sub.insert("项".into(), item.clone());
                    if eval_cond(cp, cond, &sub)? {
                        removed.push(item);
                    } else {
                        kept.push(item);
                    }
                }
                arr = kept;
            } else if let Some(target_v) = &s.值 {
                let rm = resolve_data_value(cp, target_v, scope);
                let mut kept = Vec::new();
                for item in arr {
                    if item == rm {
                        removed.push(item);
                    } else {
                        kept.push(item);
                    }
                }
                arr = kept;
            }
            if is_rel_path(&s.目标) {
                for item in removed {
                    push_rel_delta(cp, &s.目标, "remove", item, scope, rel_log);
                }
            }
            write_path(cp, &s.目标, Value::Array(arr), scope);
        }
        Step::新建(s) => create_record(cp, s, scope),
        _ => {}
    }
    Ok(())
}

// Mint an id `<prefix><n>`, insert the record into `物.<集合>`, and optionally bind the id to a local.
fn create_record(cp: &mut Checkpoint, s: &NewRecordStep, scope: &mut Scope) {
    let prefix = s.前缀.clone().unwrap_or_else(|| "R".into());
    if !cp.object_seq.contains_key(&s.集合) {
        let existing_max = cp
            .objects
            .get(&s.集合)
            .and_then(Value::as_object)
            .map(|m| {
                m.keys()
                    .filter_map(|k| {
                        k.strip_prefix(&prefix)
                            .and_then(|n| n.parse::<usize>().ok())
                    })
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0);
        cp.object_seq.insert(s.集合.clone(), existing_max);
    }
    let seq = cp.object_seq.entry(s.集合.clone()).or_insert(0);
    *seq += 1;
    let id = format!("{prefix}{seq}");
    let mut record = serde_json::Map::new();
    record.insert("id".into(), json!(id));
    for (k, v) in &s.字段 {
        record.insert(k.clone(), resolve_data_value(cp, v, scope));
    }
    let collection = cp
        .objects
        .entry(s.集合.clone())
        .or_insert_with(|| Value::Object(Default::default()));
    if !collection.is_object() {
        *collection = Value::Object(Default::default());
    }
    collection
        .as_object_mut()
        .unwrap()
        .insert(id.clone(), Value::Object(record));
    if let Some(bind) = &s.记为 {
        scope.insert(bind.clone(), json!(id));
    }
}

fn is_rel_path(path: &str) -> bool {
    path.starts_with("关系.") || path.starts_with("chord.")
}

fn push_rel_delta(
    cp: &Checkpoint,
    path: &str,
    op: &'static str,
    to: Value,
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) {
    let segs = parse_segments(cp, path, scope);
    if segs.len() >= 3 && (segs[0] == "关系" || segs[0] == "chord") {
        rel_log.push(RelationDelta {
            relation: segs[1].clone(),
            op,
            from: segs[2].clone(),
            to,
        });
    }
}

// Emit remove/add deltas when a whole `关系.<name>` graph is replaced via `设`.
fn diff_rel_graph(
    cp: &Checkpoint,
    relation: &str,
    next_val: &Value,
    rel_log: &mut Vec<RelationDelta>,
) {
    let Some(next_map) = next_val.as_object() else {
        return;
    };
    let empty = BTreeMap::new();
    let old_graph = cp.relations.get(relation).unwrap_or(&empty);
    for (from, old_tos) in old_graph {
        let new_tos = next_map.get(from).map(str_list).unwrap_or_default();
        diff_adj(relation, from, old_tos, &new_tos, rel_log);
    }
    for (from, val) in next_map {
        if old_graph.contains_key(from) {
            continue;
        }
        let new_tos = str_list(val);
        diff_adj(relation, from, &[], &new_tos, rel_log);
    }
}

fn diff_adj(
    relation: &str,
    from: &str,
    old_tos: &[String],
    new_tos: &[String],
    rel_log: &mut Vec<RelationDelta>,
) {
    for t in old_tos {
        if !new_tos.contains(t) {
            rel_log.push(RelationDelta {
                relation: relation.to_string(),
                op: "remove",
                from: from.to_string(),
                to: json!(t),
            });
        }
    }
    for t in new_tos {
        if !old_tos.contains(t) {
            rel_log.push(RelationDelta {
                relation: relation.to_string(),
                op: "add",
                from: from.to_string(),
                to: json!(t),
            });
        }
    }
}

// Run a whole action-settlement block inline (no suspension allowed inside an action body).
pub fn exec_inline_block(
    score: &Score,
    blocks: &BlockTable,
    cp: &mut Checkpoint,
    block_id: &str,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<(), String> {
    let steps = blocks.get(block_id);
    for (i, step) in steps.iter().enumerate() {
        match step {
            Step::如果(s) => {
                if eval_cond(cp, &s.条件, scope)? {
                    exec_inline_block(
                        score,
                        blocks,
                        cp,
                        &format!("{block_id}.{i}.then"),
                        scope,
                        rel_log,
                    )?;
                } else if !s.否则.is_empty() {
                    exec_inline_block(
                        score,
                        blocks,
                        cp,
                        &format!("{block_id}.{i}.else"),
                        scope,
                        rel_log,
                    )?;
                }
            }
            Step::重复(s) => {
                let max = as_num(&resolve_value(cp, &s.次数, scope))
                    .unwrap_or(0.0)
                    .max(0.0) as usize;
                for idx in 0..max {
                    scope.insert("序号".into(), json!(idx));
                    exec_inline_block(
                        score,
                        blocks,
                        cp,
                        &format!("{block_id}.{i}.body"),
                        scope,
                        rel_log,
                    )?;
                }
            }
            Step::遍历(s) => {
                let items = resolve_source(cp, &s.来源, scope);
                let bind = s.记为.clone().unwrap_or_else(|| "项".into());
                for (idx, item) in items.into_iter().enumerate() {
                    scope.insert("序号".into(), json!(idx));
                    scope.insert(bind.clone(), item);
                    exec_inline_block(
                        score,
                        blocks,
                        cp,
                        &format!("{block_id}.{i}.body"),
                        scope,
                        rel_log,
                    )?;
                }
            }
            Step::调用(target) => {
                if !exec_func_call_step(score, cp, target, scope, rel_log)? {
                    exec_inline_block(score, blocks, cp, &format!("seg:{target}"), scope, rel_log)?;
                }
            }
            other => exec_mut_step(score, cp, other, scope, rel_log)?,
        }
    }
    Ok(())
}

// Evaluate a step-level `Cond`: probability check (advances RNG) or expression string.
pub fn eval_cond(cp: &mut Checkpoint, cond: &Cond, scope: &Scope) -> Result<bool, String> {
    match cond {
        Cond::Prob { 概率 } => {
            let p = resolve_value(cp, 概率, scope)
                .as_f64()
                .ok_or_else(|| "概率条件需要数字".to_string())?;
            Ok(cp.rng.chance(p))
        }
        Cond::Expr(expr) => Ok(truthy(&eval_expr_str_checked(cp, expr, scope)?)),
    }
}

// Merge every frame's locals, innermost overriding outermost, as the visible scope.
pub fn merged_locals(stack: &[crate::state::checkpoint::Frame]) -> BTreeMap<String, Value> {
    let mut out = BTreeMap::new();
    for frame in stack {
        for (k, v) in &frame.locals {
            out.insert(k.clone(), v.clone());
        }
    }
    out
}

// If `target` is a function call expression like `foo(a, b)`, execute it and return Ok(true).
pub fn exec_func_call_step(
    score: &Score,
    cp: &mut Checkpoint,
    target: &str,
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<bool, String> {
    let t = target.trim();
    if !t.contains('(') || !t.ends_with(')') {
        return Ok(false);
    }
    let expr = parse_expr(t)?;
    let Expr::Call { name, args } = expr else {
        return Ok(false);
    };
    if !score.funcs.contains_key(&name) {
        return Err(format!("未知函数 `{name}`"));
    }
    let mut vals = Vec::with_capacity(args.len());
    for a in &args {
        let e = match a {
            CallArg::Expr(e) | CallArg::Named { value: e, .. } => e,
        };
        vals.push(eval_expr_mut_score(score, cp, e, scope, rel_log)?);
    }
    let _ = exec_func_call(score, cp, &name, &vals, rel_log)?;
    Ok(true)
}

fn exec_func_call(
    score: &Score,
    cp: &mut Checkpoint,
    name: &str,
    args: &[Value],
    rel_log: &mut Vec<RelationDelta>,
) -> Result<Value, String> {
    let func = score
        .funcs
        .get(name)
        .ok_or_else(|| format!("未知函数 `{name}`"))?;
    if args.len() != func.参数.len() {
        return Err(format!(
            "函数 `{name}` 期望 {} 个参数，实际传了 {} 个",
            func.参数.len(),
            args.len()
        ));
    }
    let mut local_scope = Scope::new();
    for (param, val) in func.参数.iter().zip(args.iter()) {
        local_scope.insert(param.clone(), val.clone());
    }
    exec_inline_steps(score, cp, &func.步骤, &mut local_scope, rel_log)?;
    if let Some(ret_expr) = &func.返回 {
        eval_expr_str_mut_score(score, cp, ret_expr, &local_scope, rel_log)
    } else {
        Ok(Value::Null)
    }
}

fn exec_inline_steps(
    score: &Score,
    cp: &mut Checkpoint,
    steps: &[Step],
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<(), String> {
    for step in steps {
        match step {
            Step::如果(s) => {
                if eval_cond(cp, &s.条件, scope)? {
                    exec_inline_steps(score, cp, &s.那么, scope, rel_log)?;
                } else if !s.否则.is_empty() {
                    exec_inline_steps(score, cp, &s.否则, scope, rel_log)?;
                }
            }
            Step::重复(s) => {
                let max = as_num(&resolve_value(cp, &s.次数, scope))
                    .unwrap_or(0.0)
                    .max(0.0) as usize;
                for idx in 0..max {
                    scope.insert("序号".into(), json!(idx));
                    exec_inline_steps(score, cp, &s.步骤, scope, rel_log)?;
                }
            }
            Step::遍历(s) => {
                let items = resolve_source(cp, &s.来源, scope);
                let bind = s.记为.clone().unwrap_or_else(|| "项".into());
                for (idx, item) in items.into_iter().enumerate() {
                    scope.insert("序号".into(), json!(idx));
                    scope.insert(bind.clone(), item);
                    exec_inline_steps(score, cp, &s.步骤, scope, rel_log)?;
                }
            }
            Step::调用(target) => {
                if !exec_func_call_step(score, cp, target, scope, rel_log)? {
                    return Err(format!("函数内不能调用流程 `{target}`"));
                }
            }
            other => exec_mut_step(score, cp, other, scope, rel_log)?,
        }
    }
    Ok(())
}

fn eval_expr_str_mut_score(
    score: &Score,
    cp: &mut Checkpoint,
    input: &str,
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<Value, String> {
    let expr = parse_expr(input)?;
    eval_expr_mut_score(score, cp, &expr, scope, rel_log)
}

fn eval_expr_mut_score(
    score: &Score,
    cp: &mut Checkpoint,
    expr: &Expr,
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<Value, String> {
    match expr {
        Expr::Null => Ok(Value::Null),
        Expr::Bool(b) => Ok(json!(b)),
        Expr::Num(n) => Ok(num_json(*n)),
        Expr::Str(s) => Ok(json!(s)),
        Expr::Path(p) => Ok(read_path(cp, p, scope)),
        Expr::List(items) => {
            let mut out = Vec::with_capacity(items.len());
            for e in items {
                out.push(eval_expr_mut_score(score, cp, e, scope, rel_log)?);
            }
            Ok(Value::Array(out))
        }
        Expr::Call { name, args } => {
            if name == "存在" || name == "exists" {
                let mut hit = false;
                if let Some(a) = args.first() {
                    let e = match a {
                        CallArg::Expr(e) | CallArg::Named { value: e, .. } => e,
                    };
                    let v = eval_expr_mut_score(score, cp, e, scope, rel_log)?;
                    hit = !v.is_null();
                }
                return Ok(json!(hit));
            }
            if name == "筛选" || name == "filter" {
                let mut rng = cp.rng.clone();
                let val = eval_filter_args(cp, args, scope, &mut rng)?;
                cp.rng = rng;
                return Ok(val);
            }
            if name == "查找" || name == "find" {
                let mut rng = cp.rng.clone();
                let val = eval_filter_args(cp, args, scope, &mut rng)?
                    .as_array()
                    .and_then(|a| a.first().cloned())
                    .unwrap_or(Value::Null);
                cp.rng = rng;
                return Ok(val);
            }
            let mut vals = Vec::with_capacity(args.len());
            for a in args {
                let e = match a {
                    CallArg::Expr(e) | CallArg::Named { value: e, .. } => e,
                };
                vals.push(eval_expr_mut_score(score, cp, e, scope, rel_log)?);
            }
            if score.funcs.contains_key(name) {
                return exec_func_call(score, cp, name, &vals, rel_log);
            }
            let mut rng = cp.rng.clone();
            let val = call_builtin(name, &vals, &mut rng);
            cp.rng = rng;
            Ok(val)
        }
        Expr::Unary { op, rhs } => {
            let v = eval_expr_mut_score(score, cp, rhs, scope, rel_log)?;
            match op {
                UnaryOp::Not => Ok(json!(!truthy(&v))),
                UnaryOp::Neg => {
                    let n = as_num(&v).ok_or_else(|| format!("一元负号需要数字，实际为: {v}"))?;
                    Ok(num_json(-n))
                }
            }
        }
        Expr::Binary { op, lhs, rhs } => match op {
            BinOp::Or => {
                let lv = eval_expr_mut_score(score, cp, lhs, scope, rel_log)?;
                if truthy(&lv) {
                    Ok(json!(true))
                } else {
                    Ok(json!(truthy(&eval_expr_mut_score(
                        score, cp, rhs, scope, rel_log
                    )?)))
                }
            }
            BinOp::And => {
                let lv = eval_expr_mut_score(score, cp, lhs, scope, rel_log)?;
                if !truthy(&lv) {
                    Ok(json!(false))
                } else {
                    Ok(json!(truthy(&eval_expr_mut_score(
                        score, cp, rhs, scope, rel_log
                    )?)))
                }
            }
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let lv = eval_expr_mut_score(score, cp, lhs, scope, rel_log)?;
                let rv = eval_expr_mut_score(score, cp, rhs, scope, rel_log)?;
                Ok(json!(compare_bin(*op, &lv, &rv)?))
            }
            BinOp::In | BinOp::NotIn => {
                let lv = eval_expr_mut_score(score, cp, lhs, scope, rel_log)?;
                let rv = eval_expr_mut_score(score, cp, rhs, scope, rel_log)?;
                let hit = rv.as_array().is_some_and(|a| a.contains(&lv))
                    || rv
                        .as_object()
                        .is_some_and(|m| m.contains_key(lv.as_str().unwrap_or("")));
                Ok(json!(if *op == BinOp::In { hit } else { !hit }))
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => {
                let lv = eval_expr_mut_score(score, cp, lhs, scope, rel_log)?;
                let rv = eval_expr_mut_score(score, cp, rhs, scope, rel_log)?;
                let la =
                    as_num(&lv).ok_or_else(|| format!("算术运算左侧需要数字，实际为: {lv}"))?;
                let rb =
                    as_num(&rv).ok_or_else(|| format!("算术运算右侧需要数字，实际为: {rv}"))?;
                match op {
                    BinOp::Add => Ok(num_json(la + rb)),
                    BinOp::Sub => Ok(num_json(la - rb)),
                    BinOp::Mul => Ok(num_json(la * rb)),
                    BinOp::Div => {
                        if rb == 0.0 {
                            Err("运行时错误: 除以 0".to_string())
                        } else {
                            Ok(num_json(la / rb))
                        }
                    }
                    BinOp::Mod => {
                        let b = rb as i64;
                        if b == 0 {
                            Err("运行时错误: 取模除数为 0".to_string())
                        } else {
                            Ok(json!((la as i64).rem_euclid(b)))
                        }
                    }
                    BinOp::Pow => {
                        let v = la.powf(rb);
                        if !v.is_finite() {
                            Err("运行时错误: 幂运算结果不是有限数".to_string())
                        } else {
                            Ok(num_json(v))
                        }
                    }
                    _ => unreachable!(),
                }
            }
        },
    }
}
