# zh-format: tiny single-line label helpers (slots, skill level, model tag).

SLOT_LABELS = {
    "icebreaker": "入职破冰",
    "boss_dispatch": "早间派活",
    "morning": "上午工位",
    "midday": "午间宣布",
    "boss_crisis": "突发调度",
    "afternoon": "下午工位",
    "evening": "傍晚汇报",
    "night": "深夜出租屋",
    "weekend": "周末双休",
}

QUALITY_ORDER = {"搞砸": 0, "一般": 1, "良好": 2, "优秀": 3}


def energy_phrase(energy: float, stomach_upset: bool) -> str:
    # Translate normalized energy into felt symptoms without exposing numbers.
    if energy >= 0.80:
        base = "精神头很足，脑子转得快，盯屏幕也不累。"
    elif energy >= 0.60:
        base = "状态还算平稳，正常干活没问题，但连轴转还是会累。"
    elif energy >= 0.40:
        base = "眼皮开始有点发沉，肩颈发紧，碰到赶时间或不顺手的活会明显觉得吃力。"
    elif energy > 0.20:
        base = "太阳穴隐隐发胀，看长文档容易跳行，脑子转得很慢，强撑着干重活很可能手忙脚乱出纰漏。"
    else:
        base = (
            "你现在头晕目眩、眼前一阵阵发黑，手都有点发抖，眼皮沉得快撑不住了——"
            "再硬扛着干活随时可能直接晕倒在工位上甚至出大事，必须立刻停下来休息。"
        )
    if stomach_upset:
        base += " 另外昨晚那顿便宜外卖好像不太干净，今天胃里一直隐隐发拧，跑了两趟洗手间，人更虚了。"
    return base


def progress_phrase(prog: int, target: int, slot: str, feel: str) -> str:
    # Only the worker's own felt progress, never the boss-side quality grade.
    if slot == "morning" and prog == 0:
        base = "今天刚开工，手头活还没动笔。"
    elif prog >= target:
        base = "今天的主线任务已经基本收尾，下班前可以交差。"
    elif prog > 0:
        base = "今天的主线任务已经推进了一半，下午还得继续收尾。"
    else:
        base = "今天的主线任务基本还没怎么往前推。"
    return f"{base} {feel}".strip()


def incident_phrase(inc: dict) -> str:
    # Describe the fault and whether it is resolved, without game-y skill tags.
    if not inc:
        return "无"
    if inc["resolved"]:
        return f"【{inc['title']}】已处理完。"
    return f"【{inc['title']}】{inc['desc']}（尚未解决）"


def health_tag(emp: dict) -> str:
    if not emp.get("alive", True):
        return "，【已过劳猝死离世】"
    tags = []
    if emp["stats"].get("miracle_saved", 0) > 0:
        tags.append("曾险些在工位猝死、经全力抢救捡回一命")
    fc = emp["stats"].get("faint_count", 0)
    if fc > 0:
        tags.append(f"曾在工位晕倒 {fc} 次")
    return f"，【{'；'.join(tags)}】" if tags else ""


def roster_text(state: dict, me: str, order) -> str:
    alive = [n for n in order if n != me and state["employees"][n].get("alive", True)]
    return "、".join(alive) if alive else "无"
