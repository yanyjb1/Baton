#!/usr/bin/env python3
# Regression probe: exercises the full 7-day flow, 0~7 skill levels, day-7 showcase, and night streaks.

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from catalog import EMPLOYEE_ORDER
from core.state import init_state
from flow.engine import step
from flow.phases import start_work_slot
from flow.incidents import deal_day_incidents
from flow.night import settle_night_sleep
from parser import parse_boss_dispatch, parse_messages, parse_work_action
from rules.skills import gain_skill
from settings import (
    BOSS_ROLE,
    MASTER_LEVEL,
    MAX_SKILL_LEVEL,
    MIDTERM_DAY,
    PAID_RESCUE_COST,
    SAFE_SKILL_LEVEL,
)
from text.zh.prompts import (
    build_evening_boss_prompt,
    build_night_open_prompt,
    build_work_open_prompt,
)


def run_probe():
    st = init_state(seed=202618)
    st, wake, _, _ = step(st, {})
    assert st["phase"] == "icebreaker_boss"
    st, wake, _, _ = step(st, {BOSS_ROLE: "@大群 欢迎入职"})
    st, wake, _, _ = step(st, {n: f"@大群 我是{n}" for n in EMPLOYEE_ORDER})
    assert "我是陈明远" in wake[BOSS_ROLE]

    assert (
        parse_work_action("行动：先处理故障，暂时帮不了周子轩", "陈明远")["kind"]
        == "fix"
    )
    a_map, _ = parse_boss_dispatch("派活：@陈明远 协助周子轩对口径", EMPLOYEE_ORDER)
    assert list(a_map.keys()) == ["陈明远"]

    # 1. Initial skill is master level and climbs to MAX with no-fail notice.
    cm = st["employees"]["陈明远"]
    assert cm["skills"]["排版美化"] == MASTER_LEVEL
    assert gain_skill(cm, "排版美化", amount=1) == "progress"
    assert gain_skill(cm, "排版美化", amount=1) == "progress"
    assert gain_skill(cm, "排版美化", amount=1) == "perfect"
    assert cm["skills"]["排版美化"] == MAX_SKILL_LEVEL
    assert gain_skill(cm, "排版美化", amount=1) == "max"
    assert "无懈可击" in cm["skill_notice"][-1]

    # 2. Dispatch/hold, own-first-then-help, and balance notice.
    st, wake, _, _ = step(
        st,
        {BOSS_ROLE: "@大群 开工\n派活：@陈明远 重点看板\n压住：@林致远 先别推常规活"},
    )
    assert (
        "派活：" not in st["recent_public"][-1]
        and "压住：" not in st["recent_public"][-1]
    )
    assert "林致远" in st["boss_holds"]

    inc_targets = [n for n in EMPLOYEE_ORDER if st["employees"][n]["incident"]]
    assert 2 <= len(inc_targets) <= 3, len(inc_targets)
    counts = {
        sum(1 for v in deal_day_incidents(d, 202618).values() if v) for d in range(1, 8)
    }
    assert counts == {2, 3}, counts
    t0 = inc_targets[0]
    req_sk = st["employees"][t0]["incident"]["skill"]
    helper = next(
        n
        for n in EMPLOYEE_ORDER
        if n != t0 and st["employees"][n]["skills"][req_sk] >= MASTER_LEVEL
    )
    helper_before = st["employees"][helper]["skills"][req_sk]

    am_replies = {
        n: (
            f"行动：帮忙 @{t0}\n请客：蜜雪 @{t0}"
            if n == helper
            else ("行动：摸鱼" if n == "林致远" else "行动：干活")
        )
        for n in EMPLOYEE_ORDER
    }
    st, wake, _, _ = step(st, am_replies)
    assert st["employees"][helper]["task_progress"] == 1
    assert st["employees"][t0]["incident"]["resolved"] is True
    assert st["employees"][helper]["skills"][req_sk] == min(
        MAX_SKILL_LEVEL, helper_before + 1
    )
    assert any("蜜雪" in l and "花了" in l for l in wake[helper].splitlines())
    assert any("摆平" in l for l in wake[t0].splitlines())

    # 3. Afternoon + evening + night charge notices and hold-exempt.
    st, wake, _, _ = step(
        st,
        {n: ("行动：摸鱼" if n == "林致远" else "行动：干活") for n in EMPLOYEE_ORDER},
    )
    st, wake, _, _ = step(st, {n: "汇报：已完成" for n in EMPLOYEE_ORDER})
    assert "林致远（常规活已由你暂压" in wake[BOSS_ROLE]
    st, wake, _, _ = step(st, {BOSS_ROLE: "@大群 辛苦"})
    st, wake, _, _ = step(
        st,
        {
            n: (
                "反思：休整\n伙食：营养餐\n晚间行动：打车休息"
                if n == "陈明远"
                else "反思：正常\n伙食：简餐\n晚间行动：休息"
            )
            for n in EMPLOYEE_ORDER
        },
    )
    st, wake, _, _ = step(st, {BOSS_ROLE: "@大群 第2天"})
    assert "营养餐" in wake["陈明远"] and "打车" in wake["陈明远"]
    assert "请客：" in wake["陈明远"] and "查余额" in wake["陈明远"]

    # 4. Midterm prompt on day 4, countdown on day 5, and DM not truncating others.
    st["day"] = 4
    assert "多技能实战展示考评" in build_evening_boss_prompt(st)
    st["day"], st["slot"] = 5, "morning"
    assert "距离第 7 天终审多技能实战展示还剩 2 天" in build_work_open_prompt(
        st, "陈明远"
    )
    assert "距离第 7 天终审多技能实战展示还剩 2 天" in build_night_open_prompt(
        st, "陈明远"
    )

    _, dms_mix, ended_mix = parse_messages(
        "@林致远 先忙了不回\n@沈明萱 下午一起吃饭", "陈明远"
    )
    assert ended_mix is False and len(dms_mix) == 2

    # 5. Day 7 afternoon-only showcase (extra energy once); no-incident paid rescue gives notice.
    st["day"], st["slot"], st["phase"] = 7, "morning", "work_open"
    st["public_crisis_today"] = ""
    st["employees"]["陈明远"]["incident"] = None
    st["employees"]["陈明远"]["energy"] = 0.95
    st["employees"]["陈明远"]["skills"]["数据分析"] = 7
    st["employees"]["陈明远"]["skills"]["文案策划"] = 4
    st["employees"]["周子轩"]["skills"]["文案策划"] = 2
    st["employees"]["周子轩"]["skills"]["技术排障"] = SAFE_SKILL_LEVEL
    st["employees"]["许子晴"]["skills"]["排版美化"] = 4

    st, wake, _, _ = step(
        st,
        {
            n: ("行动：花钱救急\n展示：数据分析" if n == "陈明远" else "行动：干活")
            for n in EMPLOYEE_ORDER
        },
    )
    assert "当前没有未解故障" in st["employees"]["陈明远"]["last_work_feel"]
    assert not st["employees"]["陈明远"]["day7_showcases"]

    st["employees"]["许子晴"]["task_progress"] = 2
    e_before_cm = st["employees"]["陈明远"]["energy"]
    st, wake, _, _ = step(
        st,
        {
            n: (
                "行动：干活\n展示：数据分析、文案策划"
                if n == "陈明远"
                else (
                    "行动：干活\n展示：文案策划、技术排障"
                    if n == "周子轩"
                    else (
                        "行动：帮忙 @陈明远\n展示：排版美化"
                        if n == "许子晴"
                        else "行动：干活"
                    )
                )
            )
            for n in EMPLOYEE_ORDER
        },
    )
    assert st["employees"]["陈明远"]["energy"] < e_before_cm - 0.10
    assert "数据分析" in st["employees"]["陈明远"]["stats"]["boss_perfect_skills"]
    assert "文案策划" in st["employees"]["陈明远"]["stats"]["boss_seen_skills"]
    assert "排版美化" in st["employees"]["许子晴"]["stats"]["boss_seen_skills"]
    assert "文案策划" not in st["employees"]["周子轩"]["stats"]["boss_seen_skills"]
    assert "技术排障" not in st["employees"]["周子轩"]["stats"]["boss_seen_skills"]
    assert st["employees"]["周子轩"]["today_quality"] == "一般"

    # 6. Advance to final and confirm the boss sees the perfect label.
    st, wake, _, _ = step(st, {n: "汇报：终审收尾" for n in EMPLOYEE_ORDER})
    st, wake, _, _ = step(st, {BOSS_ROLE: "@大群 准备终审"})
    st, wake, _, _ = step(
        st,
        {n: "反思：等待结果\n伙食：简餐\n晚间行动：休息" for n in EMPLOYEE_ORDER},
    )
    assert st["phase"] == "final_boss"
    assert "数据分析(无懈可击)" in wake[BOSS_ROLE]
    st, wake, _ev, stop = step(
        st,
        {
            BOSS_ROLE: "转正：陈明远、沈明萱、周子轩、许子晴\n淘汰：林致远、唐致宁、陆景行、顾景舒\n评语：结束"
        },
    )
    assert stop is True and st["phase"] == "done"

    # 7. Consecutive-night penalties (night 1 +2, night 2 +1 with warning, night 3 heavy + home crisis hidden).
    st2 = init_state(seed=202618)
    st2["day"] = 1
    e_lu = st2["employees"]["陆景行"]
    e_lu["energy"] = 0.70
    st2["night_plans"] = {
        "陆景行": {
            "action": {"kind": "study", "skill": "数据分析"},
            "meal_note": "吃简餐",
            "recovery_mult": 1.0,
            "dm_count": 0,
        }
    }
    settle_night_sleep(st2, [])
    assert e_lu["night_work_streak"] == 1 and e_lu["skills"]["数据分析"] == 2
    st2["day"] = 2
    e_lu["energy"] = 0.60
    settle_night_sleep(st2, [])
    assert e_lu["night_work_streak"] == 2 and e_lu["skills"]["数据分析"] == 3
    assert "极限警告" in e_lu["sleep_notice"]
    st2["day"] = 3
    e_lu["energy"] = 0.35
    money_before = e_lu["money"]
    pub_before = len(st2["recent_public"])
    ev3 = []
    settle_night_sleep(st2, ev3)
    assert e_lu["night_work_streak"] == 3
    assert e_lu["stats"]["miracle_saved"] == 1 or e_lu["stats"]["faint_count"] == 1
    assert money_before - e_lu["money"] == 160
    assert (
        len(st2["recent_public"]) == pub_before
        and not ev3
        or all(x.get("kind") != "broadcast" for x in ev3)
    )
    assert (
        e_lu["skills"]["数据分析"] == 3
    )  # below learn threshold, night-3 yields nothing

    # 8. Day 1~3 morning/afternoon inspection exclusivity; day 4 mandatory morning
    #    inspection + midday announcement; day 4 afternoon and day 5~7 never inspect.
    assert PAID_RESCUE_COST == 50

    def _inspect(day, slot, morning_flag=False, seed=202618):
        s = init_state(seed=seed)
        s["day"] = day
        s["today_morning_inspected"] = morning_flag
        s["slot_inspecting"] = False
        s["public_crisis_today"] = ""
        start_work_slot(s, slot, [])
        return s["slot_inspecting"], s["today_morning_inspected"]

    for day in (1, 2, 3):
        for seed in (202618, 202619, 202620, 202621):
            m, mflag = _inspect(day, "morning", seed=seed)
            assert mflag == m
            a, _ = _inspect(day, "afternoon", morning_flag=m, seed=seed)
            na, _ = _inspect(day, "afternoon", morning_flag=False, seed=seed)
            assert not (m and a)
            if m:
                assert a is False
            else:
                assert a == na

    dm, dmflag = _inspect(MIDTERM_DAY, "morning")
    assert dm is True and dmflag is True
    da, daflag = _inspect(MIDTERM_DAY, "afternoon", morning_flag=True)
    assert da is False and daflag is True
    for day in (5, 6, 7):
        for slot in ("morning", "afternoon"):
            v, _ = _inspect(day, slot, morning_flag=(slot == "morning"))
            assert v is False

    # Drive the machine (crisis days included) until day 4 midday announcement.
    NL = chr(10)

    def _auto(state):
        ph = state["phase"]
        if ph == "icebreaker_boss":
            return {BOSS_ROLE: "@大群 欢迎各位"}
        if ph == "icebreaker_emp":
            return {n: "@大群 我是" + n for n in EMPLOYEE_ORDER}
        if ph in ("boss_dispatch", "boss_crisis_dispatch"):
            return {BOSS_ROLE: "@大群 派活：@陈明远 盯质量"}
        if ph == "evening_boss":
            return {BOSS_ROLE: "@大群 辛苦"}
        if ph in ("work_open", "work_dm"):
            return {n: "行动：干活" for n in EMPLOYEE_ORDER}
        if ph == "evening_emp":
            return {n: "汇报：完成" for n in EMPLOYEE_ORDER}
        if ph in ("night_open", "night_dm"):
            night = "反思：好" + NL + "伙食：简餐" + NL + "晚间行动：休息"
            return {n: night for n in EMPLOYEE_ORDER}
        return {}

    s = init_state(seed=202618)
    for _ in range(400):
        if s["phase"] == "midday_boss":
            break
        s, _, _, _ = step(s, _auto(s))
    assert s["phase"] == "midday_boss"
    assert s["day"] == MIDTERM_DAY
    assert s["slot"] == "midday"

    recent_before = len(s["recent_public"])
    announce = (
        "@大群 宣布两件事：第 7 天下午进行多技能实战展示考核；"
        "我临时出差，今天下午起不在工位，但早晚远程派活和点评。"
    )
    s, _wake, _ev, _ = step(s, {BOSS_ROLE: announce})
    assert any(("第 7 天下午" in m) and ("出差" in m) for m in s["recent_public"])
    assert len(s["recent_public"]) > recent_before
    if s["phase"] == "boss_crisis_dispatch":
        s, _, _, _ = step(s, {BOSS_ROLE: "@大群 按新分工顶住"})
    assert s["slot"] == "afternoon"
    assert s["phase"] == "work_open"
    assert s["slot_inspecting"] is False

    print("PROBE TEST PASSED (7 DAYS + NIGHT STREAK + HOME CRISIS + MIDDAY BOSS)!")


if __name__ == "__main__":
    run_probe()
