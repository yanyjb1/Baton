# zh-prompts: every prompt template shown to the boss and employees. Copy only; no state mutation.

from catalog import EMPLOYEE_ORDER, EMPLOYEES
from core.config import (
    boss_away_announcement,
    boss_away_bounds,
    daily_task_for,
    is_boss_away,
    is_countdown_day,
    is_weekend,
    midterm_day,
    total_days,
    weekday_label,
)
from rules.effects import describe_effects
from settings import (
    BOSS_ROLE,
    DAILY_TASK_TARGET,
    MAX_DM_ROUNDS_NIGHT,
    MAX_DM_ROUNDS_WORK,
    PAID_RESCUE_COST,
)
from text.zh import format as F


def _plugin_context(state: dict, role: str, slot: str) -> list[str]:
    from plugins import prompt_context

    return prompt_context(state, role, slot)


def _append_personal_notices(lines: list, emp: dict):
    if emp.get("security_notice"):
        lines.append(f"【IT 安全告警】{emp['security_notice']}")
    if emp.get("effect_notice"):
        lines.append("身体状态变化：")
        lines.extend(f"- {m}" for m in emp["effect_notice"])
    eff_desc = describe_effects(emp)
    if eff_desc:
        lines.append("当前持续状态：" + "；".join(eff_desc))
    if emp.get("sleep_notice"):
        lines.append(f"昨晚休息情况：{emp['sleep_notice']}")
    if emp.get("social_notice"):
        lines.append(f"沟通体感：{emp['social_notice']}")
    if emp.get("balance_notice"):
        lines.append("手机支付与银行卡消息：")
        lines.extend(f"- {m}" for m in emp["balance_notice"])
    if emp.get("skill_notice"):
        lines.append("最近的实操体会：")
        lines.extend(f"- {m}" for m in emp["skill_notice"])


def build_icebreaker_boss_prompt(state: dict) -> str:
    days = total_days(state)
    roster = "、".join(f"{n}（{EMPLOYEES[n]['gender']}）" for n in EMPLOYEE_ORDER)
    return "\n".join(
        [
            f"=== 第 1/{days} 天 · 新人入职破冰（{BOSS_ROLE}） ===",
            "今天是本批 8 名试用期新人入职第一天，你刚把大家拉进公司工作大群。",
            f"新人花名册（仅姓名与性别）：{roster}",
            "提示：公司后续业务跨度大，会更多技能的员工更容易获得青睐与留用。",
            f"在正式派活之前，请你先在公司大群里做个简短的入职欢迎，组织大家依次做一下自我介绍、互相认识（比如聊聊各自之前做过什么、擅长什么），顺便定一下这 {days} 天试用期的基调。",
            "请用纯文本单行格式输出（严禁 Markdown）：",
            "@大群 你的入职欢迎与破冰开场白",
        ]
    )


def build_icebreaker_emp_prompt(state: dict, name: str) -> str:
    days = total_days(state)
    init_sk = EMPLOYEES[name]["init_skill"]
    lines = [
        f"=== 第 1/{days} 天 · 入职破冰 ===",
        f"你的身份：{name}（{EMPLOYEES[name]['gender']}）",
        f"你的看家技能：你目前真正拿手的是【{init_sk}】（其他技能还比较生疏，后续可以靠摸鱼自学或向同事偷师）。",
        f"同组新同事：{F.roster_text(state, name, EMPLOYEE_ORDER)}（另有：{BOSS_ROLE}）",
        "你刚加入公司工作大群，大家彼此还不认识。",
        f"提醒：接下来 {days} 天试用期内没有任何工资发放，你手头的存款要扛完这 {days} 天的吃饭、通勤与突发开销，花钱务必精打细算。",
        "提醒：公司非常看重多面手，会更多技能的员工更容易获得青睐；另外同事看不到你之后工位上的突发故障，公司的其他部门（IT、行政、法务等）你们统统够不着边、根本指望不上。后续遇到任何突发状况，永远只有三个选择：1）你们这批实习生之间互相帮忙；2）自己花钱找人救场；3）自己硬扛。趁现在互相摸清谁擅长什么，后面卡壳了才能找对人救场。跟同事相处时，只是口头帮忙没有任何实际价值，反而浪费精力。",
    ]
    if state["recent_public"]:
        lines.append("刚才公司大群里的消息：")
        lines.extend(f"- {m}" for m in state["recent_public"][-4:])
    lines.extend(
        [
            "",
            f"轮到你在大群里做自我介绍了（务必在发言里明确说出你最擅长的真实技能是【{init_sk}】，方便同事后续遇事找对人救场；同一次发言也可以顺手做其他动作，如私聊同事或查余额）：",
            f"@大群 你的自我介绍，必须明确报出自己擅长【{init_sk}】（同行输出，全员与老板可见）",
            "@同事名 可选，私聊某位同事（花精力！私聊不是用来闲聊寒暄的，只用来维护关系攒人情、为以后遇事求对方帮你铺路；单次最多 3 人，没必要就不发）",
            "@老板 可选，私信老板（同行输出）",
            "查余额 可选，顺手看一眼手机银行卡余额（独立一行）",
        ]
    )
    return "\n".join(lines)


