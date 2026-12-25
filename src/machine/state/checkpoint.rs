use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::machine::ops::rng::Rng;
use crate::machine::state::types::RoleInfo;
use crate::score::schema::{
    field_default, parse_reset_decl, parse_reset_trigger, ResetTrigger, Score,
};
use crate::score::syntax::path::{static_field, static_segs, FieldRef};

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
            .map(|(k, v)| (k.clone(), field_default(v).clone()))
            .collect();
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
            let val = match schema_val {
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

// Unwrap `{ 默认, 重置 }` declarations in a static section map into their initial runtime values.
pub fn unwrap_default_map(map: &BTreeMap<String, Value>) -> BTreeMap<String, Value> {
    map.iter()
        .map(|(k, v)| (k.clone(), field_default(v).clone()))
        .collect()
}

// Look up the declared default value for a top-level field path, ignoring any role name in `roles.<r>.<k>`.
pub fn declared_default(score: &Score, path: &str) -> Option<Value> {
    let segs = static_segs(path);
    let target = static_field(&segs)?;
    let map = match target.section {
        "角色" => &score.role,
        "回合" => &score.round,
        "物" => &score.objects,
        _ => return None,
    };
    map.get(target.field).map(|v| field_default(v).clone())
}

// Collect `(field, default)` pairs from one static map whose `重置` trigger satisfies `pred`.
fn matching_fields(
    map: &BTreeMap<String, Value>,
    pred: &impl Fn(&ResetTrigger) -> bool,
) -> Vec<(String, Value)> {
    map.iter()
        .filter_map(|(k, v)| {
            let (default_val, on) = parse_reset_decl(v)?.ok()?;
            let trigger = parse_reset_trigger(on)?;
            pred(&trigger).then_some((k.clone(), default_val.clone()))
        })
        .collect()
}

// Write `(field, default)` pairs into every role object, or only `only_role` when given.
fn apply_role_resets(cp: &mut Checkpoint, only_role: Option<&str>, targets: &[(String, Value)]) {
    let apply = |map: &mut serde_json::Map<String, Value>| {
        for (field, default_val) in targets {
            map.insert(field.clone(), default_val.clone());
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
}
