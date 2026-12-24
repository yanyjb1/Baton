# Small shared state helpers used across the flow modules.

from catalog import EMPLOYEE_ORDER


def alive_employees(state: dict) -> list[str]:
    return [n for n in EMPLOYEE_ORDER if state["employees"][n].get("alive", True)]


def append_social_notice(emp: dict, msg: str):
    if not msg:
        return
    if not emp.get("social_notice"):
        emp["social_notice"] = msg
    elif msg not in emp["social_notice"]:
        emp["social_notice"] = f"{emp['social_notice']} {msg}"


def record_boss_seen_skill(emp: dict, skill: str, perfect: bool = False):
    seen = emp["stats"].setdefault("boss_seen_skills", [])
    if skill and skill not in seen:
        seen.append(skill)
    if perfect and skill:
        perf = emp["stats"].setdefault("boss_perfect_skills", [])
        if skill not in perf:
            perf.append(skill)