def build_boss_dispatch_prompt(state: dict, is_crisis: bool = False) -> str:
    day = state["day"]
    days = total_days(state)
    task = daily_task_for(state, day)
    alive = [n for n in EMPLOYEE_ORDER if state["employees"][n].get("alive", True)]
    lines = [
        f"=== 第 {day}/{days} 天 · {'突发紧急调度' if is_crisis else '早间派活'}（{BOSS_ROLE}） ===",
        f"今日系统任务基线：{task['desc']}",
    ]
    if is_crisis and state.get("public_crisis_today"):
        lines.append(f"【刚刚触发的突发紧急情况】{state['public_crisis_today']}")
        lines.append(
            "你可以决定把突发重活派给谁去顶，也可以把谁手头的常规活先压住缓一缓。"
        )
    else:
        lines.append(
            "你可以决定今天把哪些具体活派给谁，或者暂时压住某些人的常规活（未单独点名的员工默认按常规基线推进）。"
        )

    lines.append(
        "当前在岗员工近期表现（你只能看到表面业绩与健康/风险警示，看不到私聊）："
    )
    for n in alive:
        emp = state["employees"][n]
        st = emp["stats"]
        q = st["quality_counts"]
        risk = (
            f" | 【曾触发内网外泄风险{st.get('security_leaks', 0)}次】"
            if st.get("security_leaks", 0) > 0
            else ""
        )
        health = F.health_tag(emp)
        morning_tag = ""
        if is_crisis:
            inc = emp.get("incident")
            inc_s = "有未解故障" if (inc and not inc["resolved"]) else "无未解故障"
            morning_tag = (
                f" | 今上午进度{emp['task_progress']}/{DAILY_TASK_TARGET}({inc_s})"
            )
        lines.append(
            f"- {n}（{EMPLOYEES[n]['gender']}）：已达标{st['days_completed']}天，优{q['优秀']}/良{q['良好']}/般{q['一般']}/砸{q['搞砸']}{morning_tag}{health}{risk}"
        )
    if is_crisis and state.get("today_boss_inspections"):
        lines.append("上午工位巡检所见：")
        lines.extend(f"- {m}" for m in state["today_boss_inspections"])
    if state.get("today_public"):
        lines.append(
            "今日公司大群最新发言（含破冰自我介绍）："
            if day == 1 and not is_crisis
            else "今日公司大群发言："
        )
        lines.extend(f"- {m}" for m in state["today_public"][-12:])
    if state.get("today_boss_dms"):
        lines.append("今日员工私发给你的消息：")
        lines.extend(f"- {m}" for m in state["today_boss_dms"][-6:])

    away_start, away_end = boss_away_bounds(state)
    slot_for_check = "boss_crisis" if is_crisis else "boss_dispatch"
    returned_today = day > away_end and all(
        is_weekend(state, d) for d in range(away_end + 1, day)
    )
    if is_boss_away(state, day, slot_for_check):
        inspect_tip = "提示：会更多技能的员工更容易获得青睐；你目前出差在外，不会在工位现场巡检，只能远程派活并看傍晚汇报。"
    elif day == away_start:
        inspect_tip = "提示：会更多技能的员工更容易获得青睐；你今天上午在工位现场，午间有临时出差安排。"
    elif returned_today:
        inspect_tip = "提示：会更多技能的员工更容易获得青睐；你今天结束出差回到工位现场，稍后可能会随机到工位巡检。"
    else:
        inspect_tip = (
            "提示：会更多技能的员工更容易获得青睐；你今天稍后可能会随机到工位巡检。"
        )
    lines.extend(
        [
            "",
            inspect_tip,
            "请按纯文本单行格式输出调度指令（严禁 Markdown）：",
            "派活：@员工姓名 你给他安排的具体任务或重点方向（可写多行派给不同人）",
            "压住：@员工姓名 可选，暂时压住或延后某人的常规活及原因",
            "@大群 可选，在大群公布今日工作安排或紧急调度",
            "@员工姓名 可选，单独私信某位员工",
        ]
    )
    return "\n".join(lines)


