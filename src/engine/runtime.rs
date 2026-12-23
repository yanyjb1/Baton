use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, BufRead, Read, Seek, SeekFrom, Write};

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::engine::blocks::BlockTable;
use crate::exec::parse::{format_action_menu, parse_reply};
use crate::exec::steps::{
    eval_cond, exec_inline_block, exec_mut_step, merged_locals, RelationDelta,
};
use crate::exec::template::render_template;
use crate::score::check::extract_action_refs;
use crate::score::schema::{Score, Step};
use crate::state::checkpoint::{
    init_checkpoint, Checkpoint, Frame, LoopState, PendingRetry, PendingWake,
};
use crate::state::paths::{
    as_num, read_path, resolve_data_value, resolve_source, resolve_value, write_path,
};

#[derive(Debug, Deserialize)]
struct InboundEvent {
    event: String,
    #[serde(default)]
    round: usize,
    #[serde(default)]
    roles: Vec<String>,
    #[serde(default)]
    params: BTreeMap<String, Value>,
    #[serde(default)]
    state: Option<Value>,
    #[serde(default)]
    call: Option<String>,
    #[serde(default)]
    result: Option<Value>,
}

// Run the judge protocol loop over stdin/stdout: one JSON line in, one or more calls out.
pub fn run_stdio(score: &Score) -> Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let blocks = BlockTable::from_score(score);
    let mut cp: Option<Checkpoint> = None;

    for line in stdin.lock().lines() {
        let line = line.context("reading stdin")?;
        if line.trim().is_empty() {
            continue;
        }
        let evt: InboundEvent =
            serde_json::from_str(&line).with_context(|| format!("invalid inbound JSON: {line}"))?;
        match evt.event.as_str() {
            "start" => {
                let state = init_checkpoint(score, evt.round, &evt.roles, evt.params);
                cp = Some(state);
                advance(score, &blocks, cp.as_mut().unwrap(), &mut out)?;
            }
            "load" => {
                let raw = evt.state.context("`load` event missing `state`")?;
                let state: Checkpoint =
                    serde_json::from_value(raw).context("deserializing checkpoint state")?;
                cp = Some(state);
                advance(score, &blocks, cp.as_mut().unwrap(), &mut out)?;
            }
            "result" => {
                let state = cp.as_mut().context("received `result` before start/load")?;
                state.round = evt.round;
                match evt.call.as_deref() {
                    Some("wake") => {
                        if let Some(pending) = state.pending_wake.take() {
                            handle_wake_result(
                                score,
                                &blocks,
                                state,
                                &pending,
                                evt.result.as_ref(),
                                &mut out,
                            )?;
                        }
                    }
                    Some("retry") => {
                        if let Some(pending) = state.pending_retry.take() {
                            handle_retry_result(
                                score,
                                &blocks,
                                state,
                                &pending,
                                evt.result.as_ref(),
                                &mut out,
                            )?;
                        }
                    }
                    _ => {}
                }
                advance(score, &blocks, state, &mut out)?;
            }
            "end" => break,
            other => eprintln!("baton: ignoring unknown event `{other}`"),
        }
    }
    Ok(())
}

