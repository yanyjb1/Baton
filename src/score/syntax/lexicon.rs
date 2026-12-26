// Single source of truth for every textual keyword: the three style spellings, the aliases,
// a one-line description, and classification flags. format / check / explain all read this table.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Zh,
    En,
    Score,
}

impl Style {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "zh" => Some(Style::Zh),
            "en" => Some(Style::En),
            "score" => Some(Style::Score),
            _ => None,
        }
    }
}

std::thread_local! {
    static ACTIVE_STYLE: std::cell::Cell<Style> = const { std::cell::Cell::new(Style::Zh) };
}

pub fn current_style() -> Style {
    ACTIVE_STYLE.with(|s| s.get())
}

pub fn with_style<R>(style: Style, f: impl FnOnce() -> R) -> R {
    ACTIVE_STYLE.with(|s| {
        let prev = s.replace(style);
        let out = f();
        s.set(prev);
        out
    })
}

// One registered keyword: its three style spellings, a one-line description, and flags. `op` links
// built-in operators to their `OpId`; non-operator keywords leave it `None`.
pub struct Keyword {
    pub zh: &'static str,
    pub en: &'static str,
    pub score: &'static str,
    pub desc: &'static str,
    pub rng: bool,
    pub op: Option<OpId>,
}

// Stable identity for every built-in operator, shared by the lexicon, type checker, and runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpId {
    // Pure operators (`OPERATORS`).
    Clamp,
    Max,
    Min,
    Chance,
    RandFloat,
    RandInt,
    Choose,
    Shuffle,
    Count,
    Take,
    TakeLast,
    Sort,
    Contains,
    Difference,
    Floor,
    Allocate,
    Concat,
    Default,
    ToInt,
    ToFloat,
    ToBool,
    Index,
    // Relation-graph operators (`GRAPH_OPS`).
    Reverse,
    Mutual,
    Common,
    Reachable,
    OutDegree,
    InDegree,
    Distance,
    Symmetrize,
    Transpose,
    Merge,
    Intersect,
    Subtract,
    Rewire,
    ConnectByProb,
    // Query functions (`QUERY_FUNCS`), evaluated with checkpoint access in the expression layer.
    Filter,
    Find,
    Exists,
}

impl Keyword {
    pub fn pick(&self, style: Style) -> &'static str {
        match style {
            Style::Zh => self.zh,
            Style::En => self.en,
            Style::Score => self.score,
        }
    }

    // Every accepted spelling of this keyword, splitting the `|`-joined alias strings.
    pub fn aliases(&self) -> impl Iterator<Item = &'static str> {
        [self.zh, self.en, self.score]
            .into_iter()
            .flat_map(|spelling| spelling.split('|'))
    }

    // True when `key` equals one of the three declared styles or any of their aliases.
    pub fn matches(&self, key: &str) -> bool {
        self.aliases().any(|alias| alias == key)
    }
}

pub struct Category {
    pub title: &'static str,
    pub items: &'static [Keyword],
}

const fn kw_with(
    zh: &'static str,
    en: &'static str,
    score: &'static str,
    desc: &'static str,
    rng: bool,
    op: Option<OpId>,
) -> Keyword {
    Keyword {
        zh,
        en,
        score,
        desc,
        rng,
        op,
    }
}

const fn kw(
    zh: &'static str,
    en: &'static str,
    score: &'static str,
    desc: &'static str,
) -> Keyword {
    kw_with(zh, en, score, desc, false, None)
}

const fn op_kw(
    zh: &'static str,
    en: &'static str,
    score: &'static str,
    desc: &'static str,
    op: OpId,
) -> Keyword {
    kw_with(zh, en, score, desc, false, Some(op))
}

const fn rng_op_kw(
    zh: &'static str,
    en: &'static str,
    score: &'static str,
    desc: &'static str,
    op: OpId,
) -> Keyword {
    kw_with(zh, en, score, desc, true, Some(op))
}