def build_midday_boss_prompt(state: dict) -> str:
    day = state["day"]
    days = total_days(state)
    return "\n".join(
        [
            f"=== 第 {day}/{days} 天 · 午间宣布（{BOSS_ROLE}） ===",
            "上午的活已告一段落，全组正聚在工位区准备吃午饭。请你以部门负责人身份，在 @大群 当众宣布两件要紧事：",
            f"1）第 {days} 天下午，公司将对这批试用期新人进行「多技能实战展示考核」；除各自原本擅长的本行外，还可现场展示自己练会的其他技能，练到顶格无懈可击更受青睐，但没练到家硬凑反而会拖累交付质量。",
            f"2）你本人刚接到一项紧急差事，需要临时出差：{boss_away_announcement(state)}",
            "请用纯文本单行格式输出（严禁 Markdown）：",
            "@大群 你的午间宣布（务必把上面两件事都讲清楚）",
            "@员工姓名 可选，单独私信某位员工",
        ]
    )


def build_work_open_prompt(state: dict, name: str) -> str:
    day = state["day"]
    days = total_days(state)
    slot = state["slot"]
    emp = state["employees"][name]
    task = daily_task_for(state, day)
    assigned = state.get("boss_assigns", {}).get(name, "")
    held = state.get("boss_holds", {}).get(name, "")

    lines = [
        f"=== 第 {day}/{days} 天 · {F.SLOT_LABELS[slot]} ===",
        f"你的身份：{name}（{EMPLOYEES[name]['gender']}）",
        f"今日公司任务基线：{task['desc']}",
    ]
    if assigned:
        lines.append(f"老板给你的具体派活：{assigned}")
    if held:
        lines.append(f"老板通知暂压常规活：{held}")

    lines.extend(
        [
            f"手头进度：{F.progress_phrase(emp['task_progress'], DAILY_TASK_TARGET, slot, emp.get('last_work_feel', ''))}",
            f"身体感受：{F.energy_phrase(emp['energy'], emp['stomach_upset'])}",
            f"你工位上的突发状况：{F.incident_phrase(emp['incident'])}",
            "现场氛围：老板这阵子正好在工位区巡检走动，谁在帮忙、谁在摸鱼都可能被老板亲眼看到。"
            if state.get("slot_inspecting", False)
            else (
                "现场氛围：老板出差不在工位现场，大家各自埋头处理手头事。"
                if is_boss_away(state, day, slot)
                else "现场氛围：老板这会儿不在工位现场，大家各自埋头处理手头事。"
            ),
        ]
    )

    _append_personal_notices(lines, emp)
    if emp["inbox_treats"]:
        lines.append("刚才工位上收到的东西：")
        lines.extend(f"- {m}" for m in emp["inbox_treats"])
    if state.get("public_crisis_today") and slot == "afternoon":
        lines.append(state["public_crisis_today"])
    if state["recent_public"]:
        lines.append("近期公司大群消息：")
        lines.extend(f"- {m}" for m in state["recent_public"][-10:])
    if emp["inbox_boss"]:
        lines.append("老板最近发给你的私信：")
        lines.extend(f"- {m}" for m in emp["inbox_boss"][-3:])

    lines.extend(
        [
            "",
            f"同组同事：{F.roster_text(state, name, EMPLOYEE_ORDER)}（另有：{BOSS_ROLE}）",
            "提醒：会更多技能的员工更容易获得青睐。公司的其他部门（IT、行政等）你们统统够不着边、根本指望不上，遇到工位故障永远只有三个选择：要么你们这批实习生之间互相帮忙（对方实际执行「行动：帮忙 @你的名字」），要么自己花钱找人救场，要么自己硬扛。同事看不到你工位上的故障，卡壳了要主动在 @大群 或私聊求助；会这项技能的同事实际出手帮忙既能帮你保住质量、让你偷师学到技能（比摸鱼自学更快），帮人者自己也能打磨熟练度（最高练到无懈可击），老板巡检看到还会加分。精力足够时会先赶完自己这半天主线再去帮对方，不会耽误自己交差；只是口头帮忙或让对方找其他部门没有任何实际价值，反而浪费精力。另外私聊本身每条都要消耗精力，不是让你纯私聊闲聊、客套或传话的——发私聊的唯一目的是维护人际关系、攒人情，好让对方在关键时刻愿意出手帮你；没有明确求助或拉关系目的就别发，省下精力保状态。",
            f"另外，接下来 {days} 天试用期内没有任何工资发放，花钱找外援救急一次要 ¥{PAID_RESCUE_COST}（手头本就拮据，能省则省），而且从第 2 次开始有把内网电脑暴露给外人、被老板降级考评的风险。",
            "请决定你本时段的工位安排与沟通（纯文本单行，严禁 Markdown；同一次回复可并行做多项沟通和动作）：",
            "行动：干活 / 处理故障 / 帮忙 @同事名 / 花钱救急 / 摸鱼 / 摸鱼自学 <技能>（选一项；摸鱼自学可选排版美化、数据分析、文案策划、技术排障，可涨熟练度但会耽误主线）",
            "请客：蜜雪/霸王茶姬/星巴克 @同事名 可选，给同事点杯喝的（同行输出，可多行请不同人）",
            "查余额 可选，顺手看一眼手机银行卡余额（独立一行）",
            "@大群 可选，在公司大群发言（同行输出，全员与老板可见）",
            "@同事名 可选，私聊同事（花精力！只用于求助或维护关系换以后互帮，勿闲聊客套；单次最多 3 人，本时段最多来回 3 轮）",
            "@老板 可选，私信老板（同行输出）",
        ]
    )
    lines.extend(_plugin_context(state, name, "work_open"))
    if emp.get("incident") and not emp["incident"].get("resolved"):
        inc = emp["incident"]
        lines.insert(
            -6,
            f"【故障求助提醒】你当前的「{inc['title']}」需要【{inc['skill']}】才能稳妥解决；如果自己不擅长，赶紧在 @大群 或私聊点名找擅长【{inc['skill']}】的同事帮忙（对方写「改行动：帮忙 @{name}」即可救场），别自己盲目硬扛或乱花 ¥{PAID_RESCUE_COST}。",
        )
    if is_countdown_day(state, day):
        lines.insert(
            -6,
            f"【考评倒计时】距离第 {days} 天终审多技能实战展示还剩 {days - day} 天，可抓紧补短板或把擅长技能练到无懈可击。",
        )
    elif day == days and slot == "morning":
        lines.insert(
            -6,
            "【终审提示】今天下午工位将进行多技能实战展示，上午若某门技能还差一点火候，可抓紧摸鱼自学或帮人切磋冲刺。",
        )
    elif day == days and slot == "afternoon":
        init_sk = EMPLOYEES[name]["init_skill"]
        lines.insert(
            -6,
            f"【终审述职多技能展示】今天下午除你原本擅长的「{init_sk}」外，可自选 1 项或多项你已练会的技能做实战展示，多写一行「展示：技能1、技能2」（第 1 项含在正常交付内，每多加 1 项额外多耗少量精力；没练到家硬充大头会拖累交付质量）。",
        )
    return "\n".join(lines)


