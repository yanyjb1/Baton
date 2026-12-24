# State-machine pulse: dispatch subflow stack first, then advance main day schedule.

from core.config import is_weekend, midterm_day, total_days
from flow.common import alive_employees
from flow.dialogue import dispatch_emp_chat, flush_notices, handle_check_balance
from flow.night import collect_night_replies, settle_night_sleep
from flow.phases import (
    apply_boss_dispatch,
    apply_midday_boss,
    build_midday_boss,
    collect_evening_replies,
    collect_work_replies,
    enter_final_boss,
    start_day,
    start_evening,
    start_night,
    start_work_slot,
)
from flow.result import resolve_final
from flow.weekend import collect_weekend_replies, settle_weekend, start_weekend
from flow.work import settle_work_slot
from parser import parse_messages
from plugins import handle_subflow, run_hook
from settings import BOSS_ROLE
from text import T
from text.events import ev_phase, ev_public, ev_whisper


def _resume_after_subflow(state: dict, target: str | None, events: list) -> dict:
    if target == "start_evening":
        return start_evening(state, events)
    if target == "start_afternoon":
        return start_work_slot(state, "afternoon", events)
    if target == "start_night":
        return start_night(state, events)
    return start_evening(state, events)


def step(state: dict, replies: dict) -> tuple[dict, dict, list, bool]:
    events: list = []
    state["advance_round"] = False

    if state.get("subflow_stack"):
        next_wake, return_to = handle_subflow(state, replies, events)
        if next_wake:
            return state, next_wake, events, False
        return state, _resume_after_subflow(state, return_to, events), events, False

    phase = state["phase"]

    if phase == "init":
        state["day"], state["slot"], state["phase"] = 1, "icebreaker", "icebreaker_boss"
        label, text = T.phases.icebreaker_banner()
        events.append(ev_phase(label, text))
        return (
            state,
            {BOSS_ROLE: T.prompts.build_icebreaker_boss_prompt(state)},
            events,
            False,
        )

    if phase == "icebreaker_boss":
        apply_boss_dispatch(state, replies.get(BOSS_ROLE, ""), events)
        state["phase"] = "icebreaker_emp"
        return (
            state,
            {
                n: T.prompts.build_icebreaker_emp_prompt(state, n)
                for n in alive_employees(state)
            },
            events,
            False,
        )

    if phase == "icebreaker_emp":
        for sender, text in replies.items():
            if sender in state["employees"] and state["employees"][sender].get(
                "alive", True
            ):
                handle_check_balance(state["employees"][sender], sender, text, events)
                dispatch_emp_chat(state, sender, text, events, fallback_public=True)
        return state, start_day(state, 1, events, keep_today_public=True), events, False

    if phase == "boss_dispatch":
        apply_boss_dispatch(state, replies.get(BOSS_ROLE, ""), events)
        return state, start_work_slot(state, "morning", events), events, False

    if phase == "boss_crisis_dispatch":
        apply_boss_dispatch(state, replies.get(BOSS_ROLE, ""), events)
        return state, start_work_slot(state, "afternoon", events), events, False

    if phase == "midday_boss":
        return (
            state,
            apply_midday_boss(state, replies.get(BOSS_ROLE, ""), events),
            events,
            False,
        )

    if phase in ("work_open", "work_dm"):
        next_pending = collect_work_replies(
            state, replies, events, is_followup=(phase == "work_dm")
        )
        if next_pending:
            state["phase"], state["pending_dms"] = "work_dm", next_pending
            wake = {
                t: T.prompts.build_dm_followup_prompt(state, t, msgs, is_night=False)
                for t, msgs in next_pending.items()
            }
            flush_notices(state, next_pending.keys())
            return state, wake, events, False
        settle_work_slot(state, events)
        if not alive_employees(state):
            state["advance_round"] = True
            return state, enter_final_boss(state, events), events, False
        if state["slot"] == "morning":
            if state["day"] == midterm_day(state):
                return state, build_midday_boss(state, events), events, False
            if state.get("public_crisis_today"):
                state["phase"] = "boss_crisis_dispatch"
                label, text = T.phases.crisis_dispatch_banner(state["day"])
                events.append(ev_phase(label, text))
                return (
                    state,
                    {
                        BOSS_ROLE: T.prompts.build_boss_dispatch_prompt(
                            state, is_crisis=True
                        )
                    },
                    events,
                    False,
                )
            return state, start_work_slot(state, "afternoon", events), events, False
        hook_wake = run_hook(state, "after_afternoon", "start_evening", events)
        if hook_wake:
            return state, hook_wake, events, False
        return state, start_evening(state, events), events, False

    if phase == "evening_emp":
        collect_evening_replies(state, replies, events)
        state["phase"] = "evening_boss"
        return (
            state,
            {BOSS_ROLE: T.prompts.build_evening_boss_prompt(state)},
            events,
            False,
        )

    if phase == "evening_boss":
        boss_text = replies.get(BOSS_ROLE, "")
        publics, dms, _ = parse_messages(boss_text, BOSS_ROLE)
        if publics:
            combined = " ".join(publics)
            state["boss_evening_public"] = combined
            state["recent_public"].append(f"{BOSS_ROLE}：{combined}")
            events.append(ev_public(BOSS_ROLE, combined))
        elif boss_text.strip():
            state["boss_evening_public"] = boss_text.strip()[:300]
            events.append(ev_public(BOSS_ROLE, state["boss_evening_public"]))
        for target, msg in dms:
            if target in state["employees"] and state["employees"][target].get(
                "alive", True
            ):
                state["employees"][target]["inbox_boss"].append(msg)
                events.append(ev_whisper(BOSS_ROLE, target, msg, [BOSS_ROLE, target]))
        if not alive_employees(state):
            state["advance_round"] = True
            return state, enter_final_boss(state, events), events, False
        return state, start_night(state, events), events, False

    if phase in ("night_open", "night_dm"):
        is_followup = phase == "night_dm"
        next_pending = collect_night_replies(state, replies, events, is_followup)
        if next_pending:
            state["phase"], state["pending_dms"] = "night_dm", next_pending
            wake = {
                t: T.prompts.build_dm_followup_prompt(state, t, msgs, is_night=True)
                for t, msgs in next_pending.items()
            }
            flush_notices(state, next_pending.keys())
            return state, wake, events, False
        settle_night_sleep(state, events)
        state["advance_round"] = True
        if state["day"] < total_days(state):
            next_day = state["day"] + 1
            if is_weekend(state, next_day):
                return state, start_weekend(state, next_day, events), events, False
            return state, start_day(state, next_day, events), events, False
        return state, enter_final_boss(state, events), events, False

    if phase in ("weekend_open", "weekend_dm"):
        is_followup = phase == "weekend_dm"
        next_pending = collect_weekend_replies(state, replies, events, is_followup)
        if next_pending:
            state["phase"], state["pending_dms"] = "weekend_dm", next_pending
            wake = {
                t: T.prompts.build_dm_followup_prompt(state, t, msgs, is_night=True)
                for t, msgs in next_pending.items()
            }
            flush_notices(state, next_pending.keys())
            return state, wake, events, False
        settle_weekend(state, events)
        state["advance_round"] = True
        if state["day"] < total_days(state):
            next_day = state["day"] + 1
            if is_weekend(state, next_day):
                return state, start_weekend(state, next_day, events), events, False
            return state, start_day(state, next_day, events), events, False
        return state, enter_final_boss(state, events), events, False

    if phase == "final_boss":
        stop = resolve_final(state, replies.get(BOSS_ROLE, ""), events)
        return state, {}, events, stop

    return state, {}, [], True
