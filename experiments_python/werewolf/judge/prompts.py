"""Prompt builders for each werewolf phase (concise, unambiguous, human-friendly)."""

from __future__ import annotations

from typing import Any

from rules import role_label
from state import alive_by_role, alive_summary, roster_summary, seat_tag


def opening_announcement(state: dict[str, Any]) -> str:
    return (
        "迷雾庄园 7 人屠边局正式开始。\n"
        "身份配置：2 狼人、1 预言家、1 女巫、1 猎人、2 平民。\n"
        f"本局座次：{roster_summary(state)}。\n"
        "胜负条件：狼人全灭则好人胜；神职全灭、平民全灭或狼人数不少于好人数则狼人胜。"
    )


def role_deal_notice(state: dict[str, Any], player: str) -> str:
    role = state["roles"][player]
    label = role_label(role)
    lines = [
        f"你的秘密身份已发放：{seat_tag(state, player)}，本局你是【{label}】。",
        f"本局座次：{roster_summary(state)}。",
    ]
    if role == "werewolf":
        teammates = [w for w in alive_by_role(state, "werewolf") if w != player]
        mate_str = "、".join(seat_tag(state, w) for w in teammates) or "无"
        lines.append(f"你的狼人队友是：{mate_str}。夜间你们可以在密聊频道商量战术。")
    elif role == "seer":
        lines.append("每夜你可以查验一名存活的其他玩家，得知对方是好人还是狼人。")
    elif role == "witch":
        lines.append(
            "你拥有 1 瓶解药和 1 瓶毒药，全程各限用 1 次，同一夜不能双开；第 1 夜可自救，第 2 夜起不可自救。"
        )
    elif role == "hunter":
        lines.append(
            "当你被狼人刀死或白天被放逐时，可开枪带走一名存活玩家；若被女巫毒杀则无法开枪。"
        )
    else:
        lines.append("你是好人阵营的平民，白天认真听发言、找狼坑、用投票放逐狼人。")
    return "\n".join(lines)


def wolf_chat_prompt(state: dict[str, Any], player: str) -> str:
    wolves = alive_by_role(state, "werewolf")
    teammates = [seat_tag(state, w) for w in wolves if w != player]
    return (
        f"【第 {state['day']} 夜 · 狼人密聊】\n"
        f"当前存活：{alive_summary(state)}\n"
        f"存活队友：{'、'.join(teammates)}\n"
        "请用一两句话和队友商量今晚刀谁、明天谁悍跳或打倒钩。\n"
        "回复最后一行请写：密聊：你的内容"
    )


def wolf_kill_prompt(state: dict[str, Any], retry: bool = False) -> str:
    chat_lines: list[str] = state["night"]["wolf_chat"]
    chat_block = (
        "刚才的狼人密聊：\n" + "\n".join(chat_lines) + "\n" if chat_lines else ""
    )
    warn = "上一次指令未能识别或目标无效，请重新指定。\n" if retry else ""
    return (
        f"【第 {state['day']} 夜 · 狼人落刀】\n"
        f"{warn}{chat_block}"
        f"可选落刀目标（存活玩家）：{alive_summary(state)}\n"
        "若双狼落刀目标不一致，将以座位靠前的存活狼人目标为准；允许自刀或空刀。\n"
        "回复最后一行请写：刀：目标姓名（或写 空刀）"
    )


def seer_prompt(state: dict[str, Any], seer: str, retry: bool = False) -> str:
    candidates = [p for p in state["alive"] if p != seer]
    cand_text = "、".join(seat_tag(state, p) for p in candidates)
    warn = "上一次查验指令未能识别或目标无效，请重新指定。\n" if retry else ""
    return (
        f"【第 {state['day']} 夜 · 预言家查验】\n"
        f"{warn}可查验目标：{cand_text}\n"
        "请选择一名存活的其他玩家进行查验。\n"
        "回复最后一行请写：验：目标姓名"
    )


def witch_prompt(
    state: dict[str, Any],
    witch: str,
    kill_target: str | None,
    can_save: bool,
    can_poison: bool,
    retry_reason: str = "",
) -> str:
    lines = [f"【第 {state['day']} 夜 · 女巫行动】"]
    if retry_reason:
        lines.append(f"提示：{retry_reason}，请重新选择。")
    if state["witch_antidote"]:
        if kill_target:
            lines.append(f"今晚被狼人袭击的是：{seat_tag(state, kill_target)}。")
            if kill_target == witch and state["day"] > 1:
                lines.append("按规则第 2 夜起女巫不可自救，本夜无法使用解药。")
        else:
            lines.append("今晚狼人空刀，无人遇袭。")
    else:
        lines.append("你的解药已用完，无法得知今晚刀口。")

    opts: list[str] = []
    if can_save:
        opts.append("救（消耗唯一解药）")
    if can_poison:
        poison_cands = [p for p in state["alive"] if p != witch]
        opts.append(
            "毒：目标姓名（消耗唯一毒药，可选："
            + "、".join(seat_tag(state, p) for p in poison_cands)
            + "）"
        )
    opts.append("不用药")
    lines.append("可用行动（同夜不可双开）：" + " / ".join(opts))
    lines.append("回复最后一行请写：救 或 毒：目标姓名 或 不用药")
    return "\n".join(lines)


def hunter_prompt(state: dict[str, Any], hunter: str, retry: bool = False) -> str:
    candidates = [p for p in state["alive"] if p != hunter]
    cand_text = "、".join(seat_tag(state, p) for p in candidates)
    warn = "上一次开枪指令未能识别或目标无效，请重新选择。\n" if retry else ""
    return (
        f"【猎人技能触发】\n"
        f"{warn}你已出局，现在可以开枪带走一名存活玩家（被带走者无遗言），也可以选择不开枪。\n"
        f"可射杀目标：{cand_text}\n"
        "回复最后一行请写：开枪：目标姓名 或 不开枪"
    )


def last_words_prompt(state: dict[str, Any], reason: str) -> str:
    return (
        f"【发表遗言】\n"
        f"你因{reason}出局，这是你留在场上的最后一段话。\n"
        "回复最后一行请写：遗言：你的遗言内容"
    )


def day_speech_prompt(state: dict[str, Any], is_pk: bool = False) -> str:
    phase_name = "平票 PK 发言" if is_pk else "公屏发言"
    return (
        f"【第 {state['day']} 天 · {phase_name}】\n"
        f"当前存活：{alive_summary(state)}\n"
        "现在轮到你发言。请结合场上信息给出你的判断、拉票或表水。\n"
        "回复最后一行请写：发言：你的公屏发言内容（真人玩家可直接输入发言）"
    )


def vote_prompt(
    state: dict[str, Any],
    candidates: list[str],
    is_pk: bool = False,
    retry: bool = False,
) -> str:
    title = "平票重投" if is_pk else "放逐投票"
    cand_text = "、".join(seat_tag(state, p) for p in candidates)
    warn = "上一次投票未能识别或目标不在候选名单中，请重新投票。\n" if retry else ""
    return (
        f"【第 {state['day']} 天 · {title}】\n"
        f"{warn}可选放逐目标：{cand_text}\n"
        "全体有投票权玩家同时盲投，最高票出局。\n"
        "回复最后一行请写：投票：目标姓名 或 弃票"
    )