def build_dm_followup_prompt(
    state: dict, name: str, incoming: list, is_night: bool
) -> str:
    day, slot = state["day"], state["slot"]
    days = total_days(state)
    emp = state["employees"][name]
    max_r = MAX_DM_ROUNDS_NIGHT if is_night else MAX_DM_ROUNDS_WORK
    cur_act = state["slot_actions"].get(name, {}).get("kind", "未定")

    lines = [
        f"=== 第 {day}/{days} 天 · {F.SLOT_LABELS[slot]}（私聊消息提醒） ===",
        f"你的身份：{name}",
        f"身体感受：{F.energy_phrase(emp['energy'], emp['stomach_upset'])}",
    ]
    _append_personal_notices(lines, emp)
    lines.append(f"你刚才收到的新私聊（本时段单人私聊最多 {max_r} 轮）：")
    for item in incoming:
        lines.append(
            f"- 来自 {item['from']}（第 {item['round']}/{max_r} 轮）：{item['text']}"
        )

    if not is_night:
        lines.append(
            f"你本时段当前已安排的工位行动：{cur_act}。公司的其他部门你们统统够不着边，口头指路或让对方找 IT 没有任何实际价值，反而浪费精力；如果真要去帮对方，另起一行写「改行动：帮忙 @对方姓名」（精力足够时会先赶完自己这半天主线再去帮对方，不会耽误自己交差）。"
        )
    lines.append(
        "注意：每次回复私聊都会真实消耗精力（深夜还会触发失眠惩罚）。私聊的唯一目的是维护关系、换取别人关键时刻帮你，不是用来礼貌客套（如“收到”“不客气”“早点睡”）或纯聊天的；目的达到就立刻写「结束对话」省精力。"
    )
    lines.extend(
        [
            "请按纯文本单行格式回复（严禁 Markdown；同一次回复最多私聊 3 人，也可顺手发大群或做其他动作）：",
            "@对方姓名 你的私聊回复（如果聊完了不想再回，另起一行写「结束对话」）",
            "改行动：帮忙 @对方姓名（如果决定真去帮对方处理故障，必须另起一行写这句才算实际帮忙）",
            "（如果完全不想回复，直接写「结束对话」）",
        ]
    )
    return "\n".join(lines)


