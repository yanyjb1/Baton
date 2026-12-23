# baton

A declarative, statically-reviewable state-machine engine that drives multi-agent social
simulations as an `orchestra` judge. A `.score.yml` score defines roles, relations, objects,
templates, actions, segments, and flow directly in YAML so researchers can review experiment
rules without reading Python glue code.

## Wire it into an experiment

In any `.orch.yml`, point `judge` at a score:

```yaml
judge: "baton play path/to/experiment.score.yml"
```

The engine speaks the orchestra judge protocol over stdin/stdout JSONL (`start` / `load` /
`result` / `end` in; `wake` / `probe` / `log` / `next_round` / `stop` out). Full checkpoint
state is emitted only at suspension points (`wake` / `probe` / `next_round` / `stop`).

## Subcommands

- `baton check <score.yml> [--enable <plugin>]...`: static validation (`流程.主流程`, dangling
  `{{动作.X}}`, unclosed template blocks, unknown segments, segment recursion, bad comparison ops).
- `baton play <score.yml> [--enable <plugin>]...`: run as a judge.

## Plugins

Plugins are statically merged before validation and execution:

```yaml
plugin:
  shop:
    物:
      商品:
        红糖姜茶: { 价格: 22 }
    动作:
      买药:
        格式: "买药：{{药名}}"
        执行: []
    模板:
      晚间反思:
        正文: "\n{{动作.买药}}"
```

Lookup checks `<score_dir>/plugins/<name>.score.yml` first, then falls back to `<name>` as a path.
New entries under `role`/`round`/`关系`/`物` must not collide with existing names; existing
`模板`/`动作.执行`/`乐段`/`流程` entries append to the end.

## Minimal language surface

1. Static data: `role` / `round` / `关系` / `物`.
2. Functions: `模板` / `动作` (supports `必填: true`, logged as `missing_required`) / `乐段`.
3. Flow: `流程`.

Steps (18 generic keywords): `设`, `加`, `减`, `乘`, `除`, `取模`, `加入`, `移除`, `新建`, `如果`,
`重复`, `遍历`, `调用`, `记录`, `唤醒`, `探针`, `推进回合`, `结束`.

Built-in pure operators: `加`, `减`, `乘`, `除`, `取模`, `限制范围`, `概率`, `随机小数`, `随机整数`,
`选一个`, `洗牌`, `计数`, `取前`, `排序`, `包含`, `差集`, `拼接`, `取整`, `按比例分配`.
Relation graph operators (`src/exec/graph.rs`):
- Query: `反向` (who points to node), `双向` (mutual links), `共同连接` (shared targets), `几步可达` (reachable within k steps)
- Measure: `连出数`, `连入数`, `最短距离` (-1 if unreachable)
- Transform: `变双向` (make edges mutual), `反转` (reverse edge direction), `合并关系` (union), `共同关系` (intersection), `减去关系` (difference), `随机重连` (rewire edges with probability p)
- Edge rule: `按概率连边(sources, targets, p)`
Query helpers: `筛选(base, k = v, ...)` and `反向(关系.<name>, target)`.

Each role's raw latest reply is kept in `roles.[name].最新` for free-text fallback. Wake targets
settle in role-declaration order (not lexical name order). No hidden magic keys (`_关注`, ...):
graph edges live in `关系.<name>[role]` and are edited via `加入` / `移除`.

## Examples

- `examples/dinner.score.yml` — minimal meal downgrade + drink demo.
- `examples/polarization.score.yml` — polarization replication expressed with native primitives.
