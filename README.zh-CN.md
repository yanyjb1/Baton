# Baton

[English](README.md) | 中文

Baton 是一个面向多智能体 LLM 社会学与行为实验的声明式状态机引擎。

你不需要为每个实验都手写一套 Python 调度循环，只需要用 YAML 总谱（`.score.yml`）把状态、关系图、提示词模板、带类型的动作和可开关插件写清楚。Baton 会通过标准输入/输出的换行分隔 JSON（JSONL）协议来执行这份总谱，把“实验规则”和“模型调用、API 重试、并发调度”彻底拆开。

## 为什么做 Baton

很多基于 LLM 的社会实验底层结构其实高度相似：离散回合、角色私有状态与全局状态、有向关系图、消息传递、投票或资源分配、以及定时探针；真正不同的往往只是某几个社会机制（比如开不开评论、点赞、拉黑、惩罚）。

每次都用命令式代码重写一遍，既难读，也难在对照实验之间做清晰 diff，还容易把状态改出隐蔽 bug。Baton 解决的是这个问题：

- 声明式 YAML 总谱：把角色状态、关系图、静态数据、模板、动作、流程、大纲分区写清楚。
- 插件叠加做对照实验：通过 `--enable plugin_a,plugin_b` 开关机制，不用复制粘贴整份基础实验。
- 三套可互换的关键字风格：中文（`zh`）、普通英文（`en`）、乐谱/中二英文（`score`），可用 `baton fmt --to zh|en|score` 一键原地转换。
- 静态校验与类型化槽位：在真正调 LLM 之前，提前抓出未定义路径、非法算子调用、除零和类型不匹配。
- 无 LLM 演练模式：`baton rehearsal` 在内存里用合成回复或 JSONL 剧本跑完整流程，顺便检查存档序列化、未匹配行和缺漏必填动作。
- 与模型层解耦：Baton 只负责吐出 `wake`、`retry`、`say`、`probe`、`next_round`、`log`、`stop` 这些协议帧，可以对接任何兼容的调度器（比如 MyPi Orchestra）。

## 适用范围

Baton 适合“面向 LLM、非即时并发、不要求具身感知”的实验，例如重复博弈、公共品博弈、从众与信息瀑布、观点极化、谣言传播、角色扮演职场模拟等。

不太适合的场景：
- 依赖实时抢话、毫秒级反应时或微表情/眼神等非语言线索的实验。
- 依赖连续二维/三维空间几何与物理碰撞的模拟。
- 成千上万个纯规则个体的数值模拟（这种用 Mesa 或 NetLogo 更快更省钱，没必要走 LLM）。

## 环境要求

- Rust 工具链（`cargo`，Rust 2021 edition）

## 安装

```bash
git clone https://github.com/yanyjb1/Baton.git
cd Baton
cargo build --release
```

编译后的可执行文件位于 `target/release/baton`。平时也可以直接用 `cargo run -- <命令>` 运行。

## 快速上手

检查一份总谱，并查看推导出来的变量类型：

```bash
cargo run -- check experiments/Polarization/polarization.score.yml --enable comments,like,block
cargo run -- check experiments/Polarization/polarization.score.yml --enable comments,like,block --types
```

不调用 LLM，在内存里彩排一遍：

```bash
cargo run -- rehearsal experiments/Probation/week7.score.yml --enable menstruation,upward_social,shop --roles 6 --rounds 7
```

想看每一步发出的协议帧和日志，可以加上 `--verbose`；想跑固定回复剧本，可以加上 `--script path/to/replies.jsonl`。

格式化总谱并顺手切换关键字风格：

```bash
cargo run -- fmt experiments/Polarization/polarization.score.yml --to en
```

从调度器配置（`*.orch.yml` 或 `*.orchestrator.yml`）生成一份起步用的 `.score.yml`，自动带出 `max_rounds`、`matrix` 参数默认值和公共 `role` 字段：

```bash
cargo run -- init path/to/experiment.orch.yml
```

