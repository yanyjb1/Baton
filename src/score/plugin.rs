use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use serde_json::Value;

use crate::score::schema::{ActionSpec, Score, Step, TemplateSpec};

// Top-level plugin file shape: `plugin` (or `interlude`): { <name>: { ... } }.
#[derive(Debug, Deserialize)]
struct PluginFile {
    #[serde(alias = "interlude")]
    plugin: BTreeMap<String, PluginPatch>,
}

#[derive(Debug, Default, Deserialize)]
struct PluginPatch {
    #[serde(default, alias = "角色", alias = "voice")]
    role: BTreeMap<String, Value>,
    #[serde(default, alias = "回合", alias = "bar")]
    round: BTreeMap<String, Value>,
    #[serde(default, rename = "关系", alias = "relation", alias = "chord")]
    relations: BTreeMap<String, Value>,
    #[serde(default, rename = "物", alias = "object", alias = "props")]
    objects: BTreeMap<String, Value>,
    #[serde(default, rename = "模板", alias = "template", alias = "sheet")]
    templates: BTreeMap<String, TemplatePatch>,
    #[serde(default, rename = "动作", alias = "action", alias = "cue")]
    actions: BTreeMap<String, ActionPatch>,
    #[serde(default, rename = "乐段", alias = "segment", alias = "phrase")]
    segments: BTreeMap<String, Vec<Step>>,
    #[serde(default, rename = "流程", alias = "flow", alias = "movements")]
    flows: BTreeMap<String, Vec<Step>>,
}

#[derive(Debug, Deserialize)]
struct TemplatePatch {
    #[serde(default, alias = "params")]
    参数: Vec<String>,
    #[serde(alias = "body")]
    正文: String,
}

#[derive(Debug, Deserialize)]
struct ActionPatch {
    #[serde(default, alias = "format")]
    格式: Option<String>,
    #[serde(default, alias = "description")]
    说明: String,
    #[serde(default, rename = "别名", alias = "aliases")]
    aliases: Vec<String>,
    #[serde(default, alias = "required")]
    必填: bool,
    #[serde(default, alias = "execute")]
    执行: Vec<Step>,
}

// Resolve `<score_dir>/plugins/<name>.score.yml` first, falling back to treating `<name>` as a literal path.
pub fn resolve_plugin_path(score_path: &Path, name: &str) -> PathBuf {
    let dir = score_path.parent().unwrap_or_else(|| Path::new("."));
    let candidate = dir.join("plugins").join(format!("{name}.score.yml"));
    if candidate.exists() {
        candidate
    } else {
        PathBuf::from(name)
    }
}

// Load and statically merge every requested plugin into `score` before validation or execution.
pub fn apply_plugins(score: &mut Score, score_path: &Path, enabled: &[String]) -> Result<()> {
    for name in enabled {
        let path = resolve_plugin_path(score_path, name);
        let text = fs::read_to_string(&path)
            .with_context(|| format!("reading plugin `{name}` from `{}`", path.display()))?;
        merge_plugin_yaml(score, &text, name)
            .with_context(|| format!("merging plugin `{name}` from `{}`", path.display()))?;
    }
    Ok(())
}

// Parse one plugin YAML text and merge its declared sections into `score`.
pub fn merge_plugin_yaml(score: &mut Score, text: &str, expected_name: &str) -> Result<()> {
    let file: PluginFile = serde_yaml::from_str(text)?;
    let Some(patch) = file.plugin.get(expected_name) else {
        bail!("插件文件里缺少 `plugin.{expected_name}` 或 `interlude.{expected_name}` 节点");
    };
    merge_map_strict(&mut score.role, &patch.role, expected_name, "role")?;
    merge_map_strict(&mut score.round, &patch.round, expected_name, "round")?;
    merge_map_strict(
        &mut score.relations,
        &patch.relations,
        expected_name,
        "关系",
    )?;
    merge_objects(&mut score.objects, &patch.objects, expected_name)?;

    for (tpl_name, tpl_patch) in &patch.templates {
        if let Some(existing) = score.templates.get_mut(tpl_name) {
            if !tpl_patch.参数.is_empty() {
                if existing.参数.is_empty() {
                    existing.参数 = tpl_patch.参数.clone();
                    existing.正文 = format!("{}{}", tpl_patch.正文, existing.正文);
                } else if existing.参数 != tpl_patch.参数 {
                    bail!("插件 `{expected_name}` 不能覆盖已有模板 `{tpl_name}` 的 `参数`");
                } else {
                    existing.正文.push_str(&tpl_patch.正文);
                }
            } else {
                existing.正文.push_str(&tpl_patch.正文);
            }
        } else {
            score.templates.insert(
                tpl_name.clone(),
                TemplateSpec {
                    参数: tpl_patch.参数.clone(),
                    正文: tpl_patch.正文.clone(),
                },
            );
        }
    }

    for (act_name, act_patch) in &patch.actions {
        if let Some(existing) = score.actions.get_mut(act_name) {
            if act_patch.格式.is_some() {
                bail!("插件 `{expected_name}` 不能覆盖已有动作 `{act_name}` 的 `格式`");
            }
            existing.执行.extend(act_patch.执行.clone());
        } else {
            let fmt = act_patch
                .格式
                .clone()
                .filter(|s| !s.trim().is_empty())
                .with_context(|| {
                    format!("插件 `{expected_name}` 新增动作 `{act_name}` 时必须提供 `格式`")
                })?;
            score.actions.insert(
                act_name.clone(),
                ActionSpec {
                    格式: fmt,
                    说明: act_patch.说明.clone(),
                    aliases: act_patch.aliases.clone(),
                    必填: act_patch.必填,
                    执行: act_patch.执行.clone(),
                },
            );
        }
    }

    for (seg_name, steps) in &patch.segments {
        score
            .segments
            .entry(seg_name.clone())
            .or_default()
            .extend(steps.clone());
    }
    for (flow_name, steps) in &patch.flows {
        score
            .flows
            .entry(flow_name.clone())
            .or_default()
            .extend(steps.clone());
    }
    Ok(())
}

