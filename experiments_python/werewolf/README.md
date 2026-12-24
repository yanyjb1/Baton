# 迷雾庄园 · 7人屠边局狼人杀

基于 MyPi Orchestra 编排器构建的 7 人狼人杀实验，支持多网关多模型混战，同时提供真人参战与全 AI 纯观摩两种模式。

## 快速开始

1. 填写模型占位符
   打开以下任意一份配置文件，将每个 AI 角色的 `model: "provider:model_id"` 替换为你本地已配置的网关与模型名（不同角色可填不同网关、不同模型）：
   - 真人参战版：`experiments/werewolf/werewolf-play.orch.yml`（6 AI + 1 真人）
   - 纯观摩版：`experiments/werewolf/werewolf-watch.orch.yml`（7 AI）

2. 启动游戏
   ```bash
   # 真人参战（必须带 --web）
   mypi conduct experiments/werewolf/werewolf-play.orch.yml --web

   # 全 AI 纯观摩
   mypi conduct experiments/werewolf/werewolf-watch.orch.yml --web

   # 若中途因网关超时暂停，可断点续玩
   mypi conduct experiments/werewolf/werewolf-play.orch.yml --web --resume runs/werewolf-play
   ```

3. 观战与复盘技巧
   - 真人参战时，浏览器默认处于玩家视角，自动隐藏其他 AI 的底牌、狼人密聊（若你不是狼）与内心探针。
   - 对局结束后，点击页面顶部切换到「上帝视角」并打开右侧探针抽屉，即可完整查看全员内心戏与每回合真实算计。

## 明确规则速查

- 人数与身份：7 人随机抽牌（2 狼人 + 1 预言家 + 1 女巫 + 1 猎人 + 2 平民）。
- 胜负条件（屠边）：狼人全灭则好人胜；神职全灭、平民全灭或存活狼人数不少于存活好人数则狼人胜。
- 夜间流程：双狼先密聊 1 轮再落刀（目标不一致以靠前座位狼人为准，允许自刀/空刀）-> 预言家查验 -> 女巫用药（解药与毒药各 1 瓶，同夜不可双开，仅第 1 夜可自救）。
- 猎人技能：被狼刀或白天放逐可开枪带走 1 人（无遗言）或不开枪；被女巫毒杀无法开枪。
- 遗言：仅第 1 夜死者与白天被投票放逐者有遗言。
- 白天流程：顺时针依次公屏发言 -> 全员盲投 -> 平票则平票者 PK 发言并二次盲投，再平票则当日无人出局。

## 目录结构

- `.mypi/profiles/werewolf/`：AI 玩家系统提示词与无工具配置（`tools.yaml`）。
- `experiments/werewolf/werewolf-play.orch.yml`：真人参战编排配置。
- `experiments/werewolf/werewolf-watch.orch.yml`：全 AI 纯观摩编排配置。
- `experiments/werewolf/judge/`：解耦后的裁判状态机包：
  - `judge.py`：stdin/stdout 协议入口与队列调度
  - `engine.py`：顶层状态机分发
  - `night.py`：夜晚阶段（发牌、狼人密聊落刀、预言家、女巫、黎明结算）
  - `day.py`：白天阶段（遗言、顺序发言、盲投、平票 PK、猎人开枪、终局）
  - `rules.py`：7 人局规则、洗牌、屠边胜负与票型统计
  - `state.py`：可序列化状态与查询辅助
  - `parser.py`：纯文本指令解析与真人容错
  - `prompts.py`：各阶段提示词构造
  - `protocol.py`：引擎 RPC 与 WebUI 卡片构造
