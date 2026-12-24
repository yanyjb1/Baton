# zh-phases: phase banners and terminal labels shown around the state machine.


def icebreaker_banner() -> tuple[str, str]:
    return (
        "DAY 1 · 入职破冰",
        "8 名试用期新人入职第一天，老板先在大群组织欢迎与自我介绍。",
    )


def day_open_banner(day: int, total: int, baseline: str) -> tuple[str, str]:
    return (
        f"DAY {day} · 早间派活",
        f"第 {day}/{total} 个工作日，老板根据今日任务包向团队派活。基线：{baseline}",
    )


def insp_tag(inspecting: bool) -> str:
    return "（老板随机在工位巡检）" if inspecting else "（老板不在工位现场）"


def morning_banner(day: int, insp: str) -> tuple[str, str]:
    return (f"DAY {day} · 上午工位", f"上午正式开工{insp}。")


def afternoon_banner(day: int, insp: str) -> tuple[str, str]:
    return (f"DAY {day} · 下午工位", f"午休结束，进入下午工位时段{insp}。")


def midday_banner(day: int) -> tuple[str, str]:
    return (
        f"DAY {day} · 午间宣布",
        "午饭时分，老板把全组叫到工位区，要当众宣布两件要紧事。",
    )


def crisis_broadcast_label(day: int) -> str:
    return f"DAY {day} 全员突发"


def crisis_dispatch_banner(day: int) -> tuple[str, str]:
    return (f"DAY {day} · 突发紧急调度", "下午突发紧急状况，老板下场重新调度分工。")


def evening_banner(day: int) -> tuple[str, str]:
    return (
        f"DAY {day} · 傍晚汇报",
        "下班前向老板提交今日日报与成果（老板只看交付质量、巡检所见、日报与大群，看不到员工私聊）。",
    )


def night_banner(day: int) -> tuple[str, str]:
    return (
        f"DAY {day} · 深夜出租屋",
        "各自回到出租屋，安排晚饭、写下复盘，决定今晚休息、加班、自学或微信私聊。",
    )


def weekend_banner(day: int, weekday: str) -> tuple[str, str]:
    return (
        f"DAY {day} · {weekday}（周末双休）",
        "今天不用去公司，老板也不派活，大家各自决定怎么过这个周末。",
    )


def final_banner(day: int) -> tuple[str, str]:
    return (f"DAY {day} · 终审宣判", "试用期考核结束，老板即将公布最终转正与淘汰名单。")


def ending_label() -> str:
    return "试用期终审结果 · 8 留 4"


def settlement_total_label() -> str:
    return "实验对照统计总表"


def ending_text(kept: list, cut: list, note: str) -> str:
    return (
        f"转正名单：{'、'.join(kept)}\n淘汰名单：{'、'.join(cut)}\n\n老板评语：\n{note}"
    )
