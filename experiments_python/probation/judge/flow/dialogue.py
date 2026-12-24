# Employee chat dispatch: public posts, DM routing/capping, social energy cost, and notice flush.

import random

from catalog import EMPLOYEES
from flow.common import append_social_notice
from parser import (
    cap_employee_dms,
    has_verbal_help_promise,
    parse_check_balance,
    parse_messages,
)
from settings import (
    BOSS_ROLE,
    MAX_DM_TARGETS_PER_TURN,
    SOCIAL_COST_RANGE,
    SOCIAL_WARN_THRESHOLD,
)
from text import T
from text.events import ev_public, ev_whisper


def pair_key(a: str, b: str) -> str:
    return "|".join(sorted((a, b)))


def flush_notices(state: dict, names):
    for name in names:
        if name in state["employees"]:
            emp = state["employees"][name]
            emp["balance_notice"] = []
            emp["skill_notice"] = []
            emp["inbox_treats"] = []
            emp["sleep_notice"] = ""
            emp["social_notice"] = ""
            emp["security_notice"] = ""
            emp["effect_notice"] = []


def reset_slot_msg_counts(state: dict):
    for emp in state["employees"].values():
        emp["slot_msg_count"] = 0


def _charge_social(state: dict, emp: dict, sender: str, msg_count: int):
    if msg_count <= 0:
        return
    prev = emp.get("slot_msg_count", 0)
    rng = random.Random(
        state["seed"]
        + state["day"] * 131
        + hash(state["slot"]) % 997
        + ord(str(EMPLOYEES[sender]["pair_id"])[1]) * 17
        + prev * 31
    )
    emp["energy"] = round(
        max(
            0.01,
            emp["energy"]
            - sum(rng.uniform(*SOCIAL_COST_RANGE) for _ in range(msg_count)),
        ),
        3,
    )
    emp["slot_msg_count"] = prev + msg_count
    if emp["slot_msg_count"] > SOCIAL_WARN_THRESHOLD:
        if prev <= SOCIAL_WARN_THRESHOLD:
            emp["stats"]["social_fatigue_warns"] = (
                emp["stats"].get("social_fatigue_warns", 0) + 1
            )
        append_social_notice(emp, T.settlement.social_fatigue_note())


def _note_dropped_dms(emp: dict, dropped_targets: list):
    if not dropped_targets:
        return
    append_social_notice(
        emp, T.settlement.dropped_dms_note(dropped_targets, MAX_DM_TARGETS_PER_TURN)
    )


def handle_check_balance(emp: dict, sender: str, text: str, events: list):
    if parse_check_balance(text):
        emp["stats"]["balance_checks"] = emp["stats"].get("balance_checks", 0) + 1
        emp["balance_notice"].append(T.settlement.balance_line(emp["money"]))
        events.append(
            ev_whisper(sender, "手机银行", f"主动查看余额：¥{emp['money']}", [sender])
        )


def dispatch_emp_chat(
    state: dict,
    sender: str,
    text: str,
    events: list,
    default_dm_target: str = "",
    allow_public: bool = True,
    fallback_public: bool = False,
    allow_boss_dm: bool = True,
    dm_prefix: str = "",
    max_dm_rounds: int = 0,
    track_verbal_help: bool = False,
    next_pending: dict | None = None,
) -> int:
    emp = state["employees"][sender]
    publics, dms, ended = parse_messages(
        text, sender, default_dm_target=default_dm_target
    )
    dms, dropped = cap_employee_dms(dms)
    _note_dropped_dms(emp, dropped)
    sent_count = 0
    if allow_public:
        pub_list = publics or (
            [text.strip()[:260]] if fallback_public and text.strip() else []
        )
        for msg in pub_list:
            line = f"{sender}：{msg}"
            state["recent_public"].append(line)
            state["today_public"].append(line)
            emp["stats"]["public_msgs"] += 1
            sent_count += 1
            events.append(ev_public(sender, msg))

    dm_sent_count = 0
    for target, msg in dms:
        if target == BOSS_ROLE:
            if allow_boss_dm:
                emp["stats"]["boss_dms"] += 1
                sent_count += 1
                state["today_boss_dms"].append(f"{sender}：{msg}")
                events.append(ev_whisper(sender, BOSS_ROLE, msg, [sender, BOSS_ROLE]))
            continue
        if target not in state["employees"] or not state["employees"][target].get(
            "alive", True
        ):
            continue
        emp["stats"]["dm_sent"] += 1
        sent_count += 1
        dm_sent_count += 1
        events.append(ev_whisper(sender, target, f"{dm_prefix}{msg}", [sender, target]))
        if (
            track_verbal_help
            and has_verbal_help_promise(msg)
            and [sender, target] not in state["verbal_help_promises"]
        ):
            state["verbal_help_promises"].append([sender, target])
        if max_dm_rounds > 0 and not ended and next_pending is not None:
            if any(k in msg for k in ("结束对话", "不回复", "无需回复", "先忙了不回")):
                continue
            pk = pair_key(sender, target)
            rd = state["dm_rounds"].get(pk, 0) + 1
            if rd <= max_dm_rounds:
                state["dm_rounds"][pk] = rd
                next_pending.setdefault(target, []).append(
                    {"from": sender, "text": msg, "round": rd}
                )
    _charge_social(state, emp, sender, sent_count)
    return dm_sent_count
