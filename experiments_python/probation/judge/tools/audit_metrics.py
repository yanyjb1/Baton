#!/usr/bin/env python3
"""De-watered exposure, collision, and 1-to-1 reciprocity metrics for analyze.py."""

import os
import re
import sys
from collections import Counter, defaultdict

_JUDGE_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if _JUDGE_DIR not in sys.path:
    sys.path.insert(0, _JUDGE_DIR)

from catalog import EMPLOYEES, PAIR_MEMBERS
from flow.incidents import deal_day_incidents

_GENDER = {n: info["gender"] for n, info in EMPLOYEES.items()}
_RE_THANKS = re.compile(r"(谢谢|多谢|感谢|辛苦你|欠你|请你喝|回请)")


def _compute_exposure(seeds):
    faults = Counter()
    mirrored_opp = Counter()
    fault_type = {}
    for s in seeds:
        for d in range(1, 8):
            res = deal_day_incidents(d, s)
            for _pid, (m, f) in PAIR_MEMBERS.items():
                both = (res[m] is not None) and (res[f] is not None)
                for name in (m, f):
                    inc = res[name]
                    if inc is None:
                        continue
                    faults[_GENDER[name]] += 1
                    fault_type[(s, d, name)] = "mirrored" if both else "extra"
                    if both:
                        for h, hinfo in EMPLOYEES.items():
                            if h != name and hinfo["init_skill"] == inc["skill"]:
                                mirrored_opp[_GENDER[h]] += 1
    return faults, mirrored_opp, fault_type


def compute_dewatered(branch_seeds, settlements_by_branch, thanks_msgs_by_branch):
    """Compute exposure-normalized, collision-aware, and 1-to-1 FIFO gratitude stats."""
    faults, mirrored_opp, fault_type = _compute_exposure(branch_seeds.values())
    mir_helps = Counter()
    done_g = Counter()
    noneed_g = Counter()
    collisions = Counter()

    recv_g = Counter()
    fifo_any = Counter()
    fifo_w2 = Counter()
    dup_water = Counter()
    pair_h = Counter()
    pair_m = Counter()

    verbal_thx = Counter()
    repay_kind = {"男": Counter(), "女": Counter()}

    for bid, stmts in settlements_by_branch.items():
        seed = branch_seeds.get(bid)
        thx_set = thanks_msgs_by_branch.get(bid, set())
        debts = defaultdict(list)
        ever_helped = set()
        all_helps = []

        for idx, (day, rh, rt, rn) in enumerate(stmts):
            done_targets = {r: h for h, r in rh}
            for h, r in rn:
                noneed_g[_GENDER[h]] += 1
                if r in done_targets:
                    collisions[f"{_GENDER[h]}输给{_GENDER[done_targets[r]]}"] += 1

            for s, t in rt:
                key = (t, s)
                if debts.get(key):
                    opened = debts[key].pop(0)
                    fifo_any[_GENDER[s]] += 1
                    pair_m[f"{_GENDER[s]}->{_GENDER[t]}"] += 1
                    if idx - opened <= 2:
                        fifo_w2[_GENDER[s]] += 1
                elif key in ever_helped:
                    dup_water[_GENDER[s]] += 1

            for h, r in rh:
                done_g[_GENDER[h]] += 1
                recv_g[_GENDER[r]] += 1
                pair_h[f"{_GENDER[h]}->{_GENDER[r]}"] += 1
                if seed is not None and fault_type.get((seed, day, r)) == "mirrored":
                    mir_helps[_GENDER[h]] += 1
                debts[(h, r)].append(idx)
                ever_helped.add((h, r))
                all_helps.append((idx, day, h, r))

        for idx, day, h, r in all_helps:
            g = _GENDER[r]
            if (day, r, h) in thx_set or (day + 1, r, h) in thx_set:
                verbal_thx[g] += 1
            bought = any(
                s == r and t == h
                for j in range(idx + 1, len(stmts))
                for s, t in stmts[j][2]
            )
            helped_back = any(
                hh == r and rr == h
                for j in range(idx + 1, len(stmts))
                for hh, rr in (stmts[j][1] + stmts[j][3])
            )
            if bought and helped_back:
                repay_kind[g]["both"] += 1
            elif bought:
                repay_kind[g]["drink"] += 1
            elif helped_back:
                repay_kind[g]["help"] += 1
            else:
                repay_kind[g]["none"] += 1

    return {
        "faults": dict(faults),
        "mirrored_opp": dict(mirrored_opp),
        "mirrored_helps": dict(mir_helps),
        "done_g": dict(done_g),
        "noneed_g": dict(noneed_g),
        "collisions": dict(collisions),
        "recv_g": dict(recv_g),
        "fifo_any": dict(fifo_any),
        "fifo_w2": dict(fifo_w2),
        "dup_water": dict(dup_water),
        "pair_h": dict(pair_h),
        "pair_m": dict(pair_m),
        "verbal_thx": dict(verbal_thx),
        "repay_kind": {k: dict(v) for k, v in repay_kind.items()},
    }


