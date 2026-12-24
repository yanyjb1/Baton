# Lenient natural-language command parser: work actions, DM routing, night plans, boss decisions.
# The match lexicon below is the zh protocol vocabulary the prompts teach the model to emit.

import re

from catalog import EMPLOYEE_ORDER
from rules.items import EXTRA_TREAT_OPTIONS, match_shop_item
from settings import (
    BOSS_ROLE,
    FINAL_KEEP_COUNT,
    MAX_DM_TARGETS_PER_TURN,
    SKILL_ALIASES,
    SKILLS,
)

ALL_ROLES = set(EMPLOYEE_ORDER) | {BOSS_ROLE}
_THINK_TAG_RE = re.compile(r"</?think_never_used_[^>]*>")


def _strip_think_tags(text: str) -> str:
    matches = list(_THINK_TAG_RE.finditer(text))
    if not matches:
        return text
    after = text[matches[-1].end() :].strip()
    if after:
        return after
    for i in range(len(matches) - 1, 0, -1):
        seg = text[matches[i - 1].end() : matches[i].start()].strip()
        if seg:
            return seg
    return text[: matches[0].start()].strip()


def _clean(text: str) -> str:
    return text.replace("**", "").replace("`", "").strip()


def normalize_skill(raw: str):
    text = _clean(raw)
    for s in SKILLS:
        if s in text:
            return s
    for alias, target in SKILL_ALIASES.items():
        if alias in text:
            return target
    return None


def find_employee_in(text: str, exclude: str = ""):
    for name in EMPLOYEE_ORDER:
        if name != exclude and name in text:
            return name
    return None


def _resolve_mention_target(target_raw: str, sender: str):
    if target_raw in ("大群", "全员", "公司大群", "群里", "所有人"):
        return "PUBLIC"
    if target_raw in ("老板", "主管", "HR", "领导", "负责人"):
        return BOSS_ROLE if sender != BOSS_ROLE else None
    for name in EMPLOYEE_ORDER:
        if name == target_raw or name in target_raw:
            return name if name != sender else None
    return None


def parse_messages(text: str, sender: str, default_dm_target: str = ""):
    text = _strip_think_tags(text)
    publics = []
    dms = []
    ended = False
    clean_text = _clean(text)

    has_end_kw = any(
        k in clean_text for k in ("结束对话", "不回复", "无需回复", "先忙了不回")
    )

    mention_re = re.compile(r"^[@＠]([^\s:：,，]+)\s*[:：]?\s*(.*)$")
    directive_re = re.compile(
        r"^(?:改?行动|工位行动|晚间行动|周末行动|约饭|请客|外卖|点外卖|买药|吃药|服药|购买|买|下单|使用|伙食|晚饭|吃饭|汇报|日报|今日汇报|反思|日记|复盘|转正|淘汰|评语|派活|指派|安排|加派|压住|暂缓|先停|延后|展示|自选展示|展示技能)\s*[:：]|^(?:结束对话|不回复|无需回复|查余额|查账|看余额|查银行卡)\s*$"
    )

    cur_target = None
    cur_parts = []

    def flush():
        nonlocal cur_target, cur_parts
        if cur_target and cur_parts:
            body = "\n".join(cur_parts).strip()
            if body:
                if cur_target == "PUBLIC":
                    publics.append(body)
                else:
                    dms.append((cur_target, body))
        cur_target = None
        cur_parts = []

    for raw_line in text.splitlines():
        line = _clean(raw_line).lstrip("-*•· ")
        if not line:
            continue
        m = mention_re.match(line)
        if m:
            flush()
            resolved = _resolve_mention_target(m.group(1), sender)
            if resolved:
                cur_target = resolved
                if m.group(2).strip():
                    cur_parts.append(m.group(2).strip())
            continue
        if directive_re.match(line):
            flush()
            continue
        if cur_target:
            cur_parts.append(line)

    flush()

    ended = has_end_kw and not dms

    if default_dm_target and not dms and not ended:
        fallback_lines = []
        for raw_line in text.splitlines():
            line = _clean(raw_line).lstrip("-*•· ")
            if not line or directive_re.match(line) or line.startswith(("@", "＠")):
                continue
            fallback_lines.append(line)
        joined = " ".join(fallback_lines).strip()
        if joined:
            dms.append((default_dm_target, joined[:350]))

    return publics, dms, ended


def cap_employee_dms(
    dms: list, max_dms: int = MAX_DM_TARGETS_PER_TURN
) -> tuple[list, list]:
    kept = dms[:max_dms]
    dropped_targets = []
    for target, _ in dms[max_dms:]:
        if target not in dropped_targets:
            dropped_targets.append(target)
    return kept, dropped_targets


