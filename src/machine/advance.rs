// Machine core: advance the pc_stack to the next suspension point, returning the typed call it parks
// on or the single log event it surfaces (buffered in `pending_logs` for the per-log resume protocol).
use std::collections::{BTreeMap, HashSet};

use anyhow::Result;
use serde_json::{json, Value};

use crate::machine::emit::{relation_logs, Call, CallVerb, LogData, Output};
use crate::machine::eval::expr::eval_expr_read;
use crate::machine::eval::path::with_read_tracker;
use crate::machine::eval::source::{eval_data, resolve_source};
use crate::machine::eval::template::{render_template, render_wake_template};
use crate::machine::exec::block::BlockTable;
use crate::machine::exec::step::cond::{eval_cond, eval_step_expr, merged_locals};
use crate::machine::exec::step::func::exec_func_call_step;
use crate::machine::exec::step::mutate::{draw_bind, exec_mut_step, split_draw};
use crate::machine::ops::value::as_num;
use crate::machine::state::checkpoint::{
    reset_on_read, reset_on_round_advance, reset_on_wake, unwrap_default_map, Checkpoint, Frame,
    LoopState, PendingRetry, PendingWake,
};
use crate::score::ast::step::Branch;
use crate::score::schema::{clamp_field, CallTarget, Score, Step, TemplateSpec, WakeStep};

pub(crate) fn advance(score: &Score, blocks: &BlockTable, cp: &mut Checkpoint) -> Result<Output> {
    advance_inner(score, blocks, cp)
}

fn park(cp: &mut Checkpoint, log: LogData) -> Output {
    cp.pending_logs.push_back(log);
    Output {
        call: None,
        emit: None,
    }
}

pub(crate) fn drain(cp: &mut Checkpoint) -> Option<LogData> {
    cp.pending_logs.pop_front()
}

fn call(verb: CallVerb) -> Output {
    Output {
        call: Some(Call { verb }),
        emit: None,
    }
}

fn flush_relations(
    cp: &mut Checkpoint,
    rel_log: Vec<crate::machine::exec::step::mutate::RelationDelta>,
) -> Option<Output> {
    if !cp.log_relations {
        return None;
    }
    let mut logs = relation_logs(cp.round, rel_log);
    let first = logs.first()?.clone();
    for extra in logs.drain(1..) {
        cp.pending_logs.push_back(extra);
    }
    Some(Output {
        call: None,
        emit: Some(first),
    })
}

fn branch_id(block_id: &str, step_idx: usize, branch: Branch) -> String {
    format!("{block_id}.{step_idx}.{}", branch.id())
}

