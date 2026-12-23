// The result of a typecheck pass: errors plus a printable map of inferred globals and action slot types.
use std::collections::BTreeMap;

use super::Ty;

#[derive(Debug, Default)]
pub struct TypeReport {
    pub errors: Vec<String>,
    pub globals: BTreeMap<String, Ty>,
    pub action_slots: BTreeMap<String, BTreeMap<String, Ty>>,
}

impl TypeReport {
    pub fn format_types(&self) -> String {
        let mut lines = Vec::new();
        for (k, t) in &self.globals {
            lines.push(format!("  {k}: {}", t.display()));
        }
        for (act, slots) in &self.action_slots {
            if slots.is_empty() {
                continue;
            }
            let summary: Vec<String> = slots
                .iter()
                .map(|(k, v)| format!("{k}: {}", v.display()))
                .collect();
            lines.push(format!("  动作.{act}({}):", summary.join(", ")));
        }
        lines.join("\n")
    }
}