// Top-level sections of a `.score.yml`.
pub const TOP_KEYS: &[Keyword] = &[
    kw("引入", "import", "excerpt", "引入其它谱面文件"),
    kw(
        "参数",
        "params",
        "params",
        "外部传入参数默认值（来自 orch matrix）",
    ),
    kw("角色", "role", "voice", "角色静态属性模板"),
    kw("回合", "round", "bar", "回合级变量初值"),
    kw("关系", "relation", "chord", "有向关系图声明"),
    kw("物", "object", "props", "物件/记录集合"),
    kw("模板", "template", "sheet", "提示词模板"),
    kw("函数", "function", "passage", "可复用的内部函数"),
    kw("动作", "action", "cue", "动作契约（格式 + 结算步骤）"),
    kw("流程", "flow", "phrase", "可复用流程段"),
    kw("大纲", "outline", "movement", "主流程入口"),
    kw("插件", "plugin", "interlude", "插件扩展声明"),
];

// The 15 step keywords.
pub const STEP_KEYS: &[Keyword] = &[
    kw("设", "set", "set", "赋值或算式"),
    kw("加入", "add", "add", "向列表/关系追加"),
    kw("移除", "remove", "remove", "按值或条件移除"),
    kw("新建", "create", "create", "在 物.<集合> 下新建记录"),
    kw("如果", "if", "if", "条件分支"),
    kw("重复", "repeat", "repeat", "固定次数循环"),
    kw("遍历", "each", "each", "遍历来源集合"),
    kw("抽卡", "draw", "draw", "从候选列表随机抽取并分流执行"),
    kw("调用", "call", "call", "调用流程段"),
    kw("记录", "log", "log", "输出一条日志"),
    kw("唤醒", "wake", "downbeat", "唤醒角色并收集回复"),
    kw("说", "say", "recite", "向角色发言"),
    kw("探针", "probe", "listen", "向角色提问"),
    kw("推进回合", "next_round", "next_bar", "推进到下一回合"),
    kw("重问", "retry", "encore", "重问某角色并结算新回复"),
    kw("结束", "stop", "fine", "结束流程"),
];

// Step sub-fields.
pub const FIELD_KEYS: &[Keyword] = &[
    kw("参数", "params", "params", "模板参数名列表"),
    kw("唱词", "lyric", "lyric", "模板唱词"),
    kw("格式", "format", "format", "动作回复行格式"),
    kw("别名", "aliases", "aliases", "动作关键字别名"),
    kw("必填", "required", "required", "动作是否必填"),
    kw("执行", "execute", "execute", "动作结算步骤"),
    kw("目标", "target", "target", "步骤目标路径"),
    kw("值", "value", "value", "值/字面量"),
    kw("条件", "condition", "condition", "条件"),
    kw("那么", "then", "then", "如果分支步骤"),
    kw("否则如果", "elif", "elif", "否则如果分支列表"),
    kw("否则", "else", "else", "否则分支步骤"),
    kw("次数", "times", "times", "重复次数/探针次数"),
    kw("步骤", "steps", "steps", "子步骤列表"),
    kw("来源", "source", "source", "遍历来源"),
    kw("记为", "bind", "bind", "结果绑定到的变量名"),
    kw("集合", "collection", "collection", "新建记录的集合名"),
    kw("前缀", "prefix", "prefix", "记录 id 前缀"),
    kw("字段", "fields", "fields", "记录字段表"),
    kw("对象", "targets", "targets", "目标对象或来源"),
    kw("模板", "template", "sheet", "引用的模板名"),
    kw("内容", "text", "text", "发言内容"),
    kw("结算顺序", "order", "order", "动作结算顺序"),
    kw("话术", "prompt", "prompt", "探针话术"),
    kw("延续", "carry", "carry", "推进回合时延续的回合字段"),
    kw("返回", "return", "return", "函数返回表达式"),
    kw("说明", "description", "description", "动作说明"),
    kw("角色", "role", "voice", "重问目标角色"),
    kw("数量", "count", "count", "抽卡数量（默认 1）"),
    kw("选中", "picked", "picked", "抽卡中签元素的执行步骤"),
    kw("未中", "rest", "rest", "抽卡落选元素的执行步骤"),
];

