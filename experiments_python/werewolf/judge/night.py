"""Night phase state machine: deal roles, wolf chat & kill, seer check, witch action, dawn."""

from __future__ import annotations

from typing import Any

from day import StepOut, begin_day
from parser import (
    parse_seer_check,
    parse_witch_action,
    parse_wolf_chat,
    parse_wolf_kill,
)
from prompts import (
    opening_announcement,
    role_deal_notice,
    seer_prompt,
    witch_prompt,
    wolf_chat_prompt,
    wolf_kill_prompt,
)
from protocol import ev_phase, ev_receipt, ev_whisper
from rules import camp_of
from state import (
    alive_by_role,
    find_role_holder,
    mark_dead,
    reset_night,
    seat_tag,
)


def start_game(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    banner = opening_announcement(state)
    events.append(ev_phase("迷雾庄园 · 开局发牌", banner))
    for player in state["seats"]:
        notice = role_deal_notice(state, player)
        says.append((player, notice))
        events.append(ev_receipt("秘密底牌", notice, visible_to=[player]))
    return start_night(state, says, events, advance_round=False)


def start_next_night(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    state["day"] += 1
    return start_night(state, says, events, advance_round=True)


def start_night(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
    advance_round: bool,
) -> StepOut:
    reset_night(state)
    state["retry_pending"] = {}
    state["advance_round"] = advance_round
    events.append(
        ev_phase(
            f"第 {state['day']} 夜 · 天黑请闭眼",
            "夜幕降临，狼人、预言家与女巫将依次暗中行动。",
        )
    )
    wolves = alive_by_role(state, "werewolf")
    if len(wolves) >= 2:
        state["phase"] = "night_wolf_chat"
        return (
            state,
            says,
            events,
            {w: wolf_chat_prompt(state, w) for w in wolves},
            False,
        )
    if len(wolves) == 1:
        state["phase"] = "night_wolf_kill"
        return (state, says, events, {wolves[0]: wolf_kill_prompt(state)}, False)
    return _enter_seer(state, says, events)


def handle_night_phase(
    state: dict[str, Any],
    replies: dict[str, str],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    phase = state["phase"]

    if phase == "night_wolf_chat":
        wolves = alive_by_role(state, "werewolf")
        for wolf in wolves:
            msg = parse_wolf_chat(replies.get(wolf, ""))
            line = f"{seat_tag(state, wolf)}：{msg}"
            state["night"]["wolf_chat"].append(line)
            events.append(ev_whisper(wolf, "狼人频道", msg, visible_to=list(wolves)))
        state["phase"] = "night_wolf_kill"
        state["retry_pending"] = {}
        prompt = wolf_kill_prompt(state)
        return (state, says, events, {w: prompt for w in wolves}, False)

    if phase == "night_wolf_kill":
        return _handle_wolf_kill(state, replies, says, events)

    if phase == "night_seer":
        return _handle_seer(state, replies, says, events)

    if phase == "night_witch":
        return _handle_witch(state, replies, says, events)

    return (state, says, events, {}, True)


def _handle_wolf_kill(
    state: dict[str, Any],
    replies: dict[str, str],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    wolves = alive_by_role(state, "werewolf")
    targets: dict[str, str | None] = state["night"]["wolf_targets"]
    retry_pending: dict[str, bool] = state["retry_pending"]
    need_retry: dict[str, str] = {}

    for wolf, raw in replies.items():
        parsed = parse_wolf_kill(raw, state["alive"], state["seats"])
        if parsed.ok:
            targets[wolf] = parsed.target if parsed.kind == "kill" else None
        elif not retry_pending.get(wolf):
            retry_pending[wolf] = True
            need_retry[wolf] = wolf_kill_prompt(state, retry=True)
        else:
            targets[wolf] = None

    if need_retry:
        return (state, says, events, need_retry, False)

    # Front-most alive wolf's seat breaks ties when wolves pick different targets.
    ordered_wolves = [p for p in state["seats"] if p in wolves]
    chosen = targets.get(ordered_wolves[0]) if ordered_wolves else None
    state["night"]["kill_target"] = chosen

    kill_desc = seat_tag(state, chosen) if chosen else "空刀"
    receipt = f"狼队最终落刀确认：{kill_desc}。"
    for wolf in wolves:
        says.append((wolf, f"【狼队落刀回执】{receipt}"))
    events.append(ev_receipt("狼队落刀", receipt, visible_to=list(wolves)))
    return _enter_seer(state, says, events)


def _enter_seer(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    seer = find_role_holder(state, "seer")
    if seer is None or len(state["alive"]) <= 1:
        return _enter_witch(state, says, events)
    state["phase"] = "night_seer"
    state["retry_pending"] = {}
    return (state, says, events, {seer: seer_prompt(state, seer)}, False)


def _handle_seer(
    state: dict[str, Any],
    replies: dict[str, str],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    seer = find_role_holder(state, "seer")
    if seer is None:
        return _enter_witch(state, says, events)

    candidates = [p for p in state["alive"] if p != seer]
    parsed = parse_seer_check(replies.get(seer, ""), candidates, state["seats"])
    if not parsed.ok and not state["retry_pending"].get(seer):
        state["retry_pending"][seer] = True
        return (
            state,
            says,
            events,
            {seer: seer_prompt(state, seer, retry=True)},
            False,
        )

    target = (
        parsed.target
        if (parsed.ok and parsed.target)
        else (candidates[0] if candidates else None)
    )
    if target is not None:
        state["night"]["seer_target"] = target
        camp = "狼人" if camp_of(state["roles"][target]) == "wolf" else "好人"
        note = f"查验结果：{seat_tag(state, target)} 是【{camp}】。"
        says.append((seer, f"【预言家验人回执】{note}"))
        events.append(ev_receipt("预言家验人", note, visible_to=[seer]))
    return _enter_witch(state, says, events)


def _witch_capabilities(state: dict[str, Any], witch: str) -> tuple[bool, bool]:
    kill_target: str | None = state["night"]["kill_target"]
    can_save = (
        bool(state["witch_antidote"])
        and kill_target is not None
        and (kill_target != witch or state["day"] == 1)
    )
    can_poison = bool(state["witch_poison"]) and len(state["alive"]) > 1
    return (can_save, can_poison)


def _enter_witch(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    witch = find_role_holder(state, "witch")
    if witch is None:
        return _settle_night(state, says, events)
    can_save, can_poison = _witch_capabilities(state, witch)
    if not can_save and not can_poison:
        return _settle_night(state, says, events)
    state["phase"] = "night_witch"
    state["retry_pending"] = {}
    prompt = witch_prompt(
        state,
        witch,
        state["night"]["kill_target"],
        can_save=can_save,
        can_poison=can_poison,
    )
    return (state, says, events, {witch: prompt}, False)


def _handle_witch(
    state: dict[str, Any],
    replies: dict[str, str],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    witch = find_role_holder(state, "witch")
    if witch is None:
        return _settle_night(state, says, events)

    can_save, can_poison = _witch_capabilities(state, witch)
    poison_cands = [p for p in state["alive"] if p != witch]
    parsed = parse_witch_action(
        replies.get(witch, ""),
        can_save=can_save,
        can_poison=can_poison,
        poison_candidates=poison_cands,
        seats=state["seats"],
    )

    if not parsed.ok and not state["retry_pending"].get(witch):
        state["retry_pending"][witch] = True
        reason_map = {
            "cannot_save": "当前无法使用解药（已用完、今晚无刀口或非首夜不可自救）",
            "cannot_poison": "你的毒药已经用完",
            "invalid_poison_target": "毒药目标无效或不是存活的其他玩家",
            "invalid": "未能识别你的用药选择",
        }
        prompt = witch_prompt(
            state,
            witch,
            state["night"]["kill_target"],
            can_save=can_save,
            can_poison=can_poison,
            retry_reason=reason_map.get(parsed.kind, "指令无效"),
        )
        return (state, says, events, {witch: prompt}, False)

    if parsed.ok and parsed.kind == "save":
        state["witch_antidote"] = False
        state["night"]["witch_saved"] = True
        target = state["night"]["kill_target"]
        note = (
            f"你使用了解药，救下了 {seat_tag(state, target)}。"
            if target
            else "你使用了解药。"
        )
    elif parsed.ok and parsed.kind == "poison" and parsed.target:
        state["witch_poison"] = False
        state["night"]["witch_poison_target"] = parsed.target
        note = f"你使用了毒药，毒杀了 {seat_tag(state, parsed.target)}。"
    else:
        note = "你本夜选择不用药。"

    says.append((witch, f"【女巫回执】{note}"))
    events.append(ev_receipt("女巫行动", note, visible_to=[witch]))
    return _settle_night(state, says, events)


def _settle_night(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    kill_target: str | None = state["night"]["kill_target"]
    saved: bool = state["night"]["witch_saved"]
    poison_target: str | None = state["night"]["witch_poison_target"]

    causes: dict[str, str] = {}
    if kill_target and not saved and kill_target in state["alive"]:
        causes[kill_target] = "wolf"
    if poison_target and poison_target in state["alive"]:
        # Poison overrides wolf kill so a poisoned hunter cannot shoot.
        causes[poison_target] = "poison"

    deaths = [p for p in state["seats"] if p in causes]
    for victim in deaths:
        mark_dead(state, victim, causes[victim])

    state["night"]["deaths"] = deaths
    state["night"]["death_causes"] = causes
    return begin_day(state, says, events)
