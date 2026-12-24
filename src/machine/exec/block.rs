// Flattened step blocks indexed by stable string ids, so a PC frame is just (block_id, step_idx).
use std::collections::BTreeMap;

use crate::score::ast::step;
use crate::score::schema::{Score, Step};

pub struct BlockTable {
    blocks: BTreeMap<String, Vec<Step>>,
}

impl BlockTable {
    pub fn from_score(score: &Score) -> Self {
        let mut table = Self {
            blocks: BTreeMap::new(),
        };
        table.register("outline", &score.outline);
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
            for (branch, kids) in step::children(step) {
                if kids.is_empty() {
                    continue;
                }
                self.register(&format!("{id}.{i}.{}", branch.id()), kids);
            }
        }
    }

    pub fn get(&self, id: &str) -> &[Step] {
        self.blocks.get(id).map(Vec::as_slice).unwrap_or(&[])
    }
}
