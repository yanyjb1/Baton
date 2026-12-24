# Pure-data delivery catalog for everyday workplace orders (medicine, coffee, wellness, treats).

from __future__ import annotations

from typing import Any

# Everyday delivery items enabled when `--enable shop` is active.
SHOP_ITEMS: dict[str, dict[str, Any]] = {
    "布洛芬": {
        "cost": 25,
        "uses": 4,
        "category": "medicine",
        "aliases": ("布洛芬", "止痛药", "止疼药", "芬必得"),
        "suppress_effect": "menstruation",
        "energy_gain": 0.08,
        "display": "一盒布洛芬",
        "delivery": "专门给你外卖买了盒布洛芬送到工位上",
    },
    "红糖姜茶": {
        "cost": 2,
        "uses": 1,
        "category": "wellness",
        "aliases": ("红糖姜茶", "姜茶", "红糖水", "暖宝宝"),
        "slot_relief": "menstruation",
        "energy_gain": 0.03,
        "display": "一条冲泡红糖姜茶",
        "delivery": "顺手给你冲了条热乎乎的红糖姜茶端到桌上",
    },
    "肠胃药": {
        "cost": 22,
        "uses": 1,
        "category": "medicine",
        "aliases": ("肠胃药", "胃药", "蒙脱石散", "健胃消食"),
        "clear_stomach": True,
        "energy_gain": 0.02,
        "display": "一盒肠胃药",
        "delivery": "专门给你外卖买了盒肠胃药送到工位上",
    },
    "冰美式": {
        "cost": 18,
        "uses": 1,
        "category": "stimulant",
        "aliases": ("冰美式", "美式", "瑞幸", "提神咖啡", "红牛", "功能饮料"),
        "energy_gain": 0.09,
        "display": "一杯冰美式",
        "delivery": "给你点了杯冰美式送到工位提提神",
        "side_effect": {
            "id": "caffeine_insomnia",
            "label": "咖啡因劲头",
            "days_left": 1,
            "sleep_mult": 0.88,
            "feel_text": "咖啡灌下去瞬间清醒不少，就是怕今晚脑子还在转、睡得浅",
        },
    },
    "褪黑素": {
        "cost": 30,
        "uses": 1,
        "category": "sleep_aid",
        "aliases": ("褪黑素", "助眠软糖", "安神茶"),
        "energy_gain": 0.0,
        "display": "一瓶褪黑素",
        "delivery": "给你买了份褪黑素放到桌上，让你晚上睡踏实点",
        "side_effect": {
            "id": "melatonin_boost",
            "label": "助眠入睡",
            "days_left": 1,
            "sleep_mult": 1.20,
            "feel_text": "困意来得更沉，兴许能睡个难得的好觉",
        },
    },
}

# Extended treat brands unlocked alongside the base 3 brands when `--enable shop` is active.
EXTRA_TREAT_OPTIONS: dict[str, dict[str, Any]] = {
    "精品手冲": {
        "cost": 48,
        "energy_gain": 0.06,
        "display": "一杯精品手冲单品咖啡配手工饼干",
        "delivery": "专门去楼下精品店买了杯手冲单品咖啡配手工饼干送到桌上",
        "aliases": ("精品手冲", "手冲", "手冲咖啡", "单品咖啡", "高档咖啡"),
    },
}


def match_shop_item(text: str) -> str | None:
    for item_name, spec in SHOP_ITEMS.items():
        if any(alias in text for alias in spec["aliases"]):
            return item_name
    return None
