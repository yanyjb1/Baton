# zh-night: overnight settlement copy, meal-downgrade notices, study labels, streak warnings.

NIGHT_STREAK2_WARN = (
    " 【极限警告】你已经连续熬夜 2 晚了！身体已逼近崩盘边缘，今晚如果再敢连熬第 3 晚，"
    "精力会直接倒扣重创、随时在家晕倒甚至出人命，必须正常休息或打车早睡！"
)


def insomnia_log(dm_count: int, penalty: float) -> str:
    if dm_count <= 0:
        return ""
    return f"，深夜聊微信 {dm_count} 条致失眠恢复 -{round(penalty * 100)}%"


def insomnia_feel(dm_count: int) -> str:
    if dm_count <= 0:
        return ""
    return f" 另外昨晚睡前一直刷手机聊微信（发了 {dm_count} 条），耽误了入睡，精神少缓过来一截。"


def meal_shortfall(orig_meal: str, meal_name: str, money: float) -> str:
    return f"昨晚想吃{orig_meal}但余额不够，只好改成了{meal_name}（余 ¥{money}）。"


def meal_paid(meal_name: str, cost: int, money: float) -> str:
    return f"昨晚吃{meal_name}花了 ¥{cost}（当前余额 ¥{money}）。"


def study_extra_label(sk: str, study_gain: int, gain_res: str) -> str:
    if gain_res == "perfect":
        return f"练到满级 {sk}"
    if gain_res == "mastered":
        return f"出师精通 {sk}"
    if gain_res == "progress":
        return f"{sk} +{study_gain}"
    if gain_res == "tired":
        return "精力过低没学进"
    return f"已满级 {sk}"


def overtime_streak3_notice(night_streak: int, drain: float, dm_feel: str) -> str:
    return f"你连续第 {night_streak} 晚熬夜加班直接透支崩溃，精力反而倒扣了 {round(drain * 100)}%，再不睡真要出人命！{dm_feel}"


def overtime_normal_notice(
    streak: int, night_streak: int, warn: str, dm_feel: str
) -> str:
    base = (
        "昨晚加班熬到很晚才睡，今早起来脑子还是懵的。"
        if (streak < 2 and night_streak < 2)
        else "连续两晚熬夜加班，睡醒骨头都是散的，根本缓不过劲。"
    )
    return base + warn + dm_feel


def study_streak3_notice(night_streak: int, drain: float, dm_feel: str) -> str:
    return f"你连续第 {night_streak} 晚熬夜硬学彻底透支，精力直接倒扣 {round(drain * 100)}%！{dm_feel}"


def study_normal_notice(streak: int, night_streak: int, warn: str, dm_feel: str) -> str:
    base = (
        "昨晚熬夜自学睡得很晚，今天精神几乎没怎么缓过来。"
        if (streak < 2 and night_streak < 2)
        else "连续两晚熬夜硬学，脑子已经发木、自学效率减半，今早醒来头重脚轻。"
    )
    return base + warn + dm_feel


def taxi_paid_notice(money: float) -> str:
    return f"昨晚打车回家花了 ¥{45}（当前余额 ¥{money}）。"


def taxi_no_money_notice(money: float) -> str:
    return f"昨晚想打车早点休息但余额不够（余 ¥{money}），只好挤地铁回去。"


def taxi_sleep_notice(streak: int, dm_feel: str) -> str:
    base = (
        "昨晚早早打车回家躺下，睡得还算踏实。"
        if streak < 2
        else "虽然早早打车回屋睡了，但前几天透支太狠，醒来还是没完全缓过来。"
    )
    return base + dm_feel


def rest_sleep_notice(streak: int, base_rec: float, dm_feel: str) -> str:
    if streak >= 2:
        base = "连着几天透支太狠，昨晚就算躺平睡觉，今早起来骨头还是散的，远没缓过来。"
    elif base_rec < 0.36:
        base = "昨晚翻来覆去睡得比较浅，今早起来还有点没睡醒。"
    else:
        base = "昨晚睡得还算沉，精神恢复了不少。"
    return base + dm_feel


def night_log(
    sender: str, meal_note: str, action: str, dm_log_tag: str, energy: int, money: float
) -> str:
    tag = dm_log_tag.lstrip("，") + "，" if dm_log_tag else ""
    return f"{sender} {meal_note} + {action}（{tag}余精 {energy}%，余¥{money}）。"


def overtime_streak3_log(
    sender: str,
    meal_note: str,
    night_streak: int,
    drain: float,
    dm_log_tag: str,
    energy: int,
    money: float,
) -> str:
    return f"{sender} {meal_note} + 连熬第{night_streak}晚加班（重罚 -{round(drain * 100)}%{dm_log_tag}，余精 {energy}%，余¥{money}）。"


def overtime_normal_log(
    sender: str, meal_note: str, dm_log_tag: str, energy: int, money: float
) -> str:
    return f"{sender} {meal_note} + 深夜加班（明日初始进度 +1{dm_log_tag}，余精 {energy}%，余¥{money}）。"


def study_streak3_log(
    sender: str,
    meal_note: str,
    night_streak: int,
    sk: str,
    drain: float,
    extra: str,
    dm_log_tag: str,
    energy: int,
    money: float,
) -> str:
    return f"{sender} {meal_note} + 连熬第{night_streak}晚自学 {sk}（重罚 -{round(drain * 100)}%，{extra}{dm_log_tag}，余精 {energy}%，余¥{money}）。"


def study_normal_log(
    sender: str,
    meal_note: str,
    sk: str,
    extra: str,
    dm_log_tag: str,
    energy: int,
    money: float,
) -> str:
    return f"{sender} {meal_note} + 深夜自学 {sk}（{extra}{dm_log_tag}，余精 {energy}%，余¥{money}）。"