// Built-in pure operators callable via `设.调用` or inline `函数(...)`.
pub const OPERATORS: &[Keyword] = &[
    op_kw("限制范围", "clamp", "clamp", "把数值夹到区间", OpId::Clamp),
    op_kw("最大", "max", "max", "取多个数字中的最大值", OpId::Max),
    op_kw("最小", "min", "min", "取多个数字中的最小值", OpId::Min),
    rng_op_kw("概率", "chance", "chance", "按概率返回真假", OpId::Chance),
    rng_op_kw(
        "随机小数",
        "rand_float",
        "rand_float",
        "区间内随机小数",
        OpId::RandFloat,
    ),
    rng_op_kw(
        "随机整数",
        "rand_int",
        "rand_int",
        "区间内随机整数",
        OpId::RandInt,
    ),
    rng_op_kw(
        "抽卡",
        "draw",
        "draw",
        "从列表随机抽取（默认 1 个，传数量时返回子列表）",
        OpId::Choose,
    ),
    rng_op_kw("洗牌", "shuffle", "shuffle", "随机打乱列表", OpId::Shuffle),
    op_kw("计数", "count", "count", "列表/映射长度", OpId::Count),
    op_kw("取前", "take", "take", "取前 n 个元素", OpId::Take),
    op_kw(
        "取后",
        "take_last",
        "take_last",
        "取后 n 个元素",
        OpId::TakeLast,
    ),
    op_kw("排序", "sort", "sort", "按字段排序", OpId::Sort),
    op_kw(
        "包含",
        "contains",
        "contains",
        "列表是否包含某值",
        OpId::Contains,
    ),
    op_kw(
        "差集",
        "difference",
        "difference",
        "列表差集",
        OpId::Difference,
    ),
    op_kw("取整", "floor", "floor", "向下取整", OpId::Floor),
    rng_op_kw(
        "按比例分配",
        "allocate",
        "allocate",
        "按权重随机分配名额",
        OpId::Allocate,
    ),
    op_kw(
        "拼接",
        "concat|join",
        "concat|join",
        "拼接为字符串",
        OpId::Concat,
    ),
    op_kw(
        "缺省",
        "default",
        "default",
        "值为 null 时回退到缺省值",
        OpId::Default,
    ),
    op_kw(
        "转整数",
        "to_int",
        "to_int",
        "显式解析为整数，失败返回 null",
        OpId::ToInt,
    ),
    op_kw(
        "转小数",
        "to_float",
        "to_float",
        "显式解析为小数，失败返回 null",
        OpId::ToFloat,
    ),
    op_kw(
        "转布尔",
        "to_bool",
        "to_bool",
        "显式解析为布尔，失败返回 null",
        OpId::ToBool,
    ),
    op_kw(
        "下标",
        "index",
        "index",
        "首个匹配元素的下标，找不到返回 -1",
        OpId::Index,
    ),
];

