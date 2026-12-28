// Typed Score / Step AST and its single YAML parse entry (`ScoreDoc::parse_yaml`).
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::score::syntax::expr::{parse_call, parse_expr, parse_specs, split_assign, CallArg, Expr};
use crate::score::syntax::lexicon::{current_style, FIELD_KEYS, STEP_KEYS, TOP_KEYS};
use crate::score::syntax::path::Path;
use crate::score::syntax::template::{DataVal, Node, Template};

// Either a full score file or a plugin file (`插件` / `plugin` / `interlude`).
#[derive(Debug, Clone)]
pub enum ScoreDoc {
    Score(Score),
    Plugin(BTreeMap<String, Score>),
}

impl ScoreDoc {
    pub fn parse_yaml(input: &str) -> anyhow::Result<Self> {
        let raw: serde_yaml::Value = serde_yaml::from_str(input)?;
        let is_plugin = raw.as_mapping().is_some_and(|m| {
            m.keys().any(|k| {
                k.as_str()
                    .is_some_and(|s| TOP_KEYS.iter().any(|kw| kw.zh == "插件" && kw.matches(s)))
            })
        });
        if is_plugin {
            let file: PluginFile = serde_yaml::from_value(raw)?;
            Ok(ScoreDoc::Plugin(file.plugin))
        } else {
            Ok(ScoreDoc::Score(serde_yaml::from_value(raw)?))
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct PluginFile {
    #[serde(alias = "插件", alias = "interlude")]
    plugin: BTreeMap<String, Score>,
}

// Top-level `.score.yml` (and plugin patch) specification: static data, functions, and flow.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Score {
    #[serde(default, rename = "引入", alias = "import", alias = "excerpt", skip_serializing_if = "Vec::is_empty")]
    pub imports: Vec<String>,
    #[serde(default, rename = "参数", alias = "params", skip_serializing_if = "BTreeMap::is_empty")]
    pub params: BTreeMap<String, Value>,
    #[serde(default, rename = "角色", alias = "role", alias = "voice", skip_serializing_if = "BTreeMap::is_empty")]
    pub role: BTreeMap<String, Value>,
    #[serde(default, rename = "回合", alias = "round", alias = "bar", skip_serializing_if = "BTreeMap::is_empty")]
    pub round: BTreeMap<String, Value>,
    #[serde(default, rename = "关系", alias = "relation", alias = "chord", skip_serializing_if = "BTreeMap::is_empty")]
    pub relations: BTreeMap<String, Value>,
    #[serde(default, rename = "物", alias = "object", alias = "props", skip_serializing_if = "BTreeMap::is_empty")]
    pub objects: BTreeMap<String, Value>,
    #[serde(default, rename = "模板", alias = "template", alias = "sheet", skip_serializing_if = "BTreeMap::is_empty")]
    pub templates: BTreeMap<String, TemplateSpec>,
    #[serde(default, rename = "函数", alias = "function", alias = "passage", skip_serializing_if = "BTreeMap::is_empty")]
    pub funcs: BTreeMap<String, FuncSpec>,
    #[serde(default, rename = "动作", alias = "action", alias = "cue", skip_serializing_if = "BTreeMap::is_empty")]
    pub actions: BTreeMap<String, ActionSpec>,
    #[serde(default, rename = "流程", alias = "flow", alias = "phrase", skip_serializing_if = "BTreeMap::is_empty")]
    pub segments: BTreeMap<String, Vec<Step>>,
    #[serde(default, rename = "大纲", alias = "outline", alias = "movement", skip_serializing_if = "Vec::is_empty")]
    pub outline: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateSpec {
    #[serde(default, alias = "params", skip_serializing_if = "Vec::is_empty")]
    pub 参数: Vec<String>,
    #[serde(alias = "lyric")]
    pub 唱词: Template,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FuncSpec {
    #[serde(default, alias = "params", skip_serializing_if = "Vec::is_empty")]
    pub 参数: Vec<String>,
    #[serde(default, alias = "steps", skip_serializing_if = "Vec::is_empty")]
    pub 步骤: Vec<Step>,
    #[serde(default, alias = "return", skip_serializing_if = "Option::is_none")]
    pub 返回: Option<Expr>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionSpec {
    #[serde(default, alias = "format", skip_serializing_if = "String::is_empty")]
    pub 格式: String,
    #[serde(default, alias = "description", skip_serializing_if = "Template::is_empty")]
    pub 说明: Template,
    #[serde(default, rename = "别名", alias = "aliases", skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default, alias = "required", skip_serializing_if = "std::ops::Not::not")]
    pub 必填: bool,
    #[serde(default, alias = "execute", skip_serializing_if = "Vec::is_empty")]
    pub 执行: Vec<Step>,
}

#[derive(Debug, Clone)]
pub enum CallTarget {
    Segment(String),
    Func { name: String, args: Vec<CallArg> },
}

impl Serialize for CallTarget {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            CallTarget::Segment(name) => s.serialize_str(name),
            CallTarget::Func { name, args } => Expr::Call {
                name: name.clone(),
                args: args.clone(),
            }
            .serialize(s),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Step {
    设(SetStep),
    加入(PushStep),
    移除(RemoveStep),
    新建(NewRecordStep),
    如果(IfStep),
    重复(RepeatStep),
    遍历(EachStep),
    抽卡(DrawStep),
    调用(CallTarget),
    记录(DataVal),
    唤醒(WakeStep),
    说(SayStep),
    探针(ProbeStep),
    推进回合(Option<NextRoundSpec>),
    重问(RetryStep),
    结束(Option<bool>),
}

impl Serialize for Step {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(None)?;
        match self {
            Step::设(x) => {
                let st = current_style();
                let lhs: Vec<String> = x.目标.iter().map(|p| p.fmt_style(st)).collect();
                m.serialize_entry("设", &format!("{} = {}", lhs.join(", "), x.表达式.fmt_style(st)))?;
            }
            Step::加入(x) => m.serialize_entry("加入", x)?,
            Step::移除(x) => m.serialize_entry("移除", x)?,
            Step::新建(x) => m.serialize_entry("新建", x)?,
            Step::如果(x) => {
                m.serialize_entry("如果", &x.条件)?;
                m.serialize_entry("那么", &x.那么)?;
                if !x.否则如果.is_empty() {
                    m.serialize_entry("否则如果", &x.否则如果)?;
                }
                if !x.否则.is_empty() {
                    m.serialize_entry("否则", &x.否则)?;
                }
            }
            Step::重复(x) => m.serialize_entry("重复", x)?,
            Step::遍历(x) => m.serialize_entry("遍历", x)?,
            Step::抽卡(x) => {
                let st = current_style();
                let head = match &x.记为 {
                    Some(b) => format!("{b} in {}", x.来源.fmt_style(st)),
                    None => x.来源.fmt_style(st),
                };
                m.serialize_entry("抽卡", &head)?;
                if let Some(cnt) = &x.数量 {
                    m.serialize_entry("数量", cnt)?;
                }
                if !x.选中.is_empty() {
                    m.serialize_entry("选中", &x.选中)?;
                }
                if !x.未中.is_empty() {
                    m.serialize_entry("未中", &x.未中)?;
                }
            }
            Step::调用(x) => m.serialize_entry("调用", x)?,
            Step::记录(x) => m.serialize_entry("记录", x)?,
            Step::唤醒(x) => m.serialize_entry("唤醒", x)?,
            Step::说(x) => m.serialize_entry("说", x)?,
            Step::探针(x) => m.serialize_entry("探针", x)?,
            Step::推进回合(x) => m.serialize_entry("推进回合", x)?,
            Step::重问(x) => m.serialize_entry("重问", x)?,
            Step::结束(x) => m.serialize_entry("结束", x)?,
        }
        m.end()
    }
}

impl<'de> Deserialize<'de> for Step {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = Value::deserialize(deserializer)?;
        let Some(obj) = raw.as_object() else {
            return Err(serde::de::Error::custom("步骤必须是映射（例如 { 设: ... }）"));
        };
        let (k, v, zh) = obj
            .iter()
            .find_map(|(k, v)| step_kw(k).map(|zh| (k, v, zh)))
            .ok_or_else(|| serde::de::Error::custom("步骤缺少动作关键字"))?;
        if !matches!(zh, "如果" | "抽卡") && obj.len() != 1 {
            return Err(serde::de::Error::custom(format!("步骤 `{k}` 不能包含多余键")));
        }
        let err = |e: serde_json::Error| serde::de::Error::custom(format!("步骤 `{k}` 格式错误: {e}"));
        let msg = |e: String| serde::de::Error::custom(format!("步骤 `{k}`: {e}"));
        match zh {
            "设" => {
                let s = v.as_str().ok_or_else(|| serde::de::Error::custom("`设` 格式应为 `目标 = 表达式` 字符串"))?;
                let (lhs, rhs) = split_assign(s)
                    .ok_or_else(|| serde::de::Error::custom(format!("`设` 算式格式应为 `目标 = 表达式`: `{s}`")))?;
                let targets = parse_specs(lhs)
                    .into_iter()
                    .map(|t| Path::parse(&t))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(msg)?;
                Ok(Step::设(SetStep {
                    目标: targets,
                    表达式: parse_expr(rhs).map_err(msg)?,
                }))
            }
            "如果" => Ok(Step::如果(parse_if(obj).map_err(msg)?)),
            "抽卡" => Ok(Step::抽卡(parse_draw(obj).map_err(msg)?)),
            "遍历" => {
                let Some(map) = v.as_object().filter(|m| m.len() == 1) else {
                    return Err(serde::de::Error::custom("`遍历` 格式应为 `{ 变量 in 来源: [步骤...] }`"));
                };
                let (header, body) = map.iter().next().unwrap();
                let Some((bind, src)) = header.split_once(" in ") else {
                    return Err(serde::de::Error::custom(format!("`遍历` 头缺少 ` in `: `{header}`")));
                };
                Ok(Step::遍历(EachStep {
                    来源: parse_expr(src.trim()).map_err(msg)?,
                    记为: Some(bind.trim().to_string()),
                    步骤: serde_json::from_value(body.clone()).map_err(err)?,
                }))
            }
            "调用" => {
                let s = v.as_str().ok_or_else(|| serde::de::Error::custom("`调用` 必须是字符串"))?;
                Ok(Step::调用(match parse_call(s).map_err(msg)? {
                    Some((name, args)) => CallTarget::Func { name, args },
                    None => CallTarget::Segment(s.trim().to_string()),
                }))
            }
            "记录" => Ok(Step::记录(DataVal::from_json(v).map_err(msg)?)),
            "加入" => Ok(Step::加入(serde_json::from_value(v.clone()).map_err(err)?)),
            "移除" => Ok(Step::移除(serde_json::from_value(v.clone()).map_err(err)?)),
            "新建" => Ok(Step::新建(serde_json::from_value(v.clone()).map_err(err)?)),
            "重复" => Ok(Step::重复(serde_json::from_value(v.clone()).map_err(err)?)),
            "唤醒" => Ok(Step::唤醒(serde_json::from_value(v.clone()).map_err(err)?)),
            "说" => Ok(Step::说(serde_json::from_value(v.clone()).map_err(err)?)),
            "探针" => Ok(Step::探针(serde_json::from_value(v.clone()).map_err(err)?)),
            "推进回合" => Ok(Step::推进回合(serde_json::from_value(v.clone()).map_err(err)?)),
            "重问" => Ok(Step::重问(serde_json::from_value(v.clone()).map_err(err)?)),
            "结束" => Ok(Step::结束(serde_json::from_value(v.clone()).map_err(err)?)),
            _ => unreachable!("STEP_KEYS covers every step variant"),
        }
    }
}

fn step_kw(k: &str) -> Option<&'static str> {
    STEP_KEYS.iter().find(|kw| kw.matches(k)).map(|kw| kw.zh)
}

fn steps_of(v: &Value) -> Result<Vec<Step>, String> {
    serde_json::from_value(v.clone()).map_err(|e| e.to_string())
}

fn parse_if(map: &serde_json::Map<String, Value>) -> Result<IfStep, String> {
    let (mut cond, mut then, mut elif, mut else_) = (None, None, Vec::new(), Vec::new());
    for (k, v) in map {
        let zh = STEP_KEYS
            .iter()
            .chain(FIELD_KEYS.iter())
            .find(|kw| kw.matches(k))
            .map(|kw| kw.zh);
        match zh {
            Some("如果") => cond = Some(parse_expr(v.as_str().ok_or("`如果` 条件必须是字符串")?)?),
            Some("那么") => then = Some(steps_of(v)?),
            Some("否则") => else_ = steps_of(v)?,
            Some("否则如果") => {
                let arr = v.as_array().ok_or("`否则如果` 必须是列表")?;
                for item in arr {
                    let arm = item
                        .as_object()
                        .filter(|m| m.len() == 1)
                        .ok_or("`否则如果` 每项必须是单键映射 `{ \"<条件>\": [步骤...] }`")?;
                    let (c, body) = arm.iter().next().unwrap();
                    elif.push(ElseIfArm {
                        条件: parse_expr(c)?,
                        那么: steps_of(body)?,
                    });
                }
            }
            _ => return Err(format!("`如果` 不允许键 `{k}`")),
        }
    }
    Ok(IfStep {
        条件: cond.ok_or("`如果` 缺少条件表达式")?,
        那么: then.ok_or("`如果` 缺少 `那么`")?,
        否则如果: elif,
        否则: else_,
    })
}

fn parse_draw(map: &serde_json::Map<String, Value>) -> Result<DrawStep, String> {
    let (mut src, mut bind, mut count, mut picked, mut rest) =
        (None, None, None, Vec::new(), Vec::new());
    for (k, v) in map {
        let zh = STEP_KEYS
            .iter()
            .chain(FIELD_KEYS.iter())
            .find(|kw| kw.matches(k))
            .map(|kw| kw.zh);
        match zh {
            Some("抽卡") => {
                let s = v.as_str().ok_or("`抽卡` 来源必须是表达式字符串")?;
                if let Some((b, expr_s)) = s.split_once(" in ") {
                    bind = Some(b.trim().to_string());
                    src = Some(parse_expr(expr_s.trim())?);
                } else {
                    src = Some(parse_expr(s.trim())?);
                }
            }
            Some("数量") => {
                count = Some(match v {
                    Value::Number(n) => Expr::Num(n.as_f64().ok_or("`数量` 必须是有限数字")?),
                    Value::String(s) => parse_expr(s)?,
                    _ => return Err("`数量` 必须是数字或表达式字符串".to_string()),
                });
            }
            Some("选中") => picked = steps_of(v)?,
            Some("未中") => rest = steps_of(v)?,
            _ => return Err(format!("`抽卡` 不允许键 `{k}`")),
        }
    }
    if picked.is_empty() && rest.is_empty() {
        return Err("`抽卡` 至少需要提供 `选中` 或 `未中` 步骤".to_string());
    }
    Ok(DrawStep {
        来源: src.ok_or("`抽卡` 缺少来源表达式")?,
        记为: bind,
        数量: count,
        选中: picked,
        未中: rest,
    })
}

#[derive(Debug, Clone)]
pub struct SetStep {
    pub 目标: Vec<Path>,
    pub 表达式: Expr,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushStep {
    #[serde(alias = "target")]
    pub 目标: Path,
    #[serde(alias = "value")]
    pub 值: DataVal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveStep {
    #[serde(alias = "target")]
    pub 目标: Path,
    #[serde(default, alias = "value", skip_serializing_if = "Option::is_none")]
    pub 值: Option<DataVal>,
    #[serde(default, alias = "condition", skip_serializing_if = "Option::is_none")]
    pub 条件: Option<Expr>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewRecordStep {
    #[serde(alias = "collection")]
    pub 集合: String,
    #[serde(default, alias = "prefix", skip_serializing_if = "Option::is_none")]
    pub 前缀: Option<String>,
    #[serde(default, alias = "fields", skip_serializing_if = "BTreeMap::is_empty")]
    pub 字段: BTreeMap<String, DataVal>,
    #[serde(default, alias = "bind", skip_serializing_if = "Option::is_none")]
    pub 记为: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ElseIfArm {
    pub 条件: Expr,
    pub 那么: Vec<Step>,
}

impl Serialize for ElseIfArm {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(Some(1))?;
        m.serialize_entry(&self.条件.fmt_style(current_style()), &self.那么)?;
        m.end()
    }
}

#[derive(Debug, Clone)]
pub struct IfStep {
    pub 条件: Expr,
    pub 那么: Vec<Step>,
    pub 否则如果: Vec<ElseIfArm>,
    pub 否则: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepeatStep {
    #[serde(alias = "times")]
    pub 次数: Expr,
    #[serde(alias = "steps")]
    pub 步骤: Vec<Step>,
}

#[derive(Debug, Clone)]
pub struct EachStep {
    pub 来源: Expr,
    pub 记为: Option<String>,
    pub 步骤: Vec<Step>,
}

#[derive(Debug, Clone)]
pub struct DrawStep {
    pub 来源: Expr,
    pub 记为: Option<String>,
    pub 数量: Option<Expr>,
    pub 选中: Vec<Step>,
    pub 未中: Vec<Step>,
}

impl Serialize for EachStep {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(Some(1))?;
        let head = format!(
            "{} in {}",
            self.记为.as_deref().unwrap_or("项"),
            self.来源.fmt_style(current_style())
        );
        m.serialize_entry(&head, &self.步骤)?;
        m.end()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WakeStep {
    #[serde(alias = "targets")]
    pub 对象: Expr,
    #[serde(alias = "template", alias = "sheet")]
    pub 模板: String,
    #[serde(default, alias = "order", skip_serializing_if = "Vec::is_empty")]
    pub 结算顺序: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SayStep {
    #[serde(
        default = "default_all",
        alias = "to",
        alias = "targets",
        skip_serializing_if = "is_default_all"
    )]
    pub 对象: Template,
    #[serde(alias = "text", alias = "话术")]
    pub 内容: Template,
}

fn default_all() -> Template {
    Template(vec![Node::Text("all".to_string())])
}

fn is_default_all(t: &Template) -> bool {
    matches!(t.0.as_slice(), [Node::Text(s)] if s == "all")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeStep {
    #[serde(alias = "targets")]
    pub 对象: Expr,
    #[serde(alias = "prompt")]
    pub 话术: Template,
    #[serde(default = "default_one", alias = "times", skip_serializing_if = "is_one")]
    pub 次数: usize,
}

fn default_one() -> usize {
    1
}

fn is_one(n: &usize) -> bool {
    *n == 1
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NextRoundSpec {
    #[serde(default, alias = "carry", skip_serializing_if = "BTreeMap::is_empty")]
    pub 延续: BTreeMap<String, Expr>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetryStep {
    #[serde(alias = "role", alias = "voice")]
    pub 角色: Template,
}

impl Score {
    pub fn from_yaml_str(text: &str) -> anyhow::Result<Self> {
        Ok(serde_yaml::from_str(text)?)
    }

    pub fn section_map(&self, section: &str) -> Option<&BTreeMap<String, Value>> {
        match section {
            "角色" => Some(&self.role),
            "回合" => Some(&self.round),
            "物" => Some(&self.objects),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResetTrigger {
    Wake,
    Round,
    Read,
    Field {
        section: &'static str,
        field: String,
    },
}

pub fn field_default(v: &Value) -> &Value {
    parse_field_decl(v)
        .and_then(|d| d.ok())
        .map(|d| d.default)
        .unwrap_or(v)
}

pub fn field_range(v: &Value) -> Option<FieldRange> {
    parse_field_decl(v)?.ok()?.range
}

pub fn field_initial(v: &Value) -> Value {
    match parse_field_decl(v) {
        Some(Ok(decl)) => decl.initial(),
        _ => v.clone(),
    }
}

pub fn clamp_field(score: &Score, section: &str, field: &str, value: Value) -> Value {
    match score
        .section_map(section)
        .and_then(|m| m.get(field))
        .and_then(field_range)
    {
        Some(range) => range.clamp(&value),
        None => value,
    }
}

#[derive(Debug, Clone)]
pub struct FieldDecl<'a> {
    pub default: &'a Value,
    pub reset: Option<&'a str>,
    pub range: Option<FieldRange>,
}

impl FieldDecl<'_> {
    pub fn initial(&self) -> Value {
        match self.range {
            Some(r) => r.clamp(self.default),
            None => self.default.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldRange {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl FieldRange {
    pub fn clamp(&self, v: &Value) -> Value {
        let Some(n) = v.as_f64() else {
            return v.clone();
        };
        let mut x = n;
        if let Some(lo) = self.min {
            x = x.max(lo);
        }
        if let Some(hi) = self.max {
            x = x.min(hi);
        }
        if x == n {
            return v.clone();
        }
        if x.fract() == 0.0 && x >= i64::MIN as f64 && x <= i64::MAX as f64 {
            Value::from(x as i64)
        } else {
            Value::from(x)
        }
    }
}

const DECL_KEYS: [&str; 6] = ["默认", "default", "重置", "reset", "范围", "range"];

pub fn parse_field_decl(v: &Value) -> Option<Result<FieldDecl<'_>, String>> {
    let map = v.as_object()?;
    if !DECL_KEYS.iter().any(|k| map.contains_key(*k)) {
        return None;
    }
    for k in map.keys() {
        if !DECL_KEYS.contains(&k.as_str()) {
            return Some(Err(format!(
                "字段声明只能包含 `默认`、`重置`、`范围`，发现未知键 `{k}`"
            )));
        }
    }
    let pick = |zh: &str, en: &str| match (map.get(zh), map.get(en)) {
        (Some(_), Some(_)) => Err(format!("字段声明同时写了 `{zh}` 和 `{en}`")),
        (Some(v), _) | (_, Some(v)) => Ok(Some(v)),
        _ => Ok(None),
    };
    let parse = || -> Result<FieldDecl<'_>, String> {
        let default = pick("默认", "default")?.ok_or("字段声明缺少 `默认`")?;
        let reset = pick("重置", "reset")?
            .map(|v| v.as_str().ok_or("`重置` 必须是字符串"))
            .transpose()?;
        let range = pick("范围", "range")?.map(parse_field_range).transpose()?;
        Ok(FieldDecl { default, reset, range })
    };
    Some(parse())
}

fn parse_field_range(v: &Value) -> Result<FieldRange, String> {
    let arr = v
        .as_array()
        .filter(|a| a.len() == 2)
        .ok_or_else(|| "`范围` 必须是长度为 2 的数组 `[下限, 上限]`".to_string())?;
    let endpoint = |idx: usize, label: &str| match &arr[idx] {
        Value::Null => Ok(None),
        Value::Number(n) => n
            .as_f64()
            .map(Some)
            .ok_or_else(|| format!("`范围` {label}必须是有限数字或 null")),
        _ => Err(format!("`范围` {label}必须是数字或 null")),
    };
    let (min, max) = (endpoint(0, "下限")?, endpoint(1, "上限")?);
    if let (Some(lo), Some(hi)) = (min, max) {
        if lo > hi {
            return Err(format!("`范围` 下限 {lo} 不能大于上限 {hi}"));
        }
    }
    Ok(FieldRange { min, max })
}

pub fn parse_reset_trigger(on: &str) -> Option<ResetTrigger> {
    let trimmed = on.trim();
    if STEP_KEYS.iter().any(|k| k.zh == "唤醒" && k.matches(trimmed)) {
        return Some(ResetTrigger::Wake);
    }
    if STEP_KEYS.iter().any(|k| k.zh == "推进回合" && k.matches(trimmed)) {
        return Some(ResetTrigger::Round);
    }
    if crate::score::syntax::lexicon::RESET_TRIGGERS
        .iter()
        .any(|k| k.zh == "取用" && k.matches(trimmed))
    {
        return Some(ResetTrigger::Read);
    }
    let (ns, field) = trimmed.split_once('.')?;
    let field = field.trim();
    if field.is_empty() {
        return None;
    }
    let section = match crate::score::syntax::lexicon::namespace_root(ns.trim())? {
        s @ ("回合" | "物" | "角色") => s,
        _ => return None,
    };
    Some(ResetTrigger::Field {
        section,
        field: field.to_string(),
    })
}
