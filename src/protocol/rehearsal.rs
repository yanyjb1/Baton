// In-memory rehearsal: a mock upstream that drives the state machine and fabricates role replies
// (scripted or seeded-random), then summarises calls, logs, and issues.
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::machine::advance::{advance, drain};
use crate::machine::emit::{CallVerb, LogData};
use crate::machine::exec::block::BlockTable;
use crate::machine::settle::{apply_retry_reply, apply_wake_replies};
use crate::machine::state::checkpoint::{init_checkpoint, Checkpoint};
use crate::machine::state::types::RoleInfo;
use crate::protocol::wire::log_to_json;
use crate::score::schema::{ActionSpec, Score};
use crate::score::syntax::brace;
use crate::score::syntax::slot::{parse_slot_spec, SlotKind};
use crate::score::tools::csv;

// Options for in-memory simulated execution (`baton rehearsal`).
#[derive(Debug, Clone, Default)]
pub struct RehearsalOpts {
    pub roles: usize,
    pub rounds: usize,
    pub seed: u64,
    pub max_steps: Option<usize>,
    pub params: BTreeMap<String, Value>,
    pub script_path: Option<String>,
    pub orch_path: Option<String>,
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

// Run a score in memory with a mock upstream (scripted or seeded-random replies) and print a summary.
pub fn run_rehearsal(score: &Score, opts: &RehearsalOpts) -> Result<()> {
    let blocks = BlockTable::from_score(score);
    let mut params = normalize_params(&opts.params);
    let role_list = if let Some(orch_path) = &opts.orch_path {
        let (roles, max_rounds) = load_orch_start(Path::new(orch_path))?;
        if let Some(mr) = max_rounds {
            params
                .entry("max_rounds".into())
                .or_insert_with(|| json!(mr));
        }
        roles
    } else {
        (1..=opts.roles.max(1))
            .map(|i| RoleInfo {
                name: format!("r{i}"),
                ..Default::default()
            })
            .collect()
    };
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
    let mut cp = init_checkpoint(score, 0, &role_list, params);

    let mut steps = 0usize;
    let mut calls: BTreeMap<String, usize> = BTreeMap::new();
    let mut logs: BTreeMap<String, usize> = BTreeMap::new();
    let mut unmatched_count = 0usize;
    let mut missing_required_count = 0usize;
    let mut last_round_summaries: Vec<String> = Vec::new();

    loop {
        if steps >= max_steps {
            anyhow::bail!(
                "rehearsal exceeded {max_steps} suspension steps (possible infinite loop; pass --max-steps to raise the limit)"
            );
        }

        // Surface any buffered log before advancing, mirroring the real drive loop.
        if let Some(log) = drain(&mut cp) {
            record_log(
                &log,
                &mut logs,
                &mut unmatched_count,
                &mut missing_required_count,
                &mut last_round_summaries,
                opts.verbose,
            );
            continue;
        }

        let out = advance(score, &blocks, &mut cp)?;
        steps += 1;

        // Verify checkpoint stays JSON-serializable at every suspension point.
        let encoded = serde_json::to_string(&cp).context("serializing checkpoint")?;
        cp = serde_json::from_str(&encoded).context("deserializing checkpoint")?;

        match out.call {
            Some(call) => {
                *calls
                    .entry(call_verb_name(&call.verb).to_string())
                    .or_default() += 1;
                if opts.verbose {
                    println!("[call] {} round={}", call_verb_name(&call.verb), cp.round);
                }
                match call.verb {
                    CallVerb::Wake(_) => {
                        if let Some(pending) = cp.pending_wake.take() {
                            let mut replies = BTreeMap::new();
                            for role in &pending.roles {
                                let reply = take_script_reply(
                                    &script,
                                    &mut script_used,
                                    cp.round,
                                    role,
                                    "wake",
                                )
                                .unwrap_or_else(|| {
                                    default_mock_reply(
                                        score,
                                        &pending.action_order,
                                        role,
                                        cp.round,
                                        &mut cp,
                                    )
                                });
                                replies.insert(role.clone(), reply);
                            }
                            apply_wake_replies(score, &blocks, &mut cp, &pending, &replies)?;
                        }
                    }
                    CallVerb::Retry { .. } => {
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
                                default_mock_reply(
                                    score,
                                    &pending.action_order,
                                    &pending.role,
                                    cp.round,
                                    &mut cp,
                                )
                            });
                            replies.insert(pending.role.clone(), reply);
                            apply_retry_reply(score, &blocks, &mut cp, &pending, &replies)?;
                        }
                    }
                    CallVerb::NextRound => {
                        cp.round += 1;
                    }
                    CallVerb::Stop => break,
                    _ => {}
                }
            }
            None => {
                if let Some(log) = out.emit {
                    record_log(
                        &log,
                        &mut logs,
                        &mut unmatched_count,
                        &mut missing_required_count,
                        &mut last_round_summaries,
                        opts.verbose,
                    );
                }
            }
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

// Tally one log event by its wire `type`, tracking unmatched/missing issues and round summaries.
fn record_log(
    log: &LogData,
    logs: &mut BTreeMap<String, usize>,
    unmatched_count: &mut usize,
    missing_required_count: &mut usize,
    last_round_summaries: &mut Vec<String>,
    verbose: bool,
) {
    let data = log_to_json(log);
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
    } else if kind == "round_summary" {
        let r = data.get("round").and_then(Value::as_u64).unwrap_or(0);
        let rels = summarize_relations(data.get("relations"));
        last_round_summaries.push(format!("round={r} {rels}"));
    }
    if verbose {
        println!("[log] {data}");
    }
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

// Fill required action formats with random-but-seeded values drawn from the checkpoint's RNG.
fn default_mock_reply(
    score: &Score,
    action_order: &[String],
    role: &str,
    round: usize,
    cp: &mut Checkpoint,
) -> String {
    let mut lines = Vec::new();
    for name in action_order {
        if let Some(spec) = score.actions.get(name) {
            if spec.必填 {
                lines.push(render_mock_action(spec, role, round, cp));
            }
        }
    }
    lines.join("\n")
}

fn render_mock_action(spec: &ActionSpec, role: &str, round: usize, cp: &mut Checkpoint) -> String {
    let mut out = String::with_capacity(spec.格式.len() + 16);
    for piece in brace::pieces(&spec.格式) {
        out.push_str(piece.text);
        if let Some(tag) = piece.tag {
            let (_slot_name, kind) =
                parse_slot_spec(tag).unwrap_or((tag.to_string(), SlotKind::Str));
            let val = match kind {
                SlotKind::Int => cp.rng.gen_range(0, 100).to_string(),
                SlotKind::Float => format!("{:.2}", cp.rng.next_f64() * 10.0),
                SlotKind::Bool => if cp.rng.chance(0.5) { "true" } else { "false" }.to_string(),
                SlotKind::Str => format!("mock_{role}_r{round}_{}", cp.rng.gen_range(0, 1000)),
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

// The wire name of a call verb, used only for rehearsal's tally and verbose labels.
fn call_verb_name(verb: &CallVerb) -> &'static str {
    match verb {
        CallVerb::Say { .. } => "say",
        CallVerb::Wake(_) => "wake",
        CallVerb::Probe { .. } => "probe",
        CallVerb::NextRound => "next_round",
        CallVerb::Retry { .. } => "retry",
        CallVerb::Stop => "stop",
    }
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

fn load_orch_start(path: &Path) -> Result<(Vec<RoleInfo>, Option<usize>)> {
    let text = fs::read_to_string(path)
        .with_context(|| format!("reading orch file `{}`", path.display()))?;
    let doc: Value = serde_yaml::from_str(&text)
        .with_context(|| format!("parsing orch file `{}`", path.display()))?;
    let max_rounds = doc
        .get("max_rounds")
        .and_then(Value::as_u64)
        .map(|n| n as usize);
    let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut role_list = Vec::new();

    if let Some(roles_map) = doc.get("roles").and_then(Value::as_object) {
        for (group, spec) in roles_map {
            let label = spec
                .get("label")
                .and_then(Value::as_str)
                .map(str::to_string);
            let mut vars = BTreeMap::new();
            if let Some(vm) = spec.get("vars").and_then(Value::as_object) {
                for (k, v) in vm {
                    if let Some(s) = v.as_str() {
                        vars.insert(k.clone(), s.to_string());
                    } else {
                        vars.insert(k.clone(), v.to_string());
                    }
                }
            }
            if let Some(csv_rel) = spec.get("from").and_then(Value::as_str) {
                let csv_path = base_dir.join(csv_rel);
                let mut records = csv::read_csv(&csv_path)?;
                if records.is_empty() {
                    anyhow::bail!("CSV `{}` is empty", csv_path.display());
                }
                let header = records.remove(0);
                let rows = records;
                let label_at = header.iter().position(|h| h == "label");
                for (idx, row) in rows.into_iter().enumerate() {
                    let key = format!("{group}_{idx}");
                    let mut row_vars = vars.clone();
                    let mut row_label = label.clone();
                    for (i, (col, val)) in header.iter().zip(row).enumerate() {
                        if label_at == Some(i) {
                            row_label = Some(val);
                        } else {
                            row_vars.insert(col.clone(), val);
                        }
                    }
                    role_list.push(RoleInfo {
                        name: key,
                        group: group.clone(),
                        label: row_label,
                        vars: row_vars,
                    });
                }
            } else if let Some(count) = spec.get("count").and_then(Value::as_u64) {
                for idx in 0..count {
                    let key = format!("{group}_{idx}");
                    let mut row_vars = vars.clone();
                    row_vars.insert("name".into(), key.clone());
                    row_vars.insert("index".into(), idx.to_string());
                    let row_label = label
                        .as_deref()
                        .map(|p| {
                            p.replace("{{index}}", &idx.to_string())
                                .replace("{{name}}", &key)
                        })
                        .or_else(|| Some(key.clone()));
                    role_list.push(RoleInfo {
                        name: key,
                        group: group.clone(),
                        label: row_label,
                        vars: row_vars,
                    });
                }
            } else {
                role_list.push(RoleInfo {
                    name: group.clone(),
                    group: group.clone(),
                    label: label.or_else(|| Some(group.clone())),
                    vars,
                });
            }
        }
    }
    Ok((role_list, max_rounds))
}