// Apply a wake's replies: parse each role's actions in declared order, settle, and log missing required actions.
pub(crate) fn apply_wake_replies(
    score: &Score,
    blocks: &BlockTable,
    cp: &mut Checkpoint,
    pending: &PendingWake,
    replies: &BTreeMap<String, String>,
    out: &mut impl Write,
) -> Result<()> {
    let mut unmatched_log = Vec::new();
    let mut missing_required_log = Vec::new();
    let required: Vec<&String> = pending
        .action_order
        .iter()
        .filter(|name| score.actions.get(*name).is_some_and(|spec| spec.必填))
        .collect();
    // Phase 1: record latest replies, parse all roles, and collect diagnostics.
    let mut parsed_by_role = Vec::with_capacity(pending.roles.len());
    for role_name in &pending.roles {
        let Some(reply_text) = replies.get(role_name) else {
            if !required.is_empty() {
                missing_required_log.push(json!({ "role": role_name, "missing": required }));
            }
            continue;
        };
        if let Some(Value::Object(map)) = cp.roles.get_mut(role_name) {
            map.insert("最新".into(), json!(reply_text));
        }
        let (matched, unmatched) = parse_reply(reply_text, &score.actions, &pending.action_order);
        if !unmatched.is_empty() {
            unmatched_log.push(json!({ "role": role_name, "lines": unmatched }));
        }
        let missing: Vec<&String> = required
            .iter()
            .copied()
            .filter(|name| !matched.get(*name).is_some_and(|v| !v.is_empty()))
            .collect();
        if !missing.is_empty() {
            missing_required_log.push(json!({ "role": role_name, "missing": missing }));
        }
        parsed_by_role.push((role_name, matched));
    }
    // Phase 2: settle batch-by-batch per action type across all roles in wake order.
    for act_name in &pending.action_order {
        for (role_name, matched) in &parsed_by_role {
            if let Some(instances) = matched.get(act_name) {
                for inst in instances {
                    emit_log(
                        out,
                        json!({"type": "action", "round": cp.round, "actor": *role_name, "kind": act_name, "slots": inst.slots}),
                    )?;
                    let mut scope = BTreeMap::new();
                    scope.insert("role".into(), json!(*role_name));
                    for (k, v) in &inst.slots {
                        scope.insert(k.clone(), json!(v));
                    }
                    let mut rel_log = Vec::new();
                    exec_inline_block(
                        score,
                        blocks,
                        cp,
                        &format!("act:{act_name}"),
                        &mut scope,
                        &mut rel_log,
                    );
                    emit_rel_deltas(out, cp.round, rel_log)?;
                }
            }
        }
    }
    if !unmatched_log.is_empty() {
        emit_log(
            out,
            json!({"type": "unmatched", "round": cp.round, "items": unmatched_log}),
        )?;
    }
    if !missing_required_log.is_empty() {
        emit_log(
            out,
            json!({"type": "missing_required", "round": cp.round, "items": missing_required_log}),
        )?;
    }
    Ok(())
}

fn handle_wake_result(
    score: &Score,
    blocks: &BlockTable,
    cp: &mut Checkpoint,
    pending: &PendingWake,
    result: Option<&Value>,
    out: &mut impl Write,
) -> Result<()> {
    let replies = read_wake_replies(result)?;
    apply_wake_replies(score, blocks, cp, pending, &replies, out)
}

// Settle one re-asked role's fresh reply through the same action pipeline as a wake.
pub(crate) fn apply_retry_reply(
    score: &Score,
    blocks: &BlockTable,
    cp: &mut Checkpoint,
    pending: &PendingRetry,
    replies: &BTreeMap<String, String>,
    out: &mut impl Write,
) -> Result<()> {
    let role_name = pending.role.as_str();
    let Some(reply_text) = replies.get(&pending.role) else {
        return Ok(());
    };
    if let Some(Value::Object(map)) = cp.roles.get_mut(role_name) {
        map.insert("最新".into(), json!(reply_text));
    }
    let (matched, unmatched) = parse_reply(reply_text, &score.actions, &pending.action_order);
    if !unmatched.is_empty() {
        emit_log(
            out,
            json!({"type": "unmatched", "round": cp.round, "items": [{"role": role_name, "lines": unmatched}]}),
        )?;
    }
    let required: Vec<&String> = pending
        .action_order
        .iter()
        .filter(|name| score.actions.get(*name).is_some_and(|spec| spec.必填))
        .collect();
    let missing: Vec<&String> = required
        .iter()
        .copied()
        .filter(|name| !matched.get(*name).is_some_and(|v| !v.is_empty()))
        .collect();
    if !missing.is_empty() {
        emit_log(
            out,
            json!({"type": "missing_required", "round": cp.round, "items": [{"role": role_name, "missing": missing}]}),
        )?;
    }
    for act_name in &pending.action_order {
        if let Some(instances) = matched.get(act_name) {
            for inst in instances {
                emit_log(
                    out,
                    json!({"type": "action", "round": cp.round, "actor": role_name, "kind": act_name, "slots": inst.slots}),
                )?;
                let mut scope = BTreeMap::new();
                scope.insert("role".into(), json!(role_name));
                for (k, v) in &inst.slots {
                    scope.insert(k.clone(), json!(v));
                }
                let mut rel_log = Vec::new();
                exec_inline_block(
                    score,
                    blocks,
                    cp,
                    &format!("act:{act_name}"),
                    &mut scope,
                    &mut rel_log,
                );
                emit_rel_deltas(out, cp.round, rel_log)?;
            }
        }
    }
    Ok(())
}

fn handle_retry_result(
    score: &Score,
    blocks: &BlockTable,
    cp: &mut Checkpoint,
    pending: &PendingRetry,
    result: Option<&Value>,
    out: &mut impl Write,
) -> Result<()> {
    let replies = read_wake_replies(result)?;
    apply_retry_reply(score, blocks, cp, pending, &replies, out)
}

