// Judge protocol main loop over stdin/stdout: read one event, advance the pc_stack to the next suspension point.
use std::collections::{BTreeMap, VecDeque};
use std::io::{self, BufRead, Write};

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::engine::protocol::settle::{emit_call, emit_log, emit_rel_deltas, handle_result};
use crate::exec::flow::block::BlockTable;
use crate::exec::flow::step::{eval_cond, exec_func_call_step, exec_mut_step, merged_locals};
use crate::exec::text::brace;
use crate::exec::text::parse::format_action_menu;
use crate::exec::text::template::render_template;
use crate::lang::operator::builtin::as_num;
use crate::lang::source::{resolve_data_value, resolve_source, resolve_value};
use crate::score::check::extract_action_refs;
use crate::score::schema::{Score, Step};
use crate::state::checkpoint::{
    init_checkpoint, Checkpoint, Frame, LoopState, PendingRetry, PendingWake,
};
use crate::state::paths::{read_path, write_path};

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

fn extract_log_data(buf: &[u8], queue: &mut VecDeque<Value>) -> Result<()> {
    let raw = String::from_utf8_lossy(buf);
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let frame: Value = serde_json::from_str(trimmed).context("parsing outbound log frame")?;
        if frame.get("call").and_then(Value::as_str) == Some("log") {
            let data = frame
                .get("args")
                .and_then(|a| a.get("data"))
                .cloned()
                .unwrap_or(Value::Null);
            queue.push_back(data);
        }
    }
    Ok(())
}

fn emit_pending_log(cp: &mut Checkpoint, out: &mut impl Write) -> Result<bool> {
    let Some(data) = cp.pending_logs.pop_front() else {
        return Ok(false);
    };
    emit_call(out, "log", json!({ "data": data }), Some(cp))?;
    Ok(true)
}

fn drive(
    score: &Score,
    blocks: &BlockTable,
    cp: &mut Checkpoint,
    out: &mut impl Write,
    buf: &mut Vec<u8>,
) -> Result<()> {
    if emit_pending_log(cp, out)? {
        return Ok(());
    }
    buf.clear();
    advance_inner(score, blocks, cp, buf, true)?;
    if emit_pending_log(cp, out)? {
        return Ok(());
    }
    out.write_all(buf)?;
    out.flush()?;
    Ok(())
}

// Run the judge protocol loop over stdin/stdout: strictly one stateful call per event.
pub fn run_stdio(score: &Score) -> Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let blocks = BlockTable::from_score(score);
    let mut cp: Option<Checkpoint> = None;
    let mut buf: Vec<u8> = Vec::new();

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
                drive(score, &blocks, cp.as_mut().unwrap(), &mut out, &mut buf)?;
            }
            "load" => {
                buf.clear();
                if let Some(raw) = evt.state {
                    if !raw.is_null() {
                        let state: Checkpoint = serde_json::from_value(raw)
                            .context("deserializing checkpoint state")?;
                        cp = Some(state);
                    }
                }
            }
            "result" => {
                let call = evt.call.as_deref().unwrap_or("");
                let state = cp.as_mut().context("received `result` before start/load")?;
                state.round = evt.round;
                if call == "log" {
                    drive(score, &blocks, state, &mut out, &mut buf)?;
                    continue;
                }
                let pending_wake = if call == "wake" {
                    state
                        .pending_wake
                        .take()
                        .context("received `wake` result with no pending_wake")?
                } else {
                    PendingWake {
                        roles: Vec::new(),
                        action_order: Vec::new(),
                    }
                };
                let pending_retry = if call == "retry" {
                    Some(
                        state
                            .pending_retry
                            .take()
                            .context("received `retry` result with no pending_retry")?,
                    )
                } else {
                    None
                };
                buf.clear();
                handle_result(
                    score,
                    &blocks,
                    state,
                    call,
                    pending_wake,
                    pending_retry,
                    evt.result.as_ref(),
                    &mut buf,
                )?;
                extract_log_data(&buf, &mut state.pending_logs)?;
                drive(score, &blocks, state, &mut out, &mut buf)?;
            }
            "end" => break,
            other => eprintln!("baton: ignoring unknown event `{other}`"),
        }
    }
    Ok(())
}

// Drive the pc_stack until a suspension point (wake / probe / next_round / stop).
pub(crate) fn advance(
    score: &Score,
    blocks: &BlockTable,
    cp: &mut Checkpoint,
    out: &mut impl Write,
) -> Result<()> {
    advance_inner(score, blocks, cp, out, false)
}