## 命令行参考

```text
baton init <file.orch.yml|file.orchestrator.yml> [--force]
baton check <file.score.yml> [--enable <plugin>]... [--types]
baton play <file.score.yml> [--enable <plugin>]...
baton fmt <file.score.yml> [--to zh|en|score]
baton rehearsal <file.score.yml> [--enable <plugin>]... [--roles N] [--rounds N] [--seed N] [--max-steps N] [--param k=v]... [--script file.jsonl] [--verbose]
baton explain [--zh|--en|--score]
```

说明：
- `--enable` 支持重复传参，也支持逗号分隔（例如 `--enable comments,like,block`）。
- `--max-steps` 用于覆盖演练的防死循环挂起步数上限；不传时默认取 `max(500, rounds * 20)`。
- `baton explain` 会生成对应风格的关键字与语法速查文件。

## 总谱分区

一份 Baton 总谱按职责分成下面这些顶层分区：

| 分区（`zh` / `en` / `score`） | 用途 |
| --- | --- |
| `引入` / `imports` / `imports` | 把大总谱或长文案拆分到外部 `.score.yml` 文件 |
| `参数` / `params` / `params` | 声明实验参数及默认值（例如来自 `matrix`） |
| `角色` / `role` / `voice` | 每个角色私有的状态变量 |
| `回合` / `round` / `bar` | 每回合重置或更新的回合变量 |
| `关系` / `relations` / `chord` | 有向关系图（例如关注、拉黑） |
| `物` / `props` / `props` | 全局集合与静态查表数据 |
| `模板` / `templates` / `sheet` | 可复用的提示词模板 |
| `动作` / `actions` / `cue` | 动作格式（支持 `:int`、`:float`、`:bool` 槽位，默认文本）与状态结算 |
| `流程` / `procedures` / `phrase` | 可复用的子流程 |
| `大纲` / `outline` / `movement` | 实验主循环 |
| `插件` / `plugins` / `interludes` | 用于对照实验的可开关机制补丁 |

动作槽位会在解析时检查基础值类型（比如 `BET {{amount:int}}`），格式不对直接判未匹配，不会默默乱转。

## 内置示例实验

- `experiments/Polarization/`
  - `polarization.score.yml`：中文极化实验基础版，带 `comments`、`like`、`block` 三个可开关插件。
  - `polarization_en.score.yml`：全功能英文模型交互版。
- `experiments/Probation/`
  - `week7.score.yml`：7 天职场模拟实验，文本和员工数据拆分在 `employees.score.yml`、`texts_week7.score.yml`，带 `menstruation`、`upward_social`、`shop` 三个可开关插件。

## 协议对接

`baton play <file.score.yml> [--enable ...]` 会把 Baton 作为状态机通过 stdin/stdout 跑起来，输出以下 JSONL 协议帧：

- `wake`：唤醒一组角色并等待回复文本。
- `retry`：出现未匹配动作或缺漏必填动作时，单独重问某个角色。
- `say`：向角色发送消息或提示，不做动作解析。
- `probe`：让宿主记录或评估一次观测/探针。
- `next_round`：推进回合计数。
- `log`：输出结构化日志（`round_summary`、`unmatched`、`missing_required` 及实验自定义日志）。
- `stop`：正常结束实验。

## 演练剧本格式

需要确定性调试时，可以给 `baton rehearsal --script replies.jsonl` 传入每行一个 JSON 对象的剧本：

```jsonl
{"round": 1, "role": "r1", "reply": "POST: 你好世界"}
{"round": 1, "role": "r2", "kind": "retry", "reply": "PASS"}
```

某一步没有匹配到剧本行时，Baton 会自动回退成满足必填动作格式的合成回复。

## 开源协议

本项目基于 [Apache License 2.0](LICENSE) 发布。

## 参与贡献

欢迎提 Issue 和 PR。提交改动前，请先对 `experiments/` 下受影响的总谱跑一遍 `baton check` 和 `baton rehearsal`。