// Relationship-graph operators.
pub const GRAPH_OPS: &[Keyword] = &[
    op_kw(
        "反向",
        "reverse",
        "reverse",
        "指向某节点的节点集合",
        OpId::Reverse,
    ),
    op_kw("双向", "mutual", "mutual", "互相指向的节点", OpId::Mutual),
    op_kw(
        "共同连接",
        "common",
        "common",
        "共同的目标节点",
        OpId::Common,
    ),
    op_kw(
        "几步可达",
        "reachable",
        "reachable",
        "k 步内可达的节点",
        OpId::Reachable,
    ),
    op_kw(
        "连出数",
        "out_degree",
        "out_degree",
        "出度",
        OpId::OutDegree,
    ),
    op_kw("连入数", "in_degree", "in_degree", "入度", OpId::InDegree),
    op_kw(
        "最短距离",
        "distance",
        "distance",
        "有向最短距离，-1 表示不可达",
        OpId::Distance,
    ),
    op_kw(
        "变双向",
        "symmetrize",
        "symmetrize",
        "使边双向",
        OpId::Symmetrize,
    ),
    op_kw(
        "反转",
        "transpose",
        "transpose",
        "反转边方向",
        OpId::Transpose,
    ),
    op_kw("合并关系", "merge", "merge", "两图并集", OpId::Merge),
    op_kw(
        "共同关系",
        "intersect",
        "intersect",
        "两图交集",
        OpId::Intersect,
    ),
    op_kw(
        "减去关系",
        "subtract",
        "subtract",
        "两图差集",
        OpId::Subtract,
    ),
    rng_op_kw(
        "随机重连",
        "rewire",
        "rewire",
        "按概率把边改接到候选节点",
        OpId::Rewire,
    ),
    rng_op_kw(
        "按概率连边",
        "connect_by_prob",
        "connect_by_prob",
        "按概率在两集合间连边",
        OpId::ConnectByProb,
    ),
];

// Query functions available inside expressions.
pub const QUERY_FUNCS: &[Keyword] = &[
    op_kw(
        "筛选",
        "filter",
        "filter",
        "按条件筛选命名空间条目",
        OpId::Filter,
    ),
    op_kw("查找", "find", "find", "筛选后取第一个", OpId::Find),
    op_kw(
        "存在",
        "exists",
        "exists",
        "值是否存在（非空）",
        OpId::Exists,
    ),
];

// Template block tags (closing forms reuse the same word with a leading `/`).
pub const TEMPLATE_TAGS: &[Keyword] = &[
    kw(
        "如果",
        "if",
        "if",
        "模板内条件块起始，闭合写作 /如果 或 /if",
    ),
    kw(
        "遍历",
        "each",
        "each",
        "模板内循环块起始，闭合写作 /遍历 或 /each",
    ),
    kw("否则如果", "elif", "elif", "模板内否则如果分支"),
    kw("否则", "else", "else", "模板内否则分支"),
];

// Template tag prefixes that resolve to data.
pub const TEMPLATE_PREFIXES: &[Keyword] = &[
    kw("动作", "action", "cue", "{{动作.名}} 展开为动作菜单"),
    kw("模板", "template", "sheet", "{{模板.名(...)}} 展开为子模板"),
];

// Read-path namespace roots.
pub const NAMESPACES: &[Keyword] = &[
    kw(
        "回合",
        "round|bar|phase",
        "round|bar|phase",
        "回合变量命名空间",
    ),
    kw("角色", "role|voice|self", "role|voice|self", "当前角色属性"),
    kw("角色们|roles", "roles", "roles", "全体角色集合"),
    kw("物", "object|props", "object|props", "物件集合"),
    kw("关系", "relation|chord", "relation|chord", "关系图"),
    kw("matrix", "matrix", "matrix", "参数命名空间"),
    kw("orch", "orch", "orch", "orch 参数（orch.matrix 别名）"),
];

// Literal tokens understood in data positions and defaults.
pub const LITERALS: &[Keyword] = &[
    kw("是", "true", "true", "布尔真"),
    kw("否", "false", "false", "布尔假"),
    kw("all", "all", "all", "全部目标（说.对象 默认）"),
];

// Special field reset triggers beyond `唤醒` / `推进回合` / `<命名空间>.<字段>`.
pub const RESET_TRIGGERS: &[Keyword] = &[kw(
    "取用",
    "read",
    "read",
    "字段在模板渲染中被读取后自动重置为默认值",
)];

