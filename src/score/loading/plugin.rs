// Static plugin loading and merging into a parsed `Score`.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::score::schema::{Score, ScoreDoc, TemplateSpec};

pub fn resolve_plugin_path(score_path: &Path, name: &str) -> PathBuf {
    let dir = score_path.parent().unwrap_or_else(|| Path::new("."));
    let candidate = dir.join("plugins").join(format!("{name}.score.yml"));
    if candidate.exists() {
        candidate
    } else {
        PathBuf::from(name)
    }
}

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

pub fn merge_plugin_yaml(score: &mut Score, text: &str, expected_name: &str) -> Result<()> {
    let ScoreDoc::Plugin(plugins) = ScoreDoc::parse_yaml(text)? else {
        bail!("插件文件里缺少 `插件.{expected_name}` / `plugin.{expected_name}` / `interlude.{expected_name}` 节点");
    };
    let Some(patch) = plugins.get(expected_name) else {
        bail!("插件文件里缺少 `插件.{expected_name}` / `plugin.{expected_name}` / `interlude.{expected_name}` 节点");
    };
    merge_map_strict(&mut score.role, &patch.role, expected_name, "role")?;
    merge_map_strict(&mut score.round, &patch.round, expected_name, "round")?;
    merge_map_strict(&mut score.relations, &patch.relations, expected_name, "关系")?;
    merge_objects(&mut score.objects, &patch.objects, expected_name)?;

    for (tpl_name, tpl_patch) in &patch.templates {
        if let Some(existing) = score.templates.get_mut(tpl_name) {
            if !tpl_patch.参数.is_empty() {
                if existing.参数.is_empty() {
                    existing.参数 = tpl_patch.参数.clone();
                    let mut combined = tpl_patch.唱词.0.clone();
                    combined.extend(existing.唱词.0.drain(..));
                    existing.唱词.0 = combined;
                } else if existing.参数 != tpl_patch.参数 {
                    bail!("插件 `{expected_name}` 不能覆盖已有模板 `{tpl_name}` 的 `参数`");
                } else {
                    existing.唱词.0.extend(tpl_patch.唱词.0.clone());
                }
            } else {
                existing.唱词.0.extend(tpl_patch.唱词.0.clone());
            }
        } else {
            score.templates.insert(
                tpl_name.clone(),
                TemplateSpec {
                    参数: tpl_patch.参数.clone(),
                    唱词: tpl_patch.唱词.clone(),
                },
            );
        }
    }

    for (func_name, func_spec) in &patch.funcs {
        if score.funcs.contains_key(func_name) {
            bail!("插件 `{expected_name}` 的 `函数.{func_name}` 与现有声明重名");
        }
        score.funcs.insert(func_name.clone(), func_spec.clone());
    }

    for (act_name, act_patch) in &patch.actions {
        if let Some(existing) = score.actions.get_mut(act_name) {
            if !act_patch.格式.trim().is_empty() {
                bail!("插件 `{expected_name}` 不能覆盖已有动作 `{act_name}` 的 `格式`");
            }
            existing.执行.extend(act_patch.执行.clone());
        } else {
            if act_patch.格式.trim().is_empty() {
                bail!("插件 `{expected_name}` 新增动作 `{act_name}` 时必须提供 `格式`");
            }
            score.actions.insert(act_name.clone(), act_patch.clone());
        }
    }

    for (seg_name, steps) in &patch.segments {
        score
            .segments
            .entry(seg_name.clone())
            .or_default()
            .extend(steps.clone());
    }
    score.outline.extend(patch.outline.clone());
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
