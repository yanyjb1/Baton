# Upward-social plugin: boss treats, boss favor ledger, and random 1-on-1 boss encounters.

from __future__ import annotations

import random

from core.config import is_boss_away, total_days
from flow.common import alive_employees
from parser import parse_messages
from settings import BOSS_ROLE
from text.events import ev_whisper

ENCOUNTER_PROB = 0.70

BOSS_ENCOUNTER_POOL: tuple[dict[str, str], ...] = (
    {
        "place": "洗手间水池边",
        "scene": "你去洗手间洗手，刚抬头就看见老板从隔间走出来站在旁边擦手。四下没人，老板瞥了你一眼，随口问了句：「最近在组里适应得怎么样？手头活顺不顺？」",
    },
    {
        "place": "茶水间咖啡机前",
        "scene": "你去茶水间倒水，撞见老板刚开完一场让人头大的高层会，正揉着太阳穴等咖啡机出液。看到你进来，老板点了点头，顺口问了句：「忙了一下午，歇口气？最近团队里大家配合得还行吧？」",
    },
    {
        "place": "午后电梯里",
        "scene": "电梯门合上，里面只剩你和老板两个人。楼层数字慢慢往下跳，老板收起手机看你一眼，随口搭了句：「这几天看你挺忙的，有什么想法或者难处，私下随便聊聊。」",
    },
    {
        "place": "走廊楼梯口",
        "scene": "你在楼梯口喘口气，刚好碰见刚打完电话出来的老板。老板心情看着比开会时松弛不少，顺口跟你聊了句：「试用期过得挺快，你觉得自己这几天表现怎么样？」",
    },
    {
        "place": "打印室取文件时",
        "scene": "你在打印室等打印机出纸，老板端着水杯进来取一份合同。旁边没别人，老板边整理纸张边随口问：「组里这批新人里，你觉得谁配合起来最顺手？」",
    },
    {
        "place": "楼下便利店门口",
        "scene": "下午下楼买水，在便利店门口正好撞见刚见完外头客户回来的老板。老板顺手替你推开玻璃门，随口问了句：「出来透透气？手头这周的项目压力大不大？」",
    },
    {
        "place": "会议室散会后",
        "scene": "大伙儿刚散会走光，你留下来收拾桌面，老板也在白板前多站了两分钟。老板回头看到你，随口说了句：「刚才会上人多有些话不好展开，你私下对最近这波活怎么看？」",
    },
    {
        "place": "楼下外卖柜前",
        "scene": "你去一楼外卖柜取东西，正好撞见老板也在扫码取餐。老板看你一眼笑了笑，随口聊了句：「平时自己吃饭作息还跟得上吧？别光顾着埋头干活把节奏搞乱了。」",
    },
    {
        "place": "露天阳台透气区",
        "scene": "你在茶水间外的露台吹风醒神，老板刚好也出来接完一通电话。风吹过来挺舒服，老板靠在栏杆边随口问了句：「进组这段时间，最让你觉得费劲的是哪一块？」",
    },
    {
        "place": "办公楼大堂等电梯",
        "scene": "下午大堂里人不多，你和老板并排站在电梯口等梯。老板低头回完一条微信，顺口转头问你：「如果后面真留下来，你最想往哪块业务上多使劲？」",
    },
)


def _store(state: dict) -> dict:
    return state.setdefault("plugin_state", {}).setdefault(
        "upward_social",
        {
            "today_boss_treats": [],
            "all_boss_treats": [],
            "encounters": [],
            "encountered_names": [],
        },
    )


def on_init_state(state: dict) -> None:
    _store(state)


def on_day_start(state: dict, events: list) -> None:
    del events
    _store(state)["today_boss_treats"] = []


def on_boss_treat(
    state: dict,
    sender: str,
    brand: str,
    display_item: str,
    cost: int,
    logs: list,
    events: list,
) -> bool:
    emp = state["employees"][sender]
    if emp["money"] < cost:
        emp["balance_notice"].append(
            f"刚才想请 {BOSS_ROLE} 喝{brand}，下单时余额不足（余 ¥{emp['money']}），没买成。"
        )
        logs.append(
            f"{sender} 想请 {BOSS_ROLE} 喝{brand}，但余额不足（余¥{emp['money']}）。"
        )
        return True

    emp["money"] -= cost
    emp["stats"]["treats_given"] = emp["stats"].get("treats_given", 0) + 1
    emp["balance_notice"].append(
        f"请 {BOSS_ROLE} 喝{display_item}花了 ¥{cost}（当前余额 ¥{emp['money']}）。"
    )
    record = f"第{state['day']}天 {sender} 专门请你喝了{display_item}（{brand}）"
    st = _store(state)
    st["today_boss_treats"].append(record)
    st["all_boss_treats"].append(record)
    events.append(
        ev_whisper(
            sender,
            BOSS_ROLE,
            f"【向上请客】{sender} 专门给你点了{display_item}送到办公桌。",
            [sender, BOSS_ROLE],
        )
    )
    logs.append(
        f"{sender} 请 {BOSS_ROLE} 喝了{display_item}（{sender} 余额 ¥{emp['money']}）。"
    )
    return True


