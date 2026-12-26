// Slot type annotation and slot extraction for action reply formats (`{{n:int}}`, `{{目标:角色.name}}`).
use crate::score::syntax::brace;
use crate::score::syntax::path::{Path, Root, Seg};

// Value type or lookup-path annotation on a format slot.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotKind {
    Str,
    Int,
    Float,
    Bool,
    Path(Path),
}

// Parse a slot tag like `分数:int` or `目标:角色.name` into `(name, SlotKind)`.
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
        other => match parse_slot_path(other) {
            Some(path) => SlotKind::Path(path),
            None => {
                return Err(format!(
                    "不支持的槽位类型 `:{other}`（支持 str / int / float / bool，或 角色.<字段> / 物.<路径> 查找）"
                ));
            }
        },
    };
    Ok((name.to_string(), kind))
}

fn parse_slot_path(raw: &str) -> Option<Path> {
    let path = Path::parse(raw).ok()?;
    if !path.segs.iter().all(|s| matches!(s, Seg::Lit(_))) {
        return None;
    }
    match path.root {
        Root::Role => Some(path),
        Root::Object if !path.segs.is_empty() => Some(path),
        _ => None,
    }
}

// Extract all declared slots and their value types from an action's `格式` pattern.
pub fn parse_format_slots(pattern: &str) -> Result<Vec<(String, SlotKind)>, String> {
    brace::pieces(pattern)
        .filter_map(|p| p.tag)
        .map(parse_slot_spec)
        .collect()
}
