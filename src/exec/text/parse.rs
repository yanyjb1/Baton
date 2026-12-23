use std::collections::BTreeMap;


use crate::score::schema::ActionSpec;

// Slots extracted from one reply line that matched an `ActionSpec.格式`.
#[derive(Debug, Clone)]
pub struct MatchedAction {
    pub slots: BTreeMap<String, String>,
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
    Slot(&'a str),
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
            parts.push(PatternPart::Slot(after[..end].trim()));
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

fn match_parts(input: &str, parts: &[PatternPart<'_>]) -> Option<BTreeMap<String, String>> {
    let mut slots = BTreeMap::new();
    let mut cursor = input;
    let mut i = 0;
    while i < parts.len() {
        match parts[i] {
            PatternPart::Lit(lit) => {
                cursor = cursor.strip_prefix(lit)?;
            }
            PatternPart::Slot(slot_name) => {
                if i + 1 < parts.len() {
                    if let PatternPart::Lit(next_lit) = parts[i + 1] {
                        let pos = cursor.find(next_lit)?;
                        let val = &cursor[..pos];
                        if val.is_empty() {
                            return None;
                        }
                        slots.insert(slot_name.to_string(), val.trim().to_string());
                        cursor = &cursor[pos..];
                    } else {
                        return None;
                    }
                } else {
                    if cursor.is_empty() {
                        return None;
                    }
                    slots.insert(slot_name.to_string(), cursor.trim().to_string());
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

// Turn `POST: {{内容}}` into `POST: <内容>` for the menu the model reads.
fn slotize(pattern: &str) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                out.push('<');
                out.push_str(after[..end].trim());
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

