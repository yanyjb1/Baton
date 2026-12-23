// Wake/retry reply settlement and the JSONL event emitters shared with the protocol driver.
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};

use anyhow::{Context, Result};
use serde_json::{json, Value};

use crate::exec::flow::block::BlockTable;
use crate::exec::flow::step::{exec_inline_block, RelationDelta};
use crate::exec::text::parse::parse_reply;
use crate::score::schema::Score;
use crate::state::checkpoint::{Checkpoint, PendingRetry, PendingWake};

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
                    scope.insert(k.clone(), v.clone());
                }
                let mut rel_log = Vec::new();
                exec_inline_block(
                    score,
                    blocks,
                    cp,
                    &format!("act:{act_name}"),
                    &mut scope,
                    &mut rel_log,
                )
                .map_err(|e| anyhow::anyhow!("动作 `{act_name}` 执行失败: {e}"))?;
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
    if let Some(err) = result.and_then(|v| v.get("error")).and_then(Value::as_str) {
        emit_log(
            out,
            json!({
                "type": "retry_error",
                "round": cp.round,
                "role": pending.role,
                "error": err,
            }),
        )?;
        return Ok(());
    }
    let replies = read_wake_replies(result)?;
    apply_retry_reply(score, blocks, cp, pending, &replies, out)
}

pub(crate) fn handle_result(
    score: &Score,
    blocks: &BlockTable,
    cp: &mut Checkpoint,
    call: &str,
    pending_wake: PendingWake,
    pending_retry: Option<PendingRetry>,
    result: Option<&Value>,
    out: &mut impl Write,
) -> Result<()> {
    match call {
        "wake" => handle_wake_result(score, blocks, cp, &pending_wake, result, out),
        "retry" => match pending_retry {
            Some(p) => handle_retry_result(score, blocks, cp, &p, result, out),
            None => Ok(()),
        },
        _ => Ok(()),
    }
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
                        scope.insert(k.clone(), v.clone());
                    }
                    let mut rel_log = Vec::new();
                    exec_inline_block(
                        score,
                        blocks,
                        cp,
                        &format!("act:{act_name}"),
                        &mut scope,
                        &mut rel_log,
                    )
                    .map_err(|e| anyhow::anyhow!("动作 `{act_name}` 执行失败: {e}"))?;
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

pub(crate) fn emit_rel_deltas(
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

pub(crate) fn emit_log(out: &mut impl Write, data: Value) -> Result<()> {
    // Rehearsal reads these frames directly; `play` buffers them in `cp.pending_logs` and emits each with `state` for exact `--resume`.
    let frame = json!({ "call": "log", "args": { "data": data } });
    writeln!(out, "{frame}")?;
    out.flush()?;
    Ok(())
}

pub(crate) fn emit_call(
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
