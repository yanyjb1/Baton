use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::machine::eval::expr::eval_expr_read;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::ActionSpec;
use crate::score::syntax::brace;
use crate::score::syntax::expr::Expr;
use crate::score::syntax::lexicon::resolve_role_field;
use crate::score::syntax::path::{Path, Seg};
use crate::score::syntax::slot::{parse_slot_spec, SlotKind};

// Slots extracted from one reply line that matched an `ActionSpec.格式`.
#[derive(Debug, Clone)]
pub struct MatchedAction {
    pub slots: BTreeMap<String, Value>,
}

fn parse_slot_value(raw: &str, kind: &SlotKind, cp: &Checkpoint, actor: &str) -> Option<Value> {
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
        SlotKind::Expr { source, field } => slot_candidates(source, field.as_deref(), cp, actor)
            .into_iter()
            .find(|(display, _)| display == t)
            .map(|(_, val)| val),
    }
}

fn scalar_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn collect_projected(items: &[Value], field: &str, cp: &Checkpoint) -> Vec<(String, Value)> {
    let role_key = resolve_role_field(field).unwrap_or(field);
    let mut out = Vec::new();
    for item in items {
        if let Some(id) = item.as_str() {
            if let Some(role_map) = cp.roles.get(id).and_then(Value::as_object) {
                if let Some(text) = role_map.get(role_key).and_then(scalar_text) {
                    out.push((text, json!(id)));
                }
                continue;
            }
        }
        if let Some(val) = item.as_object().and_then(|m| m.get(field)) {
            if let Some(text) = scalar_text(val) {
                out.push((text, val.clone()));
            }
        }
    }
    out
}

// Evaluate a slot's candidate expression into `(matched_text, bound_value)` pairs.
pub(crate) fn slot_candidates(
    source: &Expr,
    field: Option<&str>,
    cp: &Checkpoint,
    actor: &str,
) -> Vec<(String, Value)> {
    let mut scope = BTreeMap::new();
    if !actor.is_empty() {
        scope.insert("role".to_string(), json!(actor));
    }
    let val = eval_expr_read(cp, source, &scope).unwrap_or(Value::Null);
    if let Some(f) = field {
        return match val {
            Value::Array(items) => collect_projected(&items, f, cp),
            _ => Vec::new(),
        };
    }
    match val {
        Value::Object(map) => map.keys().map(|k| (k.clone(), json!(k))).collect(),
        Value::Array(items) => items
            .into_iter()
            .filter_map(|v| scalar_text(&v).map(|t| (t, v)))
            .collect(),
        Value::Null => {
            // Fallback for `<object-list>.<field>` paths such as `物.饮品.品牌名`.
            if let Expr::Path(p) = source {
                if let Some((Seg::Lit(last), init)) = p.segs.split_last() {
                    if !init.is_empty() {
                        let parent = Expr::Path(Path {
                            root: p.root.clone(),
                            segs: init.to_vec(),
                        });
                        if let Ok(Value::Array(items)) = eval_expr_read(cp, &parent, &scope) {
                            return collect_projected(&items, last, cp);
                        }
                    }
                }
            }
            Vec::new()
        }
        other => scalar_text(&other)
            .map(|t| vec![(t, other)])
            .unwrap_or_default(),
    }
}

// Match one line strictly against an action pattern; aliases only relabel the leading keyword.
pub fn match_action_line(
    line: &str,
    spec: &ActionSpec,
    cp: &Checkpoint,
    actor: &str,
) -> Option<MatchedAction> {
    if let Some(m) = match_parts(line, &split_pattern(&spec.格式), cp, actor) {
        return Some(MatchedAction { slots: m });
    }
    for alias in &spec.aliases {
        let mut pat = spec.格式.clone();
        if let Some(canon) = leading_keyword(&spec.格式) {
            if let Some(rest) = pat.strip_prefix(&canon) {
                pat = format!("{alias}{rest}");
            }
        }
        if let Some(m) = match_parts(line, &split_pattern(&pat), cp, actor) {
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
    cp: &Checkpoint,
    actor: &str,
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
                if let Some(m) = match_action_line(line, spec, cp, actor) {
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
    for piece in brace::pieces(pattern) {
        if !piece.text.is_empty() {
            parts.push(PatternPart::Lit(piece.text));
        }
        if let Some(tag) = piece.tag {
            let (name, kind) =
                parse_slot_spec(tag).unwrap_or_else(|_| (tag.to_string(), SlotKind::Str));
            parts.push(PatternPart::Slot(name, kind));
        }
    }
    parts
}

fn match_parts(
    input: &str,
    parts: &[PatternPart<'_>],
    cp: &Checkpoint,
    actor: &str,
) -> Option<BTreeMap<String, Value>> {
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
                        let val = parse_slot_value(&cursor[..pos], kind, cp, actor)?;
                        slots.insert(slot_name.clone(), val);
                        cursor = &cursor[pos..];
                    } else {
                        return None;
                    }
                } else {
                    let val = parse_slot_value(cursor, kind, cp, actor)?;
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
    for piece in brace::pieces(pattern) {
        out.push_str(piece.text);
        if let Some(tag) = piece.tag {
            let name = tag.split_once(':').map(|(n, _)| n.trim()).unwrap_or(tag);
            out.push('<');
            out.push_str(name);
            out.push('>');
        }
    }
    out
}