fn advance_inner(score: &Score, blocks: &BlockTable, cp: &mut Checkpoint) -> Result<Output> {
    loop {
        let Some(top_idx) = cp.pc_stack.len().checked_sub(1) else {
            return Ok(call(CallVerb::Stop));
        };
        let block_id = cp.pc_stack[top_idx].block_id.clone();
        let step_idx = cp.pc_stack[top_idx].step_idx;
        let steps = blocks.get(&block_id);

        if step_idx >= steps.len() {
            let loop_bind = match &cp.pc_stack[top_idx].loop_state {
                Some(LoopState::Each { bind, .. }) => Some(bind.clone()),
                _ => None,
            };
            if advance_loop(cp, top_idx) {
                continue;
            }
            if let Some(child) = cp.pc_stack.pop() {
                if let Some(parent) = cp.pc_stack.last_mut() {
                    write_back_locals(parent, &child, loop_bind.as_deref());
                }
            }
            continue;
        }

        let mut scope = merged_locals(&cp.pc_stack);
        let fail = |e: String| anyhow::anyhow!("{block_id}[{step_idx}]: {e}");

        match &steps[step_idx] {
            step @ (Step::设(_) | Step::加入(_) | Step::移除(_) | Step::新建(_)) => {
                let mut rel_log = Vec::new();
                exec_mut_step(score, cp, step, &mut scope, &mut rel_log).map_err(fail)?;
                cp.pc_stack[top_idx].locals = scope;
                cp.pc_stack[top_idx].step_idx += 1;
                if let Some(out) = flush_relations(cp, rel_log) {
                    return Ok(out);
                }
            }
            Step::如果(s) => {
                let mut branch = None;
                if eval_cond(cp, &s.条件, &scope).map_err(fail)? {
                    branch = Some(Branch::Then);
                } else {
                    for (i, arm) in s.否则如果.iter().enumerate() {
                        if eval_cond(cp, &arm.条件, &scope).map_err(fail)? {
                            branch = Some(Branch::ElseIf(i));
                            break;
                        }
                    }
                    if branch.is_none() && !s.否则.is_empty() {
                        branch = Some(Branch::Else);
                    }
                }
                cp.pc_stack[top_idx].step_idx += 1;
                if let Some(branch) = branch {
                    push_frame(cp, &branch_id(&block_id, step_idx, branch), scope);
                }
            }
            Step::重复(s) => {
                let max = as_num(&eval_step_expr(cp, &s.次数, &scope).map_err(fail)?)
                    .unwrap_or(0.0)
                    .max(0.0) as usize;
                cp.pc_stack[top_idx].step_idx += 1;
                if max > 0 {
                    scope.insert("序号".into(), json!(0));
                    push_loop_frame(
                        cp,
                        &branch_id(&block_id, step_idx, Branch::Body),
                        scope,
                        LoopState::Repeat { current: 0, max },
                    );
                }
            }
            Step::遍历(s) => {
                let items = resolve_source(cp, &s.来源, &scope).map_err(fail)?;
                let bind = crate::score::syntax::lexicon::normalize_bind(
                    s.记为.as_deref().unwrap_or("项"),
                )
                .to_string();
                cp.pc_stack[top_idx].step_idx += 1;
                if let Some(first) = items.first().cloned() {
                    scope.insert("序号".into(), json!(0));
                    scope.insert(bind.clone(), first);
                    push_loop_frame(
                        cp,
                        &branch_id(&block_id, step_idx, Branch::Body),
                        scope,
                        LoopState::Each {
                            items,
                            idx: 0,
                            bind,
                        },
                    );
                }
            }
            Step::抽卡(s) => {
                let items = resolve_source(cp, &s.来源, &scope).map_err(fail)?;
                let count = match &s.数量 {
                    Some(e) => as_num(&eval_step_expr(cp, e, &scope).map_err(fail)?)
                        .unwrap_or(1.0)
                        .max(0.0) as usize,
                    None => 1,
                };
                let bind = draw_bind(cp, s.记为.as_deref(), &items);
                let (picked, rest) = split_draw(items, count, &mut cp.rng);
                cp.pc_stack[top_idx].step_idx += 1;
                // Push `未中` first so LIFO stack runs `选中` before `未中`.
                for (branch, body, group) in [
                    (Branch::Rest, &s.未中, rest),
                    (Branch::Picked, &s.选中, picked),
                ] {
                    if !body.is_empty() {
                        if let Some(first) = group.first().cloned() {
                            let mut fscope = scope.clone();
                            fscope.insert("序号".into(), json!(0));
                            fscope.insert(bind.clone(), first);
                            push_loop_frame(
                                cp,
                                &branch_id(&block_id, step_idx, branch),
                                fscope,
                                LoopState::Each {
                                    items: group,
                                    idx: 0,
                                    bind: bind.clone(),
                                },
                            );
                        }
                    }
                }
            }
            Step::调用(CallTarget::Func { name, args }) => {
                let mut rel_log = Vec::new();
                exec_func_call_step(score, cp, name, args, &scope, &mut rel_log).map_err(fail)?;
                cp.pc_stack[top_idx].step_idx += 1;
                if let Some(out) = flush_relations(cp, rel_log) {
                    return Ok(out);
                }
            }
            Step::调用(CallTarget::Segment(target)) => {
                cp.pc_stack[top_idx].step_idx += 1;
                push_frame(cp, &format!("seg:{target}"), scope);
            }
            Step::记录(data) => {
                let rendered = eval_data(&score.templates, cp, data, &scope).map_err(fail)?;
                cp.pc_stack[top_idx].step_idx += 1;
                return Ok(park(cp, LogData::Record(rendered)));
            }
            Step::唤醒(w) => {
                let (args, role_list, reads) = build_wake_args(score, cp, w, &scope).map_err(fail)?;
                cp.pc_stack[top_idx].step_idx += 1;
                if role_list.is_empty() {
                    return Ok(park(
                        cp,
                        LogData::WakeSkipped {
                            round: cp.round,
                            reason: "no valid target roles".to_string(),
                        },
                    ));
                }
                let action_order = if !w.结算顺序.is_empty() {
                    w.结算顺序.clone()
                } else {
                    score
                        .templates
                        .get(&w.模板)
                        .map(|t| t.唱词.action_refs())
                        .unwrap_or_default()
                };
                reset_on_wake(score, cp);
                reset_on_read(score, cp, &reads);
                for r in &role_list {
                    cp.last_wake.insert(r.clone(), action_order.clone());
                }
                cp.pending_wake = Some(PendingWake {
                    roles: role_list,
                    action_order,
                });
                return Ok(call(CallVerb::Wake(args)));
            }
            Step::说(s) => {
                let to = render_template(&score.templates, cp, &s.对象, &scope).map_err(fail)?;
                let (text_res, reads) =
                    with_read_tracker(|| render_template(&score.templates, cp, &s.内容, &scope));
                let text = text_res.map_err(fail)?;
                reset_on_read(score, cp, &reads);
                cp.pc_stack[top_idx].step_idx += 1;
                if to != "all" && !cp.roles.contains_key(&to) {
                    return Ok(park(
                        cp,
                        LogData::SaySkipped {
                            round: cp.round,
                            to,
                            reason: "unknown target role".to_string(),
                        },
                    ));
                }
                return Ok(call(CallVerb::Say { to, text }));
            }
            Step::探针(p) => {
                let who: Vec<String> = resolve_source(cp, &p.对象, &scope)
                    .map_err(fail)?
                    .into_iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .filter(|name| cp.roles.contains_key(name))
                    .collect();
                cp.pc_stack[top_idx].step_idx += 1;
                if who.is_empty() {
                    continue;
                }
                let (ask_res, reads) =
                    with_read_tracker(|| render_template(&score.templates, cp, &p.话术, &scope));
                let ask = ask_res.map_err(fail)?;
                reset_on_read(score, cp, &reads);
                let times = p.次数.max(1);
                return Ok(call(CallVerb::Probe {
                    who,
                    ask: vec![ask],
                    times,
                }));
            }
            Step::推进回合(spec) => {
                let mut carried = BTreeMap::new();
                if let Some(s) = spec {
                    for (dst, src) in &s.延续 {
                        let val = eval_expr_read(cp, src, &scope).map_err(fail)?;
                        carried.insert(dst.clone(), val);
                    }
                }
                let old_round = cp.round_vars.clone();
                cp.round_vars = unwrap_default_map(&score.round);
                for (k, v) in carried {
                    let v = clamp_field(score, "回合", &k, v);
                    cp.round_vars.insert(k, v);
                }
                reset_on_round_advance(score, cp, &old_round);
                cp.pc_stack[top_idx].step_idx += 1;
                return Ok(call(CallVerb::NextRound));
            }
            Step::重问(r) => {
                let role = render_template(&score.templates, cp, &r.角色, &scope).map_err(fail)?;
                let action_order = cp.last_wake.get(&role).cloned().unwrap_or_default();
                cp.pending_retry = Some(PendingRetry {
                    role: role.clone(),
                    action_order,
                });
                cp.pc_stack[top_idx].step_idx += 1;
                return Ok(call(CallVerb::Retry { role }));
            }
            Step::结束(_) => {
                cp.pc_stack.clear();
                return Ok(call(CallVerb::Stop));
            }
        }
    }
}

