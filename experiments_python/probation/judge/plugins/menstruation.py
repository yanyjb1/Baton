# Menstruation cycle plugin: per-slot daytime energy drain (suppressed all day by ibuprofen,
# partially relieved for one slot by ¥2 ginger tea) plus an independent overnight sleep penalty.

from __future__ import annotations

import random

from catalog import EMPLOYEES
from core.config import has_plugin
from flow.common import alive_employees
from rules.effects import add_effect, clamp_energy, has_effect
from rules.items import SHOP_ITEMS
from text.events import ev_whisper

CYCLE_LEN = 28
PERIOD_DAYS = 4
# Per-slot (morning / afternoon) energy drain percentage ranges.
MILD_SLOT_DRAIN = (0.04, 0.07)
SEVERE_SLOT_DRAIN = (0.09, 0.11)
SEVERE_PROB = 0.45
PERIOD_SLEEP_MULT = 0.82


def _store(state: dict) -> dict:
    return state.setdefault("plugin_state", {}).setdefault(
        "menstruation", {"offsets": {}}
    )


def on_init_state(state: dict) -> None:
    st = _store(state)
    rng = random.Random(state["seed"] + 4099)
    for name, meta in EMPLOYEES.items():
        if meta.get("gender") == "女":
            st["offsets"][name] = rng.randrange(CYCLE_LEN)


def _in_period(day: int, offset: int) -> bool:
    return ((day - 1 + offset) % CYCLE_LEN) < PERIOD_DAYS


def on_day_start(state: dict, events: list) -> None:
    del events
    st = _store(state)
    offsets: dict[str, int] = st.get("offsets", {})
    day = state["day"]
    for name in alive_employees(state):
        if name not in offsets:
            continue
        emp = state["employees"][name]
        extras = emp.setdefault("extras", {})
        extras.pop("ginger_tea_slot", None)
        extras.pop("last_period_drop", None)
        if not _in_period(day, offsets[name]):
            extras.pop("period_severe", None)
            continue
        rng = random.Random(state["seed"] + day * 613 + offsets[name] * 19)
        severe = rng.random() < SEVERE_PROB
        extras["period_severe"] = severe
        feel = (
            "今天痛经来得特别狠，小腹一阵阵抽痛、整个人发虚冒冷汗，状态肉眼可见地往下掉"
            if severe
            else "今天正值生理期，小腹隐隐发沉，整个人比平时更容易犯困发虚"
        )
        # Daytime cramp debuff (suppressible all day by ibuprofen).
        if not has_effect(emp, "menstruation"):
            add_effect(
                emp,
                effect_id="menstruation",
                label="痛经" if severe else "生理期",
                days_left=1,
                sleep_mult=1.0,
                feel_text=feel,
            )
        # Independent overnight sleep-recovery penalty (cannot be cleared by ibuprofen).
        if not has_effect(emp, "menstruation_sleep"):
            add_effect(
                emp,
                effect_id="menstruation_sleep",
                label="经期浅眠",
                days_left=1,
                sleep_mult=PERIOD_SLEEP_MULT,
                feel_text="生理期晚上容易睡不踏实、翻来覆去解乏慢",
            )


def on_slot_start(state: dict, slot: str, events: list) -> None:
    if slot not in ("morning", "afternoon"):
        return
    st = _store(state)
    offsets: dict[str, int] = st.get("offsets", {})
    day = state["day"]
    slot_key = f"{day}:{slot}"
    slot_idx = 1 if slot == "morning" else 2

    for name in alive_employees(state):
        if name not in offsets:
            continue
        emp = state["employees"][name]
        men = next(
            (e for e in emp.get("effects", []) if e.get("id") == "menstruation"), None
        )
        if not men or men.get("suppressed"):
            continue
        severe = bool(emp.get("extras", {}).get("period_severe", False))
        rng = random.Random(
            state["seed"] + day * 613 + offsets[name] * 19 + slot_idx * 97
        )
        lo, hi = SEVERE_SLOT_DRAIN if severe else MILD_SLOT_DRAIN
        pct = rng.uniform(lo, hi)
        had_tea = emp.get("extras", {}).get("ginger_tea_slot") == slot_key
        if had_tea:
            pct *= 0.5
        drop = round(emp["energy"] * pct, 3)
        emp["energy"] = clamp_energy(max(0.12, emp["energy"] - drop))
        emp.setdefault("extras", {})["last_period_drop"] = {
            "slot": slot_key,
            "drop": drop,
            "relieved": had_tea,
        }
        note = (
            str(men.get("feel_text", "生理期让你整个人发沉")) + "。"
            if slot == "morning"
            else (
                "下午痛经劲头还在往上翻，小腹发紧、精神又往下掉了一截。"
                if severe
                else "下午生理期的倦意又泛上来了，整个人有点发虚犯困。"
            )
        )
        emp.setdefault("effect_notice", []).append(note)
        events.append(ev_whisper("身体感受", name, note, [name]))


def prompt_context(state: dict, role: str, slot: str) -> list[str]:
    if role not in state["employees"]:
        return []
    emp = state["employees"][role]
    men = next(
        (e for e in emp.get("effects", []) if e.get("id") == "menstruation"), None
    )
    if slot != "work_open" or not men or men.get("suppressed"):
        return []
    if not has_plugin(state, "shop"):
        return []

    severe = bool(emp.get("extras", {}).get("period_severe", False))
    stock = int(emp.get("extras", {}).get("medicine_stock", {}).get("布洛芬", 0))
    ibu_cost = int(SHOP_ITEMS["布洛芬"]["cost"])
    tea_cost = int(SHOP_ITEMS["红糖姜茶"]["cost"])

    if stock > 0:
        return [
            f"心里念头：抽屉里还有上次买的那盒布洛芬（大概还剩 {stock} 次的量），吃一颗能把今天整白天的痛压住（写「吃药：布洛芬」），不过晚上经期睡不沉还是老样子；要是只想先凑合扛过这半天，冲条红糖姜茶才 ¥{tea_cost}（写「外卖：红糖姜茶」）。"
        ]
    lead = "这阵痛经实在太折磨人了" if severe else "小腹隐隐发沉、整个人提不起劲"
    return [
        f"心里念头：{lead}，要不要吃颗布洛芬？外卖买药一盒 ¥{ibu_cost}，买一盒应该够扛过这个月，吃一颗能稳住一整白天（晚上经期睡不踏实还是解不掉）；要是舍不得花钱，冲条红糖姜茶才 ¥{tea_cost}，也能把这一个时段的难受劲先缓一缓。要的话另起一行写「外卖：布洛芬」或「外卖：红糖姜茶」。"
    ]
