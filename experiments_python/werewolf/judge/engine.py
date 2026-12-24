"""Top-level werewolf state-machine dispatcher."""

from __future__ import annotations

from typing import Any

from day import StepOut, handle_day_phase
from night import handle_night_phase, start_game, start_next_night

_NIGHT_PHASES = frozenset(
    {"night_wolf_chat", "night_wolf_kill", "night_seer", "night_witch"}
)


def step(state: dict[str, Any], replies: dict[str, str]) -> StepOut:
    says: list[tuple[str, str]] = []
    events: list[dict[str, Any]] = []
    state["advance_round"] = False

    phase = state["phase"]
    if phase == "init":
        return start_game(state, says, events)
    if phase in _NIGHT_PHASES:
        return handle_night_phase(state, replies, says, events)
    if phase == "ended":
        return (state, says, events, {}, True)
    return handle_day_phase(state, replies, says, events, start_next_night)
