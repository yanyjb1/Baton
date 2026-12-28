// Wake/retry reply settlement: parse replies, run action bodies, and queue typed log events onto the
// checkpoint's pending log buffer for the protocol layer to surface one at a time.
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use anyhow::{Context, Result};
use serde_json::{json, Value};

use crate::machine::emit::{relation_logs, LogData, MissingItem, UnmatchedItem};
use crate::machine::eval::reply::{parse_reply, MatchedAction};
use crate::machine::exec::step::mutate::exec_action;
use crate::machine::state::checkpoint::{Checkpoint, PendingRetry, PendingWake};
use crate::score::schema::Score;

fn handle_wake_result(
    score: &Score,
    cp: &mut Checkpoint,
    pending: &PendingWake,
    result: Option<&Value>,
) -> Result<()> {
    let replies = read_wake_replies(result)?;
    apply_wake_replies(score, cp, pending, &replies)
}

// Settle one re-asked role's fresh reply through the same action pipeline as a wake.
pub(crate) fn apply_retry_reply(
    score: &Score,
    cp: &mut Checkpoint,
    pending: &PendingRetry,
    replies: &BTreeMap<String, String>,
) -> Result<()> {
    let role_name = pending.role.as_str();
    let Some(reply_text) = replies.get(&pending.role) else {
        return Ok(());
    };
    if let Some(Value::Object(map)) = cp.roles.get_mut(role_name) {
        map.insert("最新".into(), json!(reply_text));
    }
    let (matched, unmatched) = parse_reply(reply_text, &score.actions, &pending.action_order, cp, role_name);
    if !unmatched.is_empty() {
        cp.pending_logs.push_back(LogData::Unmatched {
            round: cp.round,
            items: vec![UnmatchedItem {
                role: role_name.to_string(),
                lines: unmatched,
            }],
        });
    }
    let required: Vec<&String> = pending
        .action_order
        .iter()
        .filter(|name| score.actions.get(*name).is_some_and(|spec| spec.必填))
        .collect();
    let missing: Vec<String> = required
        .iter()
        .copied()
        .filter(|name| !matched.get(*name).is_some_and(|v| !v.is_empty()))
        .map(|name| name.clone())
        .collect();
    if !missing.is_empty() {
        cp.pending_logs.push_back(LogData::MissingRequired {
            round: cp.round,
            items: vec![MissingItem {
                role: role_name.to_string(),
                missing,
            }],
        });
    }
    for act_name in &pending.action_order {
        if let Some(instances) = matched.get(act_name) {
            for inst in instances {
                settle_action(score, cp, role_name, act_name, inst)?;
            }
        }
    }
    Ok(())
}

fn handle_retry_result(
    score: &Score,
    cp: &mut Checkpoint,
    pending: &PendingRetry,
    result: Option<&Value>,
) -> Result<()> {
    if let Some(err) = result.and_then(|v| v.get("error")).and_then(Value::as_str) {
        cp.pending_logs.push_back(LogData::RetryError {
            round: cp.round,
            role: pending.role.clone(),
            error: err.to_string(),
        });
        return Ok(());
    }
    let replies = read_wake_replies(result)?;
    apply_retry_reply(score, cp, pending, &replies)
}

// Log one matched action instance, bind its {role, slots} scope, run its body, emit relation deltas.
fn settle_action(
    score: &Score,
    cp: &mut Checkpoint,
    role: &str,
    act_name: &str,
    inst: &MatchedAction,
) -> Result<()> {
    cp.pending_logs.push_back(LogData::Action {
        round: cp.round,
        actor: role.to_string(),
        kind: act_name.to_string(),
        slots: inst.slots.clone(),
    });
    if let Some(Value::Object(role_map)) = cp.roles.get_mut(role) {
        let actions_entry = role_map
            .entry("动作".to_string())
            .or_insert_with(|| json!({}));
        if !actions_entry.is_object() {
            *actions_entry = json!({});
        }
        if let Some(actions_map) = actions_entry.as_object_mut() {
            let record = if inst.slots.is_empty() {
                Value::Bool(true)
            } else {
                Value::Object(inst.slots.clone().into_iter().collect())
            };
            actions_map.insert(act_name.to_string(), record);
        }
    }
    let mut scope = BTreeMap::new();
    scope.insert("role".into(), json!(role));
    for (k, v) in &inst.slots {
        scope.insert(k.clone(), v.clone());
    }
    let mut rel_log = Vec::new();
    exec_action(score, cp, act_name, &mut scope, &mut rel_log)
        .map_err(|e| anyhow::anyhow!("动作 `{act_name}` 执行失败: {e}"))?;
    if cp.log_relations {
        for log in relation_logs(cp.round, rel_log) {
            cp.pending_logs.push_back(log);
        }
    }
    Ok(())
}

pub(crate) fn handle_result(
    score: &Score,
    cp: &mut Checkpoint,
    call: &str,
    pending_wake: PendingWake,
    pending_retry: Option<PendingRetry>,
    result: Option<&Value>,
) -> Result<()> {
    match call {
        "wake" => handle_wake_result(score, cp, &pending_wake, result),
        "retry" => match pending_retry {
            Some(p) => handle_retry_result(score, cp, &p, result),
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
    cp: &mut Checkpoint,
    pending: &PendingWake,
    replies: &BTreeMap<String, String>,
) -> Result<()> {
    let mut unmatched_items = Vec::new();
    let mut missing_items = Vec::new();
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
                missing_items.push(MissingItem {
                    role: role_name.clone(),
                    missing: required.iter().map(|s| (*s).clone()).collect(),
                });
            }
            continue;
        };
        if let Some(Value::Object(map)) = cp.roles.get_mut(role_name) {
            map.insert("最新".into(), json!(reply_text));
        }
        let (matched, unmatched) = parse_reply(reply_text, &score.actions, &pending.action_order, cp, role_name);
        if !unmatched.is_empty() {
            unmatched_items.push(UnmatchedItem {
                role: role_name.clone(),
                lines: unmatched,
            });
        }
        let missing: Vec<String> = required
            .iter()
            .copied()
            .filter(|name| !matched.get(*name).is_some_and(|v| !v.is_empty()))
            .map(|name| name.clone())
            .collect();
        if !missing.is_empty() {
            missing_items.push(MissingItem {
                role: role_name.clone(),
                missing,
            });
        }
        parsed_by_role.push((role_name, matched));
    }
    // Phase 2: settle batch-by-batch per action type across all roles in wake order.
    for act_name in &pending.action_order {
        for (role_name, matched) in &parsed_by_role {
            if let Some(instances) = matched.get(act_name) {
                for inst in instances {
                    settle_action(score, cp, role_name, act_name, inst)?;
                }
            }
        }
    }
    if !unmatched_items.is_empty() {
        cp.pending_logs.push_back(LogData::Unmatched {
            round: cp.round,
            items: unmatched_items,
        });
    }
    if !missing_items.is_empty() {
        cp.pending_logs.push_back(LogData::MissingRequired {
            round: cp.round,
            items: missing_items,
        });
    }
    Ok(())
}