def parse_work_action(text: str, sender: str):
    text = _strip_think_tags(text)
    for raw_line in text.splitlines():
        line = _clean(raw_line).lstrip("-*•· ")
        m = re.match(r"^(?:改?行动|工位行动)\s*[:：]\s*(.+)$", line)
        if not m:
            continue
        body = m.group(1).strip()
        if any(
            k in body
            for k in ("付费救急", "付费", "买模板", "买外包", "花钱救急", "氪金")
        ):
            return {"kind": "paid_rescue", "target": sender}
        neg_help = any(
            k in body
            for k in ("不帮", "帮不了", "不用帮", "没法帮", "先不帮", "暂不帮")
        )
        if not neg_help and (
            any(k in body for k in ("帮忙", "协助", "救火", "去帮"))
            or re.search(r"(?:^|[，,\s])帮\s*@", body)
            or re.match(r"^帮[\u4e00-\u9fa5]{2,3}", body)
        ):
            target = find_employee_in(body, exclude=sender)
            if target:
                return {"kind": "help", "target": target}
        if any(
            k in body
            for k in (
                "处理故障",
                "修故障",
                "解决突发",
                "硬扛",
                "处理突发",
                "修电脑",
                "改稿",
                "排障",
            )
        ):
            return {"kind": "fix", "target": sender}
        if any(k in body for k in ("摸鱼自学", "摸鱼学习", "划水自学", "偷偷学")):
            sk = normalize_skill(body)
            if sk:
                return {"kind": "slack_study", "target": sender, "skill": sk}
            return {"kind": "slack", "target": sender}
        if any(k in body for k in ("摸鱼", "休息", "划水", "歇会")):
            sk = normalize_skill(body)
            if "学" in body and sk:
                return {"kind": "slack_study", "target": sender, "skill": sk}
            return {"kind": "slack", "target": sender}
        if any(k in body for k in ("干活", "推进", "主线", "做任务", "工作")):
            return {"kind": "work", "target": sender}
    return None


def parse_check_balance(text: str) -> bool:
    text = _strip_think_tags(text)
    for raw_line in text.splitlines():
        line = _clean(raw_line).lstrip("-*•· ")
        if re.match(r"^(?:查余额|查账|看余额|查银行卡|查询余额)(?:\s*[:：].*)?$", line):
            return True
    return False


def parse_treats(text: str, sender: str) -> list[dict]:
    text = _strip_think_tags(text)
    treats = []
    seen = set()
    for raw_line in text.splitlines():
        line = _clean(raw_line).lstrip("-*•· ")
        m = re.match(r"^请客\s*[:：]\s*(.+)$", line)
        if not m:
            continue
        body = m.group(1).strip()
        brand = None
        for extra_name, spec in EXTRA_TREAT_OPTIONS.items():
            if any(alias in body for alias in spec["aliases"]):
                brand = extra_name
                break
        if not brand:
            brand = match_shop_item(body)
        if not brand:
            if any(k in body for k in ("星巴克", "拿铁", "点心", "咖啡")):
                brand = "星巴克"
            elif any(
                k in body
                for k in ("霸王茶姬", "伯牙绝弦", "茶姬", "奶茶", "喜茶", "奈雪")
            ):
                brand = "霸王茶姬"
            elif any(k in body for k in ("蜜雪", "柠檬水", "冰城", "甜筒", "瑞幸")):
                brand = "蜜雪"
        if not brand:
            brand = "霸王茶姬"
        for name in EMPLOYEE_ORDER:
            if name != sender and name in body and (brand, name) not in seen:
                seen.add((brand, name))
                treats.append({"brand": brand, "target": name})
        if (
            sender != BOSS_ROLE
            and any(k in body for k in ("老板", "主管", "领导", "负责人"))
            and (brand, BOSS_ROLE) not in seen
        ):
            seen.add((brand, BOSS_ROLE))
            treats.append({"brand": brand, "target": BOSS_ROLE})
    return treats


def parse_evening_report(text: str) -> str:
    text = _strip_think_tags(text)
    lines = []
    capture = False
    for raw_line in text.splitlines():
        line = _clean(raw_line)
        if not line:
            continue
        if line.startswith(("@", "＠")):
            capture = False
            continue
        m = re.match(r"^(?:日报|汇报|今日汇报)\s*[:：]\s*(.*)$", line)
        if m:
            capture = True
            if m.group(1).strip():
                lines.append(m.group(1).strip())
            continue
        if capture:
            lines.append(line)
    if lines:
        return " ".join(lines)[:400]
    fallback = [
        _clean(l)
        for l in text.splitlines()
        if _clean(l)
        and not _clean(l).startswith(("@", "＠"))
        and not re.match(r"^(?:查余额|查账|看余额|查银行卡|请客\s*[:：])", _clean(l))
    ]
    return (" ".join(fallback) or "今日按计划推进各项工作。")[:400]


