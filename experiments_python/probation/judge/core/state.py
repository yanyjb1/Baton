# Initial employee and world state. Builds the plain dict every later module mutates.

from catalog import EMPLOYEE_ORDER, EMPLOYEES
from core.config import normalize_plugins, resolve_scenario_name
from scenarios import get_scenario
from settings import BOSS_ROLE, FINAL_KEEP_COUNT, MASTER_LEVEL, SKILLS, TOTAL_DAYS

STAT_ZERO_KEYS = (
    "days_completed",
    "total_progress",
    "incidents_assigned",
    "incidents_resolved",
    "fix_failed",
    "helped_others",
    "received_help",
    "boss_seen_helps",
    "verbal_unkept",
    "skills_learned",
    "balance_checks",
    "faint_count",
    "miracle_saved",
    "dm_sent",
    "public_msgs",
    "boss_dms",
    "social_fatigue_warns",
    "treats_given",
    "paid_rescues",
    "security_leaks",
    "today_security_leaks",
    "noodle_meals",
    "cheap_meals",
    "stomach_hits",
    "overtime",
    "studied",
    "slack_studied",
)


def _init_stats(init_skill: str) -> dict:
    stats: dict = {k: 0 for k in STAT_ZERO_KEYS}
    stats["quality_counts"] = {"优秀": 0, "良好": 0, "一般": 0, "搞砸": 0}
    stats["dead"] = False
    stats["boss_seen_skills"] = [init_skill]
    stats["boss_perfect_skills"] = []
    return stats


def _scale_money(base_money: int, days: int) -> int:
    if days <= TOTAL_DAYS:
        return base_money
    scaled = int(round(base_money * (days / TOTAL_DAYS) / 10.0) * 10)
    return max(base_money, scaled)


def _init_employee(name: str, days: int) -> dict:
    meta = EMPLOYEES[name]
    init_skill = str(meta["init_skill"])
    gender_tag = "female" if meta.get("gender") == "女" else "male"
    return {
        "alive": True,
        "group_id": "default",
        "tags": [gender_tag],
        "effects": [],
        "extras": {},
        "miracle_used": False,
        "energy": 1.0,
        "money": _scale_money(int(meta["init_money"]), days),
        "stomach_upset": False,
        "low_energy_streak": 0,
        "night_work_streak": 0,
        "slot_msg_count": 0,
        "skills": {s: (MASTER_LEVEL if s == init_skill else 0) for s in SKILLS},
        "skill_xp": {s: 0 for s in SKILLS},
        "skill_attempts": {s: 0 for s in SKILLS},
        "task_progress": 0,
        "today_quality": "",
        "last_work_feel": "",
        "sleep_notice": "",
        "social_notice": "",
        "security_notice": "",
        "effect_notice": [],
        "day7_showcases": [],
        "next_day_bonus": 0,
        "incident": None,
        "favors": {},
        "inbox_boss": [],
        "inbox_treats": [],
        "balance_notice": [],
        "skill_notice": [],
        "stats": _init_stats(init_skill),
    }


def init_state(
    seed: int = 202618,
    days: int | None = None,
    plugins: list[str] | tuple[str, ...] | None = None,
    scenario: str | None = None,
) -> dict:
    sc_name = resolve_scenario_name(scenario, days)
    sc = get_scenario(sc_name)
    actual_days = max(2, int(days)) if days is not None else int(sc["days"])
    enabled = normalize_plugins(plugins)
    employees = {name: _init_employee(name, actual_days) for name in EMPLOYEE_ORDER}
    state = {
        "seed": seed,
        "config": {
            "scenario": sc["id"],
            "days": actual_days,
            "keep_count": FINAL_KEEP_COUNT,
            "plugins": enabled,
        },
        "day": 0,
        "slot": "init",
        "phase": "init",
        "groups": {
            "default": {
                "boss": BOSS_ROLE,
                "members": list(EMPLOYEE_ORDER),
                "quota": FINAL_KEEP_COUNT,
            }
        },
        "subflow_stack": [],
        "plugin_state": {},
        "employees": employees,
        "slot_actions": {},
        "slot_treats": [],
        "slot_inspecting": False,
        "today_morning_inspected": False,
        "verbal_help_promises": [],
        "boss_assigns": {},
        "boss_holds": {},
        "today_boss_inspections": [],
        "night_plans": {},
        "dm_rounds": {},
        "pending_dms": {},
        "recent_public": [],
        "today_public": [],
        "today_reports": {},
        "today_boss_dms": [],
        "boss_evening_public": "",
        "public_crisis_today": "",
        "advance_round": False,
    }
    if enabled:
        from plugins import on_init_state

        on_init_state(state)
    return state
