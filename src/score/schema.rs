use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::score::syntax::expr::{parse_literal, split_args};

// Top-level `.score.yml` specification with three reviewable layers: static data, functions, and flow.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Score {
    #[serde(default, rename = "引入", alias = "import", alias = "excerpt")]
    pub imports: Vec<String>,

    #[serde(default, rename = "参数", alias = "params")]
    pub params: BTreeMap<String, Value>,

    #[serde(default, alias = "角色", alias = "voice")]
    pub role: BTreeMap<String, Value>,

    #[serde(default, alias = "回合", alias = "bar")]
    pub round: BTreeMap<String, Value>,

    #[serde(default, rename = "关系", alias = "relation", alias = "chord")]
    pub relations: BTreeMap<String, Value>,

    #[serde(default, rename = "物", alias = "object", alias = "props")]
    pub objects: BTreeMap<String, Value>,

    #[serde(default, rename = "模板", alias = "template", alias = "sheet")]
    pub templates: BTreeMap<String, TemplateSpec>,

    #[serde(default, rename = "函数", alias = "function", alias = "passage")]
    pub funcs: BTreeMap<String, FuncSpec>,

    #[serde(default, rename = "动作", alias = "action", alias = "cue")]
    pub actions: BTreeMap<String, ActionSpec>,

    #[serde(default, rename = "流程", alias = "flow", alias = "phrase")]
    pub segments: BTreeMap<String, Vec<Step>>,

    #[serde(default, rename = "大纲", alias = "outline", alias = "movement")]
    pub outline: Vec<Step>,
}

// A named template with parameters and a body containing `{{...}}` placeholders and blocks.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TemplateSpec {
    #[serde(default, alias = "params")]
    pub 参数: Vec<String>,
    #[serde(alias = "lyric")]
    pub 唱词: String,
}

// A reusable callable function with local parameters, non-suspending steps, and an optional return expression.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FuncSpec {
    #[serde(default, alias = "params")]
    pub 参数: Vec<String>,
    #[serde(default, alias = "steps")]
    pub 步骤: Vec<Step>,
    #[serde(default, alias = "return")]
    pub 返回: Option<String>,
}

// One action contract combining a reply-line pattern (menu + parse) with its settlement steps.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionSpec {
    #[serde(alias = "format")]
    pub 格式: String,
    #[serde(default, alias = "description")]
    pub 说明: String,
    #[serde(default, rename = "别名", alias = "aliases")]
    pub aliases: Vec<String>,
    #[serde(default, alias = "required")]
    pub 必填: bool,
    #[serde(default, alias = "execute")]
    pub 执行: Vec<Step>,
}

// One executable step represented as a single-key YAML mapping such as `{ 设: ... }`.
#[derive(Debug, Clone, Serialize)]
pub enum Step {
    设(SetStep),
    加入(PushStep),
    移除(RemoveStep),
    新建(NewRecordStep),
    如果(IfStep),
    重复(RepeatStep),
    遍历(EachStep),
    调用(String),
    记录(Value),
    唤醒(WakeStep),
    说(SayStep),
    探针(ProbeStep),
    推进回合(Option<NextRoundSpec>),
    重问(RetryStep),
    结束(Option<bool>),
}

