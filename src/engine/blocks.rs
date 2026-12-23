use std::collections::BTreeMap;

use crate::score::schema::{Score, Step};

// Flattened step blocks indexed by stable string ids, so a PC frame is just (block_id, step_idx).
pub struct BlockTable {
    blocks: BTreeMap<String, Vec<Step>>,
}

impl BlockTable {
    pub fn from_score(score: &Score) -> Self {
        let mut table = Self {
            blocks: BTreeMap::new(),
        };
        for (name, steps) in &score.flows {
            table.register(&format!("flow:{name}"), steps);
        }
        for (name, steps) in &score.segments {
            table.register(&format!("seg:{name}"), steps);
        }
        for (name, act) in &score.actions {
            table.register(&format!("act:{name}"), &act.执行);
        }
        table
    }

    fn register(&mut self, id: &str, steps: &[Step]) {
        self.blocks.insert(id.to_string(), steps.to_vec());
        for (i, step) in steps.iter().enumerate() {
            match step {
                Step::如果(s) => {
                    self.register(&format!("{id}.{i}.then"), &s.那么);
                    if !s.否则.is_empty() {
                        self.register(&format!("{id}.{i}.else"), &s.否则);
                    }
                }
                Step::重复(s) => self.register(&format!("{id}.{i}.body"), &s.步骤),
                Step::遍历(s) => self.register(&format!("{id}.{i}.body"), &s.步骤),
                _ => {}
            }
        }
    }

    pub fn get(&self, id: &str) -> &[Step] {
        self.blocks.get(id).map(Vec::as_slice).unwrap_or(&[])
    }
}
