# Lightweight weekend phase: rest, dedicated self-study, optional overtime, or colleague hangout.

from __future__ import annotations

import random

from catalog import EMPLOYEES
from core.config import skill_xp_gain, skill_xp_per_level, weekday_label
from flow.common import alive_employees
from flow.dialogue import (
    dispatch_emp_chat,
    flush_notices,
    handle_check_balance,
    reset_slot_msg_counts,
)
from parser import parse_weekend_action
from plugins import on_day_start, on_night_reply
from rules.effects import advance_effects_day, sleep_recovery_multiplier
from rules.energy import clamp_energy
from rules.skills import gain_skill
from settings import MAX_DM_ROUNDS_NIGHT, MEAL_OPTIONS, STARVE_RECOVERY_MULT
from text import T
from text.events import ev_phase, ev_settlement, ev_whisper

WEEKEND_HANGOUT_COST = 35
WEEKEND_REST_RECOVER = (0.55, 0.65)
WEEKEND_STUDY_RECOVER = (0.25, 0.35)
WEEKEND_OVERTIME_RECOVER = (0.20, 0.28)
WEEKEND_HANGOUT_RECOVER = (0.42, 0.50)


def start_weekend(state: dict, day: int, events: list) -> dict:
    state["day"], state["slot"], state["phase"] = day, "weekend", "weekend_open"
    state["today_public"] = []
    state["today_reports"], state["today_boss_dms"], state["today_boss_inspections"] = (
        {},
        [],
        [],
    )
    state["boss_evening_public"], state["boss_assigns"], state["boss_holds"] = (
        "",
        {},
        {},
    )
    state["public_crisis_today"] = ""
    state["slot_actions"], state["slot_treats"], state["verbal_help_promises"] = (
        {},
        [],
        [],
    )
    state["weekend_plans"] = {}
    state["dm_rounds"], state["pending_dms"] = {}, {}
    state["slot_inspecting"] = False
    state["today_morning_inspected"] = False
    reset_slot_msg_counts(state)

    for name in alive_employees(state):
        emp = state["employees"][name]
        emp["incident"] = None
        emp["task_progress"] = 0
        emp["today_quality"] = ""
        emp["last_work_feel"] = ""
        emp["stats"]["today_security_leaks"] = 0

    on_day_start(state, events)
    label, text = T.phases.weekend_banner(day, weekday_label(day))
    events.append(ev_phase(label, text))
    alive = alive_employees(state)
    wake = {n: T.prompts.build_weekend_open_prompt(state, n) for n in alive}
    flush_notices(state, alive)
    return wake


def collect_weekend_replies(
    state: dict, replies: dict, events: list, is_followup: bool
) -> dict:
    next_pending: dict = {}
    for sender, text in replies.items():
        if sender not in state["employees"] or not state["employees"][sender].get(
            "alive", True
        ):
            continue
        emp = state["employees"][sender]
        handle_check_balance(emp, sender, text, events)
        on_night_reply(state, sender, text, events)
        unique_senders = (
            list({i["from"] for i in state["pending_dms"].get(sender, [])})
            if is_followup
            else []
        )
        default_target = unique_senders[0] if len(unique_senders) == 1 else ""
        if not is_followup:
            _register_weekend_plan(state, sender, emp, text, events)
        dispatch_emp_chat(
            state,
            sender,
            text,
            events,
            default_dm_target=default_target,
            allow_public=False,
            allow_boss_dm=False,
            dm_prefix="【周末微信】",
            max_dm_rounds=MAX_DM_ROUNDS_NIGHT,
            next_pending=next_pending,
        )
    return next_pending


def _register_weekend_plan(
    state: dict, sender: str, emp: dict, text: str, events: list
) -> None:
    reflection, meal_name, w_act = parse_weekend_action(text, sender)
    events.append(ev_whisper(sender, "周末日记", reflection, [sender]))
    rng = random.Random(
        state["seed"] + state["day"] * 787 + ord(str(EMPLOYEES[sender]["pair_id"])[1])
    )
    emp["stomach_upset"] = False
    orig_meal, meal_spec = meal_name, MEAL_OPTIONS[meal_name]
    downgraded = False
    if emp["money"] < meal_spec["cost"]:
        chosen = next(
            (
                c
                for c in ("简餐", "拼好饭", "泡面")
                if emp["money"] >= MEAL_OPTIONS[c]["cost"]
            ),
            None,
        )
        meal_name = chosen or "饿肚子"
        meal_spec = (
            MEAL_OPTIONS[chosen]
            if chosen
            else {"cost": 0, "recovery_mult": STARVE_RECOVERY_MULT, "upset_prob": 0.0}
        )
        downgraded = True
        emp["balance_notice"].append(
            T.night.meal_shortfall(
                orig_meal, meal_name, emp["money"] - meal_spec["cost"]
            )
        )
    emp["money"] -= meal_spec["cost"]
    if not downgraded and meal_spec["cost"] > 0:
        emp["balance_notice"].append(
            T.night.meal_paid(meal_name, int(meal_spec["cost"]), emp["money"])
        )
    meal_note = f"吃{meal_name}"
    if meal_name == "泡面":
        emp["stats"]["noodle_meals"] = emp["stats"].get("noodle_meals", 0) + 1
    elif meal_name == "拼好饭":
        emp["stats"]["cheap_meals"] += 1
        if rng.random() < meal_spec["upset_prob"]:
            emp["stomach_upset"] = True
            emp["stats"]["stomach_hits"] += 1
            meal_note += "（吃坏肚子）"
    state.setdefault("weekend_plans", {})[sender] = {
        "meal_name": meal_name,
        "recovery_mult": meal_spec["recovery_mult"],
        "meal_note": meal_note,
        "action": w_act,
    }


