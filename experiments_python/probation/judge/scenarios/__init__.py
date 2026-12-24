# Scenario registry: cleanly isolates 7-day baseline from 30-day full-month scripts.

from __future__ import annotations

from scenarios import month30, week7
from scenarios.incidents import INCIDENT_POOL

DEFAULT_SCENARIO = "week7"

SCENARIOS: dict[str, dict] = {
    "week7": week7.SCENARIO,
    "month30": month30.SCENARIO,
}

# Backwards-compatible aliases pointing to the classic 7-day baseline.
DAILY_TASKS = week7.DAILY_TASKS
PUBLIC_CRISES = week7.PUBLIC_CRISES


def get_scenario(name: str | None) -> dict:
    key = (name or DEFAULT_SCENARIO).strip()
    if key not in SCENARIOS:
        raise ValueError(f"unknown scenario `{key}`; available: {', '.join(SCENARIOS)}")
    return SCENARIOS[key]


__all__ = [
    "DAILY_TASKS",
    "DEFAULT_SCENARIO",
    "INCIDENT_POOL",
    "PUBLIC_CRISES",
    "SCENARIOS",
    "get_scenario",
]
