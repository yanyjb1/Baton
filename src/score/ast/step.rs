// Step tree navigation shared by static checks, block indexing, and the inline interpreter.
use crate::score::schema::Step;

// Which child step block a compound step owns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branch {
    Then,
    Else,
    Body,
}

impl Branch {
    // Chinese location suffix used in check diagnostics.
    pub fn loc(self) -> &'static str {
        match self {
            Branch::Then => "那么",
            Branch::Else => "否则",
            Branch::Body => "步骤",
        }
    }

    // Block-id suffix used by `BlockTable`.
    pub fn id(self) -> &'static str {
        match self {
            Branch::Then => "then",
            Branch::Else => "else",
            Branch::Body => "body",
        }
    }
}

// Child step blocks of a compound step, in source order.
pub fn children(step: &Step) -> Vec<(Branch, &[Step])> {
    match step {
        Step::如果(s) => vec![(Branch::Then, &s.那么), (Branch::Else, &s.否则)],
        Step::重复(s) => vec![(Branch::Body, &s.步骤)],
        Step::遍历(s) => vec![(Branch::Body, &s.步骤)],
        _ => Vec::new(),
    }
}

// Depth-first walk over a step list and every nested block, passing each step with its location.
pub fn walk<'a>(steps: &'a [Step], ctx: &str, visit: &mut impl FnMut(&'a Step, &str)) {
    for (i, step) in steps.iter().enumerate() {
        let loc = format!("{ctx}[{i}]");
        visit(step, &loc);
        for (branch, kids) in children(step) {
            walk(kids, &format!("{loc}.{}", branch.loc()), visit);
        }
    }
}
