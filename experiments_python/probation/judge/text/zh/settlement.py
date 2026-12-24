# zh-settlement: day-work settlement copy (help/pay-rescue/slack), inspection notes, treat narration.


def dropped_dms_note(dropped: list, max_targets: int) -> str:
    if not dropped:
        return ""
    return f"刚才一下子想同时给好几个人发私聊，实在太累顾不过来，最后只发出去前 {max_targets} 个，原本想跟 {'、'.join(dropped)} 说的话没顾上发出去。"


def social_fatigue_note() -> str:
    return "刚才这一阵高强度刷消息、跟人来回拉扯挺耗心神的——聊天本身也是会消耗精力的，别光顾着聊天把自己聊虚了。"


def balance_line(money: float) -> str:
    return f"你掏出手机看了一眼银行卡，当前余额为 ¥{money}。"


def help_not_mastered_self(own_feel: str, target: str) -> str:
    return (
        f"{own_feel} 赶去帮 {target} 折腾了半天，但这块自己也不熟，没帮上忙。".strip()
    )


def help_not_mastered_other(name: str, title: str) -> str:
    return f"刚才 {name} 想过来帮你处理「{title}」，但自己也不太熟没能帮上。"


def help_slipped_self(own_feel: str, target: str) -> str:
    return f"{own_feel} 状态实在太差，帮 {target} 处理麻烦时手滑搞砸了，自己也该歇歇了。".strip()


def help_slipped_other(name: str, title: str) -> str:
    return f"刚才 {name} 过来帮你处理「{title}」，但太累手滑没弄好。"


def help_done_self(own_feel: str, target: str, title: str) -> str:
    return f"{own_feel} 同时顺手帮 {target} 把「{title}」摆平了。".strip()


def help_done_other(name: str, title: str) -> str:
    return f"刚才 {name} 抽空过来帮你把「{title}」摆平了。"


def own_main_drained(target: str) -> str:
    return f" 刚把自己这半天活赶完就已经精力见底，实在抽不出余力再去帮 {target} 了。"


def own_main_drained_log(name: str, q: str, target: str, energy: int) -> str:
    return f"{name} 赶完自己主线（质量：{q}）后精力见底，没余力再帮 {target}（余精 {energy}%）。"


def target_no_need_self(own_feel: str) -> str:
    return f"{own_feel} 对方那边已经不需要帮忙了。".strip()


def target_no_need_log(name: str, target: str, energy: int) -> str:
    return f"{name} 推完自己主线后想帮 {target}，但对方无未解故障（余精 {energy}%）。"


def help_not_mastered_log(name: str, target: str, title: str, req_skill: str) -> str:
    return f"{name} 想帮 {target} 处理「{title}」，但未精通 {req_skill}，没帮上忙。"


def help_slipped_log(name: str, target: str, title: str) -> str:
    return f"{name} 状态太差，帮 {target} 处理「{title}」时搞砸，故障未解。"


def help_done_log(
    name: str, target: str, title: str, gain: str, energy: int, vis: str
) -> str:
    return f"{name} 兼顾主线并帮 {target} 搞定「{title}」（偷师:{gain}，余精 {energy}%）{vis}"


def inspection_help_note(slot_label: str, name: str, target: str, title: str) -> str:
    return f"{slot_label}巡检时看到 {name} 主动帮 {target} 搞定了「{title}」。"


def help_vis_tag(inspecting: bool) -> str:
    return "【巡检被老板看到】" if inspecting else "【老板未在场，产出归被帮者】"


def verbal_unkept_log(promiser: str, target: str) -> str:
    return f"{promiser} 私聊口头答应帮 {target} 却未行动（下轮触发双方负反馈）。"


def slack_self() -> str:
    return "刚才在工位摸鱼划水躲开了干活，精力没继续往下掉。"


def inspection_slack_note(slot_label: str, name: str) -> str:
    return f"{slot_label}巡检时看到 {name} 在工位明显摸鱼没推进正事。"


def slack_log(name: str, energy: int) -> str:
    return f"{name} 工位摸鱼划水（余精 {energy}%）。"


def slack_study_self(sk: str) -> str:
    return f"刚才趁工位间隙偷偷摸鱼自学了 {sk}，手头主线没往前推。"


def inspection_study_note(slot_label: str, name: str) -> str:
    return f"{slot_label}巡检时看到 {name} 没推进主线任务，在工位看其他资料。"


def slack_study_log(name: str, sk: str, gain_res: str, energy: int) -> str:
    return f"{name} 工位摸鱼自学 {sk}（结果：{gain_res}，余精 {energy}%）。"


def paid_rescue_paid(cost: int, money: float) -> str:
    return f"花钱找外援救急扣了 ¥{cost}（当前余额 ¥{money}）。"


