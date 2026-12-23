use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::engine::blocks::BlockTable;
use crate::exec::ops::{call_builtin, num_json};
use crate::score::schema::{Cond, NewRecordStep, Score, Step};
use crate::state::checkpoint::Checkpoint;
use crate::state::paths::{
    as_num, parse_segments, read_path, resolve_source, resolve_value, write_path, Scope,
};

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
    cp: &mut Checkpoint,
    step: &Step,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) {
    match step {
        Step::设(s) => {
            let val = if let Some(op) = &s.调用 {
                let args: Vec<Value> = s.参数.iter().map(|a| resolve_value(cp, a, scope)).collect();
                call_builtin(op, &args, &mut cp.rng)
            } else {
                s.值
                    .as_ref()
                    .map(|v| resolve_value(cp, v, scope))
                    .unwrap_or(Value::Null)
            };
            if s.目标.starts_with("关系.") {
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
                    let new_tos = adj_str_list(&val);
                    diff_adj(&segs[1], &segs[2], old_tos, &new_tos, rel_log);
                }
            }
            write_path(cp, &s.目标, val, scope);
        }
        Step::加(s) => {
            let cur = as_num(&read_path(cp, &s.目标, scope)).unwrap_or(0.0);
            let delta = as_num(&resolve_value(cp, &s.值, scope)).unwrap_or(0.0);
            write_path(cp, &s.目标, num_json(cur + delta), scope);
        }
        Step::减(s) => {
            let cur = as_num(&read_path(cp, &s.目标, scope)).unwrap_or(0.0);
            let delta = as_num(&resolve_value(cp, &s.值, scope)).unwrap_or(0.0);
            write_path(cp, &s.目标, num_json(cur - delta), scope);
        }
        Step::乘(s) => {
            let cur = as_num(&read_path(cp, &s.目标, scope)).unwrap_or(0.0);
            let factor = as_num(&resolve_value(cp, &s.值, scope)).unwrap_or(0.0);
            write_path(cp, &s.目标, num_json(cur * factor), scope);
        }
        Step::除(s) => {
            let cur = as_num(&read_path(cp, &s.目标, scope)).unwrap_or(0.0);
            let denom = as_num(&resolve_value(cp, &s.值, scope)).unwrap_or(0.0);
            write_path(
                cp,
                &s.目标,
                num_json(if denom == 0.0 { 0.0 } else { cur / denom }),
                scope,
            );
        }
        Step::取模(s) => {
            let cur = as_num(&read_path(cp, &s.目标, scope)).unwrap_or(0.0) as i64;
            let denom = as_num(&resolve_value(cp, &s.值, scope)).unwrap_or(0.0) as i64;
            write_path(
                cp,
                &s.目标,
                json!(if denom == 0 { 0 } else { cur.rem_euclid(denom) }),
                scope,
            );
        }
        Step::加入(s) => {
            let item = resolve_value(cp, &s.值, scope);
            let mut arr = read_path(cp, &s.目标, scope)
                .as_array()
                .cloned()
                .unwrap_or_default();
            // Deduplicate edges automatically when pushing into a `关系.*` adjacency list.
            if s.目标.starts_with("关系.") {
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
                    if eval_cond(cp, cond, &sub) {
                        removed.push(item);
                    } else {
                        kept.push(item);
                    }
                }
                arr = kept;
            } else if let Some(target_v) = &s.值 {
                let rm = resolve_value(cp, target_v, scope);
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
            if s.目标.starts_with("关系.") {
                for item in removed {
                    push_rel_delta(cp, &s.目标, "remove", item, scope, rel_log);
                }
            }
            write_path(cp, &s.目标, Value::Array(arr), scope);
        }
        Step::新建(s) => create_record(cp, s, scope),
        _ => {}
    }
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
        record.insert(k.clone(), resolve_value(cp, v, scope));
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

fn push_rel_delta(
    cp: &Checkpoint,
    path: &str,
    op: &'static str,
    to: Value,
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) {
    let segs = parse_segments(cp, path, scope);
    if segs.len() >= 3 && segs[0] == "关系" {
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
        let new_tos = next_map.get(from).map(adj_str_list).unwrap_or_default();
        diff_adj(relation, from, old_tos, &new_tos, rel_log);
    }
    for (from, val) in next_map {
        if old_graph.contains_key(from) {
            continue;
        }
        let new_tos = adj_str_list(val);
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

fn adj_str_list(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

// Run a whole action-settlement block inline (no suspension allowed inside an action body).
pub fn exec_inline_block(
    score: &Score,
    blocks: &BlockTable,
    cp: &mut Checkpoint,
    block_id: &str,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) {
    let steps = blocks.get(block_id).to_vec();
    for (i, step) in steps.iter().enumerate() {
        match step {
            Step::如果(s) => {
                if eval_cond(cp, &s.条件, scope) {
                    exec_inline_block(
                        score,
                        blocks,
                        cp,
                        &format!("{block_id}.{i}.then"),
                        scope,
                        rel_log,
                    );
                } else if !s.否则.is_empty() {
                    exec_inline_block(
                        score,
                        blocks,
                        cp,
                        &format!("{block_id}.{i}.else"),
                        scope,
                        rel_log,
                    );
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
                    );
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
                    );
                }
            }
            Step::调用(seg) => {
                exec_inline_block(score, blocks, cp, &format!("seg:{seg}"), scope, rel_log);
            }
            other => exec_mut_step(cp, other, scope, rel_log),
        }
    }
}

// Evaluate a structured `Cond` from the schema (step-level `如果`).
pub fn eval_cond(cp: &mut Checkpoint, cond: &Cond, scope: &Scope) -> bool {
    match cond {
        Cond::And { 且 } => 且.iter().all(|c| eval_cond(cp, c, scope)),
        Cond::Or { 或 } => 或.iter().any(|c| eval_cond(cp, c, scope)),
        Cond::Not { 非 } => !eval_cond(cp, 非, scope),
        Cond::Exists { 存在 } => !read_path(cp, 存在, scope).is_null(),
        Cond::Prob { 概率 } => {
            let p = resolve_value(cp, 概率, scope).as_f64().unwrap_or(0.0);
            cp.rng.chance(p)
        }
        Cond::Cmp { 左, 比较, 右 } => {
            let lv = resolve_value(cp, 左, scope);
            let rv = resolve_value(cp, 右, scope);
            match 比较.as_str() {
                "==" | "=" => lv == rv || as_num(&lv).zip(as_num(&rv)).is_some_and(|(a, b)| a == b),
                "!=" => !(lv == rv || as_num(&lv).zip(as_num(&rv)).is_some_and(|(a, b)| a == b)),
                "<" => as_num(&lv).zip(as_num(&rv)).is_some_and(|(a, b)| a < b),
                "<=" => as_num(&lv).zip(as_num(&rv)).is_some_and(|(a, b)| a <= b),
                ">" => as_num(&lv).zip(as_num(&rv)).is_some_and(|(a, b)| a > b),
                ">=" => as_num(&lv).zip(as_num(&rv)).is_some_and(|(a, b)| a >= b),
                "in" | "在" => rv.as_array().is_some_and(|arr| arr.contains(&lv)),
                "不在" => rv.as_array().is_none_or(|arr| !arr.contains(&lv)),
                _ => false,
            }
        }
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
