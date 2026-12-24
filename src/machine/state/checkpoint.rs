use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::machine::ops::rng::Rng;
use crate::score::schema::Score;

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
    role_names: &[String],
    params_in: BTreeMap<String, Value>,
) -> Checkpoint {
    // Score-declared `参数` are defaults; caller-supplied params (CLI / orch matrix) override them.
    let mut params = score.params.clone();
    params.extend(params_in);
    let seed = params
        .get("seed")
        .and_then(Value::as_u64)
        .unwrap_or(0xBA70_1234);
    let mut roles = BTreeMap::new();
    for name in role_names {
        let mut props = score.role.clone();
        props.insert("name".into(), json!(name));
        roles.insert(name.clone(), Value::Object(props.into_iter().collect()));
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
        role_order: role_names.to_vec(),
        roles,
        round_vars: score.round.clone(),
        relations,
        objects: score.objects.clone(),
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
