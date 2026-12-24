"""7-player werewolf rules: role deck, seating, victory checks, and vote tallying."""

from __future__ import annotations

import random
from collections import Counter
from typing import Literal

RoleId = Literal["werewolf", "seer", "witch", "hunter", "villager"]
CampId = Literal["wolf", "good"]

PLAYER_COUNT = 7

ROLE_DECK: tuple[RoleId, ...] = (
    "werewolf",
    "werewolf",
    "seer",
    "witch",
    "hunter",
    "villager",
    "villager",
)

ROLE_LABELS: dict[RoleId, str] = {
    "werewolf": "狼人",
    "seer": "预言家",
    "witch": "女巫",
    "hunter": "猎人",
    "villager": "平民",
}

GOD_ROLES: frozenset[RoleId] = frozenset({"seer", "witch", "hunter"})
VILLAGER_ROLES: frozenset[RoleId] = frozenset({"villager"})
WOLF_ROLES: frozenset[RoleId] = frozenset({"werewolf"})


def role_label(role: str) -> str:
    return ROLE_LABELS.get(role, role)  # type: ignore[arg-type]


def camp_of(role: str) -> CampId:
    return "wolf" if role in WOLF_ROLES else "good"


def deal_roles(players: list[str], seed: int) -> dict[str, RoleId]:
    if len(players) != PLAYER_COUNT:
        raise ValueError(
            f"7人局需要正好 {PLAYER_COUNT} 名玩家，实际收到 {len(players)} 名"
        )
    deck: list[RoleId] = list(ROLE_DECK)
    rng = random.Random(seed)
    rng.shuffle(deck)
    return dict(zip(players, deck, strict=True))


def check_victory(
    alive: list[str],
    roles: dict[str, RoleId],
) -> tuple[CampId, str] | None:
    wolves = [p for p in alive if roles[p] in WOLF_ROLES]
    gods = [p for p in alive if roles[p] in GOD_ROLES]
    villagers = [p for p in alive if roles[p] in VILLAGER_ROLES]
    goods = len(gods) + len(villagers)

    if not wolves:
        return ("good", "全部狼人已出局，好人阵营获胜。")
    if not gods:
        return ("wolf", "全部神职已出局（屠神达成），狼人阵营获胜。")
    if not villagers:
        return ("wolf", "全部平民已出局（屠民达成），狼人阵营获胜。")
    if len(wolves) >= goods:
        return ("wolf", "存活狼人数已不少于存活好人数，狼人阵营获胜。")
    return None


def tally_votes(
    votes: dict[str, str | None],
) -> tuple[list[str], dict[str, list[str]], list[str]]:
    """Return (top_targets, ballots_by_target, abstainers)."""
    ballots: dict[str, list[str]] = {}
    abstainers: list[str] = []
    counts: Counter[str] = Counter()

    for voter, target in votes.items():
        if target is None:
            abstainers.append(voter)
        else:
            counts[target] += 1
            ballots.setdefault(target, []).append(voter)

    if not counts:
        return ([], ballots, abstainers)

    top_count = max(counts.values())
    top_targets = [name for name, cnt in counts.items() if cnt == top_count]
    return (top_targets, ballots, abstainers)


def speech_order(
    seats: list[str],
    alive: list[str],
    day: int,
    first_night_victim: str | None,
) -> list[str]:
    """Clockwise speaking order starting after the first victim, or rotating by day."""
    alive_set = set(alive)
    n = len(seats)
    if n == 0:
        return []

    if first_night_victim and first_night_victim in seats:
        start_idx = (seats.index(first_night_victim) + 1) % n
    else:
        start_idx = (day - 1) % n

    ordered: list[str] = []
    for offset in range(n):
        candidate = seats[(start_idx + offset) % n]
        if candidate in alive_set:
            ordered.append(candidate)
    return ordered
