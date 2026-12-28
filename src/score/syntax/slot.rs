// Slot type annotation and slot extraction for action reply formats
// (`{{n:int}}`, `{{品名:物.菜单表}}`, `{{目标:筛选(角色们, 存活=true, group='员工').name}}`).
use crate::score::syntax::brace;
use crate::score::syntax::expr::{parse_expr, Expr};
use crate::score::syntax::path::{Path, Root, Seg};

// Value type or candidate-expression annotation on a format slot.
#[derive(Debug, Clone, PartialEq)]
pub enum SlotKind {
    Str,
    Int,
    Float,
    Bool,
    // Candidate expression + optional trailing `.field` projection for matching.
    Expr { source: Expr, field: Option<String> },
}

// Parse a slot tag like `分数:int` or `目标:筛选(角色们, group='员工').name` into `(name, SlotKind)`.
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
        other => parse_slot_expr(other)?,
    };
    Ok((name.to_string(), kind))
}

fn is_ident(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_')
}

fn parse_slot_expr(raw: &str) -> Result<SlotKind, String> {
    let trimmed = raw.trim();
    // Handle `<call(...)>.<field>` (e.g. `筛选(角色们, 存活=true).name`).
    if let Some((head, tail)) = trimmed.rsplit_once('.') {
        if is_ident(tail) && head.trim_end().ends_with(')') {
            let source = parse_expr(head.trim())?;
            return Ok(SlotKind::Expr {
                source,
                field: Some(tail.to_string()),
            });
        }
    }
    let expr = parse_expr(trimmed)?;
    // Normalize `角色.<field>` / `角色们.<field>` into `source = 角色们, field = Some(<field>)`.
    if let Expr::Path(ref p) = expr {
        if matches!(p.root, Root::Role | Root::Roles) && p.segs.len() == 1 {
            if let Seg::Lit(f) = &p.segs[0] {
                return Ok(SlotKind::Expr {
                    source: Expr::Path(Path {
                        root: Root::Roles,
                        segs: Vec::new(),
                    }),
                    field: Some(f.clone()),
                });
            }
        }
    }
    Ok(SlotKind::Expr {
        source: expr,
        field: None,
    })
}

// Extract all declared slots and their value types from an action's `格式` pattern.
pub fn parse_format_slots(pattern: &str) -> Result<Vec<(String, SlotKind)>, String> {
    brace::pieces(pattern)
        .filter_map(|p| p.tag)
        .map(parse_slot_spec)
        .collect()
}