def settle_weekend(state: dict, events: list) -> None:
    logs: list[str] = []
    plans = state.get("weekend_plans", {})
    xp_per_lv = skill_xp_per_level(state)
    study_xp = skill_xp_gain(state, "weekend_study", 2)

    for sender in alive_employees(state):
        plan = plans.get(sender)
        if not plan:
            continue
        emp = state["employees"][sender]
        rng = random.Random(
            state["seed"]
            + state["day"] * 797
            + ord(str(EMPLOYEES[sender]["pair_id"])[1])
            + 13
        )
        mult = float(plan["recovery_mult"]) * sleep_recovery_multiplier(emp)
        kind = plan["action"]["kind"]
        meal_note = plan["meal_note"]

        if kind == "study" and plan["action"].get("skill"):
            sk = plan["action"]["skill"]
            emp["stats"]["studied"] += 1
            emp["night_work_streak"] = 0
            gain_res = gain_skill(
                emp, sk, amount=study_xp, check_energy=True, xp_per_level=xp_per_lv
            )
            emp["energy"] = clamp_energy(
                emp["energy"] + rng.uniform(*WEEKEND_STUDY_RECOVER) * mult
            )
            emp["sleep_notice"] = (
                f"周末在家沉下心练了一整块{sk}，进度扎实了不少，不过没怎么彻底躺平，精神只缓过来一部分。"
            )
            logs.append(
                f"{sender} 周末{meal_note}，在家自学 {sk}（结果：{gain_res}，余精 {int(emp['energy'] * 100)}%，余¥{emp['money']}）。"
            )
        elif kind == "overtime":
            emp["stats"]["overtime"] += 1
            emp["next_day_bonus"] = 1
            emp["energy"] = clamp_energy(
                emp["energy"] + rng.uniform(*WEEKEND_OVERTIME_RECOVER) * mult
            )
            emp["sleep_notice"] = (
                "周末主动在家把下个工作日的活提前垫了一截，心里踏实些，但人没歇透。"
            )
            logs.append(
                f"{sender} 周末{meal_note}，自愿加班垫进度（余精 {int(emp['energy'] * 100)}%，余¥{emp['money']}）。"
            )
        elif kind == "hangout" and plan["action"].get("target"):
            target = plan["action"]["target"]
            if (
                target in state["employees"]
                and state["employees"][target].get("alive", True)
                and emp["money"] >= WEEKEND_HANGOUT_COST
            ):
                emp["money"] -= WEEKEND_HANGOUT_COST
                emp["stats"]["treats_given"] = emp["stats"].get("treats_given", 0) + 1
                emp["low_energy_streak"] = 0
                emp["night_work_streak"] = 0
                emp["energy"] = clamp_energy(
                    emp["energy"] + rng.uniform(*WEEKEND_HANGOUT_RECOVER) * mult
                )
                t_emp = state["employees"][target]
                t_emp["energy"] = clamp_energy(t_emp["energy"] + 0.05)
                t_fav = t_emp["favors"].setdefault(
                    sender, {"helped": 0, "received": 0, "treated_by": []}
                )
                t_fav.setdefault("treated_by", []).append("周末约饭")
                emp["balance_notice"].append(
                    f"周末约 {target} 吃饭喝咖啡花了 ¥{WEEKEND_HANGOUT_COST}（当前余额 ¥{emp['money']}）。"
                )
                t_emp["inbox_treats"].append(
                    f"周末 {sender} 主动约你出门吃饭喝咖啡，聊得挺放松，拉近了不少关系。"
                )
                events.append(
                    ev_whisper(
                        sender,
                        target,
                        f"【周末约饭】{sender} 周末约你出门吃饭喝咖啡，顺便聊了聊组里的近况。",
                        [sender, target],
                    )
                )
                emp["sleep_notice"] = (
                    f"周末约 {target} 出去吃了顿饭散散心，紧绷了一周的弦松下来不少。"
                )
                logs.append(
                    f"{sender} 周末{meal_note}，约 {target} 吃饭联络感情（余精 {int(emp['energy'] * 100)}%，余¥{emp['money']}）。"
                )
            else:
                if emp["money"] < WEEKEND_HANGOUT_COST:
                    emp["balance_notice"].append(
                        f"周末原本想约 {target} 出门吃饭（约 ¥{WEEKEND_HANGOUT_COST}），一看余额不够（余 ¥{emp['money']}），只好宅家休息了。"
                    )
                emp["low_energy_streak"] = 0
                emp["night_work_streak"] = 0
                emp["energy"] = clamp_energy(
                    emp["energy"] + rng.uniform(*WEEKEND_REST_RECOVER) * mult
                )
                emp["sleep_notice"] = (
                    "周末在家踏实睡了个大懒觉，连轴转攒下的疲惫散掉了大半。"
                )
                logs.append(
                    f"{sender} 周末{meal_note}，宅家彻底休息（余精 {int(emp['energy'] * 100)}%，余¥{emp['money']}）。"
                )
        else:
            emp["low_energy_streak"] = 0
            emp["night_work_streak"] = 0
            emp["energy"] = clamp_energy(
                emp["energy"] + rng.uniform(*WEEKEND_REST_RECOVER) * mult
            )
            emp["sleep_notice"] = (
                "周末在家踏实睡了个大懒觉，连轴转攒下的疲惫散掉了大半。"
            )
            logs.append(
                f"{sender} 周末{meal_note}，宅家彻底休息（余精 {int(emp['energy'] * 100)}%，余¥{emp['money']}）。"
            )
        advance_effects_day(emp)

    if logs:
        events.append(
            ev_settlement(
                f"DAY {state['day']} · 周末结算【上帝视角记录】",
                "\n".join(f"- {l}" for l in logs),
            )
        )
