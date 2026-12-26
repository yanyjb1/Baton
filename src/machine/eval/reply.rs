use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::machine::state::checkpoint::Checkpoint;
use crate::score::schema::ActionSpec;
use crate::score::syntax::brace;
use crate::score::syntax::lexicon::resolve_role_field;
use crate::score::syntax::path::{Path, Root, Seg};
use crate::score::syntax::slot::{parse_slot_spec, SlotKind};

// Slots extracted from one reply line that matched an `ActionSpec.格式`.
#[derive(Debug, Clone)]
pub struct MatchedAction {
    pub slots: BTreeMap<String, Value>,
}

fn parse_slot_value(raw: &str, kind: &SlotKind, cp: &Checkpoint) -> Option<Value> {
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
        SlotKind::Path(path) => resolve_path_slot(t, path, cp),
    }
}

fn lit_segs(path: &Path) -> Vec<&str> {
    path.segs
        .iter()
        .filter_map(|s| match s {
            Seg::Lit(k) => Some(k.as_str()),
            Seg::Dyn(_) => None,
        })
        .collect()
}

fn value_matches_str(v: &Value, target: &str) -> bool {
    match v {
        Value::String(s) => s == target,
        Value::Number(n) => n.to_string() == target,
        Value::Bool(b) => b.to_string() == target,
        _ => false,
    }
}

fn descend_static<'a>(mut cur: &'a Value, segs: &[&str]) -> Option<&'a Value> {
    for &s in segs {
        cur = match cur {
            Value::Object(map) => map.get(s)?,
            Value::Array(arr) => arr.get(s.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

fn match_object_slot(cur: &Value, segs: &[&str], target: &str) -> bool {
    match segs.split_first() {
        None => match cur {
            Value::Object(map) => map.contains_key(target),
            Value::Array(arr) => arr.iter().any(|v| value_matches_str(v, target)),
            other => value_matches_str(other, target),
        },
        Some((&head, tail)) => match cur {
            Value::Object(map) => map
                .get(head)
                .is_some_and(|next| match_object_slot(next, tail, target)),
            Value::Array(arr) => arr
                .iter()
                .any(|item| match_object_slot(item, segs, target)),
            _ => false,
        },
    }
}

fn resolve_path_slot(target: &str, path: &Path, cp: &Checkpoint) -> Option<Value> {
    let segs = lit_segs(path);
    match path.root {
        Root::Role => {
            if segs.is_empty() {
                return cp.roles.contains_key(target).then(|| json!(target));
            }
            let first = resolve_role_field(segs[0]).unwrap_or(segs[0]);
            let tail = &segs[1..];
            for role_id in cp.ordered_roles() {
                let Some(val) = cp
                    .roles
                    .get(&role_id)
                    .and_then(Value::as_object)
                    .and_then(|m| m.get(first))
                    .and_then(|v| descend_static(v, tail))
                else {
                    continue;
                };
                if value_matches_str(val, target) {
                    return Some(json!(role_id));
                }
            }
            None
        }
        Root::Object => {
            let (&first, tail) = segs.split_first()?;
            let root = cp.objects.get(first)?;
            match_object_slot(root, tail, target).then(|| json!(target))
        }
        _ => None,
    }
}

// Match one line strictly against an action pattern; aliases only relabel the leading keyword.
pub fn match_action_line(line: &str, spec: &ActionSpec, cp: &Checkpoint) -> Option<MatchedAction> {
    if let Some(m) = match_parts(line, &split_pattern(&spec.格式), cp) {
        return Some(MatchedAction { slots: m });
    }
    for alias in &spec.aliases {
        let mut pat = spec.格式.clone();
        if let Some(canon) = leading_keyword(&spec.格式) {
            if let Some(rest) = pat.strip_prefix(&canon) {
                pat = format!("{alias}{rest}");
            }
        }
        if let Some(m) = match_parts(line, &split_pattern(&pat), cp) {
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
                if let Some(m) = match_action_line(line, spec, cp) {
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
                        let val = parse_slot_value(&cursor[..pos], kind, cp)?;
                        slots.insert(slot_name.clone(), val);
                        cursor = &cursor[pos..];
                    } else {
                        return None;
                    }
                } else {
                    let val = parse_slot_value(cursor, kind, cp)?;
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