fn merge_map_strict(
    target: &mut BTreeMap<String, Value>,
    patch: &BTreeMap<String, Value>,
    plugin_name: &str,
    section: &str,
) -> Result<()> {
    for (k, v) in patch {
        if target.contains_key(k) {
            bail!("插件 `{plugin_name}` 的 `{section}.{k}` 与现有声明重名");
        }
        target.insert(k.clone(), v.clone());
    }
    Ok(())
}

fn merge_objects(
    target: &mut BTreeMap<String, Value>,
    patch: &BTreeMap<String, Value>,
    plugin_name: &str,
) -> Result<()> {
    for (col, val) in patch {
        if let (Some(Value::Object(dst)), Value::Object(src)) = (target.get_mut(col), val) {
            for (item_key, item_val) in src {
                if dst.contains_key(item_key) {
                    bail!("插件 `{plugin_name}` 的 `物.{col}.{item_key}` 与现有声明重名");
                }
                dst.insert(item_key.clone(), item_val.clone());
            }
        } else if target.contains_key(col) {
            bail!("插件 `{plugin_name}` 的 `物.{col}` 与现有声明重名");
        } else {
            target.insert(col.clone(), val.clone());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_new_action_and_appends_template_and_object() {
        let base_yaml = r#"
role:
  金钱: 100
物:
  商品:
    冰美式: { 价格: 18 }
模板:
  晚间:
    参数: [人]
    正文: "余额 {{人.金钱}}"
动作:
  吃晚饭:
    格式: "晚饭：{{餐名}}"
    执行: []
流程:
  主流程:
    - 结束: true
"#;
        let plugin_yaml = r#"
plugin:
  shop:
    role:
      plugin_shop_vip: false
    物:
      商品:
        红糖姜茶: { 价格: 22 }
    模板:
      晚间:
        正文: "\n{{动作.买药}}"
    动作:
      吃晚饭:
        执行:
          - 设: "role.金钱 = role.金钱 - 1"
      买药:
        格式: "买药：{{药名}}"
        执行: []
    流程:
      主流程:
        - 记录: { type: shop_done }
"#;
        let mut score = Score::from_yaml_str(base_yaml).unwrap();
        merge_plugin_yaml(&mut score, plugin_yaml, "shop").unwrap();
        assert!(score.role.contains_key("plugin_shop_vip"));
        assert!(score.objects["商品"].get("红糖姜茶").is_some());
        assert!(score.templates["晚间"].正文.contains("{{动作.买药}}"));
        assert_eq!(score.actions["吃晚饭"].执行.len(), 1);
        assert!(score.actions.contains_key("买药"));
        assert_eq!(score.flows["主流程"].len(), 2);
    }

    #[test]
    fn merges_interlude_and_orchestral_aliases() {
        let base_yaml = r#"
voice:
  金钱: 100
bar:
  备注: ""
chord:
  关注: {}
props:
  商品:
    冰美式: { 价格: 18 }
sheet:
  晚间:
    参数: [人]
    正文: "余额 {{人.金钱}}"
cue:
  吃晚饭:
    格式: "晚饭：{{餐名}}"
    执行: []
phrase:
  收尾: []
movements:
  主流程:
    - 结束: true
"#;
        let plugin_yaml = r#"
interlude:
  encore:
    voice:
      vip: false
    props:
      商品:
        红糖姜茶: { 价格: 22 }
    movements:
      主流程:
        - 记录: { type: encore }
"#;
        let mut score = Score::from_yaml_str(base_yaml).unwrap();
        merge_plugin_yaml(&mut score, plugin_yaml, "encore").unwrap();
        assert!(score.role.contains_key("vip"));
        assert!(score.objects["商品"].get("红糖姜茶").is_some());
        assert_eq!(score.flows["主流程"].len(), 2);
    }

    #[test]
    fn rejects_duplicate_role_field() {
        let base_yaml = "role:\n  金钱: 100\n流程:\n  主流程: []\n";
        let plugin_yaml = "plugin:\n  bad:\n    role:\n      金钱: 200\n";
        let mut score = Score::from_yaml_str(base_yaml).unwrap();
        assert!(merge_plugin_yaml(&mut score, plugin_yaml, "bad").is_err());
    }
}