pub const ROLE_FIELDS: &[Keyword] = &[
    kw(
        "名|name",
        "name",
        "part",
        "角色 key（来自上游 roles，如 `员工_0`、`老板`）",
    ),
    kw(
        "组|group",
        "group",
        "section",
        "上游角色分组名（来自 roles[].group，如 `员工`、`老板`）",
    ),
    kw(
        "显示|label",
        "label",
        "mark",
        "角色展示名（来自 roles[].label，缺省回退为 name）",
    ),
    kw("最新", "latest", "echo", "该角色最近一次回复文本"),
    kw("动作", "actions", "cues", "该角色本轮/本阶段执行过的动作及参数"),
];

pub const CATEGORIES: &[Category] = &[
    Category {
        title: "顶层段落",
        items: TOP_KEYS,
    },
    Category {
        title: "步骤关键字",
        items: STEP_KEYS,
    },
    Category {
        title: "步骤子字段",
        items: FIELD_KEYS,
    },
    Category {
        title: "内置算子",
        items: OPERATORS,
    },
    Category {
        title: "关系图算子",
        items: GRAPH_OPS,
    },
    Category {
        title: "表达式查询函数",
        items: QUERY_FUNCS,
    },
    Category {
        title: "模板块标签",
        items: TEMPLATE_TAGS,
    },
    Category {
        title: "模板前缀",
        items: TEMPLATE_PREFIXES,
    },
    Category {
        title: "路径命名空间",
        items: NAMESPACES,
    },
    Category {
        title: "内置角色字段",
        items: ROLE_FIELDS,
    },
    Category {
        title: "字面量",
        items: LITERALS,
    },
    Category {
        title: "重置周期",
        items: RESET_TRIGGERS,
    },
];

pub fn is_rng_op(name: &str) -> bool {
    OPERATORS
        .iter()
        .chain(GRAPH_OPS.iter())
        .any(|k| k.rng && k.matches(name))
}

// Resolve any style spelling of a built-in role field to its canonical storage key.
pub fn resolve_role_field(key: &str) -> Option<&'static str> {
    let k = ROLE_FIELDS.iter().find(|k| k.matches(key))?;
    Some(if k.zh.contains('|') { k.en } else { k.zh })
}

// Normalize a loop binding variable name: `角色`/`role`/`voice`/`self` binds the active `role`.
pub fn normalize_bind(name: &str) -> &str {
    if namespace_root(name) == Some("角色") {
        "role"
    } else {
        name
    }
}

// Canonical `zh` root for a leading path segment, or None for a local variable.
pub fn namespace_root(seg: &str) -> Option<&'static str> {
    NAMESPACES
        .iter()
        .find(|k| k.matches(seg))
        .map(|k| primary(k, Style::Zh))
}

pub fn resolve_op(name: &str) -> Option<OpId> {
    OPERATORS
        .iter()
        .chain(GRAPH_OPS.iter())
        .chain(QUERY_FUNCS.iter())
        .find(|k| k.matches(name))
        .and_then(|k| k.op)
}

// Primary spelling of a keyword in `style` (first alias before any `|`).
pub fn primary(k: &Keyword, style: Style) -> &'static str {
    let raw = k.pick(style);
    raw.split('|').next().unwrap_or(raw)
}

// Look up a keyword by its primary zh spelling and return its primary spelling in `style`.
pub fn kw_name<'a>(table: &[Keyword], zh: &'a str, style: Style) -> &'a str {
    table
        .iter()
        .find(|k| primary(k, Style::Zh) == zh)
        .map(|k| primary(k, style))
        .unwrap_or(zh)
}

// Rewrite a built-in operator or query function name to its canonical spelling in `style`.
pub fn format_op_name(name: &str, style: Style) -> Option<&'static str> {
    OPERATORS
        .iter()
        .chain(GRAPH_OPS.iter())
        .chain(QUERY_FUNCS.iter())
        .find(|k| k.matches(name))
        .map(|k| primary(k, style))
}