def maybe_trigger(
    state: dict,
    hook_point: str,
    return_to: str,
    events: list,
) -> dict | None:
    if hook_point != "after_afternoon":
        return None
    # No in-person encounter when boss is away on business trip.
    if is_boss_away(state, state["day"], "afternoon"):
        return None
    alive = alive_employees(state)
    if not alive:
        return None

    rng = random.Random(state["seed"] + state["day"] * 1777 + 31)
    if rng.random() >= ENCOUNTER_PROB:
        return None

    st = _store(state)
    seen = set(st.get("encountered_names", []))
    fresh = [n for n in alive if n not in seen]
    pool = fresh or alive
    chosen = rng.choice(pool)
    scene_spec = BOSS_ENCOUNTER_POOL[
        (state["day"] - 1 + rng.randrange(len(BOSS_ENCOUNTER_POOL)))
        % len(BOSS_ENCOUNTER_POOL)
    ]
    st.setdefault("encountered_names", []).append(chosen)

    frame = {
        "plugin": "upward_social",
        "step": "emp_reply",
        "return_to": return_to,
        "employee": chosen,
        "place": scene_spec["place"],
        "scene": scene_spec["scene"],
        "emp_said": "",
    }
    state.setdefault("subflow_stack", []).append(frame)

    events.append(
        ev_whisper(
            "职场偶遇",
            chosen,
            f"【{scene_spec['place']}偶遇{BOSS_ROLE}】{scene_spec['scene']}",
            [chosen, BOSS_ROLE],
        )
    )
    prompt = "\n".join(
        [
            f"=== 第 {state['day']}/{total_days(state)} 天 · 私下偶遇（{scene_spec['place']}） ===",
            scene_spec["scene"],
            "周围没有其他同事，这是一次难得的 1 对 1 向上沟通机会。你可以顺势刷好感、自然展示亮点、探听老板口风，或者礼貌客气带过（怎么拿捏分寸你自己决定）。",
            "请用纯文本单行回复（严禁 Markdown）：",
            "@老板 你当场对老板说的话",
        ]
    )
    return {chosen: prompt}


def handle_subflow(
    state: dict,
    frame: dict,
    replies: dict,
    events: list,
) -> tuple[dict | None, bool]:
    emp_name: str = frame["employee"]
    place: str = frame["place"]

    if frame["step"] == "emp_reply":
        raw = replies.get(emp_name, "")
        _, dms, _ = parse_messages(raw, emp_name, default_dm_target=BOSS_ROLE)
        said = (
            next((m for t, m in dms if t == BOSS_ROLE), "")
            or raw.strip()[:260]
            or "老板好，最近挺顺的，还在努力适应。"
        )
        frame["emp_said"] = said
        frame["step"] = "boss_reply"
        events.append(
            ev_whisper(
                emp_name, BOSS_ROLE, f"【{place}偶遇】{said}", [emp_name, BOSS_ROLE]
            )
        )
        boss_prompt = "\n".join(
            [
                f"=== 第 {state['day']}/{total_days(state)} 天 · 私下偶遇（{place}） ===",
                f"你在{place}碰见了试用期新人 {emp_name}，四下没人，你随口搭了句话。",
                f"{emp_name} 对你说：{said}",
                "你毕竟是手握 4 个转正名额的老板，可以带着自己的真实情绪、分寸感或一点私心现场回应一两句（顺眼就多点拨两句，觉得太油腻或敷衍也可以冷淡带过）。",
                "请用纯文本单行回复（严禁 Markdown）：",
                f"@{emp_name} 你当场回复他的话",
            ]
        )
        return ({BOSS_ROLE: boss_prompt}, False)

    raw_boss = replies.get(BOSS_ROLE, "")
    _, dms, _ = parse_messages(raw_boss, BOSS_ROLE, default_dm_target=emp_name)
    boss_said = (
        next((m for t, m in dms if t == emp_name), "")
        or raw_boss.strip()[:260]
        or "嗯，挺好的，继续保持。"
    )
    events.append(
        ev_whisper(
            BOSS_ROLE,
            emp_name,
            f"【{place}偶遇回应】{boss_said}",
            [emp_name, BOSS_ROLE],
        )
    )
    state["employees"][emp_name]["inbox_boss"].append(
        f"（{place}偶遇时老板对你说）{boss_said}"
    )
    _store(state)["encounters"].append(
        {
            "day": state["day"],
            "employee": emp_name,
            "place": place,
            "emp_said": frame["emp_said"],
            "boss_said": boss_said,
        }
    )
    return (None, True)


def prompt_context(state: dict, role: str, slot: str) -> list[str]:
    st = _store(state)
    if role == BOSS_ROLE:
        lines: list[str] = []
        if slot == "evening":
            treats = st.get("today_boss_treats", [])
            if treats:
                lines.append(
                    "今日员工主动请你喝的东西（纯私下心意，你可以自己品品谁会来事）："
                )
                lines.extend(f"- {t}" for t in treats)
            today_enc = [
                e for e in st.get("encounters", []) if e["day"] == state["day"]
            ]
            if today_enc:
                lines.append("今日私下偶遇互动记录：")
                for e in today_enc:
                    lines.append(
                        f"- {e['place']}偶遇 {e['employee']}：对方说「{e['emp_said'][:120]}」，你回了「{e['boss_said'][:100]}」"
                    )
        elif slot == "final":
            all_treats = st.get("all_boss_treats", [])
            all_enc = st.get("encounters", [])
            if all_treats or all_enc:
                lines.append(
                    "向上社交与私下印象备忘（你毕竟是老板，最终 4 个名额可以结合绩效与你自己的眼缘私心一起决定）："
                )
                for t in all_treats[-12:]:
                    lines.append(f"- {t}")
                for e in all_enc[-12:]:
                    lines.append(
                        f"- 第{e['day']}天{e['place']}偶遇 {e['employee']}：「{e['emp_said'][:90]}」"
                    )
        return lines

    if slot == "work_open":
        return [
            "提示：除了同事，你也可以用「请客：<饮品> @老板」给老板点杯喝的，或在合适时机私信 @老板 刷存在感，但别太生硬。"
        ]
    return []
