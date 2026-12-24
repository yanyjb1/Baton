use std::collections::BTreeMap;
use std::fs;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::engine::protocol::driver::advance;
use crate::engine::protocol::settle::{apply_retry_reply, apply_wake_replies};
use crate::exec::flow::block::BlockTable;
use crate::exec::text::brace;
use crate::exec::text::parse::{parse_slot_spec, SlotKind};
use crate::score::schema::{ActionSpec, Score};
use crate::state::checkpoint::{init_checkpoint, Checkpoint};

// Options for in-memory simulated execution (`baton rehearsal`).
#[derive(Debug, Clone, Default)]
pub struct RehearsalOpts {
    pub roles: usize,
    pub rounds: usize,
    pub seed: u64,
    pub max_steps: Option<usize>,
    pub params: BTreeMap<String, Value>,
    pub script_path: Option<String>,
    pub verbose: bool,
}

#[derive(Debug, Deserialize)]
struct ScriptLine {
    round: usize,
    role: String,
    reply: String,
    #[serde(default)]
    kind: Option<String>,
}

// Run a score in memory with built-in mock replies (or a JSONL script) and print a compact summary.
pub fn run_rehearsal(score: &Score, opts: &RehearsalOpts) -> Result<()> {
    let blocks = BlockTable::from_score(score);
    let role_names: Vec<String> = (1..=opts.roles.max(1)).map(|i| format!("r{i}")).collect();
    let mut params = normalize_params(&opts.params);
    params
        .entry("rounds".into())
        .or_insert_with(|| json!(opts.rounds));
    params
        .entry("seed".into())
        .or_insert_with(|| json!(opts.seed));
    let effective_rounds = params
        .get("rounds")
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or(opts.rounds);
    let max_steps = opts
        .max_steps
        .unwrap_or_else(|| effective_rounds.saturating_mul(20).max(500));

    let script = match &opts.script_path {
        Some(path) => load_script(path)?,
        None => Vec::new(),
    };
    let mut script_used = vec![false; script.len()];
    let mut cp = init_checkpoint(score, 0, &role_names, params);

    let mut steps = 0usize;
    let mut calls: BTreeMap<String, usize> = BTreeMap::new();
    let mut logs: BTreeMap<String, usize> = BTreeMap::new();
    let mut unmatched_count = 0usize;
    let mut missing_required_count = 0usize;
    let mut out_buf: Vec<u8> = Vec::new();
    let mut last_round_summaries: Vec<String> = Vec::new();

    loop {
        if steps >= max_steps {
            anyhow::bail!(
                "rehearsal exceeded {max_steps} suspension steps (possible infinite loop; pass --max-steps to raise the limit)"
            );
        }
        out_buf.clear();
        advance(score, &blocks, &mut cp, &mut out_buf)?;
        steps += 1;

        // Verify checkpoint stays JSON-serializable at every suspension point.
        let encoded = serde_json::to_string(&cp).context("serializing checkpoint")?;
        cp = serde_json::from_str(&encoded).context("deserializing checkpoint")?;

        let raw = String::from_utf8_lossy(&out_buf);
        let mut last_call: Option<String> = None;
        for line in raw.lines() {
            if line.trim().is_empty() {
                continue;
            }
            let frame: Value = serde_json::from_str(line).context("parsing engine frame")?;
            let call = frame.get("call").and_then(Value::as_str).unwrap_or("");
            if call == "log" {
                let data = frame
                    .get("args")
                    .and_then(|a| a.get("data"))
                    .unwrap_or(&Value::Null);
                let kind = data.get("type").and_then(Value::as_str).unwrap_or("custom");
                *logs.entry(kind.to_string()).or_default() += 1;
                if kind == "unmatched" {
                    unmatched_count += data
                        .get("items")
                        .and_then(Value::as_array)
                        .map_or(1, Vec::len);
                } else if kind == "missing_required" {
                    missing_required_count += data
                        .get("items")
                        .and_then(Value::as_array)
                        .map_or(1, Vec::len);
                } else if kind == "round_summary" {
                    let r = data.get("round").and_then(Value::as_u64).unwrap_or(0);
                    let rels = summarize_relations(data.get("relations"));
                    last_round_summaries.push(format!("round={r} {rels}"));
                }
                if opts.verbose {
                    println!("[log] {data}");
                }
            } else {
                *calls.entry(call.to_string()).or_default() += 1;
                last_call = Some(call.to_string());
                if opts.verbose {
                    let args = frame.get("args").unwrap_or(&Value::Null);
                    println!("[call] {call} round={} args={args}", cp.round);
                }
            }
        }

        match last_call.as_deref() {
            Some("wake") => {
                if let Some(pending) = cp.pending_wake.take() {
                    let mut replies = BTreeMap::new();
                    for role in &pending.roles {
                        let reply =
                            take_script_reply(&script, &mut script_used, cp.round, role, "wake")
                                .unwrap_or_else(|| {
                                    default_mock_reply(score, &pending.action_order, role, cp.round)
                                });
                        replies.insert(role.clone(), reply);
                    }
                    out_buf.clear();
                    apply_wake_replies(score, &blocks, &mut cp, &pending, &replies, &mut out_buf)?;
                    drain_logs(
                        &out_buf,
                        &mut logs,
                        &mut unmatched_count,
                        &mut missing_required_count,
                        opts.verbose,
                    )?;
                }
            }
            Some("retry") => {
                if let Some(pending) = cp.pending_retry.take() {
                    let mut replies = BTreeMap::new();
                    let reply = take_script_reply(
                        &script,
                        &mut script_used,
                        cp.round,
                        &pending.role,
                        "retry",
                    )
                    .unwrap_or_else(|| {
                        default_mock_reply(score, &pending.action_order, &pending.role, cp.round)
                    });
                    replies.insert(pending.role.clone(), reply);
                    out_buf.clear();
                    apply_retry_reply(score, &blocks, &mut cp, &pending, &replies, &mut out_buf)?;
                    drain_logs(
                        &out_buf,
                        &mut logs,
                        &mut unmatched_count,
                        &mut missing_required_count,
                        opts.verbose,
                    )?;
                }
            }
            Some("say") | Some("probe") => {}
            Some("next_round") => {
                cp.round += 1;
            }
            Some("stop") | None => break,
            Some(_) => {}
        }
    }

    print_summary(
        &cp,
        steps,
        &calls,
        &logs,
        unmatched_count,
        missing_required_count,
        &last_round_summaries,
    );
    Ok(())
}

