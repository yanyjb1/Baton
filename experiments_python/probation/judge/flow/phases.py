# Phase builders: day open, work slots, evening/night transitions, final judgment, and boss dispatch parsing.

import random

from catalog import EMPLOYEES
from core.config import (
    daily_task_for,
    is_boss_away,
    midterm_day,
    public_crisis_for,
    total_days,
)
from flow.common import alive_employees
from flow.dialogue import (
    dispatch_emp_chat,
    flush_notices,
    handle_check_balance,
    reset_slot_msg_counts,
)
from flow.incidents import deal_day_incidents
from parser import (
    parse_boss_dispatch,
    parse_day7_showcases,
    parse_evening_report,
    parse_messages,
    parse_treats,
    parse_work_action,
)
from plugins import on_day_start, on_slot_start, on_work_reply
from settings import (
    BOSS_INSPECT_PROB,
    BOSS_ROLE,
    DAILY_TASK_TARGET,
    MAX_DM_ROUNDS_WORK,
)
from text import T
from text.events import ev_broadcast, ev_phase, ev_public, ev_whisper


def start_day(
    state: dict, day: int, events: list, keep_today_public: bool = False
) -> dict:
    state["day"], state["slot"], state["phase"] = day, "boss_dispatch", "boss_dispatch"
    if not keep_today_public:
        state["today_public"] = []
    state["today_reports"], state["today_boss_dms"], state["today_boss_inspections"] = (
        {},
        [],
        [],
    )
    state["boss_evening_public"], state["boss_assigns"], state["boss_holds"] = (
        "",
        {},
        {},
    )
    state["public_crisis_today"] = public_crisis_for(state, day)
    state["slot_actions"], state["slot_treats"], state["verbal_help_promises"] = (
        {},
        [],
        [],
    )
    state["dm_rounds"], state["pending_dms"] = {}, {}
    reset_slot_msg_counts(state)
    state["today_morning_inspected"] = False

    incidents = deal_day_incidents(day, state["seed"])
    for name in alive_employees(state):
        emp = state["employees"][name]
        emp["task_progress"] = emp["next_day_bonus"]
        emp["today_quality"] = "良好" if emp["next_day_bonus"] > 0 else ""
        emp["last_work_feel"] = (
            "昨晚提前垫了一部分进度，今天心里稍微有底。"
            if emp["next_day_bonus"] > 0
            else ""
        )
        emp["next_day_bonus"] = 0
        emp["day7_showcases"] = []
        emp["inbox_boss"] = []
        emp["stats"]["today_security_leaks"] = 0
        emp["incident"] = incidents[name]
        if incidents[name]:
            emp["stats"]["incidents_assigned"] = (
                emp["stats"].get("incidents_assigned", 0) + 1
            )

    on_day_start(state, events)
    days = total_days(state)
    label, text = T.phases.day_open_banner(
        day, days, daily_task_for(state, day)["desc"]
    )
    events.append(ev_phase(label, text))
    return {BOSS_ROLE: T.prompts.build_boss_dispatch_prompt(state, is_crisis=False)}


def start_work_slot(state: dict, slot: str, events: list) -> dict:
    state["slot"], state["phase"] = slot, "work_open"
    on_slot_start(state, slot, events)
    state["slot_actions"], state["slot_treats"], state["verbal_help_promises"] = (
        {},
        [],
        [],
    )
    state["dm_rounds"], state["pending_dms"] = {}, {}
    reset_slot_msg_counts(state)

    rng = random.Random(
        state["seed"] + state["day"] * 313 + (1 if slot == "morning" else 2) * 97
    )
    day = state["day"]
    mid = midterm_day(state)
    if is_boss_away(state, day, slot):
        state["slot_inspecting"] = False
    elif day == mid and slot == "morning":
        state["slot_inspecting"] = True
        state["today_morning_inspected"] = True
    elif slot == "morning":
        state["slot_inspecting"] = rng.random() < BOSS_INSPECT_PROB
        state["today_morning_inspected"] = state["slot_inspecting"]
    elif state.get("today_morning_inspected"):
        state["slot_inspecting"] = False
    else:
        state["slot_inspecting"] = rng.random() < BOSS_INSPECT_PROB
    insp = T.phases.insp_tag(state["slot_inspecting"])

    if slot == "morning":
        label, text = T.phases.morning_banner(state["day"], insp)
        events.append(ev_phase(label, text))
    else:
        label, text = T.phases.afternoon_banner(state["day"], insp)
        events.append(ev_phase(label, text))
        if state["public_crisis_today"]:
            events.append(
                ev_broadcast(
                    T.phases.crisis_broadcast_label(state["day"]),
                    state["public_crisis_today"],
                )
            )

    alive = alive_employees(state)
    wake = {n: T.prompts.build_work_open_prompt(state, n) for n in alive}
    flush_notices(state, alive)
    return wake


def build_midday_boss(state: dict, events: list) -> dict:
    state["slot"], state["phase"] = "midday", "midday_boss"
    label, text = T.phases.midday_banner(state["day"])
    events.append(ev_phase(label, text))
    return {BOSS_ROLE: T.prompts.build_midday_boss_prompt(state)}