impl<'de> Deserialize<'de> for Step {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = Value::deserialize(deserializer)?;
        let Some(obj) = raw.as_object() else {
            return Err(serde::de::Error::custom(
                "步骤必须是单键映射（例如 { 设: ... }）",
            ));
        };
        if obj.len() != 1 {
            return Err(serde::de::Error::custom("每条步骤只能包含一个动作关键字"));
        }
        let (k, v) = obj.iter().next().unwrap();
        let err =
            |e: serde_json::Error| serde::de::Error::custom(format!("步骤 `{k}` 格式错误: {e}"));
        let kw = crate::score::syntax::lexicon::STEP_KEYS
            .iter()
            .find(|kw| kw.matches(k))
            .ok_or_else(|| serde::de::Error::custom(format!("未知步骤关键字 `{k}`")))?;
        match kw.zh {
            "设" => {
                if let Some(s) = v.as_str() {
                    let (lhs, rhs) =
                        crate::score::syntax::expr::split_assign(s).ok_or_else(|| {
                            serde::de::Error::custom(format!(
                                "`设` 算式格式应为 `目标 = 表达式`: `{s}`"
                            ))
                        })?;
                    Ok(Step::设(SetStep {
                        目标: lhs.to_string(),
                        值: None,
                        算: Some(rhs.to_string()),
                    }))
                } else {
                    Ok(Step::设(serde_json::from_value(v.clone()).map_err(err)?))
                }
            }
            "遍历" => {
                let Some(map) = v.as_object() else {
                    return Err(serde::de::Error::custom(
                        "`遍历` 格式应为 `{ 变量 in 来源: [步骤...] }`",
                    ));
                };
                if map.len() != 1 {
                    return Err(serde::de::Error::custom(
                        "`遍历` 只能包含一个 `变量 in 来源` 键",
                    ));
                }
                let (header, body) = map.iter().next().unwrap();
                let Some((bind, src)) = header.split_once(" in ") else {
                    return Err(serde::de::Error::custom(format!(
                        "`遍历` 头缺少 ` in `: `{header}`"
                    )));
                };
                let steps: Vec<Step> = serde_json::from_value(body.clone()).map_err(err)?;
                Ok(Step::遍历(EachStep {
                    来源: parse_source_str(src.trim()),
                    记为: Some(bind.trim().to_string()),
                    步骤: steps,
                }))
            }
            "记录" => Ok(Step::记录(v.clone())),
            "加入" => Ok(Step::加入(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "移除" => Ok(Step::移除(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "新建" => Ok(Step::新建(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "如果" => Ok(Step::如果(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "重复" => Ok(Step::重复(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "调用" => Ok(Step::调用(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "唤醒" => Ok(Step::唤醒(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "说" => Ok(Step::说(serde_json::from_value(v.clone()).map_err(err)?)),
            "探针" => Ok(Step::探针(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "推进回合" => Ok(Step::推进回合(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "重问" => Ok(Step::重问(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "结束" => Ok(Step::结束(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            _ => unreachable!("STEP_KEYS covers every step variant"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetStep {
    #[serde(alias = "target")]
    pub 目标: String,
    #[serde(default, alias = "value")]
    pub 值: Option<Value>,
    #[serde(default, alias = "expr")]
    pub 算: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PushStep {
    #[serde(alias = "target")]
    pub 目标: String,
    #[serde(alias = "value")]
    pub 值: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RemoveStep {
    #[serde(alias = "target")]
    pub 目标: String,
    #[serde(default, alias = "value")]
    pub 值: Option<Value>,
    #[serde(default, alias = "condition")]
    pub 条件: Option<Cond>,
}

// Create a record under `物.<集合>` with an auto-incrementing id `<前缀><n>`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewRecordStep {
    #[serde(alias = "collection")]
    pub 集合: String,
    #[serde(default, alias = "prefix")]
    pub 前缀: Option<String>,
    #[serde(default, alias = "fields")]
    pub 字段: BTreeMap<String, Value>,
    #[serde(default, alias = "bind")]
    pub 记为: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ElseIfArm {
    #[serde(alias = "condition")]
    pub 条件: Cond,
    #[serde(alias = "then")]
    pub 那么: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IfStep {
    #[serde(alias = "condition")]
    pub 条件: Cond,
    #[serde(alias = "then")]
    pub 那么: Vec<Step>,
    #[serde(default, alias = "elif")]
    pub 否则如果: Vec<ElseIfArm>,
    #[serde(default, alias = "else")]
    pub 否则: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RepeatStep {
    #[serde(alias = "times")]
    pub 次数: Value,
    #[serde(alias = "steps")]
    pub 步骤: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EachStep {
    #[serde(alias = "source")]
    pub 来源: SourceExpr,
    #[serde(default, alias = "bind")]
    pub 记为: Option<String>,
    #[serde(alias = "steps")]
    pub 步骤: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SourceExpr {
    Filter {
        #[serde(alias = "filter")]
        筛选: String,
        #[serde(default, alias = "where", alias = "condition")]
        条件: BTreeMap<String, Value>,
    },
    Path(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WakeStep {
    #[serde(alias = "targets")]
    pub 对象: SourceExpr,
    #[serde(alias = "template", alias = "sheet")]
    pub 模板: String,
    #[serde(default, alias = "order")]
    pub 结算顺序: Vec<String>,
    #[serde(default, alias = "clear")]
    pub 发完清空: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SayStep {
    #[serde(default = "default_all", alias = "to", alias = "targets")]
    pub 对象: String,
    #[serde(alias = "text", alias = "话术")]
    pub 内容: String,
}

fn default_all() -> String {
    "all".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProbeStep {
    #[serde(alias = "targets")]
    pub 对象: SourceExpr,
    #[serde(alias = "prompt")]
    pub 话术: String,
    #[serde(default = "default_one", alias = "times")]
    pub 次数: usize,
}

fn default_one() -> usize {
    1
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NextRoundSpec {
    #[serde(default, alias = "carry")]
    pub 延续: BTreeMap<String, String>,
}

// A judge-invoked re-ask: re-run one role's most recent wake verbatim and settle the new reply.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetryStep {
    #[serde(alias = "role")]
    pub 角色: String,
}

// Condition for step-level `如果` and `移除`: either a probability check (advances RNG) or an expression string.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Cond {
    Prob {
        #[serde(alias = "probability")]
        概率: Value,
    },
    Expr(String),
}

impl Score {
    pub fn from_yaml_str(text: &str) -> anyhow::Result<Self> {
        let score: Self = serde_yaml::from_str(text)?;
        Ok(score)
    }
}

// Canonical lifecycle trigger parsed from a `{ 默认: <value>, 重置: <trigger> }` declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResetTrigger {
    Wake,
    Round,
    Field {
        section: &'static str,
        field: String,
    },
}

// Declared default of a static field: unwraps `{ 默认, 重置 }`, leaving plain values untouched.
pub fn field_default(v: &Value) -> &Value {
    parse_reset_decl(v)
        .and_then(|r| r.ok())
        .map(|(d, _)| d)
        .unwrap_or(v)
}

// Recognize a `{ 默认, 重置 }` declaration; `Err` names a malformed one, `None` a plain value.
pub fn parse_reset_decl(v: &Value) -> Option<Result<(&Value, &str), String>> {
    let map = v.as_object()?;
    let names_decl = ["默认", "default", "重置", "reset"]
        .iter()
        .any(|k| map.contains_key(*k));
    if !names_decl {
        return None;
    }
    if map.len() != 2 {
        return Some(Err(format!(
            "字段声明只能包含 `默认` 与 `重置` 两个键，实际有 {} 个",
            map.len()
        )));
    }
    let Some(default_val) = map.get("默认").or_else(|| map.get("default")) else {
        return Some(Err("字段声明缺少 `默认`".to_string()));
    };
    let Some(reset_on) = map.get("重置").or_else(|| map.get("reset")) else {
        return Some(Err("字段声明缺少 `重置`".to_string()));
    };
    let Some(on) = reset_on.as_str() else {
        return Some(Err("`重置` 必须是字符串".to_string()));
    };
    Some(Ok((default_val, on)))
}

// Parse a reset trigger string into `Wake`, `Round`, or a canonical `Field` (`回合`/`物`/`角色` + field).
pub fn parse_reset_trigger(on: &str) -> Option<ResetTrigger> {
    let trimmed = on.trim();
    let step = |zh: &str| {
        crate::score::syntax::lexicon::STEP_KEYS
            .iter()
            .find(|k| k.zh == zh)
            .is_some_and(|k| k.matches(trimmed))
    };
    if step("唤醒") {
        return Some(ResetTrigger::Wake);
    }
    if step("推进回合") {
        return Some(ResetTrigger::Round);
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

// Parse a template source expression (`筛选(base, k = v, ...)` or a bare path/call) into SourceExpr.
pub fn parse_source_str(s: &str) -> SourceExpr {
    let s = s.trim();
    let filter_body = s
        .strip_prefix("筛选(")
        .or_else(|| s.strip_prefix("filter("))
        .and_then(|x| x.strip_suffix(')'));
    if let Some(inner) = filter_body {
        let parts = split_args(inner);
        let base = parts.first().map(|p| p.trim()).unwrap_or("").to_string();
        let mut conds = BTreeMap::new();
        for pair in parts.iter().skip(1) {
            if let Some((k, v)) = pair.split_once('=') {
                conds.insert(k.trim().to_string(), parse_literal(v.trim()));
            }
        }
        SourceExpr::Filter {
            筛选: base,
            条件: conds,
        }
    } else {
        SourceExpr::Path(s.to_string())
    }
}
