# Skill growth: bump an employee's proficiency with energy gating, XP scaling, and level-up notices.

from settings import LEARN_MIN_ENERGY, MASTER_LEVEL, MAX_SKILL_LEVEL
from text import T


def gain_skill(
    emp: dict,
    skill: str,
    amount: int = 1,
    check_energy: bool = True,
    xp_per_level: int = 1,
) -> str:
    before = emp["skills"][skill]
    if before >= MAX_SKILL_LEVEL:
        return "max"
    if check_energy and emp["energy"] < LEARN_MIN_ENERGY:
        emp["skill_notice"].append(T.feedback.too_tired_to_learn(skill))
        return "tired"
    step_xp = max(1, int(xp_per_level))
    xp_map = emp.setdefault("skill_xp", {})
    total_xp = int(xp_map.get(skill, 0)) + max(1, int(amount))
    level_gain = total_xp // step_xp
    xp_map[skill] = total_xp % step_xp
    if level_gain <= 0:
        emp["skill_notice"].append(T.feedback.skill_xp_progress(skill))
        return "xp"
    after = min(MAX_SKILL_LEVEL, before + level_gain)
    if after >= MAX_SKILL_LEVEL:
        xp_map[skill] = 0
    emp["skills"][skill] = after
    if before < MASTER_LEVEL <= after:
        emp["stats"]["skills_learned"] += 1
    emp["skill_notice"].append(T.feedback.skill_progress(skill, after, MAX_SKILL_LEVEL))
    if after >= MAX_SKILL_LEVEL:
        return "perfect"
    return "mastered" if before < MASTER_LEVEL <= after else "progress"