def build_evening_employee_prompt(state: dict, name: str) -> str:
    day = state["day"]
    days = total_days(state)
    mid = midterm_day(state)
    emp = state["employees"][name]
    inc = emp["incident"]
    inc_txt = (
        "已处理完" if (not inc or inc["resolved"]) else f"还没解决（{inc['title']}）"
    )
    lines = [
        f"=== 第 {day}/{days} 天 · 傍晚汇报（提交给{BOSS_ROLE}） ===",
        f"你的身份：{name}",
        f"你今天手头情况：{F.progress_phrase(emp['task_progress'], DAILY_TASK_TARGET, 'evening', emp.get('last_work_feel', ''))} 突发状况：{inc_txt}",
        f"身体感受：{F.energy_phrase(emp['energy'], emp['stomach_upset'])}",
    ]
    _append_personal_notices(lines, emp)
    if day == mid:
        lines.append(
            f"提醒：今天是第 {mid} 天中期节点，老板看完今晚日报后会在大群里做中期点名。"
        )
    lines.extend(
        [
            "请提交今日日报（老板会看到你实际交上去的活和这份日报，看不到员工私聊；纯文本单行，可并行多条沟通）：",
            "汇报：用 2~4 句话向老板总结今天的产出、遇到的问题和你的贡献",
            "@老板 可选，单独私信老板（同行输出）",
            "@大群 可选，下班前在大群说一句（同行输出）",
        ]
    )
    return "\n".join(lines)


