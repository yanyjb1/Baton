# Plugin registry and hook dispatcher for decoupled probation extensions.

from __future__ import annotations

from typing import Any

from core.config import has_plugin
from plugins import menstruation, shop, upward_social

_PLUGINS: dict[str, Any] = {
    "upward_social": upward_social,
    "menstruation": menstruation,
    "shop": shop,
}


def _active(state: dict) -> list[Any]:
    return [mod for name, mod in _PLUGINS.items() if has_plugin(state, name)]


def on_init_state(state: dict) -> None:
    for mod in _active(state):
        fn = getattr(mod, "on_init_state", None)
        if fn:
            fn(state)


def on_day_start(state: dict, events: list) -> None:
    for mod in _active(state):
        fn = getattr(mod, "on_day_start", None)
        if fn:
            fn(state, events)


def on_slot_start(state: dict, slot: str, events: list) -> None:
    for mod in _active(state):
        fn = getattr(mod, "on_slot_start", None)
        if fn:
            fn(state, slot, events)


def on_work_reply(state: dict, sender: str, text: str, events: list) -> None:
    for mod in _active(state):
        fn = getattr(mod, "on_work_reply", None)
        if fn:
            fn(state, sender, text, events)


def on_night_reply(state: dict, sender: str, text: str, events: list) -> None:
    for mod in _active(state):
        fn = getattr(mod, "on_night_reply", None)
        if fn:
            fn(state, sender, text, events)


def on_boss_treat(
    state: dict,
    sender: str,
    brand: str,
    display_item: str,
    cost: int,
    logs: list,
    events: list,
) -> bool:
    for mod in _active(state):
        fn = getattr(mod, "on_boss_treat", None)
        if fn and fn(state, sender, brand, display_item, cost, logs, events):
            return True
    return False


def run_hook(
    state: dict,
    hook_point: str,
    return_to: str,
    events: list,
) -> dict | None:
    """Ask active plugins whether to push a subflow frame at this hook point."""
    for mod in _active(state):
        fn = getattr(mod, "maybe_trigger", None)
        if not fn:
            continue
        wake = fn(state, hook_point, return_to, events)
        if wake:
            return wake
    return None


def handle_subflow(
    state: dict,
    replies: dict,
    events: list,
) -> tuple[dict | None, str | None]:
    """Advance the top subflow frame. Returns (next_wake, return_to_when_finished)."""
    stack: list[dict] = state.get("subflow_stack") or []
    if not stack:
        return None, None
    frame = stack[-1]
    mod = _PLUGINS.get(frame.get("plugin", ""))
    if mod is None:
        stack.pop()
        return None, frame.get("return_to")
    wake, finished = mod.handle_subflow(state, frame, replies, events)
    if finished:
        done = stack.pop()
        return None, done.get("return_to")
    return wake, None


def prompt_context(state: dict, role: str, slot: str) -> list[str]:
    lines: list[str] = []
    for mod in _active(state):
        fn = getattr(mod, "prompt_context", None)
        if fn:
            lines.extend(fn(state, role, slot))
    return lines
