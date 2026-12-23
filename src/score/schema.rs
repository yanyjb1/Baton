use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

// Top-level `.score.yml` specification with three reviewable layers: static data, functions, and flow.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Score {
    #[serde(default)]
    pub role: BTreeMap<String, Value>,
    #[serde(default)]
    pub round: BTreeMap<String, Value>,
    #[serde(default, rename = "关系")]
    pub relations: BTreeMap<String, Value>,
    #[serde(default, rename = "物")]
    pub objects: BTreeMap<String, Value>,
    #[serde(default, rename = "模板")]
    pub templates: BTreeMap<String, TemplateSpec>,
    #[serde(default, rename = "动作")]
    pub actions: BTreeMap<String, ActionSpec>,
    #[serde(default, rename = "乐段")]
    pub segments: BTreeMap<String, Vec<Step>>,
    #[serde(rename = "流程")]
    pub flows: BTreeMap<String, Vec<Step>>,
}

// A named template with parameters and a body containing `{{...}}` placeholders and blocks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateSpec {
    #[serde(default)]
    pub 参数: Vec<String>,
    pub 正文: String,
}

// One action contract combining a reply-line pattern (menu + parse) with its settlement steps.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActionSpec {
    pub 格式: String,
    #[serde(default)]
    pub 说明: String,
    #[serde(default, rename = "别名")]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub 必填: bool,
    #[serde(default)]
    pub 执行: Vec<Step>,
}

// One executable step represented as a single-key YAML mapping such as `{ 设: {...} }`.
#[derive(Debug, Clone, Serialize)]
pub enum Step {
    设(SetStep),
    加(MathStep),
    减(MathStep),
    乘(MathStep),
    除(MathStep),
    取模(MathStep),
    加入(PushStep),
    移除(RemoveStep),
    新建(NewRecordStep),
    如果(IfStep),
    重复(RepeatStep),
    遍历(EachStep),
    调用(String),
    记录(Value),
    唤醒(WakeStep),
    探针(ProbeStep),
    推进回合(Option<NextRoundSpec>),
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
        match k.as_str() {
            "设" => {
                if let Some(s) = v.as_str() {
                    let (lhs, rhs) = crate::exec::expr::split_assign(s).ok_or_else(|| {
                        serde::de::Error::custom(format!("`设` 算式格式应为 `目标 = 表达式`: `{s}`"))
                    })?;
                    Ok(Step::设(SetStep {
                        目标: lhs.to_string(),
                        值: None,
                        算: Some(rhs.to_string()),
                        调用: None,
                        参数: vec![],
                    }))
                } else {
                    Ok(Step::设(serde_json::from_value(v.clone()).map_err(err)?))
                }
            }
            "加" => Ok(Step::加(serde_json::from_value(v.clone()).map_err(err)?)),
            "减" => Ok(Step::减(serde_json::from_value(v.clone()).map_err(err)?)),
            "乘" => Ok(Step::乘(serde_json::from_value(v.clone()).map_err(err)?)),
            "除" => Ok(Step::除(serde_json::from_value(v.clone()).map_err(err)?)),
            "取模" => Ok(Step::取模(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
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
                    来源: crate::state::paths::parse_source_str(src.trim()),
                    记为: Some(bind.trim().to_string()),
                    步骤: steps,
                }))
            }
            "调用" => Ok(Step::调用(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "记录" => Ok(Step::记录(v.clone())),
            "唤醒" => Ok(Step::唤醒(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "探针" => Ok(Step::探针(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "推进回合" => Ok(Step::推进回合(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            "结束" => Ok(Step::结束(
                serde_json::from_value(v.clone()).map_err(err)?,
            )),
            other => Err(serde::de::Error::custom(format!(
                "未知步骤关键字 `{other}`"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SetStep {
    pub 目标: String,
    #[serde(default)]
    pub 值: Option<Value>,
    #[serde(default)]
    pub 算: Option<String>,
    #[serde(default)]
    pub 调用: Option<String>,
    #[serde(default)]
    pub 参数: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MathStep {
    pub 目标: String,
    pub 值: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushStep {
    pub 目标: String,
    pub 值: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoveStep {
    pub 目标: String,
    #[serde(default)]
    pub 值: Option<Value>,
    #[serde(default)]
    pub 条件: Option<Cond>,
}

// Create a record under `物.<集合>` with an auto-incrementing id `<前缀><n>`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewRecordStep {
    pub 集合: String,
    #[serde(default)]
    pub 前缀: Option<String>,
    #[serde(default)]
    pub 字段: BTreeMap<String, Value>,
    #[serde(default)]
    pub 记为: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IfStep {
    pub 条件: Cond,
    pub 那么: Vec<Step>,
    #[serde(default)]
    pub 否则: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepeatStep {
    pub 次数: Value,
    pub 步骤: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EachStep {
    pub 来源: SourceExpr,
    #[serde(default)]
    pub 记为: Option<String>,
    pub 步骤: Vec<Step>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SourceExpr {
    Filter {
        筛选: String,
        #[serde(default)]
        条件: BTreeMap<String, Value>,
    },
    Path(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WakeStep {
    pub 对象: SourceExpr,
    pub 模板: String,
    #[serde(default)]
    pub 结算顺序: Vec<String>,
    #[serde(default)]
    pub 发完清空: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeStep {
    pub 对象: SourceExpr,
    pub 话术: String,
    #[serde(default = "default_one")]
    pub 次数: usize,
}

fn default_one() -> usize {
    1
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NextRoundSpec {
    #[serde(default)]
    pub 延续: BTreeMap<String, String>,
}

// Condition for step-level `如果` and `移除`: either a probability check (advances RNG) or an expression string.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Cond {
    Prob { 概率: Value },
    Expr(String),
}

impl Score {
    pub fn from_yaml_str(text: &str) -> anyhow::Result<Self> {
        let score: Self = serde_yaml::from_str(text)?;
        Ok(score)
    }
}
