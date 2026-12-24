"""Engine RPC helpers and WebUI event card builders."""

from __future__ import annotations

from typing import Any


def cmd_say(to: str, text: str) -> list[Any]:
    return ["say", {"to": to, "text": text}]


def cmd_log(data: dict[str, Any]) -> list[Any]:
    return ["log", {"data": data}]


def cmd_wake(prompts: dict[str, str]) -> list[Any]:
    return ["wake", prompts]


def cmd_next_round() -> list[Any]:
    return ["next_round", {}]


def cmd_stop() -> list[Any]:
    return ["stop", {}]


def ev_phase(
    label: str, text: str, visible_to: list[str] | None = None
) -> dict[str, Any]:
    return {
        "kind": "phase",
        "label": label,
        "text": text,
        "visible_to": visible_to if visible_to is not None else ["all"],
    }


def ev_public(speaker: str, text: str) -> dict[str, Any]:
    return {
        "kind": "public",
        "from": speaker,
        "text": text,
        "visible_to": ["all"],
    }


def ev_whisper(
    sender: str,
    target_label: str,
    text: str,
    visible_to: list[str],
) -> dict[str, Any]:
    return {
        "kind": "whisper",
        "from": sender,
        "to": target_label,
        "text": text,
        "visible_to": visible_to,
    }


def ev_settlement(
    label: str,
    text: str,
    deaths: list[str],
) -> dict[str, Any]:
    return {
        "kind": "settlement",
        "label": label,
        "text": text,
        "deaths": deaths,
        "visible_to": ["all"],
    }


def ev_broadcast(
    label: str,
    text: str,
    visible_to: list[str] | None = None,
) -> dict[str, Any]:
    return {
        "kind": "broadcast",
        "label": label,
        "text": text,
        "visible_to": visible_to if visible_to is not None else ["all"],
    }


def ev_receipt(label: str, text: str, visible_to: list[str]) -> dict[str, Any]:
    return {
        "kind": "receipt",
        "label": label,
        "text": text,
        "visible_to": visible_to,
    }


def ev_ending(label: str, text: str) -> dict[str, Any]:
    return {
        "kind": "ending",
        "label": label,
        "text": text,
        "visible_to": ["all"],
    }
