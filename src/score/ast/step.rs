// Step tree navigation shared by static checks, block indexing, and the inline interpreter.
use crate::score::schema::Step;

// Which child step block a compound step owns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branch {
    Then,
    ElseIf(usize),
    Else,
    Body,
}

impl Branch {
    // Chinese location suffix used in check diagnostics.
    pub fn loc(self) -> String {
        match self {
            Branch::Then => "那么".to_string(),
            Branch::ElseIf(i) => format!("否则如果[{i}]"),
            Branch::Else => "否则".to_string(),
            Branch::Body => "步骤".to_string(),
        }
    }

    // Block-id suffix used by `BlockTable`.
    pub fn id(self) -> String {
        match self {
            Branch::Then => "then".to_string(),
            Branch::ElseIf(i) => format!("elif{i}"),
            Branch::Else => "else".to_string(),
            Branch::Body => "body".to_string(),
        }
    }
}

// Child step blocks of a compound step, in source order.
pub fn children(step: &Step) -> Vec<(Branch, &[Step])> {
    match step {
        Step::如果(s) => {
            let mut out = Vec::with_capacity(2 + s.否则如果.len());
            out.push((Branch::Then, s.那么.as_slice()));
            for (i, arm) in s.否则如果.iter().enumerate() {
                out.push((Branch::ElseIf(i), arm.那么.as_slice()));
            }
            out.push((Branch::Else, s.否则.as_slice()));
            out
        }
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
