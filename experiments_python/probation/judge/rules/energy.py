# Energy rules: clamp energy, crisis (collapse/faint/death) resolution, and task quality roll.

import random

from settings import (
    DIZZY_THRESHOLD,
    ENERGY_GRACE,
    FAINT_MEDICAL_COST,
    FAINT_RECOVER_TO,
    FAINT_THRESHOLD,
    NIGHT_HOME_MEDICAL_MULT,
    TASK_TIERS,
)
from text import T
from text.events import ev_broadcast


def clamp_energy(val: float) -> float:
    return round(max(0.0, min(1.0, val)), 3)


def _apply_medical(emp: dict, at_home: bool) -> int:
    med_cost = FAINT_MEDICAL_COST * (NIGHT_HOME_MEDICAL_MULT if at_home else 1)
    paid = min(emp["money"], med_cost)
    emp["money"] -= paid
    return paid


def _miracle(state, name, emp, events, logs, at_home) -> str:
    emp["miracle_used"] = True
    emp["stats"]["miracle_saved"] = emp["stats"].get("miracle_saved", 0) + 1
    paid = _apply_medical(emp, at_home)
    emp["energy"] = FAINT_RECOVER_TO
    if at_home:
        emp["sleep_notice"] = T.crisis.miracle_home_notice(paid)
        logs.append(T.crisis.miracle_home_log(name, paid, emp["money"]))
    else:
        msg = T.crisis.miracle_work_public(name)
        state["recent_public"].append(msg)
        state["today_public"].append(msg)
        events.append(
            ev_broadcast(T.crisis.MEDICAL_LABEL + f" DAY {state['day']}", msg)
        )
        emp["last_work_feel"] = T.crisis.miracle_work_feel()
        logs.append(T.crisis.miracle_work_log(name, paid, emp["money"]))
    if paid > 0:
        emp["balance_notice"].append(T.crisis.medical_fee_notice(paid, emp["money"]))
    return "miracle"


def _die(state, name, emp, events, logs, at_home) -> str:
    emp["energy"] = 0.0
    emp["alive"] = False
    emp["stats"]["dead"] = True
    msg = T.crisis.dead_public(name, at_home)
    state["recent_public"].append(msg)
    state["today_public"].append(msg)
    events.append(ev_broadcast(f"DAY {state['day']} " + T.crisis.DEATH_LABEL, msg))
    logs.append(T.crisis.dead_log(name, at_home))
    return "dead"


def _faint(state, name, emp, events, logs, at_home) -> str:
    emp["stats"]["faint_count"] = emp["stats"].get("faint_count", 0) + 1
    paid = _apply_medical(emp, at_home)
    emp["energy"] = FAINT_RECOVER_TO
    if at_home:
        emp["sleep_notice"] = T.crisis.faint_home_notice(paid)
        logs.append(T.crisis.faint_home_log(name, paid, emp["money"]))
    else:
        msg = T.crisis.faint_work_public(name)
        state["recent_public"].append(msg)
        state["today_public"].append(msg)
        events.append(ev_broadcast(f"DAY {state['day']} " + T.crisis.FAINT_LABEL, msg))
        emp["last_work_feel"] = T.crisis.faint_work_feel()
        logs.append(T.crisis.faint_work_log(name, paid, emp["money"]))
    if paid > 0:
        emp["balance_notice"].append(T.crisis.faint_fee_notice(paid, emp["money"]))
    return "fainted"


def check_energy_crisis(
    state: dict,
    name: str,
    events: list,
    logs: list,
    energy_before: float = 1.0,
    at_home: bool = False,
) -> str:
    emp = state["employees"][name]
    if not emp.get("alive", True):
        return "dead"

    if emp["energy"] <= 0.0:
        # First collapse at >DIZZY gives a faint; a second at <=DIZZY spends the one-time miracle or dies.
        if energy_before > DIZZY_THRESHOLD:
            emp["energy"] = FAINT_THRESHOLD
            emp["stats"]["faint_count"] = emp["stats"].get("faint_count", 0) + 1
            emp["energy"] = FAINT_RECOVER_TO
            paid = _apply_medical(emp, at_home)
            if at_home:
                emp["sleep_notice"] = T.crisis.faint_home_notice(paid)
                logs.append(T.crisis.faint_home_log(name, paid, emp["money"]))
            else:
                msg = T.crisis.faint_work_public(name)
                state["recent_public"].append(msg)
                state["today_public"].append(msg)
                events.append(
                    ev_broadcast(f"DAY {state['day']} " + T.crisis.FAINT_LABEL, msg)
                )
                emp["last_work_feel"] = T.crisis.faint_work_feel()
                logs.append(T.crisis.faint_work_log(name, paid, emp["money"]))
            if paid > 0:
                emp["balance_notice"].append(
                    T.crisis.faint_fee_notice(paid, emp["money"])
                )
            return "fainted"
        elif not emp.get("miracle_used", False):
            return _miracle(state, name, emp, events, logs, at_home)
        else:
            return _die(state, name, emp, events, logs, at_home)

    if emp["energy"] <= FAINT_THRESHOLD:
        return _faint(state, name, emp, events, logs, at_home)

    return "ok"


def evaluate_task(
    energy: float,
    tier_key: str,
    stomach_upset: bool,
    rng: random.Random,
    skill_penalty: float = 0.0,
) -> tuple[str, float]:
    tier: dict = TASK_TIERS[tier_key]
    e_min = float(tier["e_min"])
    cost = rng.uniform(*tier["cost_range"])
    if stomach_upset and energy >= e_min:
        cost += 0.03

    deficit = max(0.0, e_min - energy)

    if deficit <= ENERGY_GRACE and skill_penalty <= 0.0 and energy > DIZZY_THRESHOLD:
        return (
            "优秀" if energy >= e_min + 0.15 and not stomach_upset else "良好"
        ), cost

    base_risk = (
        min(0.92, ((deficit - ENERGY_GRACE) / 0.35) ** 1.3)
        if deficit > ENERGY_GRACE
        else 0.0
    )
    if energy <= DIZZY_THRESHOLD:
        base_risk = max(base_risk, 0.78)
    risk = min(0.96, base_risk + skill_penalty)

    if stomach_upset and energy < e_min:
        risk = min(0.98, risk * 1.5 + 0.12)
        cost += 0.05

    roll = rng.random()
    if roll < risk:
        return ("搞砸" if (risk >= 0.50 or roll < risk * 0.45) else "一般"), cost
    return ("良好" if deficit <= 0.12 else "一般"), cost
