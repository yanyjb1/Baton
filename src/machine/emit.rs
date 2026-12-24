// Typed machine output: the wire calls and log events the state machine emits. Pure data, no JSON
// key literals and no I/O; the protocol layer is the only place that turns these into bytes.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::machine::exec::step::mutate::RelationDelta;
use crate::machine::state::checkpoint::Checkpoint;

// A log event produced by the machine, one variant per event kind. Serialized only as opaque state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum LogData {
    Relation {
        round: usize,
        relation: String,
        op: String,
        from: String,
        to: Value,
    },
    Action {
        round: usize,
        actor: String,
        kind: String,
        slots: BTreeMap<String, Value>,
    },
    Unmatched {
        round: usize,
        items: Vec<UnmatchedItem>,
    },
    MissingRequired {
        round: usize,
        items: Vec<MissingItem>,
    },
    RetryError {
        round: usize,
        role: String,
        error: String,
    },
    WakeSkipped {
        round: usize,
        reason: String,
    },
    SaySkipped {
        round: usize,
        to: String,
        reason: String,
    },
    Record(Value),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UnmatchedItem {
    pub role: String,
    pub lines: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MissingItem {
    pub role: String,
    pub missing: Vec<String>,
}

// The typed verb the machine suspends on: one variant per built-in call, args in Rust fields.
pub enum CallVerb {
    Say {
        to: String,
        text: String,
    },
    Wake(BTreeMap<String, String>),
    Probe {
        who: Vec<String>,
        ask: Vec<String>,
        times: usize,
    },
    NextRound,
    Retry {
        role: String,
    },
    Stop,
}

// One wire call the machine suspends on: the typed verb plus the resumable state snapshot.
pub struct Call {
    pub verb: CallVerb,
    pub state: Checkpoint,
}

// The outcome of one advance: an optional terminal call, and an optional surfaced log (never both).
pub struct Output {
    pub call: Option<Call>,
    pub emit: Option<LogData>,
}

// Convert relation-edge deltas into typed relation log events (only called when a score opts in).
pub fn relation_logs(round: usize, deltas: Vec<RelationDelta>) -> Vec<LogData> {
    deltas
        .into_iter()
        .map(|d| LogData::Relation {
            round,
            relation: d.relation,
            op: d.op.to_string(),
            from: d.from,
            to: d.to,
        })
        .collect()
}
