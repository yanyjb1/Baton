// Non-suspending step execution: mutation primitives plus the inline interpreter shared by
// action settlement and function bodies.
use std::collections::{BTreeMap, HashSet};

use serde_json::{json, Value};

use crate::machine::eval::path::{read_path, resolve_path, write_path, Scope};
use crate::machine::eval::source::{eval_data, resolve_source};
use crate::machine::exec::step::cond::{eval_cond, eval_step_expr};
use crate::machine::exec::step::func::{eval_expr_mut_score, exec_func_call_step};
use crate::machine::ops::rng::Rng;
use crate::machine::ops::value::{as_num, str_list};
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::{CallTarget, NewRecordStep, PushStep, RemoveStep, Score, SetStep, Step};
use crate::score::syntax::lexicon::normalize_bind;
use crate::score::syntax::path::{Path, Root, Seg};

// Resolve the loop binding key for `抽卡`: explicit name, `role` when all items are roles, else `项`.
pub(crate) fn draw_bind(cp: &Checkpoint, explicit: Option<&str>, items: &[Value]) -> String {
    if let Some(name) = explicit {
        return normalize_bind(name).to_string();
    }
    let all_roles = !items.is_empty()
        && items
            .iter()
            .all(|v| v.as_str().is_some_and(|s| cp.roles.contains_key(s)));
    if all_roles {
        "role".to_string()
    } else {
        "项".to_string()
    }
}

// Randomly draw up to `count` items without replacement, returning `(picked, rest)`.
pub(crate) fn split_draw(
    items: Vec<Value>,
    count: usize,
    rng: &mut Rng,
) -> (Vec<Value>, Vec<Value>) {
    let n = items.len();
    let k = count.min(n);
    if k == 0 {
        return (Vec::new(), items);
    }
    let mut indices: Vec<usize> = (0..n).collect();
    rng.shuffle(&mut indices);
    let picked_set: HashSet<usize> = indices[..k].iter().copied().collect();
    let picked: Vec<Value> = indices[..k].iter().map(|&i| items[i].clone()).collect();
    let rest: Vec<Value> = items
        .into_iter()
        .enumerate()
        .filter_map(|(i, v)| (!picked_set.contains(&i)).then_some(v))
        .collect();
    (picked, rest)
}

#[derive(Debug, Clone)]
pub struct RelationDelta {
    pub relation: String,
    pub op: &'static str,
    pub from: String,
    pub to: Value,
}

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
                let max = as_num(&eval_step_expr(cp, &s.次数, scope)?)
                    .unwrap_or(0.0)
                    .max(0.0) as usize;
                for idx in 0..max {
                    scope.insert("序号".into(), json!(idx));
                    exec_inline_steps(score, cp, &s.步骤, scope, rel_log, allow_segments)?;
                }
            }
            Step::遍历(s) => {
                let items = resolve_source(cp, &s.来源, scope)?;
                let bind = normalize_bind(s.记为.as_deref().unwrap_or("项")).to_string();
                for (idx, item) in items.into_iter().enumerate() {
                    scope.insert("序号".into(), json!(idx));
                    scope.insert(bind.clone(), item);
                    exec_inline_steps(score, cp, &s.步骤, scope, rel_log, allow_segments)?;
                }
            }
            Step::抽卡(s) => {
                let items = resolve_source(cp, &s.来源, scope)?;
                let count = match &s.数量 {
                    Some(e) => as_num(&eval_step_expr(cp, e, scope)?)
                        .unwrap_or(1.0)
                        .max(0.0) as usize,
                    None => 1,
                };
                let bind = draw_bind(cp, s.记为.as_deref(), &items);
                let (picked, rest) = split_draw(items, count, &mut cp.rng);
                let saved_bind = scope.get(&bind).cloned();
                let saved_idx = scope.get("序号").cloned();
                for (idx, item) in picked.into_iter().enumerate() {
                    scope.insert("序号".into(), json!(idx));
                    scope.insert(bind.clone(), item);
                    exec_inline_steps(score, cp, &s.选中, scope, rel_log, allow_segments)?;
                }
                for (idx, item) in rest.into_iter().enumerate() {
                    scope.insert("序号".into(), json!(idx));
                    scope.insert(bind.clone(), item);
                    exec_inline_steps(score, cp, &s.未中, scope, rel_log, allow_segments)?;
                }
                match saved_bind {
                    Some(v) => {
                        scope.insert(bind, v);
                    }
                    None => {
                        scope.remove(&bind);
                    }
                }
                match saved_idx {
                    Some(v) => {
                        scope.insert("序号".into(), v);
                    }
                    None => {
                        scope.remove("序号");
                    }
                }
            }
            Step::调用(CallTarget::Func { name, args }) => {
                exec_func_call_step(score, cp, name, args, scope, rel_log)?;
            }
            Step::调用(CallTarget::Segment(target)) => {
                let seg = score
                    .segments
                    .get(target)
                    .filter(|_| allow_segments)
                    .ok_or_else(|| format!("函数内不能调用流程 `{target}`"))?;
                exec_inline_steps(score, cp, seg, scope, rel_log, allow_segments)?;
            }
            other => exec_mut_step(score, cp, other, scope, rel_log)?,
        }
    }
    Ok(())
}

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