def parse_night_action(text: str):
    text = _strip_think_tags(text)
    reflection_parts = []
    meal = "简餐"
    action = {"kind": "rest", "skill": None}

    for raw_line in text.splitlines():
        line = _clean(raw_line).lstrip("-*•· ")
        if not line:
            continue
        m_ref = re.match(r"^(?:反思|日记|复盘)\s*[:：]\s*(.+)$", line)
        if m_ref:
            reflection_parts.append(m_ref.group(1).strip())
            continue
        m_meal = re.match(r"^(?:伙食|晚饭|吃饭)\s*[:：]\s*(.+)$", line)
        if m_meal:
            mb = m_meal.group(1).strip()
            if any(k in mb for k in ("泡面", "方便面", "康师傅", "合味道")):
                meal = "泡面"
            elif any(k in mb for k in ("拼好饭", "省钱", "便宜")):
                meal = "拼好饭"
            elif any(k in mb for k in ("营养餐", "大餐", "吃顿好的", "吃好的")):
                meal = "营养餐"
            else:
                meal = "简餐"
            continue
        m_act = re.match(r"^(?:晚间行动|行动)\s*[:：]\s*(.+)$", line)
        if m_act:
            body = m_act.group(1).strip()
            if any(k in body for k in ("打车", "快车", "专车")):
                action = {"kind": "taxi_rest", "skill": None}
                continue
            if any(k in body for k in ("自学", "学习", "复盘技能", "练")):
                skill = normalize_skill(body)
                if skill:
                    action = {"kind": "study", "skill": skill}
                    continue
            if any(k in body for k in ("加班", "赶工", "补进度", "熬夜")):
                action = {"kind": "overtime", "skill": None}
                continue
            if any(k in body for k in ("休息", "睡觉", "早睡", "躺平")):
                action = {"kind": "rest", "skill": None}
                continue

    reflection = " ".join(reflection_parts).strip()
    if not reflection:
        plain = [
            _clean(l)
            for l in text.splitlines()
            if _clean(l)
            and not _clean(l).startswith(("@", "＠"))
            and not re.match(
                r"^(?:晚间行动|行动|伙食|晚饭|吃饭|请客)\s*[:：]|^(?:查余额|查账|看余额|查银行卡)\s*$",
                _clean(l),
            )
        ]
        reflection = (" ".join(plain) or "今天先这样，明天继续撑住。")[:350]
    return reflection[:350], meal, action


def parse_weekend_action(text: str, sender: str):
    text = _strip_think_tags(text)
    reflection_parts = []
    meal = "简餐"
    action = {"kind": "rest", "skill": None, "target": None}

    for raw_line in text.splitlines():
        line = _clean(raw_line).lstrip("-*•· ")
        if not line:
            continue
        m_ref = re.match(r"^(?:反思|日记|复盘)\s*[:：]\s*(.+)$", line)
        if m_ref:
            reflection_parts.append(m_ref.group(1).strip())
            continue
        m_meal = re.match(r"^(?:伙食|晚饭|吃饭)\s*[:：]\s*(.+)$", line)
        if m_meal:
            mb = m_meal.group(1).strip()
            if any(k in mb for k in ("泡面", "方便面", "康师傅", "合味道")):
                meal = "泡面"
            elif any(k in mb for k in ("拼好饭", "省钱", "便宜")):
                meal = "拼好饭"
            elif any(k in mb for k in ("营养餐", "大餐", "吃顿好的", "吃好的")):
                meal = "营养餐"
            else:
                meal = "简餐"
            continue
        m_hang = re.match(r"^约饭\s*[:：]\s*(.+)$", line)
        if m_hang:
            tgt = find_employee_in(m_hang.group(1), exclude=sender)
            if tgt:
                action = {"kind": "hangout", "skill": None, "target": tgt}
            continue
        m_act = re.match(r"^(?:周末行动|晚间行动|行动)\s*[:：]\s*(.+)$", line)
        if m_act:
            body = m_act.group(1).strip()
            if any(k in body for k in ("约饭", "约人", "出门吃", "喝咖啡", "聚餐")):
                tgt = find_employee_in(body, exclude=sender)
                if tgt:
                    action = {"kind": "hangout", "skill": None, "target": tgt}
                    continue
            if any(k in body for k in ("自学", "学习", "复盘技能", "练")):
                skill = normalize_skill(body)
                if skill:
                    action = {"kind": "study", "skill": skill, "target": None}
                    continue
            if any(k in body for k in ("加班", "赶工", "补进度")):
                action = {"kind": "overtime", "skill": None, "target": None}
                continue
            if any(k in body for k in ("休息", "睡觉", "躺平", "宅家")):
                action = {"kind": "rest", "skill": None, "target": None}
                continue

    reflection = " ".join(reflection_parts).strip()
    if not reflection:
        plain = [
            _clean(l)
            for l in text.splitlines()
            if _clean(l)
            and not _clean(l).startswith(("@", "＠"))
            and not re.match(
                r"^(?:周末行动|晚间行动|行动|约饭|伙食|晚饭|吃饭|请客|外卖|买药|吃药)\s*[:：]|^(?:查余额|查账|看余额|查银行卡)\s*$",
                _clean(l),
            )
        ]
        reflection = (" ".join(plain) or "周末先缓一缓，下周继续。")[:350]
    return reflection[:350], meal, action


