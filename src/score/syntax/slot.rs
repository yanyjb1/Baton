// Slot type annotation and slot extraction for action reply formats (`{{n:int}}`, `{{x:float}}`).
use crate::score::syntax::brace;

// Pure value type annotation on a format slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotKind {
    Str,
    Int,
    Float,
    Bool,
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
    brace::pieces(pattern)
        .filter_map(|p| p.tag)
        .map(parse_slot_spec)
        .collect()
}