def paid_rescue_leak_alert() -> str:
    return "你电脑屏幕立刻弹出红色安全弹窗：检测到外部人员再次远程接入内网电脑，已触发 IT 安全审计告警并自动记录在案（老板稍后会在管理视图里看到）。"


def paid_rescue_leak_feel(alert: str) -> str:
    return f"花钱找外援把故障摆平了，但屏幕上当场弹出【IT 内网安全审计告警】，{alert}"


def paid_rescue_ok_feel() -> str:
    return "花钱找外援把工位故障快速摆平了。"


def inspection_leak_note(name: str) -> str:
    return f"IT 安全日志告警：{name} 反复通过外部人员远程接入内网电脑，存在泄密风险。"


def paid_rescue_log(
    name: str, cost: int, title: str, leak_note: str, money: float
) -> str:
    return f"{name} 自掏 ¥{cost} 付费救急摆平「{title}」{leak_note}（余¥{money}）。"


def paid_rescue_no_money(money: float) -> str:
    return f"刚才想花钱找外援解决故障，余额不足（余 ¥{money}），只能自己硬扛。"


def paid_rescue_no_money_log(name: str, money: float) -> str:
    return f"{name} 想付费救急但余额不足（余¥{money}），被迫硬扛。"


def fix_weak_feel(title: str, req: str) -> str:
    return f"「{title}」需要【{req}】，这块你完全不会，硬着头皮折腾了半天越弄越乱，白耗了一大截精力还是没修好——赶紧在大群或私聊找擅长【{req}】的同事帮忙，别再自己硬扛或乱花钱。"


def fix_weak_log(
    name: str, req: str, title: str, att: int, attempts: int, energy: int
) -> str:
    return f"{name} 完全不会 {req}，硬扛「{title}」翻车（{att}/{attempts}，余精 {energy}%）。"


def fix_deadgrind_feel() -> str:
    return "连着死磕了好几次，终于踩遍了坑勉强把这事顶过去了，浑身都快散架了。"


def fix_deadgrind_log(name: str, att: int, title: str, energy: int) -> str:
    return f"{name} 死磕第 {att} 次勉强搞定「{title}」（余精 {energy}%）。"


def fix_perfect_feel(req: str, title: str) -> str:
    return f"这手{req}你早已练到无懈可击，几乎没费吹灰之力就把「{title}」完美摆平了。"


def fix_master_feel(req: str) -> str:
    return f"靠着稳定的{req}功底，稳稳把自己工位上的麻烦搞定了。"


def fix_safe_feel() -> str:
    return "靠着刚过及格线的火候勉强把麻烦兜住了，算一般过关。"


def fix_normal_feel() -> str:
    return "折腾了一阵，好歹把自己工位上的麻烦搞定了。"


def fix_done_log(name: str, title: str, lv: int, q: str, energy: int) -> str:
    return f"{name} 处理了「{title}」（{lv}级，状态：{q}，余精 {energy}%）。"


def fix_failed_log(name: str, title: str, energy: int) -> str:
    return f"{name} 尝试处理「{title}」翻车，故障仍在（余精 {energy}%）。"


def work_no_incident_pre() -> str:
    return "你工位上当前没有未解故障，直接按正常节奏推进了手头主线。"


def work_capped_feel() -> str:
    return (
        "你手头工位故障还没解决就硬推主线，交上去的东西明显带着硬伤，质量顶多算一般。"
    )


def help_capped_feel() -> str:
    return "你自己工位故障未解就硬推主线，质量顶多算一般。"


def work_messed_log(name: str, energy: int) -> str:
    return f"{name} 推进主线时出了纰漏（质量：搞砸，余精 {energy}%）。"


def work_ok_log(
    name: str, progress: int, target: int, cap_note: str, q: str, energy: int
) -> str:
    return f"{name} 推进主线（进度 {progress}/{target}{cap_note}，质量：{q}，余精 {energy}%）。"


def work_cap_note(capped: bool) -> str:
    return "，故障未解质量受限" if capped else ""


def showcase_perfect_note(skills: str) -> str:
    return f"自选展示的「{skills}」已达无懈可击水准，效果惊艳"


def showcase_good_note(skills: str) -> str:
    return f"「{skills}」也稳稳交出了稳定优秀的水准"


def showcase_barely_note(skills: str) -> str:
    return f"「{skills}」刚过及格线，勉强兜住没搞砸（一般交付）"


def showcase_weak_note(skills: str) -> str:
    return f"硬秀还没练到家的「{skills}」明显露怯，拖累了整体质量"


def showcase_extra(notes: str) -> str:
    return f"终审多技能展示：{notes}。"


def settlement_view_label(day: int, slot_label: str) -> str:
    return f"DAY {day} · {slot_label}【上帝视角记录】"


def night_settlement_view_label(day: int) -> str:
    return f"DAY {day} · 深夜结算【上帝视角记录】"
