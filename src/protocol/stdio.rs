// stdin/stdout protocol event loop: decode one inbound line, apply it to the checkpoint, stream any
// stateless log frames straight out, and write the next stateful call frame.
use std::io::{self, BufRead, Write};

use anyhow::{Context, Result};

use crate::machine::exec::block::BlockTable;
use crate::machine::settle::handle_result;
use crate::machine::state::checkpoint::{init_checkpoint, Checkpoint, PendingWake};
use crate::protocol::wire::{emit_call, emit_log, pump, InboundEvent, Outcome};
use crate::score::schema::Score;

// Stream consecutive log frames until the machine hits a suspension call carrying state.
fn pump_and_emit(
    out: &mut impl Write,
    score: &Score,
    blocks: &BlockTable,
    cp: &mut Checkpoint,
) -> Result<()> {
    loop {
        match pump(score, blocks, cp)? {
            Outcome::Log(data) => emit_log(out, data)?,
            Outcome::Call(call) => {
                emit_call(out, &call.verb, cp)?;
                return Ok(());
            }
        }
    }
}

// Run the judge protocol loop over stdin/stdout: strictly one stateful call or log per event.
pub fn run_stdio(score: &Score) -> Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    let blocks = BlockTable::from_score(score);
    let mut cp: Option<Checkpoint> = None;

    for line in stdin.lock().lines() {
        let line = line.context("reading stdin")?;
        if line.trim().is_empty() {
            continue;
        }
        let evt: InboundEvent =
            serde_json::from_str(&line).with_context(|| format!("invalid inbound JSON: {line}"))?;

        match evt.event.as_str() {
            "start" => {
                let mut state = init_checkpoint(score, evt.round, &evt.roles, evt.params);
                pump_and_emit(&mut out, score, &blocks, &mut state)?;
                cp = Some(state);
            }
            "load" => {
                if let Some(raw) = evt.state {
                    if !raw.is_null() {
                        let state: Checkpoint = serde_json::from_value(raw)
                            .context("deserializing checkpoint state")?;
                        cp = Some(state);
                    }
                }
            }
            "result" => {
                let call = evt.call.as_deref().unwrap_or("");
                let state = cp.as_mut().context("received `result` before start/load")?;
                state.round = evt.round;
                let pending_wake = if call == "wake" {
                    state
                        .pending_wake
                        .take()
                        .context("received `wake` result with no pending_wake")?
                } else {
                    PendingWake {
                        roles: Vec::new(),
                        action_order: Vec::new(),
                    }
                };
                let pending_retry = if call == "retry" {
                    Some(
                        state
                            .pending_retry
                            .take()
                            .context("received `retry` result with no pending_retry")?,
                    )
                } else {
                    None
                };
                handle_result(
                    score,
                    &blocks,
                    state,
                    call,
                    pending_wake,
                    pending_retry,
                    evt.result.as_ref(),
                )?;
                pump_and_emit(&mut out, score, &blocks, state)?;
            }
            "end" => {
                let reason = evt.reason.as_deref().unwrap_or("unspecified");
                eprintln!("baton: upstream ended the run: {reason}");
                break;
            }
            other => eprintln!("baton: ignoring unknown event `{other}`"),
        }
    }
    Ok(())
}
