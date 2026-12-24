// JSONL wire codec: the single place that knows the on-the-wire frame key names. Decodes inbound
// events, encodes outbound call/log frames, and pumps the machine while preserving the per-log
// resume protocol (every log frame carries state; the host echoes a `result{call:log}` to continue).
use std::collections::BTreeMap;
use std::io::Write;

use anyhow::Result;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::machine::advance::{advance, drain};
use crate::machine::emit::{Call, CallVerb, LogData};
use crate::machine::exec::block::BlockTable;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::Score;

// One decoded inbound line: an event kind plus its optional fields. Held only at this boundary.
#[derive(Debug, Deserialize)]
pub struct InboundEvent {
    pub event: String,
    #[serde(default)]
    pub round: usize,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub params: BTreeMap<String, Value>,
    #[serde(default)]
    pub state: Option<Value>,
    #[serde(default)]
    pub call: Option<String>,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub reason: Option<String>,
}

// What the machine wants next: a terminal call frame, or a log frame carrying the resumable state.
pub enum Outcome {
    Call(Call),
    Log(Value, Checkpoint),
}

// Serialize one typed log event into its wire JSON payload.
pub fn log_to_json(data: &LogData) -> Value {
    match data {
        LogData::Relation {
            round,
            relation,
            op,
            from,
            to,
        } => json!({
            "type": "relation",
            "round": round,
            "relation": relation,
            "op": op,
            "from": from,
            "to": to,
        }),
        LogData::Action {
            round,
            actor,
            kind,
            slots,
        } => {
            json!({ "type": "action", "round": round, "actor": actor, "kind": kind, "slots": slots })
        }
        LogData::Unmatched { round, items } => {
            json!({ "type": "unmatched", "round": round, "items": items })
        }
        LogData::MissingRequired { round, items } => {
            json!({ "type": "missing_required", "round": round, "items": items })
        }
        LogData::RetryError { round, role, error } => {
            json!({ "type": "retry_error", "round": round, "role": role, "error": error })
        }
        LogData::WakeSkipped { round, reason } => {
            json!({ "type": "wake_skipped", "round": round, "reason": reason })
        }
        LogData::SaySkipped { round, to, reason } => {
            json!({ "type": "say_skipped", "round": round, "to": to, "reason": reason })
        }
        LogData::Record(data) => data.clone(),
    }
}

// Convert one machine `Output` into the next wire outcome to emit (or None to advance again).
// Encode a typed log event into its wire payload and pair it with the resumable state.
fn log_outcome(log: LogData, cp: &Checkpoint) -> Outcome {
    Outcome::Log(log_to_json(&log), cp.clone())
}

// Pump the machine from `cp` until it yields a call or a log to surface, mirroring the original
// `drive`/`emit_pending_log` ordering. Mutates `cp` in place and returns the next outcome.
pub fn pump(score: &Score, blocks: &BlockTable, cp: &mut Checkpoint) -> Result<Outcome> {
    // Surface any log still buffered from a prior suspension before doing more work.
    if let Some(log) = drain(cp) {
        return Ok(log_outcome(log, cp));
    }
    loop {
        let out = advance(score, blocks, cp)?;
        match (out.call, out.emit) {
            (Some(call), _) => return Ok(Outcome::Call(call)),
            (None, Some(log)) => return Ok(log_outcome(log, cp)),
            (None, None) => {
                // Parked after buffering a relation batch: surface the first one.
                if let Some(log) = drain(cp) {
                    return Ok(log_outcome(log, cp));
                }
            }
        }
    }
}

// Encode one call frame: render the typed verb into `{call, args}` and attach its state snapshot.
pub fn emit_call(out: &mut impl Write, verb: &CallVerb, state: &Checkpoint) -> Result<()> {
    let (call, args) = call_frame(verb);
    let frame = json!({ "call": call, "args": args, "state": state });
    writeln!(out, "{frame}")?;
    out.flush()?;
    Ok(())
}

// The single place mapping a typed verb to its wire name and argument object.
fn call_frame(verb: &CallVerb) -> (&'static str, Value) {
    match verb {
        CallVerb::Say { to, text } => ("say", json!({ "to": to, "text": text })),
        CallVerb::Wake(map) => ("wake", serde_json::to_value(map).unwrap_or(Value::Null)),
        CallVerb::Probe { who, ask, times } => {
            ("probe", json!({ "who": who, "ask": ask, "times": times }))
        }
        CallVerb::NextRound => ("next_round", json!({})),
        CallVerb::Retry { role } => ("retry", json!({ "role": role })),
        CallVerb::Stop => ("stop", json!({})),
    }
}

// Encode one log frame with the state that lets the host resume after echoing `result{call:log}`.
pub fn emit_log(out: &mut impl Write, data: Value, state: &Checkpoint) -> Result<()> {
    let frame = json!({ "call": "log", "args": { "data": data }, "state": state });
    writeln!(out, "{frame}")?;
    out.flush()?;
    Ok(())
}

// Write whatever the machine yielded next to `out`.
pub fn emit_outcome(out: &mut impl Write, outcome: Outcome) -> Result<()> {
    match outcome {
        Outcome::Call(call) => emit_call(out, &call.verb, &call.state),
        Outcome::Log(data, state) => emit_log(out, data, &state),
    }
}
