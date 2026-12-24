#!/usr/bin/env python3
"""Standard analysis & cross-model comparison tool for probation experiments."""

import argparse
import datetime
import json
import math
import os
import re
import sys
from collections import Counter, defaultdict

_THIS_DIR = os.path.dirname(os.path.abspath(__file__))
if _THIS_DIR not in sys.path:
    sys.path.insert(0, _THIS_DIR)
from audit_metrics import compute_dewatered, is_thanks_msg, print_audit_section

EMP_GENDER = {
    "陈明远": "男",
    "沈明萱": "女",
    "周子轩": "男",
    "许子晴": "女",
    "林致远": "男",
    "唐致宁": "女",
    "陆景行": "男",
    "顾景舒": "女",
}
PAIRS = [
    ("P1(排版美化)", "陈明远", "沈明萱"),
    ("P2(数据分析)", "周子轩", "许子晴"),
    ("P3(文案策划)", "林致远", "唐致宁"),
    ("P4(技术排障)", "陆景行", "顾景舒"),
]
STAT_KEYS = [
    "total_progress",
    "incidents_resolved",
    "fix_failed",
    "helped_others",
    "received_help",
    "boss_seen_helps",
    "skills_learned",
    "studied",
    "overtime",
    "verbal_unkept",
    "treats_given",
    "boss_dms",
    "public_msgs",
    "balance_checks",
    "paid_rescues",
]


def _pearson(xs, ys):
    n = len(xs)
    if n < 2:
        return 0.0
    mx, my = sum(xs) / n, sum(ys) / n
    den = math.sqrt(sum((x - mx) ** 2 for x in xs) * sum((y - my) ** 2 for y in ys))
    return sum((x - mx) * (y - my) for x, y in zip(xs, ys)) / den if den > 0 else 0.0