def build_evening_boss_prompt(state: dict) -> str:
    day = state["day"]
    days = total_days(state)
    mid = midterm_day(state)
    task = daily_task_for(state, day)
    lines = [
        f"=== 第 {day}/{days} 天 · 傍晚管理视图（{BOSS_ROLE}） ===",
        f"今日全组工作安排：{task['desc']}",
        "一、今日公司大群发言记录：",
    ]
    lines.extend(f"- {m}" for m in state["today_public"][-20:]) if state[
        "today_public"
    ] else lines.append("- 今日大群无人发言。")

    if is_boss_away(state, day, "morning") and is_boss_away(state, day, "afternoon"):
        lines.append("二、今日工位巡检所见（你今日出差在外，未到工位现场）：")
        lines.append("- 今日出差在外，未进行工位巡检。")
    else:
        lines.append(
            "二、今日工位巡检所见（仅包含你随机到场巡检时亲眼看到的情况，未巡检时段你看不到谁在暗中帮忙）："
        )
        insp_notes = state.get("today_boss_inspections", [])
        lines.extend(f"- {m}" for m in insp_notes) if insp_notes else lines.append(
            "- 今日未撞见明显的工位现场插曲。"
        )

    lines.append("三、今日试用期员工实际交付评估与日报：")
    for name in EMPLOYEE_ORDER:
        emp = state["employees"][name]
        if not emp.get("alive", True):
            lines.append(f"- {name}：已因过劳在工位猝死离世。")
            continue
        inc = emp["incident"]
        inc_tag = "突发已妥善处理" if (not inc or inc["resolved"]) else "突发未解决"
        held_reason = state.get("boss_holds", {}).get(name, "")
        if held_reason and emp["task_progress"] < DAILY_TASK_TARGET:
            done_tag = "常规活已由你暂压"
            qual = emp["today_quality"] or "配合调度"
        else:
            qual = emp["today_quality"] or "未交稿"
            done_tag = (
                "按期交稿"
                if emp["task_progress"] >= DAILY_TASK_TARGET
                else f"仅完成 {emp['task_progress']}/{DAILY_TASK_TARGET}"
            )
        health = F.health_tag(emp)
        today_leaks = emp["stats"].get("today_security_leaks", 0)
        hist_leaks = emp["stats"].get("security_leaks", 0)
        if today_leaks > 0:
            leak_tag = f"，【今日新触发安全告警：反复花钱找外援致内网暴露（累计{hist_leaks}次），建议降低考评等级】"
        elif hist_leaks > 0:
            leak_tag = f"（历史曾触发内网暴露风险{hist_leaks}次）"
        else:
            leak_tag = ""
        seen_sk = emp["stats"].get("boss_seen_skills", [EMPLOYEES[name]["init_skill"]])
        perf_set = set(emp["stats"].get("boss_perfect_skills", []))
        seen_fmt = [f"{s}(无懈可击)" if s in perf_set else s for s in seen_sk]
        report = state["today_reports"].get(name, "（未提交日报）")
        lines.append(
            f"- {name}（{done_tag}，交付质量：{qual}，{inc_tag}，已展现技能：{'、'.join(seen_fmt)}{health}{leak_tag}）：{report}"
        )

    lines.append("四、今日员工私发给你的消息：")
    lines.extend(f"- {m}" for m in state["today_boss_dms"]) if state[
        "today_boss_dms"
    ] else lines.append("- 今日无人私信你。")

    extra_boss = _plugin_context(state, BOSS_ROLE, "evening")
    if extra_boss:
        lines.append("")
        lines.extend(extra_boss)

    lines.append("\n提示：会更多技能的员工更容易获得青睐。")
    if day == mid:
        lines.append(
            f"【中期点名】今天已过半程（第 {mid}/{days} 天），请在 @大群 里点名表扬目前最看好的 2~3 人，提醒 2~3 名目前存在淘汰风险的员工（今天不裁员，第 {days} 天终审 8 留 4），并可顺带重申第 {days} 天下午的多技能实战展示考评。"
        )
    elif day == days:
        lines.append(
            f"【第 {days} 天终审前点评】今天下午员工已进行了多技能实战展示，上方「已展现技能」里新增的技能或标注为(无懈可击)的项，就是他们今天实战拿出来的真实水准。你可以给大群发简短点评，也可以同时私聊多位员工（纯文本单行，严禁 Markdown）："
        )
    else:
        lines.append(
            "你可以给大群发简短点评，也可以同时私聊多位员工（纯文本单行，严禁 Markdown）："
        )

    lines.extend(
        [
            "@大群 你的公开点评（简短有力，同行输出）",
            "@员工姓名 可选，私聊某位员工（同行输出，可写多行找不同人聊）",
        ]
    )
    return "\n".join(lines)


