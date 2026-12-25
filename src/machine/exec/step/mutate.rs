// Non-suspending step execution: mutation primitives plus the one inline interpreter shared by
// action settlement and function bodies. Emits relation deltas without touching checkpoint edges.
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::machine::eval::path::{read_path, segments, write_path, Scope};
use crate::machine::eval::source::{resolve_data_value, resolve_source, resolve_value};
use crate::machine::exec::step::cond::eval_cond;
use crate::machine::exec::step::func::{eval_expr_str_mut_score, exec_func_call_step};
use crate::machine::ops::value::{as_num, str_list};
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::{NewRecordStep, Score, Step};
use crate::score::syntax::expr::parse_specs;

// One actual edge addition or removal emitted to events.jsonl without entering checkpoint state.
#[derive(Debug, Clone)]
pub struct RelationDelta {
    pub relation: String,
    pub op: &'static str,
    pub from: String,
    pub to: Value,
}

// Run steps inline until done; `allow_segments` controls whether `调用` may target a flow segment.
pub fn exec_inline_steps(
    score: &Score,
    cp: &mut Checkpoint,
    steps: &[Step],
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
    allow_segments: bool,
) -> Result<(), String> {
    for step in steps {
        match step {
            Step::如果(s) => {
                let branch = if eval_cond(cp, &s.条件, scope)? {
                    &s.那么
                } else {
                    let mut picked = None;
                    for arm in &s.否则如果 {
                        if eval_cond(cp, &arm.条件, scope)? {
                            picked = Some(&arm.那么);
                            break;
                        }
                    }
                    picked.unwrap_or(&s.否则)
                };
                exec_inline_steps(score, cp, branch, scope, rel_log, allow_segments)?;
            }
            Step::重复(s) => {
                let max = as_num(&resolve_value(cp, &s.次数, scope))
                    .unwrap_or(0.0)
                    .max(0.0) as usize;
                for idx in 0..max {
                    scope.insert("序号".into(), json!(idx));
                    exec_inline_steps(score, cp, &s.步骤, scope, rel_log, allow_segments)?;
                }
            }
            Step::遍历(s) => {
                let items = resolve_source(cp, &s.来源, scope);
                let bind = s.记为.clone().unwrap_or_else(|| "项".into());
                for (idx, item) in items.into_iter().enumerate() {
                    scope.insert("序号".into(), json!(idx));
                    scope.insert(bind.clone(), item);
                    exec_inline_steps(score, cp, &s.步骤, scope, rel_log, allow_segments)?;
                }
            }
            Step::调用(target) => {
                if !exec_func_call_step(score, cp, target, scope, rel_log)? {
                    let seg = score
                        .segments
                        .get(target)
                        .filter(|_| allow_segments)
                        .ok_or_else(|| format!("函数内不能调用流程 `{target}`"))?;
                    exec_inline_steps(score, cp, seg, scope, rel_log, allow_segments)?;
                }
            }
            other => exec_mut_step(score, cp, other, scope, rel_log)?,
        }
    }
    Ok(())
}

// Run one action's `执行` block inline with `{role, slots}` bound into `scope`.
pub fn exec_action(
    score: &Score,
    cp: &mut Checkpoint,
    act_name: &str,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<(), String> {
    let spec = score
        .actions
        .get(act_name)
        .ok_or_else(|| format!("未知动作 `{act_name}`"))?;
    exec_inline_steps(score, cp, &spec.执行, scope, rel_log, true)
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
        Step::设(s) => exec_set(score, cp, s, scope, rel_log)?,
        Step::加入(s) => exec_push(score, cp, s, scope, rel_log),
        Step::新建(s) => create_record(score, cp, s, scope),
        Step::移除(s) => exec_remove(score, cp, s, scope, rel_log)?,
        _ => {}
    }
    Ok(())
}

fn exec_set(
    score: &Score,
    cp: &mut Checkpoint,
    s: &crate::score::schema::SetStep,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<(), String> {
    let expr = s.算.as_deref().unwrap_or("null");
    let val = eval_expr_str_mut_score(score, cp, expr, scope, rel_log)?;
    let targets = parse_specs(&s.目标);
    if targets.len() <= 1 {
        let target = targets.first().map(String::as_str).unwrap_or(&s.目标);
        assign(score, cp, target, val, scope, rel_log);
        return Ok(());
    }
    let items = val
        .as_array()
        .ok_or_else(|| format!("多值解构 `{}` 的右值必须是数组", s.目标))?;
    if items.len() < targets.len() {
        return Err(format!(
            "多值解构 `{}` 需要至少 {} 个元素，实际为 {}",
            s.目标,
            targets.len(),
            items.len()
        ));
    }
    for (target, v) in targets.iter().zip(items.iter()) {
        assign(score, cp, target, v.clone(), scope, rel_log);
    }
    Ok(())
}

// Write one resolved value to one assignment target, emitting relation deltas for relation paths.
fn assign(
    score: &Score,
    cp: &mut Checkpoint,
    target: &str,
    val: Value,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) {
    let segs = segments(cp, target, scope);
    if is_rel_path(target) {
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
    write_path(score, cp, target, val, scope);
}

fn exec_push(
    score: &Score,
    cp: &mut Checkpoint,
    s: &crate::score::schema::PushStep,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) {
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
    write_path(score, cp, &s.目标, Value::Array(arr), scope);
}

fn exec_remove(
    score: &Score,
    cp: &mut Checkpoint,
    s: &crate::score::schema::RemoveStep,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<(), String> {
    let arr = read_path(cp, &s.目标, scope)
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut removed = Vec::new();
    let mut kept = Vec::new();
    if let Some(cond) = &s.条件 {
        for item in arr {
            let mut sub = scope.clone();
            sub.insert("项".into(), item.clone());
            if eval_cond(cp, cond, &sub)? {
                removed.push(item);
            } else {
                kept.push(item);
            }
        }
    } else if let Some(target_v) = &s.值 {
        let rm = resolve_data_value(cp, target_v, scope);
        for item in arr {
            if item == rm {
                removed.push(item);
            } else {
                kept.push(item);
            }
        }
    } else {
        kept = arr;
    }
    if is_rel_path(&s.目标) {
        for item in removed {
            push_rel_delta(cp, &s.目标, "remove", item, scope, rel_log);
        }
    }
    write_path(score, cp, &s.目标, Value::Array(kept), scope);
    Ok(())
}

// Mint an id `<prefix><n>`, insert the record into `物.<集合>`, and optionally bind the id to a local.
fn create_record(score: &Score, cp: &mut Checkpoint, s: &NewRecordStep, scope: &mut Scope) {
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
    let mut collection = cp
        .objects
        .get(&s.集合)
        .cloned()
        .unwrap_or_else(|| Value::Object(Default::default()));
    if !collection.is_object() {
        collection = Value::Object(Default::default());
    }
    collection
        .as_object_mut()
        .unwrap()
        .insert(id.clone(), Value::Object(record));
    write_path(score, cp, &format!("物.{}", s.集合), collection, scope);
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
    let segs = segments(cp, path, scope);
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
    let mut emit = |op: &'static str, other_set: &[String], peer: &String| {
        if !other_set.contains(peer) {
            rel_log.push(RelationDelta {
                relation: relation.to_string(),
                op,
                from: from.to_string(),
                to: json!(peer),
            });
        }
    };
    for t in old_tos {
        emit("remove", new_tos, t);
    }
    for t in new_tos {
        emit("add", old_tos, t);
    }
}
