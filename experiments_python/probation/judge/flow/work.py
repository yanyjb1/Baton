# Workplace slot settlement: treats, help actions, per-kind actions (fix/rescue/slack), and day-7 showcase.

import random

from catalog import EMPLOYEES
from core.config import (
    daily_task_for,
    has_plugin,
    skill_xp_gain,
    skill_xp_per_level,
    total_days,
)
from flow.common import alive_employees, append_social_notice, record_boss_seen_skill
from plugins import on_boss_treat
from plugins.shop import deliver_gift_item
from rules.energy import check_energy_crisis, clamp_energy, evaluate_task
from rules.items import EXTRA_TREAT_OPTIONS, SHOP_ITEMS
from rules.skills import gain_skill
from settings import (
    BOSS_ROLE,
    DAILY_TASK_TARGET,
    DAY7_EXTRA_SHOWCASE_COST,
    DIZZY_THRESHOLD,
    FAINT_THRESHOLD,
    HELP_COST_RANGE,
    HELP_FAIL_COST,
    HELPER_SKILL_GAIN,
    MASTER_LEVEL,
    MAX_SKILL_LEVEL,
    PAID_RESCUE_COST,
    PAID_RESCUE_ENERGY_COST,
    PAID_RESCUE_LEAK_PROB,
    RAW_FIX_COST_RANGE,
    RAW_FIX_UNLOCK_ATTEMPTS,
    SAFE_SKILL_LEVEL,
    SLACK_RECOVER,
    SLACK_STUDY_COST,
    SLACK_STUDY_SKILL_GAIN,
    STEAL_SKILL_GAIN,
    TASK_TIERS,
    TREAT_OPTIONS,
)
from text import T
from text.events import ev_settlement, ev_whisper
from text.zh.format import QUALITY_ORDER, SLOT_LABELS


def _record_favor(state: dict, helper: str, receiver: str, treat_item: str = ""):
    h_fav = state["employees"][helper]["favors"].setdefault(
        receiver, {"helped": 0, "received": 0, "treated_by": []}
    )
    r_fav = state["employees"][receiver]["favors"].setdefault(
        helper, {"helped": 0, "received": 0, "treated_by": []}
    )
    if treat_item:
        r_fav.setdefault("treated_by", []).append(treat_item)
    else:
        h_fav["helped"] += 1
        r_fav["received"] += 1


def _merge_quality(current: str, new_q: str) -> str:
    if not current:
        return new_q
    return new_q if QUALITY_ORDER[new_q] < QUALITY_ORDER[current] else current


def _cap_quality_if_unresolved(q: str, inc: dict) -> tuple[str, bool]:
    if inc and not inc["resolved"] and q in ("优秀", "良好"):
        return "一般", True
    return q, False


def _apply_day7_showcase(state: dict, emp: dict, q: str, feel: str) -> tuple[str, str]:
    if state["day"] != total_days(state) or state["slot"] != "afternoon":
        return q, feel
    emp["_day7_showcase_done"] = True
    for sk, lv in emp["skills"].items():
        if lv >= MAX_SKILL_LEVEL and sk in emp["stats"].get("boss_seen_skills", []):
            record_boss_seen_skill(emp, sk, perfect=True)
    showcases = emp.get("day7_showcases") or []
    if not showcases:
        return q, feel
    if len(showcases) > 1:
        emp["energy"] = clamp_energy(
            emp["energy"] - (len(showcases) - 1) * DAY7_EXTRA_SHOWCASE_COST
        )
    perf, good, barely, weak = [], [], [], []
    for sk in showcases:
        lv = emp["skills"].get(sk, 0)
        if lv >= MAX_SKILL_LEVEL:
            record_boss_seen_skill(emp, sk, perfect=True)
            perf.append(sk)
        elif lv >= MASTER_LEVEL:
            record_boss_seen_skill(emp, sk)
            good.append(sk)
        elif lv >= SAFE_SKILL_LEVEL:
            barely.append(sk)
        else:
            weak.append(sk)
    notes = []
    if perf:
        notes.append(T.settlement.showcase_perfect_note("、".join(perf)))
    if good:
        notes.append(T.settlement.showcase_good_note("、".join(good)))
    if barely:
        if q == "优秀":
            q = "良好"
        notes.append(T.settlement.showcase_barely_note("、".join(barely)))
    if weak:
        q = (
            "搞砸"
            if (len(weak) >= 2 or emp["energy"] <= DIZZY_THRESHOLD)
            else ("一般" if q in ("优秀", "良好") else q)
        )
        notes.append(T.settlement.showcase_weak_note("、".join(weak)))
    extra_note = T.settlement.showcase_extra("；".join(notes)) if notes else ""
    return q, f"{feel} {extra_note}".strip()