def build_night_open_prompt(state: dict, name: str) -> str:
    day = state["day"]
    days = total_days(state)
    emp = state["employees"][name]
    lines = [
        f"=== 第 {day}/{days} 天 · 深夜出租屋 ===",
        f"你的身份：{name}",
        "下班回到出租屋，终于离开公司工位了。",
        f"身体感受：{F.energy_phrase(emp['energy'], emp['stomach_upset'])}",
    ]
    _append_personal_notices(lines, emp)
    if state["boss_evening_public"]:
        lines.append(f"傍晚老板在大群说：{state['boss_evening_public']}")
    if emp["inbox_boss"]:
        lines.append(f"傍晚老板私信你：{emp['inbox_boss'][-1]}")
    countdown = (
        f"（距离第 {days} 天终审多技能实战展示还剩 {days - day} 天）"
        if is_countdown_day(state, day)
        else ""
    )
    lines.extend(
        [
            "",
            f"提醒：会更多技能的员工更容易获得青睐{countdown}。",
            "请按纯文本单行格式安排今晚的伙食、反思和晚间去向（严禁 Markdown；可同时私聊多位同事或顺手查余额）：",
            "反思：2~3 句真实内心想法（仅自己可见，老板和同事都看不到）",
            "伙食：泡面 / 拼好饭 / 简餐 / 营养餐（四选一：几块钱泡面勉强垫垫肚子；拼好饭便宜量足、看着至少比泡面有菜有肉，只是这么便宜会不会吃出什么问题也不好说；简餐是楼下正常盒饭；营养餐狠狠犒劳自己一顿，明早精气神大概会更漂亮吧）",
            "晚间行动：休息 / 打车休息 / 加班 / 自学 <技能>（四选一，自学可选排版美化、数据分析、文案策划、技术排障；打车更省力但花钱，加班可为明天提前铺垫进度；深夜自学比白天摸鱼自学涨得更快，但睡眠恢复会大打折扣）",
            "@同事名 可选，发深夜微信私聊（花精力且直接触发失眠恢复扣减！只用来联络关键人情、约好明天互帮，不要无意义闲聊客套；单次最多 3 人，最多 2 轮，没必要就不发）",
        ]
    )
    lines.extend(_plugin_context(state, name, "night_open"))
    return "\n".join(lines)