// Read wake replies by (offset, len) without inlining the whole file.
fn read_wake_replies(result: Option<&Value>) -> Result<BTreeMap<String, String>> {
    let mut out = BTreeMap::new();
    let Some(res) = result else { return Ok(out) };
    let Some(file_path) = res.get("file").and_then(Value::as_str) else {
        return Ok(out);
    };
    let Some(replies_obj) = res.get("replies").and_then(Value::as_object) else {
        return Ok(out);
    };
    let mut file =
        File::open(file_path).with_context(|| format!("opening events file `{file_path}`"))?;
    for (role, ref_val) in replies_obj {
        let offset = ref_val.get("offset").and_then(Value::as_u64).unwrap_or(0);
        let len = ref_val.get("len").and_then(Value::as_u64).unwrap_or(0) as usize;
        if len == 0 {
            continue;
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut buf = vec![0u8; len];
        file.read_exact(&mut buf)?;
        let line = String::from_utf8_lossy(&buf);
        let text = if let Ok(v) = serde_json::from_str::<Value>(&line) {
            v.get("text")
                .or_else(|| v.get("reply"))
                .or_else(|| v.get("content"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        } else {
            line.trim().to_string()
        };
        out.insert(role.clone(), text);
    }
    Ok(out)
}

// Drive the pc_stack until a suspension point (wake / probe / next_round / stop).
pub(crate) fn advance(
    score: &Score,
    blocks: &BlockTable,
    cp: &mut Checkpoint,
    out: &mut impl Write,
) -> Result<()> {
    loop {
        let Some(top_idx) = cp.pc_stack.len().checked_sub(1) else {
            emit_call(out, "stop", json!({}), Some(cp))?;
            return Ok(());
        };
        let block_id = cp.pc_stack[top_idx].block_id.clone();
        let step_idx = cp.pc_stack[top_idx].step_idx;
        let steps = blocks.get(&block_id);

        if step_idx >= steps.len() {
            let loop_bind = match &cp.pc_stack[top_idx].loop_state {
                Some(LoopState::Each { bind, .. }) => Some(bind.clone()),
                _ => None,
            };
            if advance_loop(cp, top_idx) {
                continue;
            }
            if let Some(child) = cp.pc_stack.pop() {
                if let Some(parent) = cp.pc_stack.last_mut() {
                    write_back_locals(parent, &child, loop_bind.as_deref());
                }
            }
            continue;
        }

        // Borrow the step in place; do not clone the whole (possibly nested) Step tree on every dispatch.
        let mut scope = merged_locals(&cp.pc_stack);

        match &steps[step_idx] {
            step @ (Step::设(_) | Step::加入(_) | Step::移除(_) | Step::新建(_)) => {
                let mut rel_log = Vec::new();
                exec_mut_step(cp, step, &mut scope, &mut rel_log);
                emit_rel_deltas(out, cp.round, rel_log)?;
                cp.pc_stack[top_idx].locals = scope;
                cp.pc_stack[top_idx].step_idx += 1;
            }
            Step::如果(s) => {
                let cond_ok = eval_cond(cp, &s.条件, &scope);
                cp.pc_stack[top_idx].step_idx += 1;
                if cond_ok {
                    push_frame(cp, &format!("{block_id}.{step_idx}.then"), scope);
                } else if !s.否则.is_empty() {
                    push_frame(cp, &format!("{block_id}.{step_idx}.else"), scope);
                }
            }
            Step::重复(s) => {
                let max = as_num(&resolve_value(cp, &s.次数, &scope))
                    .unwrap_or(0.0)
                    .max(0.0) as usize;
                cp.pc_stack[top_idx].step_idx += 1;
                if max > 0 {
                    scope.insert("序号".into(), json!(0));
                    cp.pc_stack.push(Frame {
                        block_id: format!("{block_id}.{step_idx}.body"),
                        step_idx: 0,
                        loop_state: Some(LoopState::Repeat { current: 0, max }),
                        locals: scope,
                    });
                }
            }
            Step::遍历(s) => {
                let items = resolve_source(cp, &s.来源, &scope);
                let bind = s.记为.clone().unwrap_or_else(|| "项".into());
                cp.pc_stack[top_idx].step_idx += 1;
                if let Some(first) = items.first().cloned() {
                    scope.insert("序号".into(), json!(0));
                    scope.insert(bind.clone(), first);
                    cp.pc_stack.push(Frame {
                        block_id: format!("{block_id}.{step_idx}.body"),
                        step_idx: 0,
                        loop_state: Some(LoopState::Each {
                            items,
                            idx: 0,
                            bind,
                        }),
                        locals: scope,
                    });
                }
            }
            Step::调用(seg) => {
                cp.pc_stack[top_idx].step_idx += 1;
                push_frame(cp, &format!("seg:{seg}"), scope);
            }
            Step::记录(data) => {
                let rendered = resolve_data_value(cp, data, &scope);
                emit_log(out, rendered)?;
                cp.pc_stack[top_idx].step_idx += 1;
            }
            Step::唤醒(w) => {
                let (args, role_list) = build_wake_args(score, cp, w, &scope);
                let action_order = if !w.结算顺序.is_empty() {
                    w.结算顺序.clone()
                } else {
                    score
                        .templates
                        .get(&w.模板)
                        .map(|t| extract_action_refs(&t.正文))
                        .unwrap_or_default()
                };
                for path in &w.发完清空 {
                    for r in &role_list {
                        let mut rscope = scope.clone();
                        rscope.insert("role".into(), json!(r));
                        write_path(cp, path, json!([]), &mut rscope);
                    }
                }
                for r in &role_list {
                    cp.last_wake.insert(r.clone(), action_order.clone());
                }
                cp.pending_wake = Some(PendingWake {
                    roles: role_list,
                    action_order,
                });
                cp.pc_stack[top_idx].step_idx += 1;
                emit_call(
                    out,
                    "wake",
                    Value::Object(args.into_iter().map(|(k, v)| (k, json!(v))).collect()),
                    Some(cp),
                )?;
                return Ok(());
            }
            Step::说(s) => {
                let to = render_template(&score.templates, cp, &s.对象, &scope);
                let text = render_template(&score.templates, cp, &s.内容, &scope);
                cp.pc_stack[top_idx].step_idx += 1;
                emit_call(out, "say", json!({ "to": to, "text": text }), Some(cp))?;
                return Ok(());
            }
            Step::探针(p) => {
                let who: Vec<String> = resolve_source(cp, &p.对象, &scope)
                    .into_iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect();
                let ask = render_template(&score.templates, cp, &p.话术, &scope);
                cp.pc_stack[top_idx].step_idx += 1;
                emit_call(
                    out,
                    "probe",
                    json!({ "who": who, "ask": [ask], "times": p.次数 }),
                    Some(cp),
                )?;
                return Ok(());
            }
            Step::推进回合(spec) => {
                if !cp.relations.is_empty() {
                    emit_log(
                        out,
                        json!({"type": "round_summary", "round": cp.round, "relations": cp.relations}),
                    )?;
                }
                // Capture carried-over fields before resetting round-scoped variables for the next round.
                let carried: BTreeMap<String, Value> = spec
                    .as_ref()
                    .map(|s| {
                        s.延续
                            .iter()
                            .map(|(dst, src)| (dst.clone(), read_path(cp, src, &scope)))
                            .collect()
                    })
                    .unwrap_or_default();
                cp.round_vars = score.round.clone();
                for (k, v) in carried {
                    cp.round_vars.insert(k, v);
                }
                cp.pc_stack[top_idx].step_idx += 1;
                emit_call(out, "next_round", json!({}), Some(cp))?;
                return Ok(());
            }
            Step::重问(r) => {
                let role = render_template(&score.templates, cp, &r.角色, &scope);
                let action_order = cp.last_wake.get(&role).cloned().unwrap_or_default();
                cp.pending_retry = Some(PendingRetry {
                    role: role.clone(),
                    action_order,
                });
                cp.pc_stack[top_idx].step_idx += 1;
                emit_call(out, "retry", json!({ "role": role }), Some(cp))?;
                return Ok(());
            }
            Step::结束(_) => {
                cp.pc_stack.clear();
                emit_call(out, "stop", json!({}), Some(cp))?;
                return Ok(());
            }
        }
    }
}

// Continue or close the loop owned by frame `top_idx`; returns true when restarted.
fn advance_loop(cp: &mut Checkpoint, top_idx: usize) -> bool {
    match cp.pc_stack[top_idx].loop_state.take() {
        Some(LoopState::Repeat { current, max }) => {
            if current + 1 < max {
                let next = current + 1;
                cp.pc_stack[top_idx]
                    .locals
                    .insert("序号".into(), json!(next));
                cp.pc_stack[top_idx].loop_state = Some(LoopState::Repeat { current: next, max });
                cp.pc_stack[top_idx].step_idx = 0;
                true
            } else {
                false
            }
        }
        Some(LoopState::Each { items, idx, bind }) => {
            if idx + 1 < items.len() {
                let next = idx + 1;
                let next_item = items[next].clone();
                cp.pc_stack[top_idx]
                    .locals
                    .insert("序号".into(), json!(next));
                cp.pc_stack[top_idx].locals.insert(bind.clone(), next_item);
                cp.pc_stack[top_idx].loop_state = Some(LoopState::Each {
                    items,
                    idx: next,
                    bind,
                });
                cp.pc_stack[top_idx].step_idx = 0;
                true
            } else {
                false
            }
        }
        None => false,
    }
}

fn push_frame(cp: &mut Checkpoint, block_id: &str, locals: BTreeMap<String, Value>) {
    cp.pc_stack.push(Frame {
        block_id: block_id.to_string(),
        step_idx: 0,
        loop_state: None,
        locals,
    });
}

// Propagate mutations to variables that already existed in the parent frame, skipping loop headers.
fn write_back_locals(parent: &mut Frame, child: &Frame, loop_bind: Option<&str>) {
    for (k, v) in &child.locals {
        if k == "序号" || loop_bind == Some(k.as_str()) {
            continue;
        }
        if parent.locals.contains_key(k) {
            parent.locals.insert(k.clone(), v.clone());
        }
    }
}

// Expand `{{动作.NAME}}` menus, then render each target's prompt from the template body.
fn build_wake_args(
    score: &Score,
    cp: &Checkpoint,
    w: &crate::score::schema::WakeStep,
    scope: &BTreeMap<String, Value>,
) -> (BTreeMap<String, String>, Vec<String>) {
    let mut out = BTreeMap::new();
    let mut ordered = Vec::new();
    let Some(tpl) = score.templates.get(&w.模板) else {
        return (out, ordered);
    };
    let targets = resolve_source(cp, &w.对象, scope);
    // Declaration order (role_order) so settling follows the roster, not lexical names.
    let roster = cp.ordered_roles();
    let mut seen = std::collections::BTreeSet::new();
    for name in &roster {
        if !targets.iter().any(|t| t.as_str() == Some(name.as_str())) || !seen.insert(name.clone())
        {
            continue;
        }
        render_wake_for(name, score, cp, tpl, scope, &mut out);
        ordered.push(name.clone());
    }
    for t in &targets {
        let Some(role_name) = t.as_str() else {
            continue;
        };
        if seen.insert(role_name.to_string()) {
            render_wake_for(role_name, score, cp, tpl, scope, &mut out);
            ordered.push(role_name.to_string());
        }
    }
    (out, ordered)
}

fn render_wake_for(
    role_name: &str,
    score: &Score,
    cp: &Checkpoint,
    tpl: &crate::score::schema::TemplateSpec,
    scope: &BTreeMap<String, Value>,
    out: &mut BTreeMap<String, String>,
) {
    let mut rscope = scope.clone();
    rscope.insert("role".into(), json!(role_name));
    if let Some(first_param) = tpl.参数.first() {
        rscope.insert(first_param.clone(), json!(role_name));
    }
    let rendered = render_template(&score.templates, cp, &tpl.正文, &rscope);
    out.insert(role_name.to_string(), expand_action_menus(score, &rendered));
}

fn expand_action_menus(score: &Score, body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            let tag = after[..end].trim();
            if let Some(name) = tag
                .strip_prefix("动作.")
                .or_else(|| tag.strip_prefix("action."))
                .or_else(|| tag.strip_prefix("cue."))
            {
                if let Some(spec) = score.actions.get(name.trim()) {
                    out.push_str(&format_action_menu(spec));
                }
            } else {
                out.push_str(&rest[start..start + 2 + end + 2]);
            }
            rest = &after[end + 2..];
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn emit_rel_deltas(
    out: &mut impl Write,
    round: usize,
    deltas: Vec<RelationDelta>,
) -> Result<()> {
    for d in deltas {
        emit_log(
            out,
            json!({
                "type": "relation",
                "round": round,
                "relation": d.relation,
                "op": d.op,
                "from": d.from,
                "to": d.to,
            }),
        )?;
    }
    Ok(())
}

fn emit_log(out: &mut impl Write, data: Value) -> Result<()> {
    // Intentionally omit `state` so `orch` does not rewrite checkpoint.json on every log.
    let frame = json!({ "call": "log", "args": { "data": data } });
    writeln!(out, "{frame}")?;
    out.flush()?;
    Ok(())
}

fn emit_call(
    out: &mut impl Write,
    call: &str,
    args: Value,
    state: Option<&Checkpoint>,
) -> Result<()> {
    let frame = match state {
        Some(cp) => json!({ "call": call, "args": args, "state": cp }),
        None => json!({ "call": call, "args": args }),
    };
    writeln!(out, "{frame}")?;
    out.flush()?;
    Ok(())
}
