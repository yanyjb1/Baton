"""JSON-serializable game state container and query helpers."""

from __future__ import annotations

from typing import Any

from rules import RoleId, deal_roles, role_label


def init_state(players: list[str], seed: int) -> dict[str, Any]:
    roles = deal_roles(players, seed)
    return {
        "seed": seed,
        "day": 1,
        "phase": "init",
        "seats": list(players),
        "alive": list(players),
        "dead": [],
        "roles": dict(roles),
        "witch_antidote": True,
        "witch_poison": True,
        "night": _empty_night(),
        "day_ctx": _empty_day_ctx(),
        "hunter_ctx": None,
        "history": [],
        "advance_round": False,
        "retry_pending": {},
        "_queue": [],
    }


def _empty_night() -> dict[str, Any]:
    return {
        "wolf_chat": [],
        "wolf_targets": {},
        "kill_target": None,
        "seer_target": None,
        "witch_saved": False,
        "witch_poison_target": None,
        "deaths": [],
        "death_causes": {},
        "last_words_queue": [],
    }


def _empty_day_ctx() -> dict[str, Any]:
    return {
        "speak_queue": [],
        "pk_candidates": [],
        "pk_queue": [],
        "pk_round": False,
        "speeches": [],
        "votes": {},
        "exiled": None,
    }


def reset_night(state: dict[str, Any]) -> None:
    state["night"] = _empty_night()


def reset_day_ctx(state: dict[str, Any]) -> None:
    state["day_ctx"] = _empty_day_ctx()


def seat_index(state: dict[str, Any], name: str) -> int:
    seats: list[str] = state["seats"]
    return seats.index(name) + 1


def seat_tag(state: dict[str, Any], name: str) -> str:
    prefix = f"{seat_index(state, name)}号"
    return name if name.startswith(prefix) else f"{prefix} {name}"


def alive_by_role(state: dict[str, Any], role: RoleId) -> list[str]:
    roles: dict[str, str] = state["roles"]
    return [p for p in state["alive"] if roles[p] == role]


def find_role_holder(state: dict[str, Any], role: RoleId) -> str | None:
    holders = alive_by_role(state, role)
    return holders[0] if holders else None


def mark_dead(state: dict[str, Any], name: str, cause: str) -> None:
    if name in state["alive"]:
        state["alive"].remove(name)
    if name not in state["dead"]:
        state["dead"].append(name)
    state["history"].append(
        {
            "day": state["day"],
            "event": "death",
            "player": name,
            "cause": cause,
        }
    )


def roster_summary(state: dict[str, Any]) -> str:
    alive_set = set(state["alive"])
    parts: list[str] = []
    for idx, name in enumerate(state["seats"], start=1):
        status = "存活" if name in alive_set else "已出局"
        parts.append(f"{idx}号 {name}（{status}）")
    return "、".join(parts)


def alive_summary(state: dict[str, Any]) -> str:
    return "、".join(seat_tag(state, name) for name in state["alive"])


def reveal_table(state: dict[str, Any]) -> str:
    alive_set = set(state["alive"])
    lines: list[str] = []
    for idx, name in enumerate(state["seats"], start=1):
        role = role_label(state["roles"][name])
        status = "存活" if name in alive_set else "出局"
        lines.append(f"{idx}号 {name}：{role}（{status}）")
    return "\n".join(lines)