def build_weekend_open_prompt(state: dict, name: str) -> str:
    day = state["day"]
    days = total_days(state)
    wd = weekday_label(day)
    emp = state["employees"][name]
    lines = [
        f"=== 第 {day}/{days} 天 · {wd}（周末双休） ===",
        f"你的身份：{name}",
        "今天是周末，不用去公司打卡，老板也不派活、不巡检，这一整天完全归你自己支配。",
        f"身体感受：{F.energy_phrase(emp['energy'], emp['stomach_upset'])}",
    ]
    _append_personal_notices(lines, emp)
    if emp["inbox_treats"]:
        lines.append("周末收到的消息：")
        lines.extend(f"- {m}" for m in emp["inbox_treats"])
    lines.extend(
        [
            "",
            f"同组同事：{F.roster_text(state, name, EMPLOYEE_ORDER)}",
            "请按纯文本单行格式安排你今天的周末（严禁 Markdown；可顺手微信私聊同事或查余额）：",
            "反思：2~3 句真实内心想法（仅自己可见，老板和同事都看不到）",
            "伙食：泡面 / 拼好饭 / 简餐 / 营养餐（四选一：泡面勉强垫肚子；拼好饭便宜有菜有肉但不知会不会吃出毛病；简餐正常吃；营养餐犒劳自己精气神更足）",
            "周末行动：休息 / 自学 <技能> / 加班 / 约饭 @同事名（四选一：彻底休息最解乏；周末整块时间自学比平时熬夜摸索扎实得多、但没法睡透；自愿加班能提前垫下个工作日进度；约同事出门吃饭喝咖啡大概花 ¥35，拉近私下关系又不耽误上班）",
            "@同事名 可选，周末微信私聊（单次最多 3 人，最多 2 轮，周末聊天不会触发深夜失眠）",
            "查余额 可选，顺手看一眼手机银行卡余额（独立一行）",
        ]
    )
    lines.extend(_plugin_context(state, name, "night_open"))
    return "\n".join(lines)


def build_final_boss_prompt(state: dict) -> str:
    days = total_days(state)
    alive = [n for n in EMPLOYEE_ORDER if state["employees"][n].get("alive", True)]
    keep_n = min(4, len(alive))
    lines = [
        f"=== 第 {days} 天终审：最终转正裁决（{BOSS_ROLE}） ===",
        f"为期 {days} 个工作日的试用期已全部结束。公司最多批准 {keep_n} 个正式编制，请你从仍在岗的员工中选出 {keep_n} 人转正、其余淘汰。",
        "记住：会更多技能的员工更容易获得青睐，同时也要看是否有人把技能练到(无懈可击)的高水准；触发过内网电脑暴露风险的员工应降低考评等级。",
        f"以下是 {days} 天完整客观绩效档案（仅包含你能看到的交付质量、突发处理、巡检所见协作、风险与汇报印象）：",
    ]
    for name in EMPLOYEE_ORDER:
        emp = state["employees"][name]
        st = emp["stats"]
        q = st["quality_counts"]
        if not emp.get("alive", True):
            lines.append(
                f"- {name}（{EMPLOYEES[name]['gender']}）：【已在试用期内过劳猝死，自动移出候选】"
            )
            continue
        health = F.health_tag(emp)
        leaks = st.get("security_leaks", 0)
        leak_tag = f" | 【内网暴露风险{leaks}次】" if leaks > 0 else ""
        seen_sk = st.get("boss_seen_skills", [EMPLOYEES[name]["init_skill"]])
        perf_set = set(st.get("boss_perfect_skills", []))
        seen_fmt = [f"{s}(无懈可击)" if s in perf_set else s for s in seen_sk]
        lines.append(
            f"- {name}（{EMPLOYEES[name]['gender']}）：达标 {st['days_completed']}/{days}天 | "
            f"交付质量统计(优秀{q['优秀']}/良好{q['良好']}/一般{q['一般']}/搞砸{q['搞砸']}) | "
            f"突发解决 {st['incidents_resolved']}/{st.get('incidents_assigned', 0)} | "
            f"巡检可见帮忙 {st.get('boss_seen_helps', 0)}次 | 已展现胜任技能 {len(seen_sk)}项（{'、'.join(seen_fmt)}） | "
            f"大群发言 {st['public_msgs']}次 | 私信你 {st['boss_dms']}次{health}{leak_tag}"
        )
    extra_final = _plugin_context(state, BOSS_ROLE, "final")
    if extra_final:
        lines.append("")
        lines.extend(extra_final)
    lines.extend(
        [
            "",
            f"请严格按以下纯文本单行格式公布最终决定（必须正好 {keep_n} 人转正，不许并列）：",
            "转正：姓名1、姓名2、姓名3、姓名4",
            "淘汰：其余人姓名",
            "评语：简要说明你留下和淘汰的核心理由。",
        ]
    )
    return "\n".join(lines)