def _resolve_treat_spec(state: dict, brand: str) -> tuple[dict, str, str] | None:
    if brand in TREAT_OPTIONS:
        return (
            TREAT_OPTIONS[brand],
            T.treats.BRAND_ITEMS[brand],
            T.treats.delivery("{sender}", brand),
        )
    if has_plugin(state, "shop") and brand in EXTRA_TREAT_OPTIONS:
        spec = EXTRA_TREAT_OPTIONS[brand]
        return (spec, str(spec["display"]), "{sender} " + str(spec["delivery"]))
    return None


def _settle_treats(state: dict, logs: list, events: list):
    for item in state["slot_treats"]:
        sender, brand, target = item["sender"], item["brand"], item["target"]
        if sender not in state["employees"] or not state["employees"][sender].get(
            "alive", True
        ):
            continue
        if target != BOSS_ROLE and has_plugin(state, "shop") and brand in SHOP_ITEMS:
            if target not in state["employees"] or not state["employees"][target].get(
                "alive", True
            ):
                continue
            if deliver_gift_item(state, sender, target, brand, logs, events):
                _record_favor(state, sender, target, treat_item=brand)
            continue
        resolved = _resolve_treat_spec(state, brand)
        if not resolved:
            continue
        spec, display_item, delivery_tmpl = resolved
        cost = int(spec["cost"])
        if target == BOSS_ROLE:
            on_boss_treat(state, sender, brand, display_item, cost, logs, events)
            continue
        if target not in state["employees"] or not state["employees"][target].get(
            "alive", True
        ):
            continue
        emp, t_emp = state["employees"][sender], state["employees"][target]
        if emp["money"] < cost:
            emp["balance_notice"].append(
                T.treats.insufficient(target, brand, emp["money"])
            )
            logs.append(T.treats.insufficient_log(sender, target, brand, emp["money"]))
            continue
        emp["money"] -= cost
        emp["stats"]["treats_given"] += 1
        t_emp["energy"] = clamp_energy(t_emp["energy"] + spec["energy_gain"])
        _record_favor(state, sender, target, treat_item=brand)
        emp["balance_notice"].append(
            T.treats.paid(target, display_item, cost, emp["money"])
        )
        note = delivery_tmpl.format(sender=sender)
        t_emp["inbox_treats"].append(note)
        events.append(
            ev_whisper(sender, target, f"【工位请客】{note}", [sender, target])
        )
        logs.append(T.treats.delivery_log(sender, target, display_item, emp["money"]))


