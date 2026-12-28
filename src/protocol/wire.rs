// JSONL wire codec: the single place that knows the on-the-wire frame key names. Decodes inbound
// events, encodes outbound call/log frames, and pumps the machine (streaming stateless log frames
// until the next suspension call, which carries the full resumable checkpoint state).
use std::collections::BTreeMap;
use std::io::Write;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::machine::advance::{advance, drain};
use crate::machine::emit::{Call, CallVerb, LogData};
use crate::machine::exec::block::BlockTable;
use crate::machine::state::checkpoint::Checkpoint;
use crate::machine::state::types::RoleInfo;
use crate::score::schema::Score;

// One decoded inbound line: an event kind plus its optional fields. Held only at this boundary.
#[derive(Debug, Deserialize)]
pub struct InboundEvent {
    pub event: String,
    #[serde(default)]
    pub round: usize,
    #[serde(default)]
    pub roles: Vec<RoleInfo>,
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

// What the machine wants next: a terminal call frame carrying state, or a stateless log frame.
pub enum Outcome {
    Call(Call),
    Log(Value),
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

// Encode a typed log event into its wire payload without cloning the checkpoint.
fn log_outcome(log: LogData) -> Outcome {
    Outcome::Log(log_to_json(&log))
}

// Pump the machine from `cp` until it yields a call or a log to surface, mirroring the original
// `drive`/`emit_pending_log` ordering. Mutates `cp` in place and returns the next outcome.
pub fn pump(score: &Score, blocks: &BlockTable, cp: &mut Checkpoint) -> Result<Outcome> {
    // Surface any log still buffered from a prior suspension before doing more work.
    if let Some(log) = drain(cp) {
        return Ok(log_outcome(log));
    }
    loop {
        let out = advance(score, blocks, cp)?;
        match (out.call, out.emit) {
            (Some(call), _) => return Ok(Outcome::Call(call)),
            (None, Some(log)) => return Ok(log_outcome(log)),
            (None, None) => {
                // Parked after buffering a relation batch: surface the first one.
                if let Some(log) = drain(cp) {
                    return Ok(log_outcome(log));
                }
            }
        }
    }
}

// Encode one call frame directly to `out` without materializing an intermediate `Value` tree.
pub fn emit_call(out: &mut impl Write, verb: &CallVerb, state: &Checkpoint) -> Result<()> {
    #[derive(Serialize)]
    struct CallFrame<'a> {
        call: &'static str,
        args: CallArgs<'a>,
        state: &'a Checkpoint,
    }
    #[derive(Serialize)]
    #[serde(untagged)]
    enum CallArgs<'a> {
        Say {
            to: &'a str,
            text: &'a str,
        },
        Wake(&'a BTreeMap<String, String>),
        Probe {
            who: &'a [String],
            ask: &'a [String],
            times: usize,
        },
        Retry {
            role: &'a str,
        },
        Empty {},
    }

    let (call, args) = match verb {
        CallVerb::Say { to, text } => ("say", CallArgs::Say { to, text }),
        CallVerb::Wake(map) => ("wake", CallArgs::Wake(map)),
        CallVerb::Probe { who, ask, times } => (
            "probe",
            CallArgs::Probe {
                who,
                ask,
                times: *times,
            },
        ),
        CallVerb::NextRound => ("next_round", CallArgs::Empty {}),
        CallVerb::Retry { role } => ("retry", CallArgs::Retry { role }),
        CallVerb::Stop => ("stop", CallArgs::Empty {}),
    };
    let frame = CallFrame { call, args, state };
    serde_json::to_writer(&mut *out, &frame)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

// Encode one stateless log frame; flushed when the following call frame is emitted.
pub fn emit_log(out: &mut impl Write, data: Value) -> Result<()> {
    let frame = json!({ "call": "log", "args": { "data": data } });
    writeln!(out, "{frame}")?;
    Ok(())
}
