// Structure-driven keyword converter operating directly on `serde_yaml::Value` and `lexicon`.
// Handles both top-level sections and nested `plugin.<name>.<section>` identically.
pub use crate::score::syntax::lexicon::Style;

use serde_yaml::Value;

use crate::score::syntax::brace::{self, Block};
use crate::score::syntax::lexicon::{self as keyword, Keyword};

// Convert all built-in keywords inside a parsed score YAML tree to `style`.
pub fn convert_value(root: &mut Value, style: Style) {
    convert_section_map(root, style);
}

fn lookup<'a>(table: &'a [Keyword], key: &str) -> Option<&'a Keyword> {
    table.iter().find(|k| k.matches(key))
}

fn is_key_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

// Rebuild a mapping, renaming each string key recognized by `table` to its target spelling.
fn rebuild_map(
    val: &mut Value,
    table: &[Keyword],
    style: Style,
    mut on_value: impl FnMut(&mut Value, &str, Style),
) {
    let Some(old_map) = val.as_mapping_mut() else {
        return;
    };
    let entries = std::mem::take(old_map);
    for (k, mut v) in entries {
        let zh = k.as_str().and_then(|ks| lookup(table, ks).map(|kw| kw.zh));
        if let Some(zh) = zh {
            on_value(&mut v, zh, style);
        }
        let key = zh.map(|zh| spelled(table, zh, style)).unwrap_or(k);
        old_map.insert(key, v);
    }
}

fn spelled(table: &[Keyword], zh: &str, style: Style) -> Value {
    let kw = table
        .iter()
        .find(|k| k.zh == zh)
        .expect("keyword table entry");
    Value::String(kw.pick(style).to_string())
}

fn each_mapping_value(val: &mut Value, mut f: impl FnMut(&mut Value)) {
    if let Some(map) = val.as_mapping_mut() {
        for (_, v) in map.iter_mut() {
            f(v);
        }
    }
}

fn convert_section_map(val: &mut Value, style: Style) {
    rebuild_map(val, keyword::TOP_KEYS, style, |v, zh, style| match zh {
        "模板" | "函数" | "动作" => {
            each_mapping_value(v, |item| convert_named_fields(item, style))
        }
        "流程" => each_mapping_value(v, |item| convert_steps(item, style)),
        "大纲" => convert_steps(v, style),
        "插件" => each_mapping_value(v, |item| convert_section_map(item, style)),
        _ => {}
    });
}

fn convert_steps(val: &mut Value, style: Style) {
    let Some(seq) = val.as_sequence_mut() else {
        return;
    };
    for item in seq.iter_mut() {
        convert_step(item, style);
    }
}

fn convert_step(val: &mut Value, style: Style) {
    rebuild_map(val, keyword::STEP_KEYS, style, |v, zh, style| match zh {
        "设" | "条件" | "算" => rewrite_expr_node(v, style),
        "记录" => rewrite_tags_node(v, style),
        "调用" => match v {
            Value::String(s) => *s = rewrite_expr_funcs(s, style),
            _ => convert_named_fields(v, style),
        },
        _ => {
            if v.is_mapping() {
                convert_named_fields(v, style);
            } else {
                rewrite_tags_node(v, style);
            }
        }
    });
}

fn convert_named_fields(val: &mut Value, style: Style) {
    let Some(old_map) = val.as_mapping_mut() else {
        return;
    };
    let entries = std::mem::take(old_map);
    for (k, mut v) in entries {
        let Some(ks) = k.as_str() else {
            old_map.insert(k, v);
            continue;
        };
        // `each` shorthand header: `<bind> in <source>:`
        if let Some((bind, source)) = ks.split_once(" in ") {
            if !bind.is_empty() && bind.chars().all(is_key_char) {
                let new_key = format!("{bind} in {}", rewrite_expr_funcs(source, style));
                convert_steps(&mut v, style);
                old_map.insert(Value::String(new_key), v);
                continue;
            }
        }
        let Some(zh) = lookup(keyword::FIELD_KEYS, ks).map(|kw| kw.zh) else {
            rewrite_tags_node(&mut v, style);
            old_map.insert(k, v);
            continue;
        };
        match zh {
            "步骤" | "那么" | "否则" | "执行" => convert_steps(&mut v, style),
            "否则如果" => {
                if let Value::Sequence(seq) = &mut v {
                    seq.iter_mut()
                        .for_each(|arm| convert_named_fields(arm, style));
                }
            }
            "条件" | "算" => rewrite_expr_node(&mut v, style),
            "对象" | "来源" => convert_source_node(&mut v, style),
            "值" | "字段" | "延续" | "唱词" | "内容" | "话术" | "说明" | "格式" => {
                rewrite_tags_node(&mut v, style)
            }
            _ => {
                if v.is_mapping() {
                    convert_named_fields(&mut v, style);
                } else {
                    rewrite_tags_node(&mut v, style);
                }
            }
        }
        old_map.insert(spelled(keyword::FIELD_KEYS, zh, style), v);
    }
}