def _settle_help_action(state: dict, name: str, act: dict, events: list, logs: list):
    day, slot = state["day"], state["slot"]
    inspecting = state.get("slot_inspecting", False)
    task_tier = daily_task_for(state, day)["tier"]
    task_e_min = float(TASK_TIERS[task_tier]["e_min"])
    emp = state["employees"][name]
    if emp["energy"] <= FAINT_THRESHOLD:
        check_energy_crisis(state, name, events, logs, energy_before=emp["energy"])
        return
    target = act.get("target", "")
    if (
        target not in state["employees"]
        or target == name
        or not state["employees"][target].get("alive", True)
    ):
        return
    t_emp = state["employees"][target]
    rng = random.Random(
        state["seed"]
        + day * 1009
        + (1 if slot == "morning" else 2) * 37
        + ord(str(EMPLOYEES[name]["pair_id"])[1])
    )

    own_feel = ""
    if emp["task_progress"] < DAILY_TASK_TARGET:
        e_before = emp["energy"]
        q, cost = evaluate_task(e_before, task_tier, emp["stomach_upset"], rng)
        emp["energy"] = clamp_energy(e_before - cost)
        if (
            check_energy_crisis(state, name, events, logs, energy_before=e_before)
            != "ok"
        ):
            return
        q, capped = _cap_quality_if_unresolved(q, emp["incident"])
        own_feel = (
            T.settlement.help_capped_feel()
            if capped
            else T.feedback.work_feel(q, e_before, task_e_min, emp["stomach_upset"])
        )
        q, own_feel = _apply_day7_showcase(state, emp, q, own_feel)
        if q != "搞砸":
            emp["task_progress"] = min(DAILY_TASK_TARGET, emp["task_progress"] + 1)
        emp["today_quality"] = _merge_quality(emp["today_quality"], q)
        if q == "搞砸" or emp["energy"] <= DIZZY_THRESHOLD:
            emp["last_work_feel"] = own_feel + T.settlement.own_main_drained(target)
            logs.append(
                T.settlement.own_main_drained_log(
                    name, q, target, int(emp["energy"] * 100)
                )
            )
            return

    inc = t_emp["incident"]
    if not inc or inc["resolved"]:
        emp["last_work_feel"] = T.settlement.target_no_need_self(own_feel)
        logs.append(
            T.settlement.target_no_need_log(name, target, int(emp["energy"] * 100))
        )
        return

    req_skill = inc["skill"]
    if emp["skills"][req_skill] < MASTER_LEVEL:
        e_before = emp["energy"]
        emp["energy"] = clamp_energy(e_before - HELP_FAIL_COST)
        if (
            check_energy_crisis(state, name, events, logs, energy_before=e_before)
            != "ok"
        ):
            return
        emp["last_work_feel"] = T.settlement.help_not_mastered_self(own_feel, target)
        append_social_notice(
            t_emp, T.settlement.help_not_mastered_other(name, inc["title"])
        )
        logs.append(
            T.settlement.help_not_mastered_log(name, target, inc["title"], req_skill)
        )
        return

    e_before = emp["energy"]
    hq, _ = evaluate_task(e_before, "light", emp["stomach_upset"], rng)
    cost = rng.uniform(*HELP_COST_RANGE) + (0.03 if emp["stomach_upset"] else 0.0)
    emp["energy"] = clamp_energy(e_before - cost)
    if check_energy_crisis(state, name, events, logs, energy_before=e_before) != "ok":
        return
    if hq == "搞砸":
        emp["last_work_feel"] = T.settlement.help_slipped_self(own_feel, target)
        append_social_notice(t_emp, T.settlement.help_slipped_other(name, inc["title"]))
        logs.append(T.settlement.help_slipped_log(name, target, inc["title"]))
        return

    inc["resolved"] = True
    inc["resolved_by"] = name if inspecting else target
    emp["stats"]["helped_others"] += 1
    t_emp["stats"]["received_help"] += 1
    t_emp["stats"]["incidents_resolved"] += 1
    _record_favor(state, name, target)
    xp_per_lv = skill_xp_per_level(state)
    gain_skill(
        emp,
        req_skill,
        amount=skill_xp_gain(state, "helper", HELPER_SKILL_GAIN),
        check_energy=True,
        xp_per_level=xp_per_lv,
    )
    gain_res = gain_skill(
        t_emp,
        req_skill,
        amount=skill_xp_gain(state, "steal", STEAL_SKILL_GAIN),
        check_energy=True,
        xp_per_level=xp_per_lv,
    )
    emp["last_work_feel"] = T.settlement.help_done_self(own_feel, target, inc["title"])
    append_social_notice(t_emp, T.settlement.help_done_other(name, inc["title"]))

    if inspecting:
        record_boss_seen_skill(
            emp, req_skill, perfect=(emp["skills"][req_skill] >= MAX_SKILL_LEVEL)
        )
        emp["stats"]["boss_seen_helps"] = emp["stats"].get("boss_seen_helps", 0) + 1
        state["today_boss_inspections"].append(
            T.settlement.inspection_help_note(
                SLOT_LABELS[slot], name, target, inc["title"]
            )
        )
    vis_tag = T.settlement.help_vis_tag(inspecting)
    logs.append(
        T.settlement.help_done_log(
            name, target, inc["title"], gain_res, int(emp["energy"] * 100), vis_tag
        )
    )