fn advance_loop(cp: &mut Checkpoint, top_idx: usize) -> bool {
    let next = match cp.pc_stack[top_idx].loop_state.take() {
        Some(LoopState::Repeat { current, max }) if current + 1 < max => {
            let next = current + 1;
            cp.pc_stack[top_idx].loop_state = Some(LoopState::Repeat { current: next, max });
            Some((next, None))
        }
        Some(LoopState::Each { items, idx, bind }) if idx + 1 < items.len() => {
            let next = idx + 1;
            let item = items[next].clone();
            cp.pc_stack[top_idx].loop_state = Some(LoopState::Each {
                items,
                idx: next,
                bind: bind.clone(),
            });
            Some((next, Some((bind, item))))
        }
        other => {
            cp.pc_stack[top_idx].loop_state = other;
            None
        }
    };
    let Some((next, each)) = next else {
        return false;
    };
    cp.pc_stack[top_idx]
        .locals
        .insert("序号".into(), json!(next));
    if let Some((bind, item)) = each {
        cp.pc_stack[top_idx].locals.insert(bind, item);
    }
    cp.pc_stack[top_idx].step_idx = 0;
    true
}

fn push_frame(cp: &mut Checkpoint, block_id: &str, locals: BTreeMap<String, Value>) {
    cp.pc_stack.push(Frame {
        block_id: block_id.to_string(),
        step_idx: 0,
        loop_state: None,
        locals,
    });
}

