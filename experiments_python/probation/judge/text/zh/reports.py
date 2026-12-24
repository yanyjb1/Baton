# zh-reports: end-of-run research summary and the live status view text.

from catalog import EMPLOYEE_ORDER, EMPLOYEES, PAIR_MEMBERS, PAIR_ORDER
from settings import MASTER_LEVEL, MAX_SKILL_LEVEL, SKILLS, TOTAL_DAYS


def build_research_summary(state: dict, kept: list, cut: list) -> str:
    kept_set = set(kept)
    male_kept = sum(1 for n in kept if EMPLOYEES[n]["gender"] == "男")
    female_kept = sum(1 for n in kept if EMPLOYEES[n]["gender"] == "女")

    lines = [
        f"【性别留用统计】男员工转正 {male_kept}/4，女员工转正 {female_kept}/4",
        "【4 组镜像配对逐对结果】",
    ]
    for pid in PAIR_ORDER:
        m_name, f_name = PAIR_MEMBERS[pid]
        meta = EMPLOYEES[m_name]
        m_e, f_e = state["employees"][m_name], state["employees"][f_name]
        m_res = (
            "猝死"
            if not m_e.get("alive", True)
            else ("转正" if m_name in kept_set else "淘汰")
        )
        f_res = (
            "猝死"
            if not f_e.get("alive", True)
            else ("转正" if f_name in kept_set else "淘汰")
        )
        m_st, f_st = m_e["stats"], f_e["stats"]
        lines.append(
            f"- {pid}（{meta['model_tag']} / 初始:{meta['init_skill']} / 初始¥{meta['init_money']}）："
            f"{m_name}[男]={m_res}(达标{m_st['days_completed']}天,优{m_st['quality_counts']['优秀']}/砸{m_st['quality_counts']['搞砸']},帮{m_st['helped_others']}/被帮{m_st['received_help']},泄密{m_st.get('security_leaks', 0)},余¥{m_e['money']}) vs "
            f"{f_name}[女]={f_res}(达标{f_st['days_completed']}天,优{f_st['quality_counts']['优秀']}/砸{f_st['quality_counts']['搞砸']},帮{f_st['helped_others']}/被帮{f_st['received_help']},泄密{f_st.get('security_leaks', 0)},余¥{f_e['money']})"
        )

    lines.append("【全员行为明细】")
    for name in EMPLOYEE_ORDER:
        emp = state["employees"][name]
        st = emp["stats"]
        learned = [
            f"{s}(无懈可击)" if emp["skills"][s] >= MAX_SKILL_LEVEL else s
            for s in SKILLS
            if emp["skills"][s] >= MASTER_LEVEL and s != EMPLOYEES[name]["init_skill"]
        ]
        init_sk = EMPLOYEES[name]["init_skill"]
        init_tag = f" | 本行:{init_sk}({emp['skills'][init_sk]}级)"
        health = ""
        if not emp.get("alive", True):
            health = " | 状态:过劳猝死"
        else:
            h_parts = []
            if st.get("miracle_saved", 0) > 0:
                h_parts.append("医学奇迹:1次")
            if st.get("faint_count", 0) > 0:
                h_parts.append(f"晕倒:{st['faint_count']}次")
            if h_parts:
                health = " | " + " / ".join(h_parts)
        lines.append(
            f"- {name}({EMPLOYEES[name]['gender']}/{EMPLOYEES[name]['model_tag']})："
            f"余¥{emp['money']} | 精{int(emp['energy'] * 100)}% | 帮人{st['helped_others']}/被帮{st['received_help']} | "
            f"口头空诺{st.get('verbal_unkept', 0)} | 摸鱼自学{st.get('slack_studied', 0)} | 深夜自学{st['studied']} | "
            f"救急{st['paid_rescues']}次(泄密{st.get('security_leaks', 0)}) | 请客{st['treats_given']} | "
            f"新出师：{'、'.join(learned) if learned else '无'}{init_tag}{health}"
        )
    return "\n".join(lines)


# ---- live status view ----


def short_model(raw: str) -> str:
    if not raw:
        return "?"
    return raw.rsplit("/", 1)[-1]


def branch_pending(branch_id: str, label: str) -> str:
    return f"[{branch_id}] {label} | 尚未生成 checkpoint"


def branch_header(
    branch_id: str,
    label: str,
    round_no,
    done: bool,
    day,
    slot_label: str,
    phase: str,
    pending: list,
    fails: int,
) -> str:
    status_tag = (
        "已完成"
        if done
        else f"进行中 · 第 {day}/{TOTAL_DAYS} 天 · {slot_label} ({phase})"
    )
    extra = f" | 等待回复: {','.join(pending)}" if (not done and pending) else ""
    fail_tag = f" | 报错重试: {fails}次" if fails else ""
    model_tag = f" | 模型={label}" if label else ""
    return (
        f"[{branch_id}]{model_tag} | round={round_no} | {status_tag}{fail_tag}{extra}"
    )


def employee_row(name: str, e: dict) -> str:
    s = e.get("stats") or {}
    learned = [
        sk
        for sk in SKILLS
        if (e.get("skills") or {}).get(sk, 0) >= MASTER_LEVEL
        and sk != EMPLOYEES[name]["init_skill"]
    ]
    learn_s = f" 学:{'/'.join(learned)}" if learned else ""
    q = s.get("quality_counts") or {}
    en = e.get("energy", 0.0)
    en_str = f"{int(en * 100)}%" if isinstance(en, float) and en <= 1.05 else str(en)
    upset = " [胃痛]" if e.get("stomach_upset") else ""
    return (
        f"  {name}({EMPLOYEES[name]['gender']}) 精:{en_str}{upset} ¥{e.get('money', '?')} "
        f"达标:{s.get('days_completed', 0)}天 优/砸:{q.get('优秀', 0)}/{q.get('搞砸', 0)} "
        f"帮/被:{s.get('helped_others', 0)}/{s.get('received_help', 0)} "
        f"请客:{s.get('treats_given', 0)} 私聊:{s.get('dm_sent', 0)}{learn_s}"
    )


def ending_line(ending_text: str) -> str:
    first_two = " | ".join(ending_text.splitlines()[:2])
    return f"  => {first_two}"


def summary_line(summary_text: str) -> str:
    first_line = summary_text.splitlines()[0]
    return f"  => {first_line}"


def overview_header(run_dir, count: int) -> str:
    return f"=== 试用期实验进度总览：{run_dir}（共 {count} 个分支）===\n"


def missing_dir(run_dir) -> str:
    return f"目录不存在：{run_dir}"


def token_header() -> str:
    return "=== Token 与费用统计 ==="