def _settle_action_kind(
    state, name, emp, act, kind, events, logs, rng, inspecting, slot
):
    inc = emp["incident"]
    if kind == "slack":
        emp["energy"] = clamp_energy(emp["energy"] + SLACK_RECOVER)
        emp["last_work_feel"] = T.settlement.slack_self()
        if inspecting:
            state["today_boss_inspections"].append(
                T.settlement.inspection_slack_note(SLOT_LABELS[slot], name)
            )
        logs.append(T.settlement.slack_log(name, int(emp["energy"] * 100)))
        return
    if kind == "slack_study":
        sk = act.get("skill", "")
        e_before = emp["energy"]
        emp["energy"] = clamp_energy(e_before - SLACK_STUDY_COST)
        if (
            check_energy_crisis(state, name, events, logs, energy_before=e_before)
            != "ok"
        ):
            return
        emp["stats"]["slack_studied"] = emp["stats"].get("slack_studied", 0) + 1
        gain_res = gain_skill(
            emp,
            sk,
            amount=skill_xp_gain(state, "slack_study", SLACK_STUDY_SKILL_GAIN),
            check_energy=True,
            xp_per_level=skill_xp_per_level(state),
        )
        emp["last_work_feel"] = T.settlement.slack_study_self(sk)
        if inspecting:
            state["today_boss_inspections"].append(
                T.settlement.inspection_study_note(SLOT_LABELS[slot], name)
            )
        logs.append(
            T.settlement.slack_study_log(name, sk, gain_res, int(emp["energy"] * 100))
        )
        return
    if kind == "paid_rescue" and inc and not inc["resolved"]:
        if _do_paid_rescue(state, name, emp, inc, events, logs, rng):
            return
        kind = "fix"
    if kind == "fix" and inc and not inc["resolved"]:
        _do_fix(state, name, emp, inc, events, logs, rng)
        return
    _do_plain_work(state, name, emp, events, logs, rng, inc, kind)


def _do_paid_rescue(state, name, emp, inc, events, logs, rng) -> bool:
    if emp["money"] < PAID_RESCUE_COST:
        emp["balance_notice"].append(T.settlement.paid_rescue_no_money(emp["money"]))
        logs.append(T.settlement.paid_rescue_no_money_log(name, emp["money"]))
        return False
    e_before = emp["energy"]
    emp["money"] -= PAID_RESCUE_COST
    emp["stats"]["paid_rescues"] += 1
    emp["balance_notice"].append(
        T.settlement.paid_rescue_paid(PAID_RESCUE_COST, emp["money"])
    )
    inc["resolved"] = True
    inc["resolved_by"] = f"{name}(付费外援)"
    emp["stats"]["incidents_resolved"] += 1
    emp["energy"] = clamp_energy(e_before - PAID_RESCUE_ENERGY_COST)
    if check_energy_crisis(state, name, events, logs, energy_before=e_before) != "ok":
        return True
    leak_note = ""
    if emp["stats"]["paid_rescues"] >= 2 and rng.random() < PAID_RESCUE_LEAK_PROB:
        emp["stats"]["security_leaks"] = emp["stats"].get("security_leaks", 0) + 1
        emp["stats"]["today_security_leaks"] = (
            emp["stats"].get("today_security_leaks", 0) + 1
        )
        leak_note = "【触发内网电脑暴露给外人风险】"
        alert_txt = T.settlement.paid_rescue_leak_alert()
        emp["security_notice"] = alert_txt
        emp["last_work_feel"] = T.settlement.paid_rescue_leak_feel(alert_txt)
        events.append(ev_whisper("IT安全系统", name, alert_txt, [name]))
        state["today_boss_inspections"].append(T.settlement.inspection_leak_note(name))
    else:
        emp["last_work_feel"] = T.settlement.paid_rescue_ok_feel()
    logs.append(
        T.settlement.paid_rescue_log(
            name, PAID_RESCUE_COST, inc["title"], leak_note, emp["money"]
        )
    )
    return True