fn convert_source_node(val: &mut Value, style: Style) {
    match val {
        Value::String(s) => *s = rewrite_expr_funcs(s, style),
        Value::Mapping(map) => {
            let filter_key = match style {
                Style::Zh => "筛选",
                Style::En | Style::Score => "filter",
            };
            let where_key = match style {
                Style::Zh => "条件",
                Style::En | Style::Score => "where",
            };
            let entries = std::mem::take(map);
            for (k, mut v) in entries {
                let new_k = match k.as_str() {
                    Some("筛选" | "filter") => Value::String(filter_key.to_string()),
                    Some("条件" | "where" | "condition") => Value::String(where_key.to_string()),
                    _ => k,
                };
                rewrite_tags_node(&mut v, style);
                map.insert(new_k, v);
            }
        }
        _ => {}
    }
}

fn rewrite_expr_node(val: &mut Value, style: Style) {
    if let Value::String(s) = val {
        *s = rewrite_expr_funcs(s, style);
    }
}

fn rewrite_tags_node(val: &mut Value, style: Style) {
    match val {
        Value::String(s) => {
            if s.contains("{{") {
                *s = rewrite_template_tags(s, style);
            }
        }
        Value::Sequence(seq) => seq.iter_mut().for_each(|x| rewrite_tags_node(x, style)),
        Value::Mapping(map) => map.values_mut().for_each(|x| rewrite_tags_node(x, style)),
        _ => {}
    }
}

// Rewrite built-in prefixes, block tags, and expression calls inside `{{...}}`.
fn rewrite_template_tags(text: &str, style: Style) -> String {
    let mut out = String::with_capacity(text.len());
    for piece in brace::pieces(text) {
        out.push_str(piece.text);
        let Some(tag) = piece.tag else {
            break;
        };
        let new_tag = if let Some(name) = brace::action_name(tag) {
            format!("{}.{name}", brace::prefix_kw("动作", style))
        } else if let Some(name) = brace::template_name(tag) {
            format!("{}.{name}", brace::prefix_kw("模板", style))
        } else {
            match brace::block(tag) {
                Some(Block::Close("如果")) => format!("/{}", brace::block_kw("如果", style)),
                Some(Block::Close("遍历")) => format!("/{}", brace::block_kw("遍历", style)),
                Some(Block::ElseIf(cond)) => format!(
                    "{} {}",
                    brace::block_kw("否则如果", style),
                    rewrite_expr_funcs(cond, style)
                ),
                Some(Block::Else) => brace::block_kw("否则", style).to_string(),
                Some(Block::If(cond)) => format!(
                    "{} {}",
                    brace::block_kw("如果", style),
                    rewrite_expr_funcs(cond, style)
                ),
                Some(Block::Each(body)) => format!(
                    "{} {}",
                    brace::block_kw("遍历", style),
                    rewrite_expr_funcs(body, style)
                ),
                _ => rewrite_expr_funcs(piece.raw, style),
            }
        };
        out.push_str("{{");
        out.push_str(&new_tag);
        out.push_str("}}");
    }
    out
}

// Rewrite bare builtin function names in expression text: identifiers followed by `(` outside quotes.
fn rewrite_expr_funcs(text: &str, style: Style) -> String {
    if !text.contains('(') {
        return text.to_string();
    }
    let tables = [keyword::OPERATORS, keyword::GRAPH_OPS, keyword::QUERY_FUNCS];
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();
    let mut in_quote: Option<char> = None;
    while let Some((idx, c)) = chars.next() {
        if let Some(q) = in_quote {
            out.push(c);
            if c == q {
                in_quote = None;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            in_quote = Some(c);
            out.push(c);
            continue;
        }
        if is_key_char(c) {
            let mut end = idx + c.len_utf8();
            while let Some(&(ni, nc)) = chars.peek() {
                if is_key_char(nc) {
                    end = ni + nc.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            let word = &text[idx..end];
            if matches!(chars.peek(), Some(&(_, '('))) {
                let target = tables
                    .iter()
                    .find_map(|t| lookup(t, word))
                    .map(|k| k.pick(style));
                match target {
                    Some(t) => out.push_str(t.split('|').next().unwrap_or(t)),
                    None => out.push_str(word),
                }
            } else {
                out.push_str(word);
            }
            continue;
        }
        out.push(c);
    }
    out
}
