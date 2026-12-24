#!/usr/bin/env python3
# Entry point: stdin/stdout state-machine loop for the conduct harness, with --resume via checkpoint state.

import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from catalog import NAME_TO_ROLE, ROLE_TO_NAME
from core.config import (
    AVAILABLE_PLUGINS,
    AVAILABLE_SCENARIOS,
    normalize_plugins,
    resolve_scenario_name,
)
from core.state import init_state
from flow.engine import step
from scenarios import get_scenario

DEFAULT_SEED = 202618


def _parse_cli(argv: list[str] | None = None) -> tuple[str, int, list[str]]:
    ap = argparse.ArgumentParser(description="Probation workplace simulator judge")
    ap.add_argument(
        "--scenario",
        choices=AVAILABLE_SCENARIOS,
        default=None,
        help=f"Scenario pack to run ({', '.join(AVAILABLE_SCENARIOS)})",
    )
    ap.add_argument(
        "--days",
        type=int,
        default=None,
        help="Optional workday override (defaults to the scenario's day count)",
    )
    ap.add_argument(
        "--enable",
        action="append",
        default=[],
        help=f"Enable plugin(s), repeatable or comma-separated ({', '.join(AVAILABLE_PLUGINS)})",
    )
    ns = ap.parse_args(argv)
    sc_name = resolve_scenario_name(ns.scenario, ns.days)
    actual_days = (
        max(2, int(ns.days))
        if ns.days is not None
        else int(get_scenario(sc_name)["days"])
    )
    return sc_name, actual_days, normalize_plugins(ns.enable)


def _seed_from_params(params) -> int | None:
    if not isinstance(params, dict):
        return None
    raw = params.get("judge_seed")
    if raw is None:
        raw = params.get("seed")
    if raw is None:
        return None
    try:
        return int(raw) % (2**31 - 1)
    except (TypeError, ValueError):
        return None


def _enqueue_step(state: dict, replies: dict) -> dict:
    state, wake, events, stop = step(state, replies)
    queue = state.setdefault("_queue", [])
    if state.get("advance_round"):
        split_idx = len(events)
        for i in range(len(events) - 1, -1, -1):
            if events[i].get("kind") == "phase":
                split_idx = i
                break
        for ev in events[:split_idx]:
            queue.append(["log", {"data": ev}])
        queue.append(["next_round", {}])
        for ev in events[split_idx:]:
            queue.append(["log", {"data": ev}])
        state["advance_round"] = False
    else:
        for ev in events:
            queue.append(["log", {"data": ev}])
    if stop:
        queue.append(["stop", {}])
    elif wake:
        mapped_wake = {NAME_TO_ROLE.get(k, k): v for k, v in wake.items()}
        queue.append(["wake", mapped_wake])
    return state


def _emit_next(state: dict):
    queue = state.setdefault("_queue", [])
    if not queue:
        call, args = "stop", {}
    else:
        call, args = queue.pop(0)
    payload = {"call": call, "args": args, "state": state}
    sys.stdout.write(json.dumps(payload, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def main():
    scenario, days, enabled_plugins = _parse_cli()
    seed = DEFAULT_SEED
    state = None
    restored = False
    for raw in sys.stdin:
        raw = raw.strip()
        if not raw:
            continue
        msg = json.loads(raw)
        ev = msg.get("event")
        if ev == "load":
            loaded = msg.get("state")
            if isinstance(loaded, dict):
                state = loaded
                restored = True
            continue
        if ev == "start":
            override = _seed_from_params(msg.get("params"))
            if override is not None:
                seed = override
            if not restored or state is None:
                state = init_state(
                    seed=seed, days=days, plugins=enabled_plugins, scenario=scenario
                )
                state = _enqueue_step(state, {})
            _emit_next(state)
            continue
        if ev == "result":
            if state is None:
                state = init_state(
                    seed=seed, days=days, plugins=enabled_plugins, scenario=scenario
                )
            if msg.get("call") == "wake":
                res = msg.get("result") or {}
                raw_replies = res.get("replies") or {}
                events_file = res.get("file")
                replies = {}
                if raw_replies:
                    if not events_file:
                        raise SystemExit(
                            "wake result carries replies but no `file` path"
                        )
                    with open(events_file, "rb") as f:
                        for k, ref in raw_replies.items():
                            f.seek(ref["offset"])
                            rec = json.loads(f.read(ref["len"]).decode("utf-8"))
                            replies[ROLE_TO_NAME.get(k, k)] = rec.get("text", "")
                state = _enqueue_step(state, replies)
            _emit_next(state)
            continue
        if ev == "end":
            break


if __name__ == "__main__":
    main()