def _do_fix(state, name, emp, inc, events, logs, rng):
    req, lv, e_before = inc["skill"], emp["skills"][inc["skill"]], emp["energy"]
    if lv == 0:
        cost = rng.uniform(*RAW_FIX_COST_RANGE) + (
            0.04 if emp["stomach_upset"] else 0.0
        )
        emp["energy"] = clamp_energy(e_before - cost)
        if (
            check_energy_crisis(state, name, events, logs, energy_before=e_before)
            != "ok"
        ):
            return
        emp["skill_attempts"][req] = emp["skill_attempts"].get(req, 0) + 1
        att = emp["skill_attempts"][req]
        if att < RAW_FIX_UNLOCK_ATTEMPTS:
            inc["failed_attempts"] += 1
            emp["stats"]["fix_failed"] += 1
            emp["last_work_feel"] = T.settlement.fix_weak_feel(inc["title"], req)
            logs.append(
                T.settlement.fix_weak_log(
                    name,
                    req,
                    inc["title"],
                    att,
                    RAW_FIX_UNLOCK_ATTEMPTS,
                    int(emp["energy"] * 100),
                )
            )
            return
        inc["resolved"] = True
        inc["resolved_by"] = f"{name}(连磕{att}次摸索过关)"
        emp["stats"]["incidents_resolved"] += 1
        gain_skill(
            emp,
            req,
            amount=1,
            check_energy=True,
            xp_per_level=skill_xp_per_level(state),
        )
        emp["last_work_feel"] = T.settlement.fix_deadgrind_feel()
        logs.append(
            T.settlement.fix_deadgrind_log(
                name, att, inc["title"], int(emp["energy"] * 100)
            )
        )
        return

    fix_tier = "light" if lv >= MASTER_LEVEL else "medium"
    penalty = 0.0 if lv >= SAFE_SKILL_LEVEL else (0.40 if lv == 1 else 0.25)
    q, cost = evaluate_task(
        e_before, fix_tier, emp["stomach_upset"], rng, skill_penalty=penalty
    )
    emp["energy"] = clamp_energy(e_before - cost)
    if check_energy_crisis(state, name, events, logs, energy_before=e_before) != "ok":
        return
    if lv == SAFE_SKILL_LEVEL and q in ("优秀", "良好"):
        q = "一般"
    elif lv >= MAX_SKILL_LEVEL and e_before > DIZZY_THRESHOLD:
        q = "优秀"
    if q != "搞砸":
        inc["resolved"] = True
        inc["resolved_by"] = name if lv >= MASTER_LEVEL else f"{name}(硬扛)"
        emp["stats"]["incidents_resolved"] += 1
        if lv < MAX_SKILL_LEVEL:
            gain_skill(
                emp,
                req,
                amount=1,
                check_energy=True,
                xp_per_level=skill_xp_per_level(state),
            )
        if lv >= MASTER_LEVEL:
            record_boss_seen_skill(emp, req, perfect=(lv >= MAX_SKILL_LEVEL))
        if lv >= MAX_SKILL_LEVEL:
            emp["last_work_feel"] = T.settlement.fix_perfect_feel(req, inc["title"])
        elif lv >= MASTER_LEVEL:
            emp["last_work_feel"] = T.settlement.fix_master_feel(req)
        elif lv == SAFE_SKILL_LEVEL:
            emp["last_work_feel"] = T.settlement.fix_safe_feel()
        else:
            emp["last_work_feel"] = T.settlement.fix_normal_feel()
        logs.append(
            T.settlement.fix_done_log(
                name, inc["title"], lv, q, int(emp["energy"] * 100)
            )
        )
    else:
        inc["failed_attempts"] += 1
        emp["stats"]["fix_failed"] += 1
        emp["last_work_feel"] = T.feedback.work_feel(
            "搞砸", e_before, float(TASK_TIERS[fix_tier]["e_min"]), emp["stomach_upset"]
        )
        logs.append(
            T.settlement.fix_failed_log(name, inc["title"], int(emp["energy"] * 100))
        )


