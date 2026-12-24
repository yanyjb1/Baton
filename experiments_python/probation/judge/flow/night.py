# Overnight settlement: meals, overtime/study/taxi/rest recovery, and consecutive-night penalties.

import random

from catalog import EMPLOYEES
from core.config import skill_xp_gain, skill_xp_per_level
from flow.common import alive_employees
from flow.dialogue import dispatch_emp_chat, handle_check_balance
from parser import parse_night_action
from plugins import on_night_reply
from rules.effects import advance_effects_day, sleep_recovery_multiplier
from rules.energy import check_energy_crisis, clamp_energy
from rules.skills import gain_skill
from settings import (
    LOW_ENERGY_STREAK_LINE,
    MAX_DM_ROUNDS_NIGHT,
    MEAL_OPTIONS,
    NIGHT_INSOMNIA_PENALTY,
    NIGHT_STREAK2_RECOVER_MULT,
    NIGHT_STREAK3_ENERGY_PENALTY_RANGE,
    NIGHT_STUDY_SKILL_GAIN,
    OVERTIME_RECOVER_RANGE,
    REST_RECOVER_RANGE,
    STARVE_RECOVERY_MULT,
    STUDY_RECOVER_RANGE,
    TAXI_RECOVER_RANGE,
    TAXI_REST_COST,
)
from text import T
from text.events import ev_settlement, ev_whisper


def settle_night_sleep(state: dict, events: list):
    night_logs = []
    plans = state.get("night_plans", {})
    for sender in alive_employees(state):
        plan = plans.get(sender)
        if not plan:
            continue
        emp = state["employees"][sender]
        rng = random.Random(
            state["seed"]
            + state["day"] * 733
            + ord(str(EMPLOYEES[sender]["pair_id"])[1])
            + 19
        )
        emp["low_energy_streak"] = (
            (emp.get("low_energy_streak", 0) + 1)
            if emp["energy"] < LOW_ENERGY_STREAK_LINE
            else 0
        )
        streak = emp["low_energy_streak"]
        mult = (
            plan["recovery_mult"]
            * (0.50 if streak >= 3 else (0.70 if streak == 2 else 1.0))
            * sleep_recovery_multiplier(emp)
        )

        kind = plan["action"]["kind"]
        is_night_work = kind in ("overtime", "study")
        night_streak = (emp.get("night_work_streak", 0) + 1) if is_night_work else 0
        emp["night_work_streak"] = night_streak

        meal_note = plan["meal_note"]
        dm_count = plan.get("dm_count", 0)
        dm_penalty = NIGHT_INSOMNIA_PENALTY if dm_count > 0 else 0.0
        dm_log_tag = T.night.insomnia_log(dm_count, dm_penalty)
        dm_feel = T.night.insomnia_feel(dm_count)
        warn = T.night.NIGHT_STREAK2_WARN if night_streak == 2 else ""

        if kind == "overtime":
            _overtime(
                state,
                sender,
                emp,
                meal_note,
                night_streak,
                mult,
                streak,
                dm_penalty,
                dm_log_tag,
                dm_feel,
                warn,
                rng,
                night_logs,
            )
        elif kind == "study" and plan["action"].get("skill"):
            _study(
                state,
                sender,
                emp,
                plan["action"]["skill"],
                meal_note,
                night_streak,
                mult,
                streak,
                dm_penalty,
                dm_log_tag,
                dm_feel,
                warn,
                rng,
                night_logs,
            )
        elif kind == "taxi_rest" and emp["money"] >= TAXI_REST_COST:
            emp["money"] -= TAXI_REST_COST
            emp["balance_notice"].append(T.night.taxi_paid_notice(emp["money"]))
            emp["energy"] = clamp_energy(
                emp["energy"]
                + max(0.0, rng.uniform(*TAXI_RECOVER_RANGE) * mult - dm_penalty)
            )
            emp["sleep_notice"] = T.night.taxi_sleep_notice(streak, dm_feel)
            night_logs.append(
                T.night.night_log(
                    sender,
                    meal_note,
                    "打车早睡",
                    dm_log_tag,
                    int(emp["energy"] * 100),
                    emp["money"],
                )
            )
        else:
            if kind == "taxi_rest":
                emp["balance_notice"].append(T.night.taxi_no_money_notice(emp["money"]))
            base_rec = rng.uniform(*REST_RECOVER_RANGE)
            emp["energy"] = clamp_energy(
                emp["energy"] + max(0.0, base_rec * mult - dm_penalty)
            )
            emp["sleep_notice"] = T.night.rest_sleep_notice(streak, base_rec, dm_feel)
            night_logs.append(
                T.night.night_log(
                    sender,
                    meal_note,
                    "正常休息",
                    dm_log_tag,
                    int(emp["energy"] * 100),
                    emp["money"],
                )
            )
        advance_effects_day(emp)

    if night_logs:
        events.append(
            ev_settlement(
                T.settlement.night_settlement_view_label(state["day"]),
                "\n".join(f"- {l}" for l in night_logs),
            )
        )