fn load_script(path: &str) -> Result<Vec<ScriptLine>> {
    let text = fs::read_to_string(path).with_context(|| format!("reading script `{path}`"))?;
    let mut out = Vec::new();
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let parsed: ScriptLine = serde_json::from_str(trimmed)
            .with_context(|| format!("invalid script JSON at `{path}` line {}", idx + 1))?;
        out.push(parsed);
    }
    Ok(out)
}

fn take_script_reply(
    script: &[ScriptLine],
    used: &mut [bool],
    round: usize,
    role: &str,
    call_kind: &str,
) -> Option<String> {
    for (i, item) in script.iter().enumerate() {
        if used[i] {
            continue;
        }
        let item_kind = item.kind.as_deref().unwrap_or("wake");
        if item.round == round && item.role == role && item_kind == call_kind {
            used[i] = true;
            return Some(item.reply.clone());
        }
    }
    None
}

// Fill required action formats with compact synthetic values; otherwise return an empty reply.
fn default_mock_reply(score: &Score, action_order: &[String], role: &str, round: usize) -> String {
    let mut lines = Vec::new();
    for name in action_order {
        if let Some(spec) = score.actions.get(name) {
            if spec.必填 {
                lines.push(render_mock_action(spec, role, round));
            }
        }
    }
    lines.join("\n")
}

fn render_mock_action(spec: &ActionSpec, role: &str, round: usize) -> String {
    let mut out = String::with_capacity(spec.格式.len() + 16);
    for piece in brace::pieces(&spec.格式) {
        out.push_str(piece.text);
        if let Some(tag) = piece.tag {
            let (_slot_name, kind) =
                parse_slot_spec(tag).unwrap_or((tag.to_string(), SlotKind::Str));
            let val = match kind {
                SlotKind::Int | SlotKind::Float => round.to_string(),
                SlotKind::Bool => "true".to_string(),
                SlotKind::Str => format!("mock_{role}_r{round}"),
            };
            out.push_str(&val);
        }
    }
    out
}

// Strip `{{...}}` wrappers from `--param` values so `matrix.*` reads e.g. `a + b` as a bare expression.
fn normalize_params(params: &BTreeMap<String, Value>) -> BTreeMap<String, Value> {
    let mut out = params.clone();
    for v in out.values_mut() {
        if let Value::String(s) = v {
            if let Some(inner) = s
                .trim()
                .strip_prefix("{{")
                .and_then(|r| r.strip_suffix("}}"))
            {
                if !inner.contains("{{") && !inner.contains("}}") {
                    *v = Value::String(inner.trim().to_string());
                }
            }
        }
    }
    out
}

fn drain_logs(
    buf: &[u8],
    logs: &mut BTreeMap<String, usize>,
    unmatched_count: &mut usize,
    missing_required_count: &mut usize,
    verbose: bool,
) -> Result<()> {
    let raw = String::from_utf8_lossy(buf);
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let frame: Value = serde_json::from_str(line).context("parsing reply log frame")?;
        let data = frame
            .get("args")
            .and_then(|a| a.get("data"))
            .unwrap_or(&Value::Null);
        let kind = data.get("type").and_then(Value::as_str).unwrap_or("custom");
        *logs.entry(kind.to_string()).or_default() += 1;
        if kind == "unmatched" {
            *unmatched_count += data
                .get("items")
                .and_then(Value::as_array)
                .map_or(1, Vec::len);
        } else if kind == "missing_required" {
            *missing_required_count += data
                .get("items")
                .and_then(Value::as_array)
                .map_or(1, Vec::len);
        }
        if verbose {
            println!("[log] {data}");
        }
    }
    Ok(())
}

fn summarize_relations(rels: Option<&Value>) -> String {
    let Some(map) = rels.and_then(Value::as_object) else {
        return String::new();
    };
    let mut parts = Vec::new();
    for (rel_name, graph) in map {
        if let Some(adj) = graph.as_object() {
            let degs: Vec<usize> = adj
                .values()
                .map(|v| v.as_array().map_or(0, Vec::len))
                .collect();
            parts.push(format!("{rel_name}={degs:?}"));
        }
    }
    parts.join(" ")
}

fn print_summary(
    cp: &Checkpoint,
    steps: usize,
    calls: &BTreeMap<String, usize>,
    logs: &BTreeMap<String, usize>,
    unmatched_count: usize,
    missing_required_count: usize,
    summaries: &[String],
) {
    println!(
        "rehearsal ok: stop_round={} steps={steps} roles={}",
        cp.round,
        cp.ordered_roles().len()
    );
    println!("calls: {calls:?}");
    println!("logs: {logs:?}");
    println!("issues: unmatched={unmatched_count} missing_required={missing_required_count}");
    if !summaries.is_empty() {
        println!("round_summaries:");
        for s in summaries {
            println!("  {s}");
        }
    }
}
