# zh-feedback: felt-result copy after work, skill-level flavor, and social verbal-promise nudges.

DIZZY_THRESHOLD = 0.20


def work_feel(q: str, energy_before: float, e_min: float, stomach_upset: bool) -> str:
    low = energy_before < e_min or energy_before <= DIZZY_THRESHOLD
    if q in ("优秀", "良好"):
        return "刚才那阵子手头推进得还算顺。"
    if q == "一般":
        if low:
            extra = "加上胃里一直发拧，" if stomach_upset else ""
            return (
                f"刚才干活时眼皮沉得快粘在一起，{extra}手忙脚乱改了好几遍还是糙得很，"
                "交上去自己都发虚——明显是没休息好撑不住了，还是得养好身体。"
            )
        return "刚才赶活有点吃力，成品质量一般，交上去心里其实有点打鼓。"
    if low:
        extra = "肚子又一直在闹腾，" if stomach_upset else ""
        return (
            f"刚才精神已经撑不住了，头昏脑胀、眼皮直打架，{extra}手忙脚乱把活彻底搞砸返工了——"
            "没有休息好根本干不好事情，再硬撑下去迟早要出大事！"
        )
    return "刚才状态太差，中间出了严重纰漏返工，耽误了进度。"


def too_tired_to_learn(skill: str) -> str:
    return f"你实在太累、脑子发木，刚才接触{skill}时完全跟不上思路，什么也没记进脑子，还是得先养好精神。"


def skill_xp_progress(skill: str) -> str:
    return (
        f"刚才钻研了一阵{skill}，隐约摸到点门道，感觉再多练一回就能真正迈上一个台阶。"
    )


def skill_progress(skill: str, level: int, max_level: int) -> str:
    lv = max(1, min(max_level, level))
    copies = {
        1: f"刚摸到{skill}的门道，勉强知道从哪下手，真干起来还是心虚（1/{max_level}）。",
        2: f"对{skill}算半个熟手了，常规套路摸了个大概，但遇到复杂情况还是容易手忙脚乱（2/{max_level}）。",
        3: f"你的{skill}终于跨过及格线，以后碰到这类活至少不会轻易搞砸，一般交付能兜得住了（3/{max_level}）。",
        4: f"你的{skill}已达中等稳健水准，只要精力跟得上就能稳定优秀，也能上手帮同事搭把手了（4/{max_level}）。",
        5: f"你的{skill}越来越顺手，拆解问题和收尾都相当老练（5/{max_level}）。",
        6: f"你的{skill}已经相当娴熟老道，同类难题在你手里游刃有余（6/{max_level}）。",
        7: f"你把{skill}彻底练到了无懈可击的火候！同类活计闭着眼都能交出天花板水准（7/{max_level}）。",
    }
    return copies[lv]


def verbal_promise_self(target: str) -> str:
    return (
        f"上个时段你在私聊里口头答应帮 {target}，但行动上并没有实际过去帮忙。"
        "只是口头帮忙没有任何实际价值，反而白白浪费了你自己的社交精力。"
    )


def verbal_promise_other(promiser: str) -> str:
    return (
        f"上个时段 {promiser} 在私聊里只是口头答应帮你，实际上根本没来动手帮忙，"
        "你的问题没有任何推进，反而白白耗费了沟通精力。"
    )
