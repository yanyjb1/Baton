# Runtime configuration helpers: scenario lookup, dynamic day count, boss schedule, and plugins.

from __future__ import annotations

from scenarios import DEFAULT_SCENARIO, SCENARIOS, get_scenario
from settings import FINAL_KEEP_COUNT, TOTAL_DAYS

AVAILABLE_PLUGINS: tuple[str, ...] = ("upward_social", "menstruation", "shop")
AVAILABLE_SCENARIOS: tuple[str, ...] = tuple(SCENARIOS.keys())


def normalize_plugins(raw: list[str] | tuple[str, ...] | None) -> list[str]:
    if not raw:
        return []
    out: list[str] = []
    for entry in raw:
        for part in str(entry).split(","):
            name = part.strip()
            if not name or name == "none":
                continue
            if name == "all":
                for p in AVAILABLE_PLUGINS:
                    if p not in out:
                        out.append(p)
                continue
            if name not in AVAILABLE_PLUGINS:
                raise ValueError(
                    f"unknown plugin `{name}`; available: {', '.join(AVAILABLE_PLUGINS)}"
                )
            if name not in out:
                out.append(name)
    return out


def resolve_scenario_name(scenario: str | None, days: int | None) -> str:
    if scenario:
        return get_scenario(scenario)["id"]
    if days is not None and int(days) >= 15:
        return "month30"
    return DEFAULT_SCENARIO


def scenario_spec(state: dict) -> dict:
    cfg = state.get("config") or {}
    name = cfg.get("scenario")
    if not name:
        days = int(cfg.get("days", TOTAL_DAYS))
        name = "month30" if days >= 15 else DEFAULT_SCENARIO
    return get_scenario(str(name))


def total_days(state: dict) -> int:
    cfg = state.get("config") or {}
    if "days" in cfg:
        return max(2, int(cfg["days"]))
    return int(scenario_spec(state)["days"])


def midterm_day(state: dict) -> int:
    sc = scenario_spec(state)
    days = total_days(state)
    if days == int(sc["days"]):
        return int(sc["midterm_day"])
    return max(2, days // 2)


def keep_count(state: dict) -> int:
    cfg = state.get("config") or {}
    return max(1, int(cfg.get("keep_count", FINAL_KEEP_COUNT)))


def enabled_plugins(state: dict) -> list[str]:
    cfg = state.get("config") or {}
    return list(cfg.get("plugins", []))


def has_plugin(state: dict, name: str) -> bool:
    return name in enabled_plugins(state)


def daily_task_for(state: dict, day: int) -> dict:
    sc = scenario_spec(state)
    tasks: dict[int, dict] = sc["daily_tasks"]
    days = total_days(state)
    sc_days = int(sc["days"])
    if day == days and sc_days in tasks:
        return tasks[sc_days]
    if day in tasks:
        return tasks[day]
    keys = sorted(k for k in tasks if k != sc_days)
    idx = (day - 1) % max(1, len(keys))
    return tasks[keys[idx]]


def is_weekend(state: dict, day: int | None = None) -> bool:
    d = int(state["day"] if day is None else day)
    sc = scenario_spec(state)
    return d in sc.get("weekend_days", ())


def weekday_label(day: int) -> str:
    names = ("周一", "周二", "周三", "周四", "周五", "周六", "周日")
    return names[(day - 1) % 7]


def skill_xp_per_level(state: dict) -> int:
    sc = scenario_spec(state)
    return max(1, int(sc.get("skill_xp_per_level", 1)))


def skill_xp_gain(state: dict, source: str, default: int = 1) -> int:
    sc = scenario_spec(state)
    table = sc.get("skill_xp") or {}
    return int(table.get(source, default))


def public_crisis_for(state: dict, day: int) -> str:
    sc = scenario_spec(state)
    crises: dict[int, str] = sc.get("public_crises", {})
    return str(crises.get(day, ""))


def boss_away_bounds(state: dict) -> tuple[int, int]:
    sc = scenario_spec(state)
    days = total_days(state)
    if days == int(sc["days"]):
        return int(sc["boss_away_start"]), int(sc["boss_away_end"])
    mid = midterm_day(state)
    return mid, days


def is_boss_away(state: dict, day: int | None = None, slot: str | None = None) -> bool:
    d = int(state["day"] if day is None else day)
    s = str(state.get("slot", "") if slot is None else slot)
    start, end = boss_away_bounds(state)
    if d < start or d > end:
        return False
    if d == start:
        return s not in ("", "init", "icebreaker", "boss_dispatch", "morning", "midday")
    return True


def is_countdown_day(state: dict, day: int) -> bool:
    sc = scenario_spec(state)
    days = total_days(state)
    if days == int(sc["days"]):
        return day in sc.get("countdown_days", ())
    mid = midterm_day(state)
    return day in (mid + 1, days - 1)


def boss_away_announcement(state: dict) -> str:
    sc = scenario_spec(state)
    return str(sc.get("boss_away_announcement", ""))
