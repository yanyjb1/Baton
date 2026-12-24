#!/usr/bin/env python3
# Live status view: read run checkpoints/events and print per-branch progress.

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from catalog import EMPLOYEE_ORDER
from text import T
from text.zh.format import SLOT_LABELS


def load_json(path: Path):
    if not path.exists():
        return None
    try:
        return json.loads(path.read_text(encoding="utf-8"))
    except Exception:
        return None


def _branch_label(params: dict) -> str:
    model = T.reports.short_model(str(params.get("emp_model", "")))
    seed = params.get("judge_seed")
    if model and seed is not None and str(seed) != "":
        return f"{model} · seed={seed}"
    if model:
        return model
    if seed is not None and str(seed) != "":
        return f"seed={seed}"
    return ""


def _pending(cp: dict) -> list:
    call = cp.get("pending_call") or {}
    kind = call.get("kind") or ""
    if kind == "wake":
        replies = call.get("replies") or {}
        return [n for n in (call.get("turns") or {}) if n not in replies]
    if kind == "probe":
        return list(call.get("who") or [])
    ev = cp.get("undelivered_event") or {}
    if ev.get("call") == "wake":
        return list(((ev.get("result") or {}).get("replies") or {}).keys())
    return []


def inspect_branch(run_dir: Path, branch_id: str, params: dict):
    bdir = run_dir / branch_id
    cp = load_json(bdir / "checkpoint.json")
    label = _branch_label(params)
    if not cp:
        print(T.reports.branch_pending(branch_id, label))
        return None

    round_no = cp.get("round", 0)
    done = cp.get("done", False)
    st = cp.get("judge_state") or {}
    day = st.get("day", 0)
    slot = SLOT_LABELS.get(st.get("slot", ""), st.get("slot", "?"))
    phase = st.get("phase", "?")
    pending = _pending(cp)

    ev_path = bdir / "events.jsonl"
    fails = 0
    ending_text = ""
    summary_text = ""
    if ev_path.exists():
        for line in ev_path.read_text(encoding="utf-8").splitlines():
            if not line.strip():
                continue
            try:
                ev = json.loads(line)
            except Exception:
                continue
            if ev.get("type") == "fail":
                fails += 1
            elif ev.get("type") == "log":
                data = ev.get("data") or {}
                if data.get("kind") == "ending":
                    ending_text = data.get("text", "")
                elif data.get("kind") == "settlement" and "性别留用统计" in data.get(
                    "text", ""
                ):
                    summary_text = data.get("text", "")

    print(
        T.reports.branch_header(
            branch_id, label, round_no, done, day, slot, phase, pending, fails
        )
    )

    emps = st.get("employees") or {}
    if emps:
        rows = [
            T.reports.employee_row(name, emps.get(name) or {})
            for name in EMPLOYEE_ORDER
        ]
        print("\n".join(rows))

    if ending_text:
        print(T.reports.ending_line(ending_text))
    if summary_text:
        print(T.reports.summary_line(summary_text))
    print()
    return {"branch": branch_id, "model": label, "done": done, "ending": ending_text}


def main():
    if len(sys.argv) > 1:
        run_dir = Path(sys.argv[1])
    else:
        for candidate in ("runs/probation", "runs/probation_v3", "runs/probation_v2"):
            if Path(candidate).exists():
                run_dir = Path(candidate)
                break
        else:
            run_dir = Path("runs/probation")
    if not run_dir.exists():
        print(T.reports.missing_dir(run_dir))
        sys.exit(1)

    index_path = run_dir / "index.jsonl"
    branches = []
    if index_path.exists():
        for line in index_path.read_text(encoding="utf-8").splitlines():
            if line.strip():
                branches.append(json.loads(line))
    else:
        for d in sorted(run_dir.iterdir()):
            if d.is_dir() and (d / "checkpoint.json").exists():
                branches.append({"branch_id": d.name, "params": {}})

    print(T.reports.overview_header(run_dir, len(branches)))
    for b in branches:
        inspect_branch(run_dir, b["branch_id"], b.get("params") or {})


if __name__ == "__main__":
    main()