fn push_loop_frame(
    cp: &mut Checkpoint,
    block_id: &str,
    locals: BTreeMap<String, Value>,
    state: LoopState,
) {
    cp.pc_stack.push(Frame {
        block_id: block_id.to_string(),
        step_idx: 0,
        loop_state: Some(state),
        locals,
    });
}

fn write_back_locals(parent: &mut Frame, child: &Frame, loop_bind: Option<&str>) {
    for (k, v) in &child.locals {
        if k == "序号" || loop_bind == Some(k.as_str()) {
            continue;
        }
        if parent.locals.contains_key(k) {
            parent.locals.insert(k.clone(), v.clone());
        }
    }
}

fn build_wake_args(
    score: &Score,
    cp: &mut Checkpoint,
    w: &WakeStep,
    scope: &BTreeMap<String, Value>,
) -> Result<(BTreeMap<String, String>, Vec<String>, HashSet<crate::machine::state::checkpoint::ReadField>), String> {
    let mut out = BTreeMap::new();
    let Some(tpl) = score.templates.get(&w.模板) else {
        return Ok((out, Vec::new(), HashSet::new()));
    };
    let targets = resolve_source(cp, &w.对象, scope)?;
    let mut seen = HashSet::with_capacity(targets.len());
    let mut ordered = Vec::new();
    let (res, reads) = with_read_tracker(|| -> Result<(), String> {
        for name in targets.iter().filter_map(Value::as_str) {
            if !cp.roles.contains_key(name) || !seen.insert(name) {
                continue;
            }
            render_wake_for(name, score, cp, tpl, scope, &mut out)?;
            ordered.push(name.to_string());
        }
        Ok(())
    });
    res?;
    Ok((out, ordered, reads))
}

fn render_wake_for(
    role_name: &str,
    score: &Score,
    cp: &Checkpoint,
    tpl: &TemplateSpec,
    scope: &BTreeMap<String, Value>,
    out: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let mut rscope = scope.clone();
    rscope.insert("role".into(), json!(role_name));
    if let Some(param) = tpl.参数.first() {
        if let Some(role_val) = cp.roles.get(role_name) {
            rscope.insert(param.clone(), role_val.clone());
        }
    }
    let rendered = render_wake_template(&score.templates, &score.actions, cp, &tpl.唱词, &rscope)?;
    out.insert(role_name.to_string(), rendered);
    Ok(())
}
