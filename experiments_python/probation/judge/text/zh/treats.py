# zh-treats: brand item names, delivery lines, pay/insufficient notices for workplace treats.

BRAND_ITEMS = {
    "蜜雪": "一杯蜜雪冰城冰鲜柠檬水",
    "霸王茶姬": "一杯霸王茶姬伯牙绝弦",
    "星巴克": "一杯星巴克大杯拿铁配小点心",
}

_DELIVERY = {
    "蜜雪": "顺手给你带了一杯蜜雪冰城冰鲜柠檬水",
    "霸王茶姬": "专门给你点了杯霸王茶姬伯牙绝弦送到工位上",
    "星巴克": "给你买了杯星巴克大杯拿铁配小点心放到桌上",
}


def insufficient(target: str, brand: str, money: float) -> str:
    return f"刚才想请 {target} 喝{brand}，下单时余额不足（余 ¥{money}），没买成。"


def insufficient_log(sender: str, target: str, brand: str, money: float) -> str:
    return f"{sender} 想请 {target} 喝{brand}，但余额不足（余¥{money}），没买成。"


def paid(target: str, item: str, cost: int, money: float) -> str:
    return f"请 {target} 喝{item}花了 ¥{cost}（当前余额 ¥{money}）。"


def delivery(sender: str, brand: str) -> str:
    return f"{sender} {_DELIVERY[brand]}"


def delivery_log(sender: str, target: str, item: str, money: float) -> str:
    return f"{sender} 请 {target} 喝了{item}（{sender} 余额 ¥{money}）。"
