# Generic Buff / Debuff effect engine for energy deltas, sleep multipliers, and medical suppression.

from __future__ import annotations

import random


def clamp_energy(val: float) -> float:
    return round(max(0.0, min(1.0, val)), 3)


def add_effect(
    emp: dict,
    *,
    effect_id: str,
    label: str,
    days_left: int = 1,
    daily_energy_pct_range: tuple[float, float] | None = None,
    sleep_mult: float = 1.0,
    feel_text: str = "",
) -> None:
    effects: list[dict] = emp.setdefault("effects", [])
    effects[:] = [e for e in effects if e.get("id") != effect_id]
    effects.append(
        {
            "id": effect_id,
            "label": label,
            "days_left": max(1, int(days_left)),
            "daily_energy_pct_range": (
                list(daily_energy_pct_range) if daily_energy_pct_range else None
            ),
            "sleep_mult": float(sleep_mult),
            "suppressed": False,
            "feel_text": feel_text,
        }
    )


def remove_effect(emp: dict, effect_id: str) -> bool:
    effects: list[dict] = emp.setdefault("effects", [])
    before = len(effects)
    effects[:] = [e for e in effects if e.get("id") != effect_id]
    return len(effects) < before


def has_effect(emp: dict, effect_id: str) -> bool:
    return any(e.get("id") == effect_id for e in emp.get("effects", []))


def suppress_effect(emp: dict, effect_id: str) -> bool:
    for eff in emp.get("effects", []):
        if eff.get("id") == effect_id and not eff.get("suppressed"):
            eff["suppressed"] = True
            return True
    return False


def tick_morning_effects(emp: dict, rng: random.Random) -> list[str]:
    """Apply daily energy percentage drain for active unsuppressed effects and return notices."""
    notices: list[str] = []
    for eff in emp.get("effects", []):
        if eff.get("suppressed"):
            continue
        pct_range = eff.get("daily_energy_pct_range")
        if not pct_range or len(pct_range) != 2:
            continue
        pct = rng.uniform(float(pct_range[0]), float(pct_range[1]))
        drop = round(emp["energy"] * pct, 3)
        emp["energy"] = clamp_energy(max(0.12, emp["energy"] - drop))
        feel = eff.get("feel_text") or f"{eff.get('label', '状态')}让你今天整个人发沉"
        notices.append(f"{feel}。")
    return notices


def sleep_recovery_multiplier(emp: dict) -> float:
    mult = 1.0
    for eff in emp.get("effects", []):
        if eff.get("suppressed"):
            continue
        mult *= float(eff.get("sleep_mult", 1.0))
    return mult


def advance_effects_day(emp: dict) -> None:
    """Decrement remaining days at end of day and drop expired effects."""
    kept: list[dict] = []
    for eff in emp.get("effects", []):
        left = int(eff.get("days_left", 1)) - 1
        if left > 0:
            eff["days_left"] = left
            eff["suppressed"] = False
            kept.append(eff)
    emp["effects"] = kept


def describe_effects(emp: dict) -> list[str]:
    notes: list[str] = []
    for eff in emp.get("effects", []):
        label = eff.get("label", eff.get("id", "状态"))
        if eff.get("suppressed"):
            notes.append(f"{label}（已用药压制，今日不再持续掉精力）")
        else:
            feel = eff.get("feel_text")
            notes.append(f"{label}：{feel}" if feel else label)
    return notes