pub fn exec_mut_step(
    score: &Score,
    cp: &mut Checkpoint,
    step: &Step,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<(), String> {
    match step {
        Step::设(s) => exec_set(score, cp, s, scope, rel_log)?,
        Step::加入(s) => exec_push(score, cp, s, scope, rel_log)?,
        Step::新建(s) => create_record(score, cp, s, scope)?,
        Step::移除(s) => exec_remove(score, cp, s, scope, rel_log)?,
        _ => {}
    }
    Ok(())
}

fn exec_set(
    score: &Score,
    cp: &mut Checkpoint,
    s: &SetStep,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<(), String> {
    let val = eval_expr_mut_score(score, cp, &s.表达式, scope, rel_log)?;
    if s.目标.len() <= 1 {
        if let Some(target) = s.目标.first() {
            assign(score, cp, target, val, scope, rel_log);
        }
        return Ok(());
    }
    let items = val
        .as_array()
        .ok_or_else(|| "多值解构的右值必须是数组".to_string())?;
    if items.len() < s.目标.len() {
        return Err(format!(
            "多值解构需要至少 {} 个元素，实际为 {}",
            s.目标.len(),
            items.len()
        ));
    }
    for (target, v) in s.目标.iter().zip(items.iter()) {
        assign(score, cp, target, v.clone(), scope, rel_log);
    }
    Ok(())
}

fn assign(
    score: &Score,
    cp: &mut Checkpoint,
    target: &Path,
    val: Value,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) {
    if target.root == Root::Relation {
        let resolved = resolve_path(cp, target, scope);
        if resolved.segs.len() == 1 {
            diff_rel_graph(cp, &resolved.segs[0], &val, rel_log);
        } else if resolved.segs.len() == 2 {
            let old_tos = cp
                .relations
                .get(&resolved.segs[0])
                .and_then(|g| g.get(&resolved.segs[1]))
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let new_tos = str_list(&val);
            diff_adj(&resolved.segs[0], &resolved.segs[1], old_tos, &new_tos, rel_log);
        }
    }
    write_path(score, cp, target, val, scope);
}

fn exec_push(
    score: &Score,
    cp: &mut Checkpoint,
    s: &PushStep,
    scope: &mut Scope,
    rel_log: &mut Vec<RelationDelta>,
) -> Result<(), String> {
    let item = eval_data(&score.templates, cp, &s.值, scope)?;
    let mut arr = read_path(cp, &s.目标, scope)
        .as_array()
        .cloned()
        .unwrap_or_default();
    if s.目标.root == Root::Relation {
        if !arr.contains(&item) {
            arr.push(item.clone());
            push_rel_delta(cp, &s.目标, "add", item, scope, rel_log);
        }
    } else {
        arr.push(item);
    }
    write_path(score, cp, &s.目标, Value::Array(arr), scope);
    Ok(())
}

fn exec_remove(
    score: &Score,
    cp: &mut Checkpoint,
    s: &RemoveStep,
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
        let rm = eval_data(&score.templates, cp, target_v, scope)?;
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
    if s.目标.root == Root::Relation {
        for item in removed {
            push_rel_delta(cp, &s.目标, "remove", item, scope, rel_log);
        }
    }
    write_path(score, cp, &s.目标, Value::Array(kept), scope);
    Ok(())
}

fn create_record(
    score: &Score,
    cp: &mut Checkpoint,
    s: &NewRecordStep,
    scope: &mut Scope,
) -> Result<(), String> {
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
        record.insert(k.clone(), eval_data(&score.templates, cp, v, scope)?);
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
    let obj_path = Path {
        root: Root::Object,
        segs: vec![Seg::Lit(s.集合.clone())],
    };
    write_path(score, cp, &obj_path, collection, scope);
    if let Some(bind) = &s.记为 {
        scope.insert(bind.clone(), json!(id));
    }
    Ok(())
}

fn push_rel_delta(
    cp: &Checkpoint,
    path: &Path,
    op: &'static str,
    to: Value,
    scope: &Scope,
    rel_log: &mut Vec<RelationDelta>,
) {
    let resolved = resolve_path(cp, path, scope);
    if resolved.root == Root::Relation && resolved.segs.len() >= 2 {
        rel_log.push(RelationDelta {
            relation: resolved.segs[0].clone(),
            op,
            from: resolved.segs[1].clone(),
            to,
        });
    }
}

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