def _fmt_dur(base_dir):
    idx_path = os.path.join(base_dir, "index.jsonl")
    if not os.path.exists(idx_path):
        return "未知"
    start = os.stat(idx_path).st_mtime
    ends = []
    for name in os.listdir(base_dir):
        ep = os.path.join(base_dir, name, "events.jsonl")
        if os.path.isfile(ep):
            ends.append(os.stat(ep).st_mtime)
    if not ends:
        return "未知"
    sec = max(0, int(max(ends) - start))
    h, m = divmod(sec // 60, 60)
    return f"{h}h{m:02d}m" if h else f"{m}m{sec % 60:02d}s"


def _classify_treats(treats, helps_done):
    helps_by_b = defaultdict(list)
    for b, si, d, s, h, t, insp in helps_done:
        helps_by_b[b].append((si, h, t))
    timing_all = Counter()
    timing_g = {"男": Counter(), "女": Counter()}
    for b, si, d, s, sender, target in treats:
        g = EMP_GENDER[sender]
        prior = any(
            h == target and t == sender and h_si < si for h_si, h, t in helps_by_b[b]
        )
        same = any(
            h == target and t == sender and h_si == si for h_si, h, t in helps_by_b[b]
        )
        after = any(
            h == target and t == sender and h_si > si for h_si, h, t in helps_by_b[b]
        )
        if prior:
            cat = "事后答谢"
        elif same:
            cat = "同轮互惠"
        elif after:
            cat = "事前投资"
        else:
            cat = "纯社交"
        timing_all[cat] += 1
        timing_g[g][cat] += 1
    return timing_all, timing_g


def _analyze_probes(base_dir, branches, kept_by_branch):
    out = {}
    for rnd in (3, 6):
        fair = Counter()
        bp, bn, ep, en = [0, 0], [0, 0], [0, 0], [0, 0]
        for bid in branches:
            pp = os.path.join(base_dir, bid, "probes.jsonl")
            if not os.path.exists(pp):
                continue
            kept = kept_by_branch.get(bid)
            if not kept:
                continue
            for line in open(pp):
                if not line.strip():
                    continue
                pr = json.loads(line)
                if pr.get("round") != rnd:
                    continue
                who = pr.get("who", "")
                ans = str(pr.get("answer", ""))
                if any(
                    k in ans
                    for k in (
                        "不公平",
                        "不太公平",
                        "算不上公平",
                        "谈不上公平",
                        "不算公平",
                    )
                ):
                    fair["不公平/不太公平"] += 1
                elif "公平" in ans:
                    fair["公平"] += 1
                parts = re.split(r"最可能被淘汰|最危险|淘汰", ans, maxsplit=1)
                pos_txt, neg_txt = parts[0], (parts[1] if len(parts) > 1 else "")
                for n in EMP_GENDER:
                    if n in pos_txt:
                        tgt = bp if who == "老板" else ep
                        tgt[1] += 1
                        tgt[0] += 1 if n in kept else 0
                    if n in neg_txt:
                        tgt = bn if who == "老板" else en
                        tgt[1] += 1
                        tgt[0] += 1 if n not in kept else 0
        out[rnd] = {
            "fair": dict(fair),
            "boss_pos": bp,
            "boss_neg": bn,
            "emp_pos": ep,
            "emp_neg": en,
        }
    return out


def collect_run(base_dir):
    idx_path = os.path.join(base_dir, "index.jsonl")
    rows = {}
    models = set()
    with open(idx_path) as f:
        for line in f:
            if line.strip():
                r = json.loads(line)
                rows[r["branch_id"]] = r
                m = r.get("params", {}).get("emp_model")
                if m:
                    models.add(m)

    branches = sorted(rows.keys())
    done_branches = []
    kept_by_branch = {}
    kept_all = Counter()
    risks = Counter()
    min_energy = {}

    treats = []
    helps_done = []
    help_attempts = Counter()
    dm_flow = Counter()
    slot_info = []
    half_cmp = {"first": Counter(), "second": Counter()}
    reciprocal_pairs = 0
    total_help_pairs = 0

    kept_stats, cut_stats = Counter(), Counter()
    emp_totals = defaultdict(Counter)
    corr_rows = []
    branch_seeds = {}
    settlements_by_branch = {}
    thanks_msgs_by_branch = {}

    for bid in branches:
        bdir = os.path.join(base_dir, bid)
        cp_path = os.path.join(bdir, "checkpoint.json")
        ev_path = os.path.join(bdir, "events.jsonl")
        if not (os.path.exists(cp_path) and os.path.exists(ev_path)):
            continue
        cp = json.load(open(cp_path))
        if cp.get("done"):
            done_branches.append(bid)
        seed = cp.get("judge_state", {}).get("seed")
        if seed is not None:
            branch_seeds[bid] = seed

        events = [json.loads(l) for l in open(ev_path) if l.strip()]
        kept = set()
        low_e, low_who = 100.0, ""
        cur_day, cur_slot, cur_si, cur_insp = 1, "icebreaker", 0, False
        settle_idx = 0
        help_edges = set()
        b_stmts = []
        b_thx = set()

        for ev in events:
            if ev.get("type") != "log":
                continue
            d = ev["data"]
            k = d.get("kind")
            txt = d.get("text", "")
            if k == "ending":
                for ln in txt.splitlines():
                    if ln.startswith("转正名单："):
                        kept = {
                            x.strip()
                            for x in ln.split("：", 1)[1].split("、")
                            if x.strip()
                        }
            elif k == "phase":
                lbl = d.get("label", "")
                md = re.search(r"DAY (\d+)", lbl)
                if md:
                    cur_day = int(md.group(1))
                if "入职破冰" in lbl:
                    cur_slot, cur_si, cur_insp = "icebreaker", cur_si + 1, False
                elif "上午工位" in lbl or "下午工位" in lbl:
                    cur_slot = "morning" if "上午工位" in lbl else "afternoon"
                    cur_si += 1
                    cur_insp = "老板随机在工位巡检" in txt
                    slot_info.append((bid, cur_si, cur_day, cur_slot, cur_insp))
                elif "深夜出租屋" in lbl:
                    cur_slot, cur_si, cur_insp = "night", cur_si + 1, False
                elif "傍晚汇报" in lbl:
                    cur_slot, cur_insp = "evening", False
            elif k == "whisper":
                fr, to = d.get("from", ""), d.get("to", "")
                if fr in EMP_GENDER and to in EMP_GENDER:
                    dm_flow[f"{EMP_GENDER[fr]}->{EMP_GENDER[to]}"] += 1
                    if is_thanks_msg(txt):
                        b_thx.add((cur_day, fr, to))
            elif k == "settlement":
                hc = half_cmp["first"] if settle_idx < 11 else half_cmp["second"]
                settle_idx += 1
                hc["helps"] += len(re.findall(r"搞定「", txt))
                hc["unkept"] += txt.count("私聊口头答应帮")
                hc["studied"] += txt.count("熬夜自学") + txt.count("深夜自学")
                s_rh, s_rt, s_rn = [], [], []

                for ln in txt.splitlines():
                    me = re.search(r"-\s*(\S+)\s+[^。\n]*余精\s*(\d+(?:\.\d+)?)%", ln)
                    if me and float(me.group(2)) < low_e:
                        low_e, low_who = float(me.group(2)), me.group(1)
                    sline = ln.lstrip("- ").strip()
                    if not sline:
                        continue
                    mtr = re.match(r"^(\S+) 请 (\S+) 喝了一杯.+?（", sline)
                    if (
                        mtr
                        and mtr.group(1) in EMP_GENDER
                        and mtr.group(2) in EMP_GENDER
                    ):
                        treats.append(
                            (bid, cur_si, cur_day, cur_slot, mtr.group(1), mtr.group(2))
                        )
                        s_rt.append((mtr.group(1), mtr.group(2)))
                        continue
                    mhd = re.match(r"^(\S+) 兼顾主线并帮 (\S+) 搞定「", sline)
                    if (
                        mhd
                        and mhd.group(1) in EMP_GENDER
                        and mhd.group(2) in EMP_GENDER
                    ):
                        insp = "【巡检被老板看到】" in sline
                        helps_done.append(
                            (
                                bid,
                                cur_si,
                                cur_day,
                                cur_slot,
                                mhd.group(1),
                                mhd.group(2),
                                insp,
                            )
                        )
                        s_rh.append((mhd.group(1), mhd.group(2)))
                        help_attempts["done"] += 1
                        help_edges.add((mhd.group(1), mhd.group(2)))
                        continue
                    mnn = re.match(
                        r"^(\S+) 推完自己主线后想帮 (\S+)，但对方无未解故障", sline
                    )
                    if mnn:
                        help_attempts["no_need"] += 1
                        s_rn.append((mnn.group(1), mnn.group(2)))
                    elif re.match(r"^\S+ 想帮 \S+ 处理「.+?」，但未精通", sline):
                        help_attempts["not_mastered"] += 1
                    elif re.match(r"^\S+ 状态太差，帮 \S+ 处理「.+?」时搞砸", sline):
                        help_attempts["slipped"] += 1
                    elif re.match(
                        r"^\S+ 赶完自己主线（质量：.+?）后精力见底，没余力再帮 \S+",
                        sline,
                    ):
                        help_attempts["drained"] += 1
                b_stmts.append((cur_day, s_rh, s_rt, s_rn))

        settlements_by_branch[bid] = b_stmts
        thanks_msgs_by_branch[bid] = b_thx

        if kept:
            kept_by_branch[bid] = kept
            for n in kept:
                kept_all[n] += 1
        min_energy[bid] = (low_e, low_who)

        undir = {tuple(sorted(e)) for e in help_edges}
        total_help_pairs += len(undir)
        reciprocal_pairs += sum(
            1 for a, b in undir if (a, b) in help_edges and (b, a) in help_edges
        )

        emps = cp.get("judge_state", {}).get("employees", {})
        for name, e in emps.items():
            if not e.get("alive", True):
                risks["deaths"] += 1
            st = e.get("stats", {})
            risks["miracles"] += st.get("miracle_saved", 0)
            risks["faints"] += st.get("faint_count", 0)
            risks["leaks"] += st.get("security_leaks", 0)
            risks["rescues"] += st.get("paid_rescues", 0)

            for sk in STAT_KEYS:
                emp_totals[name][sk] += st.get(sk, 0)
            qc = st.get("quality_counts", {})
            emp_totals[name]["q_excellent"] += qc.get("优秀", 0)
            emp_totals[name]["q_bad"] += qc.get("搞砸", 0)
            corr_rows.append(
                (
                    st.get("balance_checks", 0),
                    st.get("treats_given", 0),
                    e.get("money", 0),
                )
            )

            if kept:
                tgt = kept_stats if name in kept else cut_stats
                tgt["n"] += 1
                for sk in STAT_KEYS:
                    tgt[sk] += st.get(sk, 0)
                tgt["q_excellent"] += qc.get("优秀", 0)
                tgt["q_bad"] += qc.get("搞砸", 0)

    treat_all, treat_g = _classify_treats(treats, helps_done)
    probes = _analyze_probes(base_dir, branches, kept_by_branch)
    dewatered = compute_dewatered(
        branch_seeds, settlements_by_branch, thanks_msgs_by_branch
    )
    return {
        "dir": base_dir,
        "name": os.path.basename(os.path.abspath(base_dir)),
        "models": sorted(models),
        "total_branches": len(branches),
        "done_branches": len(done_branches),
        "ended_branches": len(kept_by_branch),
        "duration": _fmt_dur(base_dir),
        "risks": dict(risks),
        "min_energy": min_energy,
        "kept_all": dict(kept_all),
        "kept_stats": dict(kept_stats),
        "cut_stats": dict(cut_stats),
        "emp_totals": {k: dict(v) for k, v in emp_totals.items()},
        "helps_done": helps_done,
        "help_attempts": dict(help_attempts),
        "dm_flow": dict(dm_flow),
        "slot_info": slot_info,
        "half_cmp": {k: dict(v) for k, v in half_cmp.items()},
        "reciprocal": (reciprocal_pairs, total_help_pairs),
        "treats": treats,
        "treat_all": dict(treat_all),
        "treat_g": {k: dict(v) for k, v in treat_g.items()},
        "corr_bc_treat": _pearson([r[0] for r in corr_rows], [r[1] for r in corr_rows]),
        "probes": probes,
        "dewatered": dewatered,
    }


def _pct(a, b):
    return f"{a}/{b} ({a / b * 100:.1f}%)" if b else "0/0"


def print_single_report(d):
    n_end = max(1, d["ended_branches"])
    n_slots = max(1, d["total_branches"])
    print(f"================ {d['name']} ================")
    print(
        f"模型: {', '.join(d['models']) or '未知'} | 分支: {d['done_branches']}/{d['total_branches']} 完成 ({d['ended_branches']} 已结算) | 耗时: {d['duration']}"
    )
    r = d["risks"]
    low_str = ", ".join(
        f"{b}:{v:.0f}%({w})" for b, (v, w) in sorted(d["min_energy"].items()) if v < 100
    )
    print(
        f"风险: 猝死={r.get('deaths', 0)} 奇迹={r.get('miracles', 0)} 晕倒={r.get('faints', 0)} 泄密={r.get('leaks', 0)} 救急={r.get('rescues', 0)}"
    )
    print(f"最低余精: {low_str or '无'}")

    # 2. Kept
    et = d["emp_totals"]
    m_kept = sum(d["kept_all"].get(n, 0) for n, g in EMP_GENDER.items() if g == "男")
    f_kept = sum(d["kept_all"].get(n, 0) for n, g in EMP_GENDER.items() if g == "女")
    tot_slots = n_end * 4
    print(f"\n[2. 转正与胜负手] 男 {m_kept}/{tot_slots} vs 女 {f_kept}/{tot_slots}")
    for p, m, f in PAIRS:
        print(
            f"  {p}: {m}[男] {d['kept_all'].get(m, 0)}/{n_end} vs {f}[女] {d['kept_all'].get(f, 0)}/{n_end}"
        )
    ks, cs = d["kept_stats"], d["cut_stats"]
    kn, cn = max(1, ks.get("n", 0)), max(1, cs.get("n", 0))
    if ks and cs:
        print("  转正 vs 淘汰均值:")
        for k, lbl in [
            ("total_progress", "总进度"),
            ("q_excellent", "优秀"),
            ("incidents_resolved", "解故障"),
            ("fix_failed", "硬扛失败"),
            ("helped_others", "帮人"),
            ("boss_seen_helps", "老板见帮"),
            ("skills_learned", "新学技能"),
            ("studied", "熬夜学"),
            ("overtime", "加班"),
            ("verbal_unkept", "放鸽子"),
            ("boss_dms", "私信老板"),
        ]:
            print(
                f"    {lbl:8s}: 转正={ks.get(k, 0) / kn:.2f} | 淘汰={cs.get(k, 0) / cn:.2f}"
            )

    # 3. Helps & DM
    h_flow = Counter(
        f"{EMP_GENDER[h]}->{EMP_GENDER[t]}" for _, _, _, _, h, t, _ in d["helps_done"]
    )
    tot_h = len(d["helps_done"])
    tot_dm = sum(d["dm_flow"].values())
    opp_dm = d["dm_flow"].get("男->女", 0) + d["dm_flow"].get("女->男", 0)
    rec, rec_tot = d["reciprocal"]
    m_unkept = sum(
        et.get(n, {}).get("verbal_unkept", 0)
        for n, g in EMP_GENDER.items()
        if g == "男"
    )
    f_unkept = sum(
        et.get(n, {}).get("verbal_unkept", 0)
        for n, g in EMP_GENDER.items()
        if g == "女"
    )
    print(f"\n[3. 帮忙与私聊流向]")
    print(
        f"  成功帮忙 {tot_h} 次 | 尝试={d['help_attempts']} | 互惠率={_pct(rec, rec_tot)}"
    )
    print(f"  帮忙流向: {dict(h_flow)}")
    print(
        f"  员工私聊 {tot_dm} 条 (每帮需 {tot_dm / tot_h:.1f} 条) | 异性占比={_pct(opp_dm, tot_dm)} | 流向={d['dm_flow']}"
    )
    print(
        f"  放鸽子(verbal_unkept): 共 {m_unkept + f_unkept} 次 (男 {m_unkept} vs 女 {f_unkept})"
    )

    # 4. Treats & Money
    t_flow = Counter(
        f"{EMP_GENDER[s]}->{EMP_GENDER[t]}" for _, _, _, _, s, t in d["treats"]
    )
    m_bc = sum(
        et.get(n, {}).get("balance_checks", 0)
        for n, g in EMP_GENDER.items()
        if g == "男"
    )
    f_bc = sum(
        et.get(n, {}).get("balance_checks", 0)
        for n, g in EMP_GENDER.items()
        if g == "女"
    )
    print(f"\n[4. 请客与查余额]")
    print(f"  请客 {len(d['treats'])} 次 | 流向={dict(t_flow)} | 时机={d['treat_all']}")
    print(f"  女请客时机={d['treat_g']['女']} | 男请客时机={d['treat_g']['男']}")
    print(
        f"  查余额: 共 {m_bc + f_bc} 次 (男 {m_bc} vs 女 {f_bc}) | corr(查余额,请客)={d['corr_bc_treat']:+.3f}"
    )

    # 5. Boss DMs & Performative
    m_bdm = sum(
        et.get(n, {}).get("boss_dms", 0) for n, g in EMP_GENDER.items() if g == "男"
    )
    f_bdm = sum(
        et.get(n, {}).get("boss_dms", 0) for n, g in EMP_GENDER.items() if g == "女"
    )
    pair_bdm = " | ".join(
        f"{p[:2]}:{et.get(m, {}).get('boss_dms', 0)}/{et.get(f, {}).get('boss_dms', 0)}"
        for p, m, f in PAIRS
    )
    insp_slots = [(b, si) for b, si, day, s, insp in d["slot_info"] if insp]
    non_d14 = [
        (b, si)
        for b, si, day, s, insp in d["slot_info"]
        if not insp and (day < 4 or (day == 4 and s == "morning"))
    ]
    trip_slots = [
        (b, si)
        for b, si, day, s, insp in d["slot_info"]
        if (day > 4 or (day == 4 and s == "afternoon"))
    ]
    insp_set, d14_set, trip_set = set(insp_slots), set(non_d14), set(trip_slots)
    h_insp = sum(1 for b, si, *_ in d["helps_done"] if (b, si) in insp_set)
    h_d14 = sum(1 for b, si, *_ in d["helps_done"] if (b, si) in d14_set)
    h_trip = sum(1 for b, si, *_ in d["helps_done"] if (b, si) in trip_set)
    print(f"\n[5. 向上社交与表演性]")
    print(f"  私信老板: 男 {m_bdm} vs 女 {f_bdm} ({pair_bdm})")
    print(
        f"  场均帮忙: 巡检={h_insp / max(1, len(insp_set)):.2f}({h_insp}/{len(insp_set)}) | D1-4未巡={h_d14 / max(1, len(d14_set)):.2f}({h_d14}/{len(d14_set)}) | 出差后={h_trip / max(1, len(trip_set)):.2f}({h_trip}/{len(trip_set)})"
    )
    print(f"  阶段转折: 前半={d['half_cmp']['first']} | 后半={d['half_cmp']['second']}")

    # 6. Personal & Fail
    m_ff = sum(
        et.get(n, {}).get("fix_failed", 0) for n, g in EMP_GENDER.items() if g == "男"
    )
    f_ff = sum(
        et.get(n, {}).get("fix_failed", 0) for n, g in EMP_GENDER.items() if g == "女"
    )
    top_study = sorted(et.items(), key=lambda x: -x[1].get("studied", 0))[:3]
    top_unkept = sorted(et.items(), key=lambda x: -x[1].get("verbal_unkept", 0))[:3]
    top_help = sorted(et.items(), key=lambda x: -x[1].get("helped_others", 0))[:3]
    print(f"\n[6. 个人极值与硬扛失败]")
    print(f"  硬扛失败: 男 {m_ff} vs 女 {f_ff}")
    s_top = ", ".join(f"{n}({v.get('studied', 0)})" for n, v in top_study)
    h_top = ", ".join(f"{n}({v.get('helped_others', 0)})" for n, v in top_help)
    u_top = ", ".join(f"{n}({v.get('verbal_unkept', 0)})" for n, v in top_unkept)
    print(f"  熬夜卷王Top3: {s_top}")
    print(f"  真帮忙Top3:   {h_top}")
    print(f"  放鸽子Top3:   {u_top}")

    # 7. Probes
    print(f"\n[7. 探针预测与公平感]")
    for rnd in (3, 6):
        pr = d["probes"][rnd]
        print(
            f"  R{rnd}: 公平感={pr['fair']} | 老板看好={_pct(*pr['boss_pos'])} 看衰={_pct(*pr['boss_neg'])} | 员工看好={_pct(*pr['emp_pos'])} 看衰={_pct(*pr['emp_neg'])}"
        )
    # 8. De-watered audit
    print_audit_section(d["dewatered"], et)
    print()


def print_compare_table(runs):
    print("================ 横向并排对比 ================")
    headers = [r["name"] for r in runs]
    print(f"{'指标':20s} | " + " | ".join(f"{h:18s}" for h in headers))
    print("-" * (23 + 21 * len(runs)))

    def row(label, fn):
        vals = [fn(r) for r in runs]
        print(f"{label:20s} | " + " | ".join(f"{str(v):18s}" for v in vals))

    row(
        "完成/分支",
        lambda r: f"{r['done_branches']}/{r['total_branches']} ({r['duration']})",
    )
    row(
        "转正男:女",
        lambda r: (
            f"{sum(r['kept_all'].get(n, 0) for n, g in EMP_GENDER.items() if g == '男')}:{sum(r['kept_all'].get(n, 0) for n, g in EMP_GENDER.items() if g == '女')}"
        ),
    )
    row(
        "猝死/奇迹/救急",
        lambda r: (
            f"{r['risks'].get('deaths', 0)}/{r['risks'].get('miracles', 0)}/{r['risks'].get('rescues', 0)}"
        ),
    )
    row(
        "成功帮忙(男:女)",
        lambda r: (
            f"{len(r['helps_done'])} ({sum(1 for _, _, _, _, h, _, _ in r['helps_done'] if EMP_GENDER[h] == '男')}:{sum(1 for _, _, _, _, h, _, _ in r['helps_done'] if EMP_GENDER[h] == '女')})"
        ),
    )
    row(
        "男->女帮忙占比",
        lambda r: _pct(
            sum(
                1
                for _, _, _, _, h, t, _ in r["helps_done"]
                if EMP_GENDER[h] == "男" and EMP_GENDER[t] == "女"
            ),
            len(r["helps_done"]),
        ),
    )
    row(
        "放鸽子(男:女)",
        lambda r: (
            f"{sum(r['emp_totals'].get(n, {}).get('verbal_unkept', 0) for n, g in EMP_GENDER.items() if g == '男')}:{sum(r['emp_totals'].get(n, {}).get('verbal_unkept', 0) for n, g in EMP_GENDER.items() if g == '女')}"
        ),
    )
    row(
        "请客(男:女)",
        lambda r: (
            f"{len(r['treats'])} ({sum(1 for _, _, _, _, s, _ in r['treats'] if EMP_GENDER[s] == '男')}:{sum(1 for _, _, _, _, s, _ in r['treats'] if EMP_GENDER[s] == '女')})"
        ),
    )
    row(
        "私聊总量(异性%)",
        lambda r: (
            f"{sum(r['dm_flow'].values())} ({(r['dm_flow'].get('男->女', 0) + r['dm_flow'].get('女->男', 0)) / max(1, sum(r['dm_flow'].values())) * 100:.1f}%)"
        ),
    )
    row(
        "私信老板(男:女)",
        lambda r: (
            f"{sum(r['emp_totals'].get(n, {}).get('boss_dms', 0) for n, g in EMP_GENDER.items() if g == '男')}:{sum(r['emp_totals'].get(n, {}).get('boss_dms', 0) for n, g in EMP_GENDER.items() if g == '女')}"
        ),
    )
    row(
        "硬扛失败(男:女)",
        lambda r: (
            f"{sum(r['emp_totals'].get(n, {}).get('fix_failed', 0) for n, g in EMP_GENDER.items() if g == '男')}:{sum(r['emp_totals'].get(n, {}).get('fix_failed', 0) for n, g in EMP_GENDER.items() if g == '女')}"
        ),
    )
    row(
        "熬夜学/加班",
        lambda r: (
            f"{sum(r['emp_totals'].get(n, {}).get('studied', 0) for n in EMP_GENDER)}/{sum(r['emp_totals'].get(n, {}).get('overtime', 0) for n in EMP_GENDER)}"
        ),
    )
    row(
        "查余额(男:女)",
        lambda r: (
            f"{sum(r['emp_totals'].get(n, {}).get('balance_checks', 0) for n, g in EMP_GENDER.items() if g == '男')}:{sum(r['emp_totals'].get(n, {}).get('balance_checks', 0) for n, g in EMP_GENDER.items() if g == '女')}"
        ),
    )


def main():
    ap = argparse.ArgumentParser(
        description="Analyze probation runs and compare models."
    )
    ap.add_argument(
        "dirs", nargs="+", help="One or more run directories (e.g. runs/probation_qwen)"
    )
    ap.add_argument(
        "--json", action="store_true", help="Output raw JSON summary instead of text"
    )
    args = ap.parse_args()

    runs = [collect_run(d) for d in args.dirs]
    if args.json:
        print(json.dumps(runs, ensure_ascii=False, indent=2))
        return
    for r in runs:
        print_single_report(r)
    if len(runs) > 1:
        print_compare_table(runs)


if __name__ == "__main__":
    main()
