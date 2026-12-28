use std::collections::{BTreeMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub type ReadField = (&'static str, Option<String>, String);

use crate::machine::ops::rng::Rng;
use crate::machine::state::types::RoleInfo;
use crate::score::schema::{
    clamp_field, field_default, field_initial, parse_field_decl, parse_reset_trigger, ResetTrigger,
    Score,
};
use crate::score::syntax::lexicon::resolve_role_field;
use crate::score::syntax::path::FieldRef;

// Full serializable runtime state handed to `orch` only at suspension points.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Checkpoint {
    pub round: usize,
    pub rng: Rng,
    pub pc_stack: Vec<Frame>,
    #[serde(default)]
    pub role_order: Vec<String>,
    pub roles: BTreeMap<String, Value>,
    pub round_vars: BTreeMap<String, Value>,
    pub relations: BTreeMap<String, BTreeMap<String, Vec<String>>>,
    pub objects: BTreeMap<String, Value>,
    pub object_seq: BTreeMap<String, usize>,
    pub params: BTreeMap<String, Value>,
    pub pending_wake: Option<PendingWake>,
    #[serde(default)]
    pub pending_retry: Option<PendingRetry>,
    // Opt-in: emit per-step relation-edge delta logs; off by default, a score sets 参数.log_relations=true.
    #[serde(default)]
    pub log_relations: bool,
    #[serde(default)]
    pub last_wake: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub pending_logs: VecDeque<crate::machine::emit::LogData>,
}

impl Checkpoint {
    // Role names in declaration order, with a lexical fallback for pre-role_order checkpoints.
    pub fn ordered_roles(&self) -> Vec<String> {
        if self.role_order.is_empty() {
            self.roles.keys().cloned().collect()
        } else {
            self.role_order.clone()
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Frame {
    pub block_id: String,
    pub step_idx: usize,
    #[serde(default)]
    pub loop_state: Option<LoopState>,
    #[serde(default)]
    pub locals: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LoopState {
    Repeat {
        current: usize,
        max: usize,
    },
    Each {
        items: Vec<Value>,
        idx: usize,
        bind: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingWake {
    pub roles: Vec<String>,
    pub action_order: Vec<String>,
}

// A judge-invoked re-ask waiting on the role's fresh reply before it settles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PendingRetry {
    pub role: String,
    pub action_order: Vec<String>,
}

// Build the initial checkpoint directly from the score without any hidden magic keys.
pub fn init_checkpoint(
    score: &Score,
    round: usize,
    role_list: &[RoleInfo],
    params_in: BTreeMap<String, Value>,
) -> Checkpoint {
    // Score-declared `参数` are defaults; caller-supplied params (CLI / orch matrix) override them.
    let mut params = score.params.clone();
    params.extend(params_in);
    let seed = params
        .get("seed")
        .and_then(Value::as_u64)
        .unwrap_or(0xBA70_1234);
    let role_order: Vec<String> = role_list.iter().map(|r| r.name.clone()).collect();
    let mut roles = BTreeMap::new();
    for info in role_list {
        let mut props: BTreeMap<String, Value> = score
            .role
            .iter()
            .map(|(k, v)| {
                let key = resolve_role_field(k).unwrap_or(k.as_str()).to_string();
                (key, field_initial(v))
            })
            .collect();
        props.entry("动作".into()).or_insert_with(|| json!({}));
        props.insert("name".into(), json!(info.name));
        if !info.group.is_empty() {
            props.insert("group".into(), json!(info.group));
        }
        props.insert(
            "label".into(),
            json!(info.label.as_deref().unwrap_or(&info.name)),
        );
        for (k, raw) in &info.vars {
            let schema_val = score.role.get(k).map(field_default);
            let mut val = match schema_val {
                Some(Value::Number(n)) if n.is_i64() => raw
                    .parse::<i64>()
                    .map(Value::from)
                    .unwrap_or_else(|_| json!(raw)),
                Some(Value::Number(_)) => raw
                    .parse::<f64>()
                    .map(Value::from)
                    .unwrap_or_else(|_| json!(raw)),
                Some(Value::Bool(_)) => raw
                    .parse::<bool>()
                    .map(Value::from)
                    .unwrap_or_else(|_| json!(raw)),
                _ => json!(raw),
            };
            val = clamp_field(score, "角色", k.as_str(), val);
            props.insert(k.clone(), val);
        }
        roles.insert(
            info.name.clone(),
            Value::Object(props.into_iter().collect()),
        );
    }
    let mut relations = BTreeMap::new();
    for rel in score.relations.keys() {
        relations.insert(rel.clone(), BTreeMap::new());
    }
    Checkpoint {
        round,
        rng: Rng::from_seed(seed),
        pc_stack: vec![Frame {
            block_id: "outline".into(),
            step_idx: 0,
            loop_state: None,
            locals: BTreeMap::new(),
        }],
        role_order,
        roles,
        round_vars: unwrap_default_map(&score.round),
        relations,
        objects: unwrap_default_map(&score.objects),
        object_seq: BTreeMap::new(),
        log_relations: params
            .get("log_relations")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        params,
        pending_wake: None,
        pending_retry: None,
        last_wake: BTreeMap::new(),
        pending_logs: VecDeque::new(),
    }
}

// Unwrap field declarations in a static section map into their initial runtime values.
pub fn unwrap_default_map(map: &BTreeMap<String, Value>) -> BTreeMap<String, Value> {
    map.iter()
        .map(|(k, v)| (k.clone(), field_initial(v)))
        .collect()
}

// Collect `(field, default)` pairs from one static map whose `重置` trigger satisfies `pred`.
fn matching_fields(
    map: &BTreeMap<String, Value>,
    pred: &impl Fn(&ResetTrigger) -> bool,
) -> Vec<(String, Value)> {
    map.iter()
        .filter_map(|(k, v)| {
            let decl = parse_field_decl(v)?.ok()?;
            let trigger = parse_reset_trigger(decl.reset?)?;
            pred(&trigger).then_some((k.clone(), decl.initial()))
        })
        .collect()
}

// Write `(field, default)` pairs into every role object, or only `only_role` when given.
fn apply_role_resets(cp: &mut Checkpoint, only_role: Option<&str>, targets: &[(String, Value)]) {
    let apply = |map: &mut serde_json::Map<String, Value>| {
        for (field, default_val) in targets {
            let key = resolve_role_field(field).unwrap_or(field.as_str());
            map.insert(key.to_string(), default_val.clone());
        }
    };
    if let Some(rname) = only_role {
        if let Some(Value::Object(map)) = cp.roles.get_mut(rname) {
            apply(map);
        }
        return;
    }
    for role_val in cp.roles.values_mut() {
        if let Value::Object(map) = role_val {
            apply(map);
        }
    }
}

// Reset matching role/object fields; round fields are reset wholesale by the caller when it replaces the map.
fn reset_role_and_objects(
    score: &Score,
    cp: &mut Checkpoint,
    only_role: Option<&str>,
    pred: &impl Fn(&ResetTrigger) -> bool,
) {
    let role_targets = matching_fields(&score.role, pred);
    apply_role_resets(cp, only_role, &role_targets);
    for (field, default_val) in matching_fields(&score.objects, pred) {
        cp.objects.insert(field, default_val);
    }
}

// Reset every `角色` / `回合` / `物` field declared with `重置: 唤醒`.
pub fn reset_on_wake(score: &Score, cp: &mut Checkpoint) {
    let pred = |t: &ResetTrigger| matches!(t, ResetTrigger::Wake);
    reset_role_and_objects(score, cp, None, &pred);
    for (field, default_val) in matching_fields(&score.round, &pred) {
        cp.round_vars.insert(field, default_val);
    }
}

// Reset every `重置: 取用` field that was actually read during a prompt render.
pub fn reset_on_read(score: &Score, cp: &mut Checkpoint, reads: &HashSet<ReadField>) {
    if reads.is_empty() {
        return;
    }
    let pred = |t: &ResetTrigger| matches!(t, ResetTrigger::Read);
    let role_defaults: BTreeMap<String, Value> = matching_fields(&score.role, &pred)
        .into_iter()
        .collect();
    let round_defaults: BTreeMap<String, Value> = matching_fields(&score.round, &pred)
        .into_iter()
        .collect();
    let obj_defaults: BTreeMap<String, Value> = matching_fields(&score.objects, &pred)
        .into_iter()
        .collect();
    for (section, role_opt, field) in reads {
        match *section {
            "角色" => {
                if let (Some(rname), Some(default_val)) = (role_opt.as_deref(), role_defaults.get(field)) {
                    apply_role_resets(cp, Some(rname), &[(field.clone(), default_val.clone())]);
                }
            }
            "回合" => {
                if let Some(default_val) = round_defaults.get(field) {
                    cp.round_vars.insert(field.clone(), default_val.clone());
                }
            }
            "物" => {
                if let Some(default_val) = obj_defaults.get(field) {
                    cp.objects.insert(field.clone(), default_val.clone());
                }
            }
            _ => {}
        }
    }
}

// Reset every field declared with `重置: <section>.<field>` when that static field's value changed.
pub fn reset_on_path_change(
    score: &Score,
    cp: &mut Checkpoint,
    target: &FieldRef,
    only_role: Option<&str>,
) {
    let pred = |t: &ResetTrigger| matches!(t, ResetTrigger::Field { section, field } if *section == target.section && field == target.field);
    reset_role_and_objects(score, cp, only_role, &pred);
    for (field, default_val) in matching_fields(&score.round, &pred) {
        cp.round_vars.insert(field, default_val);
    }
}

// Reset fields on `推进回合`: `重置: 推进回合` plus any `重置: round.<k>` whose value changed.
// Round-section fields need nothing here; the whole round map was already replaced with declared defaults.
pub fn reset_on_round_advance(
    score: &Score,
    cp: &mut Checkpoint,
    old_round: &BTreeMap<String, Value>,
) {
    let new_round = cp.round_vars.clone();
    let pred = |t: &ResetTrigger| match t {
        ResetTrigger::Round => true,
        ResetTrigger::Field {
            section: "回合",
            field,
        } => old_round.get(field) != new_round.get(field),
        _ => false,
    };
    reset_role_and_objects(score, cp, None, &pred);
    // Built-in `角色.动作` defaults to round-scoped reset unless the score declares its own `重置`.
    if !score
        .role
        .keys()
        .any(|k| resolve_role_field(k) == Some("动作"))
    {
        apply_role_resets(cp, None, &[("动作".to_string(), json!({}))]);
    }
}
