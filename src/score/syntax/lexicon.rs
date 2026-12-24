// Single source of truth for every textual keyword: the three style spellings, the aliases,
// a one-line description, and classification flags. convert / check / explain all read this table.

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

    // True when `key` equals 中文, or any `|`-separated alias of the English / Score spellings.
    pub fn matches(&self, key: &str) -> bool {
        key == self.zh
            || self.en.split('|').any(|a| a == key)
            || self.score.split('|').any(|a| a == key)
    }
}

pub struct Category {
    pub title: &'static str,
    pub items: &'static [Keyword],
}

const fn kw(
    zh: &'static str,
    en: &'static str,
    score: &'static str,
    desc: &'static str,
) -> Keyword {
    Keyword {
        zh,
        en,
        score,
        desc,
        rng: false,
        op: None,
    }
}

const fn op_kw(
    zh: &'static str,
    en: &'static str,
    score: &'static str,
    desc: &'static str,
    op: OpId,
) -> Keyword {
    Keyword {
        zh,
        en,
        score,
        desc,
        rng: false,
        op: Some(op),
    }
}

const fn rng_op_kw(
    zh: &'static str,
    en: &'static str,
    score: &'static str,
    desc: &'static str,
    op: OpId,
) -> Keyword {
    Keyword {
        zh,
        en,
        score,
        desc,
        rng: true,
        op: Some(op),
    }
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
    kw("说明", "description", "description", "动作说明"),
    kw("别名", "aliases", "aliases", "动作关键字别名"),
    kw("必填", "required", "required", "动作是否必填"),
    kw("执行", "execute", "execute", "动作结算步骤"),
    kw("目标", "target", "target", "步骤目标路径"),
    kw("值", "value", "value", "值/字面量"),
    kw("算", "expr", "expr", "算式表达式"),
    kw("条件", "condition", "condition", "条件"),
    kw("那么", "then", "then", "如果分支步骤"),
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
    kw("发完清空", "clear", "clear", "唤醒后清空的路径"),
    kw("话术", "prompt", "prompt", "探针话术"),
    kw("延续", "carry", "carry", "推进回合时延续的字段"),
    kw("概率", "probability", "probability", "概率条件的概率值"),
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
        "选一个",
        "choose|pick",
        "choose|pick",
        "从列表随机取一个",
        OpId::Choose,
    ),
    rng_op_kw("洗牌", "shuffle", "shuffle", "随机打乱列表", OpId::Shuffle),
    op_kw("计数", "count", "count", "列表/映射长度", OpId::Count),
    op_kw("取前", "take", "take", "取前 n 个元素", OpId::Take),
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
    kw("roles", "roles", "roles", "全体角色集合"),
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

pub const TOP_KEYS_CAT: Category = Category {
    title: "顶层段落",
    items: TOP_KEYS,
};
pub const STEP_CAT: Category = Category {
    title: "步骤关键字",
    items: STEP_KEYS,
};
pub const FIELD_CAT: Category = Category {
    title: "步骤子字段",
    items: FIELD_KEYS,
};
pub const OPERATOR_CAT: Category = Category {
    title: "内置算子",
    items: OPERATORS,
};
pub const GRAPH_CAT: Category = Category {
    title: "关系图算子",
    items: GRAPH_OPS,
};
pub const QUERY_CAT: Category = Category {
    title: "表达式查询函数",
    items: QUERY_FUNCS,
};
pub const TAG_CAT: Category = Category {
    title: "模板块标签",
    items: TEMPLATE_TAGS,
};
pub const PREFIX_CAT: Category = Category {
    title: "模板前缀",
    items: TEMPLATE_PREFIXES,
};
pub const NAMESPACE_CAT: Category = Category {
    title: "路径命名空间",
    items: NAMESPACES,
};
pub const LITERAL_CAT: Category = Category {
    title: "字面量",
    items: LITERALS,
};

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
];

pub const ROLE_FIELD_CAT: Category = Category {
    title: "内置角色字段",
    items: ROLE_FIELDS,
};

pub const CATEGORIES: &[Category] = &[
    TOP_KEYS_CAT,
    STEP_CAT,
    FIELD_CAT,
    OPERATOR_CAT,
    GRAPH_CAT,
    QUERY_CAT,
    TAG_CAT,
    PREFIX_CAT,
    NAMESPACE_CAT,
    ROLE_FIELD_CAT,
    LITERAL_CAT,
];

// Step + sub-field combined table used by nested-line keyword conversion.
pub fn inner_keys() -> Vec<Keyword> {
    STEP_KEYS
        .iter()
        .chain(FIELD_KEYS.iter())
        .map(|k| Keyword {
            zh: k.zh,
            en: k.en,
            score: k.score,
            desc: k.desc,
            rng: k.rng,
            op: k.op,
        })
        .collect()
}

pub fn is_rng_op(name: &str) -> bool {
    OPERATORS
        .iter()
        .chain(GRAPH_OPS.iter())
        .any(|k| k.rng && k.matches(name))
}

// Resolve a spelled operator name (any style alias) to its stable `OpId`.
pub fn resolve_role_field(key: &str) -> Option<&'static str> {
    match key {
        "名" | "name" | "part" => Some("name"),
        "组" | "group" | "section" => Some("group"),
        "显示" | "label" | "mark" => Some("label"),
        "最新" | "latest" | "echo" => Some("最新"),
        _ => None,
    }
}

pub fn resolve_op(name: &str) -> Option<OpId> {
    OPERATORS
        .iter()
        .chain(GRAPH_OPS.iter())
        .chain(QUERY_FUNCS.iter())
        .find(|k| k.matches(name))
        .and_then(|k| k.op)
}
