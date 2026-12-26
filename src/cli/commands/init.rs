// `baton init`: generate a `<name>.score.yml` scaffold from `<name>.orch.yml` or `<name>.orchestrator.yml`.
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::cli::args::CliArgs;
use crate::score::tools::csv;

pub fn run(args: &CliArgs) -> Result<ExitCode> {
    let src = Path::new(&args.path);
    let raw = fs::read_to_string(src).with_context(|| format!("reading `{}`", src.display()))?;
    let doc: Value =
        serde_yaml::from_str(&raw).with_context(|| format!("parsing `{}`", src.display()))?;

    let out_path = derive_score_path(src);
    if out_path.exists() && !args.force {
        bail!(
            "`{}` already exists (pass `--force` to overwrite)",
            out_path.display()
        );
    }

    let rendered = generate_score_scaffold(src, &doc);
    fs::write(&out_path, rendered).with_context(|| format!("writing `{}`", out_path.display()))?;
    println!("initialized: {}", out_path.display());
    Ok(ExitCode::SUCCESS)
}

fn derive_score_path(src: &Path) -> PathBuf {
    let parent = src.parent().unwrap_or_else(|| Path::new("."));
    let file_name = src.file_name().and_then(|s| s.to_str()).unwrap_or("score");
    let stem = file_name
        .strip_suffix(".orchestrator.yml")
        .or_else(|| file_name.strip_suffix(".orchestrator.yaml"))
        .or_else(|| file_name.strip_suffix(".orch.yml"))
        .or_else(|| file_name.strip_suffix(".orch.yaml"))
        .or_else(|| file_name.strip_suffix(".yml"))
        .or_else(|| file_name.strip_suffix(".yaml"))
        .unwrap_or(file_name);
    parent.join(format!("{stem}.score.yml"))
}

fn generate_score_scaffold(src: &Path, doc: &Value) -> String {
    let src_name = src
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("orch.yml");
    let mut out = String::new();
    out.push_str(&format!("# 由 `baton init {src_name}` 生成的初始总谱\n"));
    out.push_str("# 按实验规则修改模板、动作和大纲，然后用 `baton check --types` 检查\n\n");

    // Extract params from `max_rounds` and `matrix` (taking the first element as default).
    let mut params: BTreeMap<String, Value> = BTreeMap::new();
    if let Some(mr) = doc.get("max_rounds") {
        if !mr.is_null() {
            params.insert("max_rounds".to_string(), mr.clone());
        }
    }
    if let Some(matrix) = doc.get("matrix").and_then(Value::as_object) {
        for (k, v) in matrix {
            let sample = match v {
                Value::Array(arr) => arr.first().cloned().unwrap_or(Value::Null),
                other => other.clone(),
            };
            params.insert(k.clone(), sample);
        }
    }

    // Extract role group names, `roles.*.vars`, and `roles.*.from` CSV headers from orch.yml.
    let base_dir = src.parent().unwrap_or_else(|| Path::new("."));
    let mut role_group_names: Vec<String> = Vec::new();
    let mut role_vars: BTreeMap<String, Value> = BTreeMap::new();
    if let Some(roles) = doc.get("roles").and_then(Value::as_object) {
        for (group_name, role_def) in roles {
            role_group_names.push(group_name.clone());
            if let Some(vars) = role_def.get("vars").and_then(Value::as_object) {
                for (vk, vv) in vars {
                    role_vars.entry(vk.clone()).or_insert_with(|| vv.clone());
                }
            }
            if let Some(csv_rel) = role_def.get("from").and_then(Value::as_str) {
                if let Ok(records) = csv::read_csv(&base_dir.join(csv_rel)) {
                    if let Some(header) = records.into_iter().next() {
                        for col in header {
                            let col = col.trim().to_string();
                            if !col.is_empty() {
                                role_vars
                                    .entry(col)
                                    .or_insert_with(|| Value::String(String::new()));
                            }
                        }
                    }
                }
            }
        }
    }

    out.push_str("参数:\n");
    if params.is_empty() {
        out.push_str("  {}\n");
    } else {
        for (k, v) in &params {
            out.push_str(&format!("  {k}: {}\n", format_scalar(v)));
        }
    }

    out.push_str("\n角色:\n");
    if !role_group_names.is_empty() {
        out.push_str(&format!(
            "  # 上游角色分组（运行时自动写入 group 字段）：{}\n",
            role_group_names.join("、")
        ));
    }
    out.push_str("  # 以下为引擎内置角色字段（运行时自动维护，可按需调整 `重置` 生命周期）\n");
    out.push_str("  name: \"\"     # 角色唯一 ID（来自上游 roles）\n");
    out.push_str("  group: \"\"    # 上游角色分组名\n");
    out.push_str("  label: \"\"    # 角色展示名（缺省回退为 name）\n");
    out.push_str("  最新: \"\"     # 该角色最近一次回复原文\n");
    out.push_str("  动作:        # 本阶段触发过的动作及槽位（无参动作记为 true，有参动作记为槽位字典）\n");
    out.push_str("    默认: {}\n");
    out.push_str("    重置: 推进回合   # 可改为 `唤醒` 或 `回合.<自定义字段>`（如 `回合.时段`）\n");
    for (k, v) in &role_vars {
        if matches!(
            k.as_str(),
            "name" | "group" | "label" | "最新" | "latest" | "动作" | "actions" | "cues"
        ) {
            continue;
        }
        out.push_str(&format!("  {k}: {}\n", format_scalar(v)));
    }

    out.push_str("\n回合:\n  发言数: 0\n");
    out.push_str("\n关系:\n  {}\n");
    out.push_str("\n物:\n  {}\n");
    out.push_str(
        "\n模板:\n  主提示:\n    唱词: |\n      你是 {{role.name}}，当前是第 {{round.value}} 回合。\n      可选动作：\n      - {{动作.发言}}\n",
    );
    out.push_str(
        "\n动作:\n  发言:\n    格式: \"SAY: {{内容}}\"\n    说明: \"发言内容\"\n    执行:\n      - 设: \"round.发言数 = round.发言数 + 1\"\n",
    );
    out.push_str(
        "\n大纲:\n  - 重复:\n      次数: 1\n      步骤:\n        - 唤醒:\n            对象: roles\n            模板: 主提示\n        - 推进回合: {}\n  - 结束: true\n",
    );
    out
}

fn format_scalar(v: &Value) -> String {
    match v {
        Value::Null => "null".to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string()),
        other => other.to_string(),
    }
}
