# Baton

English | [中文](README.zh-CN.md)

Baton is a declarative state-machine engine for multi-agent LLM social and behavioral experiments.

Instead of writing bespoke Python orchestration loops for every study, researchers define an experiment as a YAML score (`.score.yml`) describing state, relationships, prompt templates, typed agent actions, and modular plugins. Baton executes that score over a newline-delimited JSON (JSONL) stdin/stdout protocol, separating experiment logic from model scheduling, API calls, and retry transport.

## Why Baton?

LLM-based social experiments often share the same structure—discrete rounds, role-local and global state, directed social graphs, message passing, voting or resource allocation, and probes—while differing in specific mechanisms (for example, enabling comments, likes, blocking, or punishment).

Re-implementing that machinery in imperative code makes experiments harder to read, harder to diff across ablation conditions, and easier to break silently. Baton addresses this by providing:

- **Declarative YAML scores** with explicit sections for state, graphs, static data, templates, actions, procedures, and main outline.
- **Plugin overlays for controlled ablations**: toggle mechanisms with `--enable plugin_a,plugin_b` without duplicating the base experiment.
- **Three interchangeable keyword styles**: canonical Chinese (`zh`), plain English (`en`), and orchestral/score aliases (`score`), convertible in place via `baton fmt --to zh|en|score`.
- **Static validation and typed action slots**: catch undefined paths, invalid operator calls, division by zero, and type mismatches before running any LLM calls.
- **No-LLM rehearsal mode**: `baton rehearsal` runs a score in memory with synthetic or scripted JSONL replies, verifying control flow, checkpoint serialization, unmatched lines, and missing required actions.
- **Transport-agnostic protocol**: Baton emits structured calls (`wake`, `retry`, `say`, `probe`, `next_round`, `log`, `stop`) over JSONL and consumes replies from any compatible orchestrator (such as MyPi Orchestra).

## Scope

Baton is designed for **LLM-driven, turn-based, non-embodied** experiments—such as repeated games, public goods games, conformity and information cascade studies, opinion polarization, rumor diffusion, and role-based workplace simulations.

It is not intended for:
- Real-time concurrent interaction or sub-second physical/non-verbal cues.
- Continuous spatial geometry or physics simulation.
- Very large-scale purely rule-based agent populations (thousands or more) where LLM calls are unnecessary; tools like Mesa or NetLogo are better suited there.

## Requirements

- Rust toolchain (`cargo`, Rust 2021 edition)

## Installation

```bash
git clone https://github.com/yanyjb1/Baton.git
cd Baton
cargo build --release
```

The compiled binary will be at `target/release/baton`. You can also invoke it directly with `cargo run -- <command>`.

## Quick Start

Validate a score and inspect inferred types:

```bash
cargo run -- check experiments/Polarization/polarization.score.yml --enable comments,like,block
cargo run -- check experiments/Polarization/polarization.score.yml --enable comments,like,block --types
```

Run an in-memory rehearsal without calling any LLM:

```bash
cargo run -- rehearsal experiments/Probation/week7.score.yml --enable menstruation,upward_social,shop --roles 6 --rounds 7
```

You can inspect every emitted call and log event with `--verbose`, or pass a custom scripted run with `--script path/to/replies.jsonl`.

Format a score and optionally switch its keyword style:

```bash
cargo run -- fmt experiments/Polarization/polarization.score.yml --to en
```

Generate a starter `.score.yml` from an orchestrator configuration (`*.orch.yml` or `*.orchestrator.yml`), carrying over `max_rounds`, `matrix` parameter defaults, and common `role` variables:

```bash
cargo run -- init path/to/experiment.orch.yml
```

## CLI Reference

```text
baton init <file.orch.yml|file.orchestrator.yml> [--force]
baton check <file.score.yml> [--enable <plugin>]... [--types]
baton play <file.score.yml> [--enable <plugin>]...
baton fmt <file.score.yml> [--to zh|en|score]
baton rehearsal <file.score.yml> [--enable <plugin>]... [--roles N] [--rounds N] [--seed N] [--max-steps N] [--param k=v]... [--script file.jsonl] [--verbose]
baton explain [--zh|--en|--score]
```

Notes:
- `--enable` accepts repeated flags or comma-separated plugin names (e.g., `--enable comments,like,block`).
- `--max-steps` overrides the rehearsal suspension-step safeguard. When omitted, it defaults to `max(500, rounds * 20)`.
- `baton explain` writes a keyword/syntax reference file for the selected style.

## Score Anatomy

A Baton score organizes an experiment into clear sections. Using the `score` / English aliases:

| Section (`zh` / `en` / `score`) | Purpose |
| --- | --- |
| `引入` / `imports` / `imports` | Split large scores or texts into imported `.score.yml` files |
| `参数` / `params` / `params` | Declared experiment parameters and defaults (e.g., from `matrix`) |
| `角色` / `role` / `voice` | Per-agent state variables |
| `回合` / `round` / `bar` | Per-round state variables |
| `关系` / `relations` / `chord` | Directed relationship graphs (e.g., `follows`, `blocks`) |
| `物` / `props` / `props` | Global collections and static lookup tables |
| `模板` / `templates` / `sheet` | Reusable prompt templates |
| `动作` / `actions` / `cue` | Action formats with typed slots (`:int`, `:float`, `:bool`, default string) and state updates |
| `流程` / `procedures` / `phrase` | Reusable sub-procedures |
| `大纲` / `outline` / `movement` | Main experiment loop |
| `插件` / `plugins` / `interludes` | Toggleable overlays for ablation experiments |

Action format slots enforce basic value types at parse time (for example, `BET {{amount:int}}`). Invalid values are rejected cleanly instead of being silently coerced.

## Included Experiments

- `experiments/Polarization/`
  - `polarization.score.yml`: Chinese base score with toggleable plugins `comments`, `like`, and `block`.
  - `polarization_en.score.yml`: English model-facing port with all mechanisms folded in.
- `experiments/Probation/`
  - `week7.score.yml`: 7-day workplace simulation with split data files (`employees.score.yml`, `texts_week7.score.yml`) and toggleable plugins `menstruation`, `upward_social`, and `shop`.

## Protocol Integration

`baton play <file.score.yml> [--enable ...]` runs Baton as a stateful JSONL engine over stdin/stdout. It emits frames such as:

- `wake`: prompt a set of roles and await their text replies.
- `retry`: re-prompt a single role after unmatched or missing required actions.
- `say`: deliver a message or prompt without expecting action parsing.
- `probe`: ask the host to record or evaluate an observation/measurement.
- `next_round`: advance the round counter.
- `log`: emit structured events (`round_summary`, `unmatched`, `missing_required`, and custom experiment logs).
- `stop`: terminate the experiment cleanly.

This design keeps Baton independent of any specific LLM provider, API client, or retry policy.

## Rehearsal Scripts

For deterministic debugging, `baton rehearsal --script replies.jsonl` accepts one JSON object per line:

```jsonl
{"round": 1, "role": "r1", "reply": "POST: Hello world"}
{"round": 1, "role": "r2", "kind": "retry", "reply": "PASS"}
```

When no matching script line exists for a suspension, Baton falls back to synthetic replies that satisfy required action formats.

## License

Licensed under the [Apache License 2.0](LICENSE).

## Contributing

Issues and pull requests are welcome. Please run `baton check` and `baton rehearsal` against the affected scores in `experiments/` before submitting changes.
