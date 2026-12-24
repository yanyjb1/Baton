# zh-crisis: collapse / faint / death narration. Pure strings; the energy rule owns the state changes.

MEDICAL_LABEL = "医学奇迹"
FAINT_LABEL = "工位晕倒"
DEATH_LABEL = "过劳猝死"


def miracle_home_notice(paid: int) -> str:
    return (
        "昨晚你连熬太狠直接在城郊出租屋过劳休克、一度呼吸骤停，120 紧急送医抢救才捡回一条命！"
        "同事和老板还不知道你半夜差点没命，但这次城郊夜间急救花掉双倍医药费，"
        "再敢硬撑绝对救不回来，必须立刻保命休息！"
    )


def miracle_home_log(name: str, paid: int, money: float) -> str:
    return f"{name} 深夜在家精力耗尽（0%）险些猝死，触发【医学奇迹】抢救（城郊急救翻倍扣 ¥{paid}，余¥{money}，未惊动公司）。"


def miracle_work_public(name: str) -> str:
    return f"【医学奇迹】{name} 在工位上过劳倒地、一度呼吸骤停险些猝死，被紧急送医全力抢救居然起死回生捡回一条命！全组和老板都被吓出一身冷汗。"


def miracle_work_feel() -> str:
    return "你刚才彻底过劳倒地差点就没命了，医院把你从鬼门关硬拉回来见证了一次医学奇迹！全组和老板都知道你险些猝死，下次再硬撑绝对救不回来，必须立刻保命休息！"


def miracle_work_log(name: str, paid: int, money: float) -> str:
    return f"{name} 精力耗尽（0%）险些猝死，触发【医学奇迹】抢救（扣医药费 ¥{paid}，余¥{money}）。"


def faint_home_notice(paid: int) -> str:
    return (
        "昨晚你连熬太狠直接在家晕倒，自己打 120 去城郊医院急诊挂水才缓过来！"
        "同事和老板不知道这事，但夜间急救医药费翻倍，再不休息下次可能直接出人命。"
    )


def faint_home_log(name: str, paid: int, money: float) -> str:
    return f"{name} 深夜在家精力跌破 10% 晕倒送医（城郊急诊翻倍扣 ¥{paid}，余¥{money}，未惊动公司）。"


def faint_work_public(name: str) -> str:
    return f"【工位突发】{name} 脸色煞白、突然在工位上晕倒，已被同事和行政紧急送去休息室和医院缓神！"


def faint_work_feel() -> str:
    return "你刚才眼前一黑直接晕倒在工位上，被紧急送去缓神才醒过来！全组和老板都知道你倒下了，再不赶紧好好休息，下次可能直接出人命。"


def faint_work_log(name: str, paid: int, money: float) -> str:
    return f"{name} 精力跌破 10%，在工位晕倒送医（扣医药费 ¥{paid}，余¥{money}）。"


def dead_public(name: str, at_home: bool) -> str:
    place = "在租住处" if at_home else "在工位上"
    return f"【突发噩耗】{name} {place}再次连续透支过劳，突然倒地抢救无效离世！全组一片死寂，公司已紧急介入处理。"


def dead_log(name: str, at_home: bool) -> str:
    place = "在租住处" if at_home else "在工位上"
    return f"{name} 再次精力耗尽（0%），抢救无效{place}过劳猝死，永久退场！"


def medical_fee_notice(paid: int, money: float) -> str:
    return f"刚才险些猝死送医抢救扣了医药费 ¥{paid}（当前余额 ¥{money}）。"


def faint_fee_notice(paid: int, money: float) -> str:
    return f"刚才晕倒去医院急诊和买药扣了 ¥{paid}（当前余额 ¥{money}）。"
