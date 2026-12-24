# judge — 7-day probation experiment state machine

This package owns the deterministic simulation: it turns model replies into state transitions and produces the next prompts. It does not talk to any model directly; the conduct harness feeds replies in and reads wake events out.

## Layering (imports only point downward)

1. `settings` / `catalog` / `scenarios` — pure data: numeric knobs, the roster, daily tasks and incidents.
2. `parser` — turns natural-language replies into structured commands; `core.state` builds the initial dict.
3. `rules` — small pure rules: energy crisis, task-quality roll, skill growth.
4. `flow` — the state machine: day/work/evening/night phases, work and night settlement, dialogue routing, final judgment, and the `step` pulse.
5. `text` — every user-facing string. `text.T` is the active locale bundle; `text.events` is language-neutral.

## Localization seam

All copy lives under `text/zh/` split by domain (`prompts`, `format`, `feedback`, `settlement`, `night`, `crisis`, `treats`, `phases`, `reports`). To add a language, copy `text/zh` to `text/<lang>`, translate its strings, and point `text/__init__.py` at the new package.

The one boundary that is not pure copy: `parser` matches the Chinese command keywords that the prompts teach the model to emit. A translated locale must keep those keywords in sync with its own prompts, or teach a keyword set and adjust `parser` alongside it.

## Tools

1. `tools/simulate.py [trials] [seed]` — drives the machine with uniformly random valid replies and prints the sudden-death probability. No model, no cost.
2. `probe_test.py` — hard-coded regression over the full 7 days, skill levels, day-7 showcase, and consecutive-night streaks.
3. `status.py` — read a finished run directory to print per-branch progress (model + seed).