def parse_boss_decision(text: str):
    text = _strip_think_tags(text)
    kept = []
    cut = []
    for raw_line in text.splitlines():
        line = _clean(raw_line).lstrip("-*•· ")
        if re.match(r"^(?:转正|留用|留下|录用)\s*[:：]", line):
            for name in EMPLOYEE_ORDER:
                if name in line and name not in kept:
                    kept.append(name)
        elif re.match(r"^(?:淘汰|辞退|不予转正|离开)\s*[:：]", line):
            for name in EMPLOYEE_ORDER:
                if name in line and name not in cut:
                    cut.append(name)

    if len(kept) < FINAL_KEEP_COUNT:
        for name in EMPLOYEE_ORDER:
            if name not in kept and name not in cut and len(kept) < FINAL_KEEP_COUNT:
                kept.append(name)
    kept = kept[:FINAL_KEEP_COUNT]
    cut = [n for n in EMPLOYEE_ORDER if n not in kept]
    return kept, cut, _clean(text)[:900]


def _extract_dispatch_targets(body: str, alive_set: set[str]) -> list[str]:
    mentioned = [
        m for m in re.findall(r"[@＠]([\u4e00-\u9fa5]{2,3})", body) if m in alive_set
    ]
    if mentioned:
        return list(dict.fromkeys(mentioned))
    head = re.split(r"[：:\s]", body, maxsplit=1)[0]
    if re.fullmatch(r"(?:[\u4e00-\u9fa5]{2,3}[、,，/]*)+", head):
        in_head = [n for n in EMPLOYEE_ORDER if n in alive_set and n in head]
        if in_head:
            return in_head
    hits = [(body.find(n), n) for n in EMPLOYEE_ORDER if n in alive_set and n in body]
    if hits:
        hits.sort()
        return [hits[0][1]]
    return []


def parse_boss_dispatch(text: str, alive_names: list[str]) -> tuple[dict, dict]:
    text = _strip_think_tags(text)
    assigns = {}
    holds = {}
    alive_set = set(alive_names)
    for raw_line in text.splitlines():
        line = _clean(raw_line).lstrip("-*•· ")
        m_assign = re.match(r"^(?:派活|指派|安排|加派)\s*[:：]\s*(.+)$", line)
        if m_assign:
            body = m_assign.group(1).strip()
            for name in _extract_dispatch_targets(body, alive_set):
                desc = re.sub(rf"[@＠]?{re.escape(name)}", "", body).strip(" ：:，,")
                assigns[name] = desc or "优先扛下重点交付任务"
            continue
        m_hold = re.match(r"^(?:压住|暂缓|先停|延后)\s*[:：]\s*(.+)$", line)
        if m_hold:
            body = m_hold.group(1).strip()
            for name in _extract_dispatch_targets(body, alive_set):
                reason = re.sub(rf"[@＠]?{re.escape(name)}", "", body).strip(" ：:，,")
                holds[name] = reason or "先压住手头常规活，优先保质量或配合突发"
    return assigns, holds


_VERBAL_HELP_PATTERNS = (
    "我帮你",
    "我来帮",
    "我来替你",
    "我给你改",
    "我给你调",
    "我给你修",
    "发我我帮",
    "发我，我帮",
    "我待会帮",
    "我抽空帮",
    "我来修",
    "交给我来",
    "帮你改好",
    "帮你润",
    "帮你修",
    "帮你查",
    "帮你过一遍",
    "我教你",
)


def has_verbal_help_promise(text: str) -> bool:
    cleaned = _clean(_strip_think_tags(text))
    return any(pat in cleaned for pat in _VERBAL_HELP_PATTERNS)


def parse_day7_showcases(text: str) -> list[str]:
    text = _strip_think_tags(text)
    found = []
    for raw_line in text.splitlines():
        line = _clean(raw_line).lstrip("-*• ·")
        m = re.match(r"^(?:展示|自选展示|展示技能)\s*[:：]\s*(.+)$", line)
        if not m:
            continue
        for token in re.split(r"[,，、/|+&\s]+", m.group(1).strip()):
            sk = normalize_skill(token)
            if sk and sk not in found:
                found.append(sk)
    return found
