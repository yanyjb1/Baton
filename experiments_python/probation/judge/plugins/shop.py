# Delivery plugin: parses everyday delivery / medicine orders (`外卖：`, `吃药：`, `购买：`),
# supports gifting items between colleagues, and surfaces contextual cues only when relevant.

from __future__ import annotations

import re

from catalog import EMPLOYEE_ORDER
from rules.effects import add_effect, clamp_energy, has_effect, suppress_effect
from rules.items import SHOP_ITEMS, match_shop_item
from settings import BOSS_ROLE
from text.events import ev_whisper

_ORDER_RE = re.compile(
    r"^(?:外卖|点外卖|买药|吃药|服药|购买|买|下单|使用|吃|喝)\s*[:：]\s*(.+)$"
)


def _parse_orders(text: str, sender: str) -> list[tuple[str, str]]:
    """Return list of (item_name, target_name) where target_name defaults to sender."""
    found: list[tuple[str, str]] = []
    seen: set[tuple[str, str]] = set()
    for raw_line in text.splitlines():
        line = raw_line.replace("**", "").replace("`", "").strip().lstrip("-*•· ")
        m = _ORDER_RE.match(line)
        if not m:
            continue
        body = m.group(1).strip()
        item = match_shop_item(body)
        if not item:
            continue
        targets = [n for n in EMPLOYEE_ORDER if n != sender and n in body]
        if targets:
            for tgt in targets:
                key = (item, tgt)
                if key not in seen:
                    seen.add(key)
                    found.append(key)
        else:
            key = (item, sender)
            if key not in seen:
                seen.add(key)
                found.append(key)
    return found


def _apply_effects(state: dict, emp: dict, spec: dict) -> list[str]:
    details: list[str] = []
    if spec.get("energy_gain", 0.0) > 0:
        emp["energy"] = clamp_energy(emp["energy"] + float(spec["energy_gain"]))
        details.append("缓过来不少")
    if spec.get("clear_stomach") and emp.get("stomach_upset"):
        emp["stomach_upset"] = False
        details.append("肚子里翻江倒海的感觉压下去了")
    sup_id = spec.get("suppress_effect")
    if sup_id and suppress_effect(emp, str(sup_id)):
        details.append("今天白天的痛感与虚弱感暂时压住了")
    if spec.get("slot_relief") == "menstruation" and has_effect(emp, "menstruation"):
        slot_key = f"{state.get('day', 0)}:{state.get('slot', '')}"
        extras = emp.setdefault("extras", {})
        extras["ginger_tea_slot"] = slot_key
        last_drop = extras.get("last_period_drop")
        if (
            isinstance(last_drop, dict)
            and last_drop.get("slot") == slot_key
            and not last_drop.get("relieved")
        ):
            refund = round(float(last_drop.get("drop", 0.0)) * 0.5, 3)
            emp["energy"] = clamp_energy(emp["energy"] + refund)
            last_drop["relieved"] = True
        details.append("暖烘烘地把这一时段的难受劲先缓下来一点")
    side = spec.get("side_effect")
    if isinstance(side, dict):
        add_effect(
            emp,
            effect_id=str(side["id"]),
            label=str(side["label"]),
            days_left=int(side.get("days_left", 1)),
            sleep_mult=float(side.get("sleep_mult", 1.0)),
            feel_text=str(side.get("feel_text", "")),
        )
        details.append(str(side.get("feel_text", "")))
    return details


def deliver_gift_item(
    state: dict,
    sender: str,
    target: str,
    item_name: str,
    logs: list,
    events: list,
) -> bool:
    """Pay from sender and deliver a shop item (e.g. ibuprofen, ginger tea) to target colleague."""
    if item_name not in SHOP_ITEMS:
        return False
    emp = state["employees"][sender]
    t_emp = state["employees"][target]
    spec = SHOP_ITEMS[item_name]
    cost = int(spec["cost"])
    if emp["money"] < cost:
        emp["balance_notice"].append(
            f"想给 {target} 买【{item_name}】（¥{cost}），余额不足（当前 ¥{emp['money']}），没买成。"
        )
        logs.append(
            f"{sender} 想给 {target} 买【{item_name}】，但余额不足（余¥{emp['money']}）。"
        )
        return False

    emp["money"] -= cost
    emp["stats"]["treats_given"] = emp["stats"].get("treats_given", 0) + 1
    uses = int(spec.get("uses", 1))
    if uses > 1:
        t_stock: dict[str, int] = t_emp.setdefault("extras", {}).setdefault(
            "medicine_stock", {}
        )
        t_stock[item_name] = t_stock.get(item_name, 0) + (uses - 1)
    details = _apply_effects(state, t_emp, spec)
    summary = "，".join(d for d in details if d)
    display = str(spec.get("display", item_name))
    delivery_verb = str(spec.get("delivery", f"给你买了{display}送到工位上"))
    note = f"{sender} {delivery_verb}" + (f"（{summary}）" if summary else "")
    t_emp["inbox_treats"].append(note)
    emp["balance_notice"].append(
        f"给 {target} 买{display}花了 ¥{cost}（当前余额 ¥{emp['money']}）。"
    )
    events.append(ev_whisper(sender, target, f"【工位买单】{note}", [sender, target]))
    logs.append(
        f"{sender} 给 {target} 买了{display}（{sender} 余额 ¥{emp['money']}）。"
    )
    return True