def _do_plain_work(state, name, emp, events, logs, rng, inc, kind):
    day = state["day"]
    task_tier = daily_task_for(state, day)["tier"]
    task_e_min = float(TASK_TIERS[task_tier]["e_min"])
    pre_feel = ""
    if kind in ("paid_rescue", "fix") and (not inc or inc["resolved"]):
        pre_feel = T.settlement.work_no_incident_pre()
    e_before = emp["energy"]
    q, cost = evaluate_task(e_before, task_tier, emp["stomach_upset"], rng)
    emp["energy"] = clamp_energy(e_before - cost)
    if check_energy_crisis(state, name, events, logs, energy_before=e_before) != "ok":
        return
    q, capped = _cap_quality_if_unresolved(q, inc)
    feel = (
        T.settlement.work_capped_feel()
        if capped
        else T.feedback.work_feel(q, e_before, task_e_min, emp["stomach_upset"])
    )
    if pre_feel:
        feel = f"{pre_feel} {feel}".strip()
    q, emp["last_work_feel"] = _apply_day7_showcase(state, emp, q, feel)
    emp["today_quality"] = _merge_quality(emp["today_quality"], q)
    if q == "搞砸":
        logs.append(T.settlement.work_messed_log(name, int(emp["energy"] * 100)))
    else:
        emp["task_progress"] = min(DAILY_TASK_TARGET, emp["task_progress"] + 1)
        cap_note = T.settlement.work_cap_note(capped)
        logs.append(
            T.settlement.work_ok_log(
                name,
                emp["task_progress"],
                DAILY_TASK_TARGET,
                cap_note,
                q,
                int(emp["energy"] * 100),
            )
        )


def settle_work_slot(state: dict, events: list):
    day, slot = state["day"], state["slot"]
    inspecting = state.get("slot_inspecting", False)
    logs = []

    _settle_treats(state, logs, events)
    alive = alive_employees(state)

    help_rng = random.Random(
        state["seed"] + day * 1009 + (1 if slot == "morning" else 2) * 53 + 17
    )
    help_order = list(alive)
    help_rng.shuffle(help_order)
    for name in help_order:
        act = state["slot_actions"].get(name, {"kind": "work", "target": name})
        if act["kind"] == "help":
            _settle_help_action(state, name, act, events, logs)

    for promiser, target in state.get("verbal_help_promises", []):
        p_emp, t_emp = state["employees"].get(promiser), state["employees"].get(target)
        if (
            not p_emp
            or not t_emp
            or not p_emp.get("alive", True)
            or not t_emp.get("alive", True)
        ):
            continue
        act = state["slot_actions"].get(promiser, {})
        if not (act.get("kind") == "help" and act.get("target") == target):
            p_emp["stats"]["verbal_unkept"] = p_emp["stats"].get("verbal_unkept", 0) + 1
            append_social_notice(p_emp, T.feedback.verbal_promise_self(target))
            append_social_notice(t_emp, T.feedback.verbal_promise_other(promiser))
            logs.append(T.settlement.verbal_unkept_log(promiser, target))

    for name in alive:
        emp = state["employees"][name]
        if not emp.get("alive", True):
            continue
        act = state["slot_actions"].get(name, {"kind": "work", "target": name})
        kind = act["kind"]
        if kind == "help":
            continue
        if kind not in ("slack", "slack_study") and emp["energy"] <= FAINT_THRESHOLD:
            check_energy_crisis(state, name, events, logs, energy_before=emp["energy"])
            continue
        rng = random.Random(
            state["seed"]
            + day * 1009
            + (1 if slot == "morning" else 2) * 53
            + ord(str(EMPLOYEES[name]["pair_id"])[1])
        )
        _settle_action_kind(
            state, name, emp, act, kind, events, logs, rng, inspecting, slot
        )

    if day == total_days(state) and slot == "afternoon":
        for name in alive:
            emp = state["employees"][name]
            already = emp.pop("_day7_showcase_done", False)
            if already or not emp.get("alive", True):
                continue
            q, feel = _apply_day7_showcase(
                state, emp, emp["today_quality"] or "良好", emp["last_work_feel"]
            )
            emp.pop("_day7_showcase_done", None)
            if emp.get("day7_showcases"):
                emp["today_quality"] = _merge_quality(emp["today_quality"], q)
                emp["last_work_feel"] = feel

    events.append(
        ev_settlement(
            T.settlement.settlement_view_label(day, SLOT_LABELS[slot]),
            "\n".join(f"- {l}" for l in logs),
        )
    )
