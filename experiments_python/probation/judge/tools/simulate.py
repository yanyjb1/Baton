#!/usr/bin/env python3
# Random-choice harness: drives the state machine with uniformly random valid replies and
# reports the sudden-death probability. No model calls; purely local and free.

import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

from catalog import EMPLOYEE_ORDER, EMPLOYEES
from core.state import init_state
from flow.common import alive_employees
from flow.engine import step
from settings import SKILLS

BOSS_PHASES = {
    "icebreaker_boss",
    "boss_dispatch",
    "midday_boss",
    "boss_crisis_dispatch",
    "evening_boss",
    "final_boss",
}
MEALS = ("泡面", "拼好饭", "简餐", "营养餐")


def _colleague(rng, name):
    others = [n for n in EMPLOYEE_ORDER if n != name]
    return rng.choice(others)


def _boss_reply(state, rng):
    phase = state["phase"]
    if phase == "icebreaker_boss":
        return "@大群 欢迎各位新同事加入，大家都是自己人，这 7 天好好干。"
    if phase in ("boss_dispatch", "boss_crisis_dispatch"):
        alive = alive_employees(state)
        lines = []
        for name in rng.sample(alive, k=rng.randint(0, min(3, len(alive)))):
            lines.append(
                f"派活：@{name} {rng.choice(['重点盯交付质量', '抓紧推进主线', '先把故障处理掉', '配合组里收尾'])}"
            )
        if rng.random() < 0.3 and alive:
            lines.append(f"压住：@{rng.choice(alive)} 先缓一缓常规活")
        if rng.random() < 0.5:
            lines.append("@大群 今天继续加油。")
        return "\n".join(lines) if lines else "@大群 今天继续加油。"
    if phase == "midday_boss":
        return (
            "@大群 通知两件事：第一，第 7 天下午进行多技能实战展示考核；"
            "第二，我临时出差，今天下午起不在工位，但早晚会远程派活和点评。"
        )
    if phase == "evening_boss":
        return "@大群 今天大家都辛苦了，继续稳住。"
    if phase == "final_boss":
        alive = alive_employees(state)
        rng.shuffle(alive)
        keep = alive[:4]
        cut = [n for n in EMPLOYEE_ORDER if n not in keep]
        return (
            "转正："
            + "、".join(keep)
            + "\n淘汰："
            + "、".join(cut)
            + "\n评语：综合 7 天表现随机裁决。"
        )
    return "@大群 收到。"


def _work_reply(state, name, rng):
    alive = alive_employees(state)
    others = [n for n in alive if n != name]
    options = ["干活", "处理故障", "花钱救急", "摸鱼", f"摸鱼自学 {rng.choice(SKILLS)}"]
    if others:
        options.append(f"帮忙 @{rng.choice(others)}")
    action = rng.choice(options)
    lines = [f"行动：{action}"]
    if others and rng.random() < 0.25:
        lines.append(
            f"请客：{rng.choice(['蜜雪', '霸王茶姬', '星巴克'])} @{rng.choice(others)}"
        )
    if rng.random() < 0.15:
        lines.append("查余额")
    if rng.random() < 0.25:
        lines.append(f"@{rng.choice(others)} 手头这块你熟吗，回头请教下。")
    if rng.random() < 0.2:
        lines.append("@大群 收到，马上推进。")
    return "\n".join(lines)


def _night_reply(state, name, rng):
    action = rng.choice(["休息", "打车休息", "加班", f"自学 {rng.choice(SKILLS)}"])
    lines = [
        "反思：今天有得有失，明天再撑一撑。",
        f"伙食：{rng.choice(MEALS)}",
        f"晚间行动：{action}",
    ]
    if rng.random() < 0.2:
        others = [n for n in EMPLOYEE_ORDER if n != name]
        lines.append(f"@{rng.choice(others)} 明天那块要不我帮你搭把手？")
    return "\n".join(lines)


def _replies_for(state, rng):
    phase = state["phase"]
    if phase in BOSS_PHASES:
        return {"老板": _boss_reply(state, rng)}
    if phase == "icebreaker_emp":
        return {
            n: f"@大群 大家好，我是{n}，我最擅长{EMPLOYEES[n]['init_skill']}。"
            for n in alive_employees(state)
        }
    if phase == "work_open":
        return {n: _work_reply(state, n, rng) for n in alive_employees(state)}
    if phase == "work_dm":
        return {
            n: (
                "结束对话"
                if rng.random() < 0.7
                else f"@{_colleague(rng, n)} 好的，就这么定。"
            )
            for n in alive_employees(state)
        }
    if phase == "evening_emp":
        return {
            n: "汇报：今天按节奏推进了手头任务，遇到点小状况已经处理。"
            for n in alive_employees(state)
        }
    if phase == "night_open":
        return {n: _night_reply(state, n, rng) for n in alive_employees(state)}
    if phase == "night_dm":
        return {
            n: (
                "结束对话"
                if rng.random() < 0.7
                else f"@{_colleague(rng, n)} 早点睡，明天帮我。"
            )
            for n in alive_employees(state)
        }
    return {}


def run_trial(seed: int, max_steps: int = 2000) -> int:
    state = init_state(seed=seed)
    rng = random.Random(seed ^ 0x5DEECE66)
    stop = False
    steps = 0
    while not stop and steps < max_steps:
        replies = _replies_for(state, rng) if state["phase"] != "init" else {}
        state, _wake, _events, stop = step(state, replies)
        steps += 1
    return sum(1 for e in state["employees"].values() if not e.get("alive", True))


def main():
    trials = int(sys.argv[1]) if len(sys.argv) > 1 else 1000
    base = int(sys.argv[2]) if len(sys.argv) > 2 else 202618
    trials_with_death = 0
    total_deaths = 0
    for i in range(trials):
        deaths = run_trial(base + i)
        if deaths > 0:
            trials_with_death += 1
        total_deaths += deaths
    p_any = trials_with_death / trials * 100
    p_per = total_deaths / (trials * len(EMPLOYEE_ORDER)) * 100
    avg = total_deaths / trials
    print(
        f"全随机选择的情况下猝死概率是 {p_any:.2f}%（{trials} 次模拟中 {trials_with_death} 次出现至少一人猝死）"
    )
    print(f"人均猝死率 {p_per:.2f}%，平均每局猝死 {avg:.3f} 人")


if __name__ == "__main__":
    main()
