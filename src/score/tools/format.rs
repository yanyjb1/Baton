// Thin `.score.yml` formatter over the typed `ScoreDoc` AST: serialize with active `Style` display
// switch, translate structural keyword keys when non-Zh, and emit canonical layer headers.
use anyhow::Result;
use serde_yaml::{Mapping, Value};

use crate::score::schema::ScoreDoc;
use crate::score::syntax::lexicon::{self as kw, with_style, Keyword, Style};

const LAYER_HEADERS: [&str; 3] = [
    "# === I. PRELUDE ===",
    "# === II. CADENZA ===",
    "# === III. MOVEMENT ===",
];
const LAYER_ENDS: [usize; 3] = [6, 10, 11];

pub fn format_score(input: &str, style: Option<Style>) -> Result<String> {
    let style = style.unwrap_or(Style::Zh);
    let header: Vec<&str> = input
        .lines()
        .take_while(|l| !l.trim().is_empty() && l.trim().starts_with('#'))
        .filter(|l| !LAYER_HEADERS.contains(&l.trim()))
        .collect();
    let mut out = if header.is_empty() {
        String::new()
    } else {
        format!("{}\n\n", header.join("\n"))
    };
    let doc = ScoreDoc::parse_yaml(input)?;
    with_style(style, || -> Result<()> {
        match doc {
            ScoreDoc::Plugin(plugins) => {
                let mut inner = Mapping::new();
                for (name, patch) in &plugins {
                    let mut val = serde_yaml::to_value(patch)?;
                    if style != Style::Zh {
                        rekey(&mut val, kw::TOP_KEYS, style, |zh, v| rename_section(zh, v, style));
                    }
                    inner.insert(Value::String(name.clone()), val);
                }
                let mut root = Mapping::new();
                root.insert(kw_val(kw::TOP_KEYS, "插件", style), Value::Mapping(inner));
                out.push_str(&serde_yaml::to_string(&root)?);
            }
            ScoreDoc::Score(score) => {
                let mut val = serde_yaml::to_value(&score)?;
                let mut layer: Option<usize> = None;
                for (k, mut v) in std::mem::take(val.as_mapping_mut().unwrap()) {
                    let zh = k.as_str().unwrap_or("");
                    let pos = kw::TOP_KEYS.iter().position(|x| x.zh == zh).unwrap_or(usize::MAX);
                    let cur = LAYER_ENDS.iter().position(|end| pos < *end).unwrap_or(2);
                    match layer {
                        None => out.push_str(&format!("{}\n", LAYER_HEADERS[cur])),
                        Some(prev) if prev == cur => out.push('\n'),
                        Some(_) => out.push_str(&format!("\n{}\n", LAYER_HEADERS[cur])),
                    }
                    if style != Style::Zh {
                        rename_section(zh, &mut v, style);
                    }
                    let mut single = Mapping::new();
                    single.insert(kw_val(kw::TOP_KEYS, zh, style), v);
                    out.push_str(&serde_yaml::to_string(&single)?);
                    layer = Some(cur);
                }
            }
        }
        Ok(())
    })?;
    Ok(out)
}

fn kw_val(table: &[Keyword], zh: &str, style: Style) -> Value {
    Value::String(kw::kw_name(table, zh, style).to_string())
}

fn rekey(val: &mut Value, table: &[Keyword], style: Style, mut on_val: impl FnMut(&str, &mut Value)) {
    let Some(map) = val.as_mapping_mut() else { return };
    for (k, mut v) in std::mem::take(map) {
        let zh = k.as_str().unwrap_or("");
        on_val(zh, &mut v);
        map.insert(kw_val(table, zh, style), v);
    }
}

fn rename_section(zh: &str, val: &mut Value, style: Style) {
    match zh {
        "模板" | "函数" | "动作" => {
            if let Some(m) = val.as_mapping_mut() {
                m.values_mut().for_each(|v| rename_fields(v, style));
            }
        }
        "流程" => {
            if let Some(m) = val.as_mapping_mut() {
                m.values_mut().for_each(|v| rename_steps(v, style));
            }
        }
        "大纲" => rename_steps(val, style),
        _ => {}
    }
}

fn rename_steps(val: &mut Value, style: Style) {
    if let Some(seq) = val.as_sequence_mut() {
        for step in seq {
            let Some(map) = step.as_mapping_mut() else { continue };
            for (k, mut v) in std::mem::take(map) {
                let zh = k.as_str().unwrap_or("");
                let is_step = kw::STEP_KEYS.iter().any(|x| x.zh == zh);
                match zh {
                    "遍历" => {
                        if let Some(m) = v.as_mapping_mut() {
                            m.values_mut().for_each(|s| rename_steps(s, style));
                        }
                    }
                    "那么" | "否则" | "选中" | "未中" => rename_steps(&mut v, style),
                    "否则如果" => {
                        if let Some(arms) = v.as_sequence_mut() {
                            for arm in arms {
                                if let Some(m) = arm.as_mapping_mut() {
                                    m.values_mut().for_each(|s| rename_steps(s, style));
                                }
                            }
                        }
                    }
                    "加入" | "移除" | "新建" | "重复" | "唤醒" | "说" | "探针" | "推进回合" | "重问" => {
                        rename_fields(&mut v, style);
                    }
                    _ => {}
                }
                let table = if is_step { kw::STEP_KEYS } else { kw::FIELD_KEYS };
                map.insert(kw_val(table, zh, style), v);
            }
        }
    }
}

fn rename_fields(val: &mut Value, style: Style) {
    rekey(val, kw::FIELD_KEYS, style, |zh, v| {
        if matches!(zh, "步骤" | "执行") {
            rename_steps(v, style);
        }
    });
}