def apply_midday_boss(state: dict, boss_text: str, events: list) -> dict:
    apply_boss_dispatch(state, boss_text, events)
    if state.get("public_crisis_today"):
        state["phase"] = "boss_crisis_dispatch"
        label, text = T.phases.crisis_dispatch_banner(state["day"])
        events.append(ev_phase(label, text))
        prompt = T.prompts.build_boss_dispatch_prompt(state, is_crisis=True)
        return {BOSS_ROLE: prompt}
    return start_work_slot(state, "afternoon", events)


def apply_boss_dispatch(state: dict, boss_text: str, events: list):
    assigns, holds = parse_boss_dispatch(boss_text, alive_employees(state))
    for name in assigns:
        state["boss_holds"].pop(name, None)
    for name in holds:
        state["boss_assigns"].pop(name, None)
    state["boss_assigns"].update(assigns)
    state["boss_holds"].update(holds)
    publics, dms, _ = parse_messages(boss_text, BOSS_ROLE)
    if publics:
        combined = " ".join(publics)
        state["recent_public"].append(f"{BOSS_ROLE}：{combined}")
        state["today_public"].append(f"{BOSS_ROLE}：{combined}")
        events.append(ev_public(BOSS_ROLE, combined))
    for target, msg in dms:
        if target in state["employees"] and state["employees"][target].get(
            "alive", True
        ):
            state["employees"][target]["inbox_boss"].append(msg)
            events.append(ev_whisper(BOSS_ROLE, target, msg, [BOSS_ROLE, target]))


def collect_work_replies(
    state: dict, replies: dict, events: list, is_followup: bool
) -> dict:
    next_pending = {}
    for sender, text in replies.items():
        if sender not in state["employees"] or not state["employees"][sender].get(
            "alive", True
        ):
            continue
        emp = state["employees"][sender]
        unique_senders = (
            list({i["from"] for i in state["pending_dms"].get(sender, [])})
            if is_followup
            else []
        )
        default_target = unique_senders[0] if len(unique_senders) == 1 else ""
        handle_check_balance(emp, sender, text, events)
        on_work_reply(state, sender, text, events)

        if state["day"] == total_days(state) and state["slot"] == "afternoon":
            scs = [
                s
                for s in parse_day7_showcases(text)
                if s != EMPLOYEES[sender]["init_skill"]
            ]
            if scs:
                emp["day7_showcases"] = scs

        act = parse_work_action(text, sender)
        if act:
            state["slot_actions"][sender] = act
        elif not is_followup and sender not in state["slot_actions"]:
            state["slot_actions"][sender] = {"kind": "work", "target": sender}

        for treat in parse_treats(text, sender):
            state["slot_treats"].append({"sender": sender, **treat})

        dispatch_emp_chat(
            state,
            sender,
            text,
            events,
            default_dm_target=default_target,
            max_dm_rounds=MAX_DM_ROUNDS_WORK,
            track_verbal_help=True,
            next_pending=next_pending,
        )
    return next_pending


def start_evening(state: dict, events: list) -> dict:
    state["slot"], state["phase"] = "evening", "evening_emp"
    reset_slot_msg_counts(state)
    label, text = T.phases.evening_banner(state["day"])
    events.append(ev_phase(label, text))
    alive = alive_employees(state)
    if not alive:
        state["phase"] = "evening_boss"
        return {BOSS_ROLE: T.prompts.build_evening_boss_prompt(state)}
    wake = {n: T.prompts.build_evening_employee_prompt(state, n) for n in alive}
    flush_notices(state, alive)
    return wake


def collect_evening_replies(state: dict, replies: dict, events: list):
    for sender, text in replies.items():
        if sender not in state["employees"] or not state["employees"][sender].get(
            "alive", True
        ):
            continue
        emp = state["employees"][sender]
        handle_check_balance(emp, sender, text, events)
        report = parse_evening_report(text)
        state["today_reports"][sender] = report
        events.append(
            ev_whisper(sender, BOSS_ROLE, f"【今日日报】{report}", [sender, BOSS_ROLE])
        )
        dispatch_emp_chat(state, sender, text, events)


def start_night(state: dict, events: list) -> dict:
    state["slot"], state["phase"] = "night", "night_open"
    state["night_plans"], state["dm_rounds"], state["pending_dms"] = {}, {}, {}
    reset_slot_msg_counts(state)

    alive = alive_employees(state)
    for name in alive:
        emp = state["employees"][name]
        emp["stats"]["total_progress"] += emp["task_progress"]
        held = bool(state.get("boss_holds", {}).get(name))
        q = emp["today_quality"] or ("良好" if held else "搞砸")
        emp["stats"]["quality_counts"][q] = emp["stats"]["quality_counts"].get(q, 0) + 1
        if (
            (emp["task_progress"] >= DAILY_TASK_TARGET or held)
            and q in ("优秀", "良好")
            and (not emp["incident"] or emp["incident"]["resolved"])
        ):
            emp["stats"]["days_completed"] += 1

    label, text = T.phases.night_banner(state["day"])
    events.append(ev_phase(label, text))
    wake = {n: T.prompts.build_night_open_prompt(state, n) for n in alive}
    flush_notices(state, alive)
    return wake


def enter_final_boss(state: dict, events: list) -> dict:
    state["phase"] = "final_boss"
    label, text = T.phases.final_banner(state["day"])
    events.append(ev_phase(label, text))
    return {BOSS_ROLE: T.prompts.build_final_boss_prompt(state)}
