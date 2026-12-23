use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::score::schema::ActionSpec;

// Pure value type annotation on a format slot (`{{n:int}}`, `{{x:float}}`, `{{b:bool}}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    Str,
    Int,
    Float,
    Bool,
}

// Slots extracted from one reply line that matched an `ActionSpec.格式`.
#[derive(Debug, Clone)]
pub struct MatchedAction {
    pub slots: BTreeMap<String, Value>,
}

// Parse a slot tag like `分数:int` into `(name, SlotKind)`. Unknown suffixes return an error.
pub fn parse_slot_spec(raw: &str) -> Result<(String, SlotKind), String> {
    let trimmed = raw.trim();
    let Some((name, kind_str)) = trimmed.split_once(':') else {
        return Ok((trimmed.to_string(), SlotKind::Str));
    };
    let name = name.trim();
    if name.is_empty() {
        return Err(format!("槽位名不能为空: `{{{{{raw}}}}}`"));
    }
    let kind = match kind_str.trim() {
        "str" | "文本" => SlotKind::Str,
        "int" | "整数" => SlotKind::Int,
        "float" | "小数" => SlotKind::Float,
        "bool" | "布尔" => SlotKind::Bool,
        other => {
            return Err(format!(
                "不支持的槽位类型 `:{other}`（仅支持 int / float / bool / str）"
            ));
        }
    };
    Ok((name.to_string(), kind))
}

// Extract all declared slots and their value types from an action's `格式` pattern.
pub fn parse_format_slots(pattern: &str) -> Result<Vec<(String, SlotKind)>, String> {
    let mut out = Vec::new();
    let mut rest = pattern;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else { break };
        out.push(parse_slot_spec(&after[..end])?);
        rest = &after[end + 2..];
    }
    Ok(out)
}

fn parse_slot_value(raw: &str, kind: SlotKind) -> Option<Value> {
    let t = raw.trim();
    if t.is_empty() {
        return None;
    }
    match kind {
        SlotKind::Str => Some(Value::String(t.to_string())),
        SlotKind::Int => t.parse::<i64>().ok().map(|i| json!(i)),
        SlotKind::Float => t
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .map(|f| json!(f)),
        SlotKind::Bool => match t.to_ascii_lowercase().as_str() {
            "true" | "是" => Some(json!(true)),
            "false" | "否" => Some(json!(false)),
            _ => None,
        },
    }
}

// Match one line strictly against an action pattern; aliases only relabel the leading keyword.
pub fn match_action_line(line: &str, spec: &ActionSpec) -> Option<MatchedAction> {
    if let Some(m) = match_parts(line, &split_pattern(&spec.格式)) {
        return Some(MatchedAction { slots: m });
    }
    for alias in &spec.aliases {
        let mut pat = spec.格式.clone();
        if let Some(canon) = leading_keyword(&spec.格式) {
            if let Some(rest) = pat.strip_prefix(&canon) {
                pat = format!("{alias}{rest}");
            }
        }
        if let Some(m) = match_parts(line, &split_pattern(&pat)) {
            return Some(MatchedAction { slots: m });
        }
    }
    None
}

// The leading keyword run (letters/CJK/underscore) before any space, separator, or placeholder.
fn leading_keyword(pattern: &str) -> Option<String> {
    let lit: String = pattern
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if lit.is_empty() {
        None
    } else {
        Some(lit)
    }
}

// Parse a whole reply into matched actions grouped by action name plus the unmatched lines.
pub fn parse_reply(
    reply: &str,
    actions: &BTreeMap<String, ActionSpec>,
    order: &[String],
) -> (BTreeMap<String, Vec<MatchedAction>>, Vec<String>) {
    let mut matched: BTreeMap<String, Vec<MatchedAction>> = BTreeMap::new();
    let mut unmatched = Vec::new();
    for line in reply.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut hit = false;
        for act_name in order {
            if let Some(spec) = actions.get(act_name) {
                if let Some(m) = match_action_line(line, spec) {
                    matched.entry(act_name.clone()).or_default().push(m);
                    hit = true;
                    break;
                }
            }
        }
        if !hit {
            unmatched.push(line.to_string());
        }
    }
    (matched, unmatched)
}

#[derive(Debug)]
enum PatternPart<'a> {
    Lit(&'a str),
    Slot(String, SlotKind),
}

fn split_pattern(pattern: &str) -> Vec<PatternPart<'_>> {
    let mut parts = Vec::new();
    let mut rest = pattern;
    while let Some(start) = rest.find("{{") {
        if start > 0 {
            parts.push(PatternPart::Lit(&rest[..start]));
        }
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            let (name, kind) = parse_slot_spec(&after[..end])
                .unwrap_or_else(|_| (after[..end].trim().to_string(), SlotKind::Str));
            parts.push(PatternPart::Slot(name, kind));
            rest = &after[end + 2..];
        } else {
            parts.push(PatternPart::Lit(&rest[start..]));
            return parts;
        }
    }
    if !rest.is_empty() {
        parts.push(PatternPart::Lit(rest));
    }
    parts
}

fn match_parts(input: &str, parts: &[PatternPart<'_>]) -> Option<BTreeMap<String, Value>> {
    let mut slots = BTreeMap::new();
    let mut cursor = input;
    let mut i = 0;
    while i < parts.len() {
        match &parts[i] {
            PatternPart::Lit(lit) => {
                cursor = cursor.strip_prefix(lit)?;
            }
            PatternPart::Slot(slot_name, kind) => {
                if i + 1 < parts.len() {
                    if let PatternPart::Lit(next_lit) = &parts[i + 1] {
                        let pos = cursor.find(next_lit)?;
                        let val = parse_slot_value(&cursor[..pos], *kind)?;
                        slots.insert(slot_name.clone(), val);
                        cursor = &cursor[pos..];
                    } else {
                        return None;
                    }
                } else {
                    let val = parse_slot_value(cursor, *kind)?;
                    slots.insert(slot_name.clone(), val);
                    cursor = "";
                }
            }
        }
        i += 1;
    }
    if cursor.is_empty() {
        Some(slots)
    } else {
        None
    }
}

// Render an action menu line for `{{动作.NAME}}`.
pub fn format_action_menu(spec: &ActionSpec) -> String {
    let shown = slotize(&spec.格式);
    if spec.说明.is_empty() {
        shown
    } else {
        format!("{shown}  （{}）", spec.说明)
    }
}

// Turn `POST: {{内容}}` or `SCORE: {{分数:int}}` into `POST: <内容>` / `SCORE: <分数>`.
fn slotize(pattern: &str) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let raw = after[..end].trim();
                let name = raw
                    .split_once(':')
                    .map(|(n, _)| n.trim())
                    .unwrap_or(raw);
                out.push('<');
                out.push_str(name);
                out.push('>');
                rest = &after[end + 2..];
            }
            None => {
                out.push_str(&rest[start..]);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