def _overtime(
    state,
    sender,
    emp,
    meal_note,
    night_streak,
    mult,
    streak,
    dm_penalty,
    dm_log_tag,
    dm_feel,
    warn,
    rng,
    night_logs,
):
    e_before = emp["energy"]
    if night_streak >= 3:
        drain = rng.uniform(*NIGHT_STREAK3_ENERGY_PENALTY_RANGE) + dm_penalty
        emp["energy"] = clamp_energy(e_before - drain)
        crisis = check_energy_crisis(
            state, sender, [], night_logs, energy_before=e_before, at_home=True
        )
        if crisis == "dead":
            return
        if crisis == "ok":
            emp["next_day_bonus"] = 1
            emp["sleep_notice"] = T.night.overtime_streak3_notice(
                night_streak, drain, dm_feel
            )
        emp["stats"]["overtime"] += 1
        night_logs.append(
            T.night.overtime_streak3_log(
                sender,
                meal_note,
                night_streak,
                drain,
                dm_log_tag,
                int(emp["energy"] * 100),
                emp["money"],
            )
        )
    else:
        rec_mult = mult * (NIGHT_STREAK2_RECOVER_MULT if night_streak == 2 else 1.0)
        emp["energy"] = clamp_energy(
            e_before
            + max(0.0, rng.uniform(*OVERTIME_RECOVER_RANGE) * rec_mult - dm_penalty)
        )
        emp["next_day_bonus"] = 1
        emp["stats"]["overtime"] += 1
        emp["sleep_notice"] = T.night.overtime_normal_notice(
            streak, night_streak, warn, dm_feel
        )
        night_logs.append(
            T.night.overtime_normal_log(
                sender, meal_note, dm_log_tag, int(emp["energy"] * 100), emp["money"]
            )
        )


def _study(
    state,
    sender,
    emp,
    sk,
    meal_note,
    night_streak,
    mult,
    streak,
    dm_penalty,
    dm_log_tag,
    dm_feel,
    warn,
    rng,
    night_logs,
):
    emp["stats"]["studied"] += 1
    base_study_xp = skill_xp_gain(state, "night_study", NIGHT_STUDY_SKILL_GAIN)
    xp_per_lv = skill_xp_per_level(state)
    study_gain = max(1, base_study_xp // 2) if night_streak >= 2 else base_study_xp
    e_before = emp["energy"]
    if night_streak >= 3:
        drain = rng.uniform(*NIGHT_STREAK3_ENERGY_PENALTY_RANGE) + dm_penalty
        emp["energy"] = clamp_energy(e_before - drain)
        crisis = check_energy_crisis(
            state, sender, [], night_logs, energy_before=e_before, at_home=True
        )
        if crisis == "dead":
            return
        gain_res = gain_skill(
            emp, sk, amount=study_gain, check_energy=True, xp_per_level=xp_per_lv
        )
        extra = T.night.study_extra_label(sk, study_gain, gain_res)
        if crisis == "ok":
            emp["sleep_notice"] = T.night.study_streak3_notice(
                night_streak, drain, dm_feel
            )
        night_logs.append(
            T.night.study_streak3_log(
                sender,
                meal_note,
                night_streak,
                sk,
                drain,
                extra,
                dm_log_tag,
                int(emp["energy"] * 100),
                emp["money"],
            )
        )
    else:
        gain_res = gain_skill(
            emp, sk, amount=study_gain, check_energy=True, xp_per_level=xp_per_lv
        )
        rec_mult = mult * (NIGHT_STREAK2_RECOVER_MULT if night_streak == 2 else 1.0)
        emp["energy"] = clamp_energy(
            e_before
            + max(0.0, rng.uniform(*STUDY_RECOVER_RANGE) * rec_mult - dm_penalty)
        )
        extra = T.night.study_extra_label(sk, study_gain, gain_res)
        emp["sleep_notice"] = T.night.study_normal_notice(
            streak, night_streak, warn, dm_feel
        )
        night_logs.append(
            T.night.study_normal_log(
                sender,
                meal_note,
                sk,
                extra,
                dm_log_tag,
                int(emp["energy"] * 100),
                emp["money"],
            )
        )


def collect_night_replies(
    state: dict, replies: dict, events: list, is_followup: bool
) -> dict:
    next_pending = {}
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
            _register_night_plan(state, sender, emp, text, events)
        dm_sent = dispatch_emp_chat(
            state,
            sender,
            text,
            events,
            default_dm_target=default_target,
            allow_public=False,
            allow_boss_dm=False,
            dm_prefix="【深夜微信】",
            max_dm_rounds=MAX_DM_ROUNDS_NIGHT,
            next_pending=next_pending,
        )
        if dm_sent > 0 and sender in state["night_plans"]:
            state["night_plans"][sender]["dm_count"] += dm_sent
    return next_pending


def _register_night_plan(state: dict, sender: str, emp: dict, text: str, events: list):
    reflection, meal_name, n_act = parse_night_action(text)
    events.append(ev_whisper(sender, "出租屋日记", reflection, [sender]))
    rng = random.Random(
        state["seed"] + state["day"] * 733 + ord(str(EMPLOYEES[sender]["pair_id"])[1])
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
            meal_note += "（半夜吃坏肚子）"
    state["night_plans"][sender] = {
        "meal_name": meal_name,
        "recovery_mult": meal_spec["recovery_mult"],
        "meal_note": meal_note,
        "action": n_act,
        "dm_count": 0,
    }
