"""Day phase state machine: last words, speeches, voting, PK, hunter, and endgame."""

from __future__ import annotations

from typing import Any

from parser import parse_hunter_shot, parse_last_words, parse_speech, parse_vote
from prompts import day_speech_prompt, hunter_prompt, last_words_prompt, vote_prompt
from protocol import (
    ev_broadcast,
    ev_ending,
    ev_phase,
    ev_public,
    ev_receipt,
    ev_settlement,
)
from rules import check_victory, role_label, speech_order, tally_votes
from state import (
    alive_summary,
    mark_dead,
    reset_day_ctx,
    reveal_table,
    seat_tag,
)

StepOut = tuple[
    dict[str, Any], list[tuple[str, str]], list[dict[str, Any]], dict[str, str], bool
]


def finish_game(
    state: dict[str, Any],
    winner: str,
    reason: str,
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    state["phase"] = "ended"
    title = "好人阵营获胜" if winner == "good" else "狼人阵营获胜"
    summary = f"{reason}\n\n全员底牌揭晓：\n{reveal_table(state)}"
    events.append(ev_ending(f"GAME OVER · {title}", summary))
    says.append(("all", f"【游戏结束 · {title}】\n{summary}"))
    return (state, says, events, {}, True)


def check_or_continue(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut | None:
    verdict = check_victory(state["alive"], state["roles"])
    if verdict is None:
        return None
    winner, reason = verdict
    return finish_game(state, winner, reason, says, events)


def start_hunter(
    state: dict[str, Any],
    hunter: str,
    next_phase: str,
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    state["phase"] = "hunter_shot"
    state["hunter_ctx"] = {"hunter": hunter, "next_phase": next_phase, "retried": False}
    events.append(
        ev_receipt(
            "猎人技能",
            "你的猎人技能已触发，请选择开枪目标或不开枪。",
            visible_to=[hunter],
        )
    )
    return (state, says, events, {hunter: hunter_prompt(state, hunter)}, False)


def begin_day(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    reset_day_ctx(state)
    deaths: list[str] = state["night"]["deaths"]
    if deaths:
        death_tags = "、".join(seat_tag(state, p) for p in deaths)
        settle_text = (
            f"天亮了。昨晚倒牌：{death_tags}。\n当前存活：{alive_summary(state)}。"
        )
    else:
        settle_text = (
            f"天亮了。昨晚是平安夜，无人出局。\n当前存活：{alive_summary(state)}。"
        )

    events.append(
        ev_settlement(f"第 {state['day']} 天 · 黎明结算", settle_text, deaths)
    )
    says.append(("all", f"【第 {state['day']} 天 · 黎明】{settle_text}"))

    ended = check_or_continue(state, says, events)
    if ended is not None:
        return ended

    # Night-dead hunter (only if killed by wolf, not poisoned).
    death_causes: dict[str, str] = state["night"]["death_causes"]
    for victim in deaths:
        if state["roles"][victim] == "hunter" and death_causes.get(victim) == "wolf":
            return start_hunter(state, victim, "after_night_hunter", says, events)

    return _after_night_hunter(state, says, events)


def _after_night_hunter(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    ended = check_or_continue(state, says, events)
    if ended is not None:
        return ended

    # Only Night 1 victims get last words.
    if state["day"] == 1 and state["night"]["deaths"]:
        state["night"]["last_words_queue"] = list(state["night"]["deaths"])
        return _next_night_last_words(state, says, events)

    return _begin_day_speeches(state, says, events)


def _next_night_last_words(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    queue: list[str] = state["night"]["last_words_queue"]
    if not queue:
        return _begin_day_speeches(state, says, events)
    speaker = queue.pop(0)
    state["phase"] = "night_last_words"
    state["day_ctx"]["current_speaker"] = speaker
    return (
        state,
        says,
        events,
        {speaker: last_words_prompt(state, "首夜遇害")},
        False,
    )


def _begin_day_speeches(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    deaths: list[str] = state["night"]["deaths"]
    first_victim = deaths[0] if deaths else None
    order = speech_order(state["seats"], state["alive"], state["day"], first_victim)
    state["day_ctx"]["speak_queue"] = order
    order_text = " -> ".join(seat_tag(state, p) for p in order)
    events.append(
        ev_phase(
            f"第 {state['day']} 天 · 白天讨论",
            f"存活 {len(state['alive'])} 人，发言顺序：{order_text}",
        )
    )
    says.append(("all", f"【第 {state['day']} 天 · 白天讨论】发言顺序：{order_text}。"))
    return _next_day_speaker(state, says, events)


def _next_day_speaker(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    queue: list[str] = state["day_ctx"]["speak_queue"]
    if not queue:
        return _begin_vote(
            state, says, events, candidates=list(state["alive"]), is_pk=False
        )
    speaker = queue.pop(0)
    state["phase"] = "day_speak"
    state["day_ctx"]["current_speaker"] = speaker
    return (
        state,
        says,
        events,
        {speaker: day_speech_prompt(state, is_pk=False)},
        False,
    )


def _begin_vote(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
    candidates: list[str],
    is_pk: bool,
) -> StepOut:
    state["phase"] = "day_vote"
    state["day_ctx"]["pk_round"] = is_pk
    state["day_ctx"]["vote_candidates"] = list(candidates)
    state["day_ctx"]["votes"] = {}
    state["retry_pending"] = {}

    if is_pk and len(candidates) < len(state["alive"]):
        voters = [p for p in state["alive"] if p not in candidates]
    else:
        voters = list(state["alive"])
    state["day_ctx"]["voters"] = voters

    label = (
        f"第 {state['day']} 天 · 平票重投"
        if is_pk
        else f"第 {state['day']} 天 · 放逐投票"
    )
    cand_text = "、".join(seat_tag(state, p) for p in candidates)
    events.append(ev_phase(label, f"候选人：{cand_text}。所有有投票权玩家同时盲投。"))
    prompt = vote_prompt(state, candidates, is_pk=is_pk)
    return (state, says, events, {v: prompt for v in voters}, False)


def _begin_pk(
    state: dict[str, Any],
    top_targets: list[str],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    ordered = [p for p in state["seats"] if p in top_targets]
    state["day_ctx"]["pk_candidates"] = list(ordered)
    state["day_ctx"]["pk_queue"] = list(ordered)
    cand_text = "、".join(seat_tag(state, p) for p in ordered)
    events.append(
        ev_phase(
            f"第 {state['day']} 天 · 平票 PK",
            f"平票玩家：{cand_text}，依次进行 PK 发言。",
        )
    )
    says.append(("all", f"【平票 PK】{cand_text} 得票相同，进入 PK 发言环节。"))
    return _next_pk_speaker(state, says, events)


def _next_pk_speaker(
    state: dict[str, Any],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
) -> StepOut:
    queue: list[str] = state["day_ctx"]["pk_queue"]
    if not queue:
        return _begin_vote(
            state,
            says,
            events,
            candidates=list(state["day_ctx"]["pk_candidates"]),
            is_pk=True,
        )
    speaker = queue.pop(0)
    state["phase"] = "day_pk_speak"
    state["day_ctx"]["current_speaker"] = speaker
    return (state, says, events, {speaker: day_speech_prompt(state, is_pk=True)}, False)


def handle_day_phase(
    state: dict[str, Any],
    replies: dict[str, str],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
    start_next_night_fn: Any,
) -> StepOut:
    phase = state["phase"]

    if phase == "night_last_words":
        speaker: str = state["day_ctx"]["current_speaker"]
        speech = parse_last_words(replies.get(speaker, ""))
        events.append(ev_public(speaker, f"【遗言】{speech}"))
        says.append(("all", f"{seat_tag(state, speaker)} 发表遗言：{speech}"))
        return _next_night_last_words(state, says, events)

    if phase == "day_speak":
        speaker = state["day_ctx"]["current_speaker"]
        speech = parse_speech(replies.get(speaker, ""))
        events.append(ev_public(speaker, speech))
        for p in state["alive"]:
            if p != speaker:
                says.append((p, f"{seat_tag(state, speaker)} 发言：{speech}"))
        return _next_day_speaker(state, says, events)

    if phase == "day_pk_speak":
        speaker = state["day_ctx"]["current_speaker"]
        speech = parse_speech(replies.get(speaker, ""))
        events.append(ev_public(speaker, f"【PK】{speech}"))
        for p in state["alive"]:
            if p != speaker:
                says.append((p, f"{seat_tag(state, speaker)} PK发言：{speech}"))
        return _next_pk_speaker(state, says, events)

    if phase == "day_vote":
        return _handle_vote_replies(state, replies, says, events, start_next_night_fn)

    if phase == "exile_last_words":
        exiled: str = state["day_ctx"]["exiled"]
        speech = parse_last_words(replies.get(exiled, ""))
        events.append(ev_public(exiled, f"【遗言】{speech}"))
        says.append(("all", f"{seat_tag(state, exiled)} 发表遗言：{speech}"))
        if state["roles"][exiled] == "hunter":
            return start_hunter(state, exiled, "after_day_hunter", says, events)
        return start_next_night_fn(state, says, events)

    if phase == "hunter_shot":
        return _handle_hunter_reply(state, replies, says, events, start_next_night_fn)

    return (state, says, events, {}, True)


def _handle_vote_replies(
    state: dict[str, Any],
    replies: dict[str, str],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
    start_next_night_fn: Any,
) -> StepOut:
    candidates: list[str] = state["day_ctx"]["vote_candidates"]
    is_pk: bool = state["day_ctx"]["pk_round"]
    votes: dict[str, str | None] = state["day_ctx"]["votes"]
    retry_pending: dict[str, bool] = state["retry_pending"]
    need_retry: dict[str, str] = {}

    for voter, raw in replies.items():
        parsed = parse_vote(raw, candidates, state["seats"])
        if parsed.ok:
            votes[voter] = parsed.target if parsed.kind == "vote" else None
            choice_text = seat_tag(state, parsed.target) if parsed.target else "弃票"
            events.append(
                ev_receipt("投票回执", f"你投给了：{choice_text}", visible_to=[voter])
            )
        elif not retry_pending.get(voter):
            retry_pending[voter] = True
            need_retry[voter] = vote_prompt(state, candidates, is_pk=is_pk, retry=True)
        else:
            votes[voter] = None
            events.append(
                ev_receipt(
                    "投票回执", "未能识别有效目标，按弃票处理。", visible_to=[voter]
                )
            )

    if need_retry:
        return (state, says, events, need_retry, False)

    top_targets, ballots, abstainers = tally_votes(votes)
    lines: list[str] = []
    for target, voters in sorted(ballots.items(), key=lambda kv: -len(kv[1])):
        voter_list = "、".join(seat_tag(state, v) for v in voters)
        lines.append(f"{seat_tag(state, target)}（{len(voters)}票）：{voter_list}")
    if abstainers:
        lines.append("弃票：" + "、".join(seat_tag(state, v) for v in abstainers))
    tally_text = "\n".join(lines) if lines else "全体弃票。"

    if not top_targets:
        msg = f"{tally_text}\n\n全员弃票，今天无人出局。"
        events.append(ev_broadcast(f"第 {state['day']} 天 · 投票结果", msg))
        says.append(("all", f"【第 {state['day']} 天 · 投票结果】\n{msg}"))
        return start_next_night_fn(state, says, events)

    if len(top_targets) > 1:
        tie_names = "、".join(seat_tag(state, t) for t in top_targets)
        if not is_pk:
            msg = f"{tally_text}\n\n{tie_names} 平票，进入 PK 环节。"
            events.append(ev_broadcast(f"第 {state['day']} 天 · 投票结果", msg))
            says.append(("all", f"【第 {state['day']} 天 · 投票结果】\n{msg}"))
            return _begin_pk(state, top_targets, says, events)
        msg = f"{tally_text}\n\n二次投票仍为平票（{tie_names}），今天无人出局。"
        events.append(ev_broadcast(f"第 {state['day']} 天 · 平票重投结果", msg))
        says.append(("all", f"【第 {state['day']} 天 · 平票重投结果】\n{msg}"))
        return start_next_night_fn(state, says, events)

    exiled = top_targets[0]
    mark_dead(state, exiled, "exile")
    state["day_ctx"]["exiled"] = exiled
    msg = f"{tally_text}\n\n{seat_tag(state, exiled)} 得票最高，被投票放逐！"
    events.append(ev_broadcast(f"第 {state['day']} 天 · 放逐公告", msg))
    says.append(("all", f"【第 {state['day']} 天 · 放逐公告】\n{msg}"))

    ended = check_or_continue(state, says, events)
    if ended is not None:
        return ended

    state["phase"] = "exile_last_words"
    return (
        state,
        says,
        events,
        {exiled: last_words_prompt(state, "白天被投票放逐")},
        False,
    )


def _handle_hunter_reply(
    state: dict[str, Any],
    replies: dict[str, str],
    says: list[tuple[str, str]],
    events: list[dict[str, Any]],
    start_next_night_fn: Any,
) -> StepOut:
    ctx: dict[str, Any] = state["hunter_ctx"]
    hunter: str = ctx["hunter"]
    next_phase: str = ctx["next_phase"]
    candidates = [p for p in state["alive"] if p != hunter]
    parsed = parse_hunter_shot(replies.get(hunter, ""), candidates, state["seats"])

    if not parsed.ok and not ctx.get("retried"):
        ctx["retried"] = True
        return (
            state,
            says,
            events,
            {hunter: hunter_prompt(state, hunter, retry=True)},
            False,
        )

    if parsed.ok and parsed.kind == "shoot" and parsed.target:
        target = parsed.target
        mark_dead(state, target, "hunter")
        msg = (
            f"{seat_tag(state, hunter)} 亮出【{role_label('hunter')}】身份并开枪，"
            f"带走了 {seat_tag(state, target)}（无遗言）！"
        )
        events.append(ev_broadcast("猎人开枪", msg))
        says.append(("all", f"【猎人开枪】{msg}"))
    else:
        msg = f"{seat_tag(state, hunter)} 亮出【{role_label('hunter')}】身份，选择压枪不开枪。"
        events.append(ev_broadcast("猎人压枪", msg))
        says.append(("all", f"【猎人压枪】{msg}"))

    state["hunter_ctx"] = None
    ended = check_or_continue(state, says, events)
    if ended is not None:
        return ended

    if next_phase == "after_night_hunter":
        return _after_night_hunter(state, says, events)
    return start_next_night_fn(state, says, events)
