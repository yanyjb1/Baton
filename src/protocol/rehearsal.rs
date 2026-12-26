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
use crate::score::syntax::lexicon::resolve_role_field;
use crate::score::syntax::path::{Path as ScorePath, Root, Seg};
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

// Mutable tallies gathered across one rehearsal run.
struct Tally {
    calls: BTreeMap<String, usize>,
    logs: BTreeMap<String, usize>,
    unmatched: usize,
    missing_required: usize,
    round_summaries: Vec<String>,
}

// Run a score in memory with a mock upstream (scripted or seeded-random replies) and print a summary.
pub fn run_rehearsal(score: &Score, opts: &RehearsalOpts) -> Result<()> {
    let blocks = BlockTable::from_score(score);
    let mut params = normalize_params(&opts.params);
    let role_list = load_roles(opts, &mut params)?;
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
    let mut tally = Tally {
        calls: BTreeMap::new(),
        logs: BTreeMap::new(),
        unmatched: 0,
        missing_required: 0,
        round_summaries: Vec::new(),
    };

    let mut steps = 0usize;
    loop {
        if steps >= max_steps {
            anyhow::bail!(
                "rehearsal exceeded {max_steps} suspension steps (possible infinite loop; pass --max-steps to raise the limit)"
            );
        }

        // Surface any buffered log before advancing, mirroring the real drive loop.
        if let Some(log) = drain(&mut cp) {
            tally.record(&log, opts.verbose);
            continue;
        }

        let out = advance(score, &blocks, &mut cp)?;
        steps += 1;

        // Verify checkpoint stays JSON-serializable at every suspension point.
        let encoded = serde_json::to_string(&cp).context("serializing checkpoint")?;
        cp = serde_json::from_str(&encoded).context("deserializing checkpoint")?;

        match out.call {
            Some(call) => {
                let name = call_verb_name(&call.verb);
                *tally.calls.entry(name.to_string()).or_default() += 1;
                if opts.verbose {
                    println!("[call] {name} round={}", cp.round);
                }
                match call.verb {
                    CallVerb::Wake(_) => {
                        if let Some(pending) = cp.pending_wake.take() {
                            let mut replies = BTreeMap::new();
                            for role in &pending.roles {
                                let reply = mock_reply(
                                    score,
                                    &script,
                                    &mut script_used,
                                    cp.round,
                                    role,
                                    "wake",
                                    &pending.action_order,
                                    &mut cp,
                                );
                                replies.insert(role.clone(), reply);
                            }
                            apply_wake_replies(score, &mut cp, &pending, &replies)?;
                        }
                    }
                    CallVerb::Retry { .. } => {
                        if let Some(pending) = cp.pending_retry.take() {
                            let mut replies = BTreeMap::new();
                            let reply = mock_reply(
                                score,
                                &script,
                                &mut script_used,
                                cp.round,
                                &pending.role,
                                "retry",
                                &pending.action_order,
                                &mut cp,
                            );
                            replies.insert(pending.role.clone(), reply);
                            apply_retry_reply(score, &mut cp, &pending, &replies)?;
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
                    tally.record(&log, opts.verbose);
                }
            }
        }
    }

    print_summary(&cp, steps, &tally);
    Ok(())
}

impl Tally {
    // Tally one log event by its wire `type`, tracking unmatched/missing issues and round summaries.
    fn record(&mut self, log: &LogData, verbose: bool) {
        let data = log_to_json(log);
        let kind = data.get("type").and_then(Value::as_str).unwrap_or("custom");
        *self.logs.entry(kind.to_string()).or_default() += 1;
        let items = data
            .get("items")
            .and_then(Value::as_array)
            .map_or(1, Vec::len);
        match kind {
            "unmatched" => self.unmatched += items,
            "missing_required" => self.missing_required += items,
            "round_summary" => {
                let r = data.get("round").and_then(Value::as_u64).unwrap_or(0);
                let rels = summarize_relations(data.get("relations"));
                self.round_summaries.push(format!("round={r} {rels}"));
            }
            _ => {}
        }
        if verbose {
            println!("[log] {data}");
        }
    }
}

// Role list from `--orch` when present, otherwise `--roles` synthetic placeholders.
fn load_roles(opts: &RehearsalOpts, params: &mut BTreeMap<String, Value>) -> Result<Vec<RoleInfo>> {
    let Some(orch_path) = &opts.orch_path else {
        return Ok((1..=opts.roles.max(1))
            .map(|i| RoleInfo {
                name: format!("r{i}"),
                ..Default::default()
            })
            .collect());
    };
    let (roles, max_rounds) = load_orch_start(Path::new(orch_path))?;
    if let Some(mr) = max_rounds {
        params
            .entry("max_rounds".into())
            .or_insert_with(|| json!(mr));
    }
    Ok(roles)
}

// Scripted reply when one matches, otherwise a seeded mock filled in from the required actions.
#[allow(clippy::too_many_arguments)]
fn mock_reply(
    score: &Score,
    script: &[ScriptLine],
    used: &mut [bool],
    round: usize,
    role: &str,
    call_kind: &str,
    action_order: &[String],
    cp: &mut Checkpoint,
) -> String {
    take_script_reply(script, used, round, role, call_kind)
        .unwrap_or_else(|| default_mock_reply(score, action_order, role, round, cp))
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
    let lines: Vec<String> = action_order
        .iter()
        .filter_map(|name| score.actions.get(name))
        .filter(|spec| spec.必填)
        .map(|spec| render_mock_action(spec, role, round, cp))
        .collect();
    lines.join("\n")
}

fn render_mock_action(spec: &ActionSpec, role: &str, round: usize, cp: &mut Checkpoint) -> String {
    let mut out = String::with_capacity(spec.格式.len() + 16);
    for piece in brace::pieces(&spec.格式) {
        out.push_str(piece.text);
        if let Some(tag) = piece.tag {
            let (_, kind) = parse_slot_spec(tag).unwrap_or((tag.to_string(), SlotKind::Str));
            let val = match &kind {
                SlotKind::Int => cp.rng.gen_range(0, 100).to_string(),
                SlotKind::Float => format!("{:.2}", cp.rng.next_f64() * 10.0),
                SlotKind::Bool => cp.rng.chance(0.5).to_string(),
                SlotKind::Str => format!("mock_{role}_r{round}_{}", cp.rng.gen_range(0, 1000)),
                SlotKind::Path(path) => sample_slot_path(path, cp)
                    .unwrap_or_else(|| format!("mock_{role}_r{round}_{}", cp.rng.gen_range(0, 1000))),
            };
            out.push_str(&val);
        }
    }
    out
}

fn collect_object_candidates(cur: &Value, segs: &[&str], out: &mut Vec<String>) {
    match segs.split_first() {
        None => match cur {
            Value::Object(map) => out.extend(map.keys().cloned()),
            Value::Array(arr) => {
                for v in arr {
                    if let Some(s) = v.as_str() {
                        out.push(s.to_string());
                    } else if v.is_number() || v.is_boolean() {
                        out.push(v.to_string());
                    }
                }
            }
            Value::String(s) => out.push(s.clone()),
            other if other.is_number() || other.is_boolean() => out.push(other.to_string()),
            _ => {}
        },
        Some((&head, tail)) => match cur {
            Value::Object(map) => {
                if let Some(next) = map.get(head) {
                    collect_object_candidates(next, tail, out);
                }
            }
            Value::Array(arr) => {
                for item in arr {
                    collect_object_candidates(item, segs, out);
                }
            }
            _ => {}
        },
    }
}

fn sample_slot_path(path: &ScorePath, cp: &mut Checkpoint) -> Option<String> {
    let segs: Vec<&str> = path
        .segs
        .iter()
        .filter_map(|s| match s {
            Seg::Lit(k) => Some(k.as_str()),
            Seg::Dyn(_) => None,
        })
        .collect();
    let mut candidates = Vec::new();
    match path.root {
        Root::Role => {
            if segs.is_empty() {
                candidates = cp.ordered_roles();
            } else {
                let first = resolve_role_field(segs[0]).unwrap_or(segs[0]);
                for role_id in cp.ordered_roles() {
                    let mut cur = cp
                        .roles
                        .get(&role_id)
                        .and_then(Value::as_object)
                        .and_then(|m| m.get(first));
                    for &s in &segs[1..] {
                        cur = cur.and_then(Value::as_object).and_then(|m| m.get(s));
                    }
                    if let Some(s) = cur.and_then(Value::as_str) {
                        candidates.push(s.to_string());
                    }
                }
            }
        }
        Root::Object => {
            if let Some((&first, tail)) = segs.split_first() {
                if let Some(root) = cp.objects.get(first) {
                    collect_object_candidates(root, tail, &mut candidates);
                }
            }
        }
        _ => {}
    }
    if candidates.is_empty() {
        return None;
    }
    let idx = cp.rng.gen_range(0, candidates.len() - 1);
    Some(candidates.swap_remove(idx))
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
    let parts: Vec<String> = map
        .iter()
        .filter_map(|(rel_name, graph)| {
            let adj = graph.as_object()?;
            let degs: Vec<usize> = adj
                .values()
                .map(|v| v.as_array().map_or(0, Vec::len))
                .collect();
            Some(format!("{rel_name}={degs:?}"))
        })
        .collect();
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

fn print_summary(cp: &Checkpoint, steps: usize, tally: &Tally) {
    println!(
        "rehearsal ok: stop_round={} steps={steps} roles={}",
        cp.round,
        cp.ordered_roles().len()
    );
    println!("calls: {:?}", tally.calls);
    println!("logs: {:?}", tally.logs);
    println!(
        "issues: unmatched={} missing_required={}",
        tally.unmatched, tally.missing_required
    );
    if !tally.round_summaries.is_empty() {
        println!("round_summaries:");
        for s in &tally.round_summaries {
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
    let Some(roles_map) = doc.get("roles").and_then(Value::as_object) else {
        return Ok((role_list, max_rounds));
    };
    for (group, spec) in roles_map {
        let base = RoleTemplate {
            group: group.clone(),
            label: spec
                .get("label")
                .and_then(Value::as_str)
                .map(str::to_string),
            vars: role_vars(spec),
        };
        if let Some(csv_rel) = spec.get("from").and_then(Value::as_str) {
            role_list.extend(roles_from_csv(&base, &base_dir.join(csv_rel))?);
        } else if let Some(count) = spec.get("count").and_then(Value::as_u64) {
            role_list.extend(roles_from_count(&base, count));
        } else {
            role_list.push(base.into_info(base.label.clone().or_else(|| Some(base.group.clone()))));
        }
    }
    Ok((role_list, max_rounds))
}

// One role group's declared defaults: static `vars` and `label` shared by every generated role.
struct RoleTemplate {
    group: String,
    label: Option<String>,
    vars: BTreeMap<String, String>,
}

impl RoleTemplate {
    fn into_info(&self, label: Option<String>) -> RoleInfo {
        RoleInfo {
            name: self.group.clone(),
            group: self.group.clone(),
            label,
            vars: self.vars.clone(),
        }
    }
}

fn role_vars(spec: &Value) -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    if let Some(vm) = spec.get("vars").and_then(Value::as_object) {
        for (k, v) in vm {
            let val = match v.as_str() {
                Some(s) => s.to_string(),
                None => v.to_string(),
            };
            vars.insert(k.clone(), val);
        }
    }
    vars
}

// Expand a group from a CSV: one role per data row, `label` column fills the display name.
fn roles_from_csv(base: &RoleTemplate, csv_path: &Path) -> Result<Vec<RoleInfo>> {
    let mut records = csv::read_csv(csv_path)?;
    if records.is_empty() {
        anyhow::bail!("CSV `{}` is empty", csv_path.display());
    }
    let header = records.remove(0);
    let label_at = header.iter().position(|h| h == "label");
    let mut out = Vec::with_capacity(records.len());
    for (idx, row) in records.into_iter().enumerate() {
        let name = format!("{}_{idx}", base.group);
        let mut vars = base.vars.clone();
        let mut label = base.label.clone();
        for (i, (col, val)) in header.iter().zip(row).enumerate() {
            if label_at == Some(i) {
                label = Some(val);
            } else {
                vars.insert(col.clone(), val);
            }
        }
        out.push(RoleInfo {
            name,
            group: base.group.clone(),
            label,
            vars,
        });
    }
    Ok(out)
}

// Expand a group by `count`: sequential names with `{{index}}` / `{{name}}` interpolated in the label.
fn roles_from_count(base: &RoleTemplate, count: u64) -> Vec<RoleInfo> {
    (0..count)
        .map(|idx| {
            let name = format!("{}_{idx}", base.group);
            let mut vars = base.vars.clone();
            vars.insert("name".into(), name.clone());
            vars.insert("index".into(), idx.to_string());
            let label = base
                .label
                .as_deref()
                .map(|p| {
                    p.replace("{{index}}", &idx.to_string())
                        .replace("{{name}}", &name)
                })
                .or_else(|| Some(name.clone()));
            RoleInfo {
                name,
                group: base.group.clone(),
                label,
                vars,
            }
        })
        .collect()
}