fn advance_inner(
    score: &Score,
    blocks: &BlockTable,
    cp: &mut Checkpoint,
    out: &mut impl Write,
    suspend_on_log: bool,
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
                exec_mut_step(score, cp, step, &mut scope, &mut rel_log)
                    .map_err(|e| anyhow::anyhow!("{block_id}[{step_idx}]: {e}"))?;
                cp.pc_stack[top_idx].locals = scope;
                cp.pc_stack[top_idx].step_idx += 1;
                if suspend_on_log {
                    if !rel_log.is_empty() {
                        for d in rel_log {
                            cp.pending_logs.push_back(json!({
                                "type": "relation",
                                "round": cp.round,
                                "relation": d.relation,
                                "op": d.op,
                                "from": d.from,
                                "to": d.to,
                            }));
                        }
                        return Ok(());
                    }
                } else {
                    emit_rel_deltas(out, cp.round, rel_log)?;
                }
            }
            Step::如果(s) => {
                let cond_ok = eval_cond(cp, &s.条件, &scope)
                    .map_err(|e| anyhow::anyhow!("{block_id}[{step_idx}]: {e}"))?;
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
            Step::调用(target) => {
                let mut rel_log = Vec::new();
                let called_func = exec_func_call_step(score, cp, target, &scope, &mut rel_log)
                    .map_err(|e| anyhow::anyhow!("{block_id}[{step_idx}]: {e}"))?;
                cp.pc_stack[top_idx].step_idx += 1;
                if called_func {
                    if suspend_on_log {
                        if !rel_log.is_empty() {
                            for d in rel_log {
                                cp.pending_logs.push_back(json!({
                                    "type": "relation",
                                    "round": cp.round,
                                    "relation": d.relation,
                                    "op": d.op,
                                    "from": d.from,
                                    "to": d.to,
                                }));
                            }
                            return Ok(());
                        }
                    } else {
                        emit_rel_deltas(out, cp.round, rel_log)?;
                    }
                } else {
                    push_frame(cp, &format!("seg:{target}"), scope);
                }
            }
            Step::记录(data) => {
                let rendered = resolve_data_value(cp, data, &scope);
                cp.pc_stack[top_idx].step_idx += 1;
                if suspend_on_log {
                    cp.pending_logs.push_back(rendered);
                    return Ok(());
                }
                emit_log(out, rendered)?;
            }
            Step::唤醒(w) => {
                let (args, role_list) = build_wake_args(score, cp, w, &scope);
                cp.pc_stack[top_idx].step_idx += 1;
                if role_list.is_empty() {
                    let msg = json!({
                        "type": "wake_skipped",
                        "round": cp.round,
                        "reason": "no valid target roles",
                    });
                    if suspend_on_log {
                        cp.pending_logs.push_back(msg);
                        return Ok(());
                    }
                    emit_log(out, msg)?;
                    continue;
                }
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
                if to != "all" && !cp.roles.contains_key(&to) {
                    let msg = json!({
                        "type": "say_skipped",
                        "round": cp.round,
                        "to": to,
                        "reason": "unknown target role",
                    });
                    if suspend_on_log {
                        cp.pending_logs.push_back(msg);
                        return Ok(());
                    }
                    emit_log(out, msg)?;
                    continue;
                }
                emit_call(out, "say", json!({ "to": to, "text": text }), Some(cp))?;
                return Ok(());
            }
            Step::探针(p) => {
                let who: Vec<String> = resolve_source(cp, &p.对象, &scope)
                    .into_iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .filter(|name| cp.roles.contains_key(name))
                    .collect();
                cp.pc_stack[top_idx].step_idx += 1;
                if who.is_empty() {
                    continue;
                }
                let ask = render_template(&score.templates, cp, &p.话术, &scope);
                let times = p.次数.max(1);
                emit_call(
                    out,
                    "probe",
                    json!({ "who": who, "ask": [ask], "times": times }),
                    Some(cp),
                )?;
                return Ok(());
            }
            Step::推进回合(spec) => {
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
    // Follow the roster order received from `start.roles`.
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
        if !cp.roles.contains_key(role_name) {
            continue;
        }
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
    let rendered = render_template(&score.templates, cp, &tpl.正文, &rscope);
    out.insert(role_name.to_string(), expand_action_menus(score, &rendered));
}

fn expand_action_menus(score: &Score, body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    for piece in brace::pieces(body) {
        out.push_str(piece.text);
        let Some(tag) = piece.tag else {
            break;
        };
        if let Some(name) = brace::action_name(tag) {
            if let Some(spec) = score.actions.get(name.trim()) {
                out.push_str(&format_action_menu(spec));
            }
        } else {
            out.push_str("{{");
            out.push_str(piece.raw);
            out.push_str("}}");
        }
    }
    out
}
