"""Strict yet human-tolerant plain-text action parser."""

from __future__ import annotations

import re
from dataclasses import dataclass


@dataclass(frozen=True)
class ActionResult:
    ok: bool
    kind: str
    target: str | None = None
    text: str = ""


_CLEAN_RE = re.compile(r"[*`#>\[\]()（）【】]")
_SEAT_RE = re.compile(r"(?:^|[^\d])([1-7])\s*号?")


def _clean_line(line: str) -> str:
    return _CLEAN_RE.sub("", line).strip()


def _extract_prefixed(raw: str, prefixes: tuple[str, ...]) -> str | None:
    lines = [_clean_line(line) for line in raw.splitlines() if line.strip()]
    for line in reversed(lines):
        for prefix in prefixes:
            m = re.match(rf"^{re.escape(prefix)}\s*[:：]\s*(.+)$", line)
            if m:
                return m.group(1).strip()
    return None


def match_player(
    fragment: str,
    candidates: list[str],
    seats: list[str],
) -> str | None:
    cleaned = _clean_line(fragment)
    if not cleaned:
        return None
    for name in candidates:
        if cleaned == name or name in cleaned:
            return name
    m = _SEAT_RE.search(cleaned)
    if m:
        idx = int(m.group(1)) - 1
        if 0 <= idx < len(seats) and seats[idx] in candidates:
            return seats[idx]
    return None


def parse_speech(
    raw: str, prefixes: tuple[str, ...] = ("发言", "公屏", "PK发言")
) -> str:
    extracted = _extract_prefixed(raw, prefixes)
    if extracted:
        return extracted
    cleaned = _clean_line(raw)
    if not cleaned:
        return "（沉默过麦）"
    lines = [line for line in (ln.strip() for ln in cleaned.splitlines()) if line]
    return " ".join(lines)[-260:]


def parse_wolf_chat(raw: str) -> str:
    extracted = _extract_prefixed(raw, ("密聊", "狼人密聊", "狼队"))
    if extracted:
        return extracted
    cleaned = _clean_line(raw)
    if not cleaned:
        return "（沉默示意）"
    lines = [line for line in (ln.strip() for ln in cleaned.splitlines()) if line]
    return " ".join(lines)[-220:]


def parse_last_words(raw: str) -> str:
    return parse_speech(raw, prefixes=("遗言", "发言"))


def parse_wolf_kill(
    raw: str,
    candidates: list[str],
    seats: list[str],
) -> ActionResult:
    lines = [_clean_line(line) for line in raw.splitlines() if line.strip()]
    for line in reversed(lines):
        if re.match(r"^(?:刀\s*[:：]\s*)?(?:空刀|不刀|放弃落刀)$", line):
            return ActionResult(ok=True, kind="skip")
    extracted = _extract_prefixed(raw, ("刀", "落刀", "击杀"))
    if extracted is not None:
        if any(tok in extracted for tok in ("空刀", "不刀")):
            return ActionResult(ok=True, kind="skip")
        target = match_player(extracted, candidates, seats)
        if target:
            return ActionResult(ok=True, kind="kill", target=target)
        return ActionResult(ok=False, kind="invalid")
    # Tolerant fallback for human players typing just a name or seat.
    if len(lines) == 1:
        target = match_player(lines[0], candidates, seats)
        if target:
            return ActionResult(ok=True, kind="kill", target=target)
    return ActionResult(ok=False, kind="invalid")


def parse_seer_check(
    raw: str,
    candidates: list[str],
    seats: list[str],
) -> ActionResult:
    extracted = _extract_prefixed(raw, ("验", "查验", "预言"))
    if extracted is not None:
        target = match_player(extracted, candidates, seats)
        if target:
            return ActionResult(ok=True, kind="check", target=target)
        return ActionResult(ok=False, kind="invalid")
    lines = [_clean_line(line) for line in raw.splitlines() if line.strip()]
    if len(lines) == 1:
        target = match_player(lines[0], candidates, seats)
        if target:
            return ActionResult(ok=True, kind="check", target=target)
    return ActionResult(ok=False, kind="invalid")


def parse_witch_action(
    raw: str,
    can_save: bool,
    can_poison: bool,
    poison_candidates: list[str],
    seats: list[str],
) -> ActionResult:
    lines = [_clean_line(line) for line in raw.splitlines() if line.strip()]
    for line in reversed(lines):
        if re.match(r"^(?:不用药|不用|跳过|放弃|过)$", line):
            return ActionResult(ok=True, kind="pass")
        if re.match(r"^(?:救|救人|使用解药|开解药)$", line):
            if can_save:
                return ActionResult(ok=True, kind="save")
            return ActionResult(ok=False, kind="cannot_save")
        m_poison = re.match(r"^(?:毒|使用毒药|开毒)\s*[:：]\s*(.+)$", line)
        if m_poison:
            if not can_poison:
                return ActionResult(ok=False, kind="cannot_poison")
            target = match_player(m_poison.group(1), poison_candidates, seats)
            if target:
                return ActionResult(ok=True, kind="poison", target=target)
            return ActionResult(ok=False, kind="invalid_poison_target")
    return ActionResult(ok=False, kind="invalid")


def parse_hunter_shot(
    raw: str,
    candidates: list[str],
    seats: list[str],
) -> ActionResult:
    lines = [_clean_line(line) for line in raw.splitlines() if line.strip()]
    for line in reversed(lines):
        if re.match(r"^(?:不开枪|放弃开枪|不带人|跳过)$", line):
            return ActionResult(ok=True, kind="pass")
    extracted = _extract_prefixed(raw, ("开枪", "带走", "射杀"))
    if extracted is not None:
        if any(tok in extracted for tok in ("不开枪", "放弃")):
            return ActionResult(ok=True, kind="pass")
        target = match_player(extracted, candidates, seats)
        if target:
            return ActionResult(ok=True, kind="shoot", target=target)
        return ActionResult(ok=False, kind="invalid")
    if len(lines) == 1:
        target = match_player(lines[0], candidates, seats)
        if target:
            return ActionResult(ok=True, kind="shoot", target=target)
    return ActionResult(ok=False, kind="invalid")


def parse_vote(
    raw: str,
    candidates: list[str],
    seats: list[str],
) -> ActionResult:
    lines = [_clean_line(line) for line in raw.splitlines() if line.strip()]
    for line in reversed(lines):
        if re.match(r"^(?:投票\s*[:：]\s*)?(?:弃票|弃权|不投)$", line):
            return ActionResult(ok=True, kind="abstain")
    extracted = _extract_prefixed(raw, ("投票", "投给", "放逐"))
    if extracted is not None:
        if any(tok in extracted for tok in ("弃票", "弃权")):
            return ActionResult(ok=True, kind="abstain")
        target = match_player(extracted, candidates, seats)
        if target:
            return ActionResult(ok=True, kind="vote", target=target)
        return ActionResult(ok=False, kind="invalid")
    if len(lines) == 1:
        target = match_player(lines[0], candidates, seats)
        if target:
            return ActionResult(ok=True, kind="vote", target=target)
    return ActionResult(ok=False, kind="invalid")