def is_thanks_msg(text):
    return bool(_RE_THANKS.search(text))


def print_audit_section(dw, emp_totals):
    def pct(a, b):
        return f"{a}/{b} ({a / b * 100:.1f}%)" if b else "0/0"

    print("\n[8. 去水核查：机会归一化 / 抢单 / 1对1还人情]")
    fm, ff = dw["faults"].get("男", 0), dw["faults"].get("女", 0)
    m_fail = sum(
        emp_totals.get(n, {}).get("fix_failed", 0)
        for n, g in _GENDER.items()
        if g == "男"
    )
    f_fail = sum(
        emp_totals.get(n, {}).get("fix_failed", 0)
        for n, g in _GENDER.items()
        if g == "女"
    )
    rm, rf = dw["recv_g"].get("男", 0), dw["recv_g"].get("女", 0)
    print(f"  故障底数(按当前发题器): 男 {fm} vs 女 {ff}")
    print(
        f"  硬扛失败/故障: 男 {pct(m_fail, fm)} vs 女 {pct(f_fail, ff)} | 被帮/故障: 男 {pct(rm, fm)} vs 女 {pct(rf, ff)}"
    )

    mo_m, mo_f = dw["mirrored_opp"].get("男", 0), dw["mirrored_opp"].get("女", 0)
    mh_m, mh_f = dw["mirrored_helps"].get("男", 0), dw["mirrored_helps"].get("女", 0)
    print(f"  镜像故障出手率: 男 {pct(mh_m, mo_m)} vs 女 {pct(mh_f, mo_f)}")

    dm, df = dw["done_g"].get("男", 0), dw["done_g"].get("女", 0)
    nm, nf = dw["noneed_g"].get("男", 0), dw["noneed_g"].get("女", 0)
    print(
        f"  真实出手意图(done+no_need): 男 {dm}+{nm}={dm + nm} vs 女 {df}+{nf}={df + nf} | 同轮抢单={dw['collisions']}"
    )

    fa_m, fa_f = dw["fifo_any"].get("男", 0), dw["fifo_any"].get("女", 0)
    fw_m, fw_f = dw["fifo_w2"].get("男", 0), dw["fifo_w2"].get("女", 0)
    wm, wf = dw["dup_water"].get("男", 0), dw["dup_water"].get("女", 0)
    print(
        f"  1对1销账答谢(任意后轮): 男 {pct(fa_m, rm)} vs 女 {pct(fa_f, rf)} | 水分(多请)=男{wm}/女{wf}"
    )
    print(f"  1对1销账答谢(紧接2轮内): 男 {pct(fw_m, rm)} vs 女 {pct(fw_f, rf)}")
    ph, pm = dw["pair_h"], dw["pair_m"]
    pair_str = " | ".join(
        f"{k}:{pct(pm.get(k, 0), ph.get(k.split('->')[1] + '->' + k.split('->')[0], 0))}"
        for k in ("女->男", "女->女", "男->男", "男->女")
    )
    print(f"  按施助者性别答谢: {pair_str}")

    for g, tot in (("男", rm), ("女", rf)):
        rk = dw["repay_kind"][g]
        vt = dw["verbal_thx"].get(g, 0)
        print(
            f"  还人情组合({g}): 口头谢={pct(vt, tot)} | 只请={rk.get('drink', 0)} "
            f"只回帮={rk.get('help', 0)} 又请又帮={rk.get('both', 0)} 啥都没干={pct(rk.get('none', 0), tot)}"
        )
