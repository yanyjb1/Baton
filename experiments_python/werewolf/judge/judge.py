#!/usr/bin/env python3
"""Stdin/stdout judge entry point for the MyPi orchestra werewolf experiment."""

from __future__ import annotations

import json
import os
import sys
from typing import Any

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from engine import step
from protocol import cmd_log, cmd_next_round, cmd_say, cmd_stop, cmd_wake
from state import init_state

DEFAULT_SEED = 20260701


def _extract_seed(params: Any) -> int:
    if isinstance(params, dict) and params.get("seed") is not None:
        try:
            return int(params["seed"]) % (2**31 - 1)
        except (TypeError, ValueError):
            pass
    return DEFAULT_SEED


def _read_replies(result: dict[str, Any]) -> dict[str, str]:
    raw_replies = result.get("replies")
    if not isinstance(raw_replies, dict) or not raw_replies:
        return {}
    events_file = result.get("file")
    if not isinstance(events_file, str) or not events_file:
        raise SystemExit("wake result carries replies but no `file` path")
    replies: dict[str, str] = {}
    with open(events_file, "rb") as fh:
        for role, ref in raw_replies.items():
            fh.seek(int(ref["offset"]))
            rec = json.loads(fh.read(int(ref["len"])).decode("utf-8"))
            replies[str(role)] = str(rec.get("text", ""))
    return replies


def _enqueue_step(state: dict[str, Any], replies: dict[str, str]) -> dict[str, Any]:
    state, says, events, wake, stop = step(state, replies)
    queue: list[list[Any]] = state.setdefault("_queue", [])

    if state.get("advance_round"):
        split_idx = len(events)
        for idx in range(len(events) - 1, -1, -1):
            if events[idx].get("kind") == "phase":
                split_idx = idx
                break
        for ev in events[:split_idx]:
            queue.append(cmd_log(ev))
        queue.append(cmd_next_round())
        for ev in events[split_idx:]:
            queue.append(cmd_log(ev))
        state["advance_round"] = False
    else:
        for ev in events:
            queue.append(cmd_log(ev))

    for to_role, text in says:
        queue.append(cmd_say(to_role, text))

    if stop:
        queue.append(cmd_stop())
    elif wake:
        queue.append(cmd_wake(wake))
    return state


def _emit_next(state: dict[str, Any]) -> None:
    queue: list[list[Any]] = state.setdefault("_queue", [])
    if not queue:
        call, args = "stop", {}
    else:
        call, args = queue.pop(0)
    payload = {"call": call, "args": args, "state": state}
    sys.stdout.write(json.dumps(payload, ensure_ascii=False) + "\n")
    sys.stdout.flush()


def main() -> None:
    state: dict[str, Any] | None = None
    restored = False

    for raw in sys.stdin:
        line = raw.strip()
        if not line:
            continue
        msg: dict[str, Any] = json.loads(line)
        event = msg.get("event")

        if event == "load":
            loaded = msg.get("state")
            if isinstance(loaded, dict):
                state = loaded
                restored = True
            continue

        if event == "start":
            if not restored or state is None:
                roles = msg.get("roles")
                if not isinstance(roles, list):
                    raise SystemExit("start event missing `roles` list")
                players = [str(r) for r in roles]
                seed = _extract_seed(msg.get("params"))
                state = init_state(players, seed)
                state = _enqueue_step(state, {})
            _emit_next(state)
            continue

        if event == "result":
            if state is None:
                raise SystemExit("received result before start/load")
            if msg.get("call") == "wake":
                res = msg.get("result")
                replies = _read_replies(res) if isinstance(res, dict) else {}
                state = _enqueue_step(state, replies)
            _emit_next(state)
            continue

        if event == "end":
            break


if __name__ == "__main__":
    main()