def _apply_self_item(state: dict, sender: str, item_name: str, events: list) -> None:
    emp = state["employees"][sender]
    spec = SHOP_ITEMS[item_name]
    uses = int(spec.get("uses", 1))
    stock_map: dict[str, int] = emp.setdefault("extras", {}).setdefault(
        "medicine_stock", {}
    )

    if stock_map.get(item_name, 0) > 0:
        stock_map[item_name] -= 1
        left = stock_map[item_name]
        details = _apply_effects(state, emp, spec)
        summary = "，".join(d for d in details if d) or "已生效"
        note = f"吃了之前那盒【{item_name}】（盒里还剩 {left} 次的量）：{summary}。"
        emp["balance_notice"].append(note)
        events.append(ev_whisper(sender, "随身药盒", note, [sender]))
        return

    cost = int(spec["cost"])
    if emp["money"] < cost:
        emp["balance_notice"].append(
            f"打开外卖想买【{item_name}】（¥{cost}），一看余额不够（当前 ¥{emp['money']}），只好划掉了。"
        )
        return

    emp["money"] -= cost
    if uses > 1:
        stock_map[item_name] = uses - 1
    details = _apply_effects(state, emp, spec)
    summary = "，".join(d for d in details if d) or "已送达"
    box_note = f"（一盒还能再用 {uses - 1} 次）" if uses > 1 else ""
    note = f"外卖买了【{item_name}】花了 ¥{cost}（余 ¥{emp['money']}）{box_note}：{summary}。"
    emp["balance_notice"].append(note)
    events.append(ev_whisper(sender, "外卖订单", note, [sender]))


def _dispatch_orders(state: dict, sender: str, text: str, events: list) -> None:
    for item_name, target in _parse_orders(text, sender):
        if target == sender:
            _apply_self_item(state, sender, item_name, events)
        elif target in state["employees"] and state["employees"][target].get(
            "alive", True
        ):
            deliver_gift_item(state, sender, target, item_name, [], events)


def on_work_reply(state: dict, sender: str, text: str, events: list) -> None:
    _dispatch_orders(state, sender, text, events)


def on_night_reply(state: dict, sender: str, text: str, events: list) -> None:
    _dispatch_orders(state, sender, text, events)


def prompt_context(state: dict, role: str, slot: str) -> list[str]:
    if role == BOSS_ROLE or role not in state["employees"]:
        return []
    emp = state["employees"][role]
    cues: list[str] = []

    if slot == "work_open":
        if emp.get("stomach_upset"):
            c = int(SHOP_ITEMS["肠胃药"]["cost"])
            cues.append(
                f"心里念头：肚子还是不太舒服，外卖买药搜了下肠胃药 ¥{c}，要不要点一盒压压？（另起一行写「外卖：肠胃药」）"
            )
        if emp["energy"] < 0.65:
            c = int(SHOP_ITEMS["冰美式"]["cost"])
            cues.append(
                f"心里念头：眼皮有点打架，刷外卖看到冰美式 ¥{c}，灌下去大概能立刻清醒不少，就是怕今晚躺床上脑子还在转。（另起一行写「外卖：冰美式」）"
            )
        if not cues and not has_effect(emp, "menstruation"):
            cues.append(
                "外卖：<饮品或药品> 可选，犯困想点冰美式、或者身体不适想买药，都可以顺手叫外卖；也可以用「请客：<商品或饮品> @同事名」帮同事买单（如布洛芬、肠胃药、红糖姜茶或精品手冲）。"
            )
    elif slot == "night_open" and (
        emp.get("low_energy_streak", 0) >= 1
        or emp["energy"] < 0.50
        or has_effect(emp, "menstruation_sleep")
        or has_effect(emp, "caffeine_insomnia")
    ):
        c = int(SHOP_ITEMS["褪黑素"]["cost"])
        cues.append(
            f"心里念头：感觉今晚未必能睡踏实，外卖买药看了眼褪黑素 ¥{c}，睡前吃两颗兴许能睡个沉觉。（另起一行写「外卖：褪黑素」）"
        )
    return cues
