// Step tree navigation shared by static checks, block indexing, and the inline interpreter.
use crate::score::schema::{CallTarget, Step};
use crate::score::syntax::expr::Expr;

// Which child step block a compound step owns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Branch {
    Then,
    ElseIf(usize),
    Else,
    Body,
    Picked,
    Rest,
}

impl Branch {
    pub fn loc(self) -> String {
        match self {
            Branch::Then => "那么".to_string(),
            Branch::ElseIf(i) => format!("否则如果[{i}]"),
            Branch::Else => "否则".to_string(),
            Branch::Body => "步骤".to_string(),
            Branch::Picked => "选中".to_string(),
            Branch::Rest => "未中".to_string(),
        }
    }

    pub fn id(self) -> String {
        match self {
            Branch::Then => "then".to_string(),
            Branch::ElseIf(i) => format!("elif{i}"),
            Branch::Else => "else".to_string(),
            Branch::Body => "body".to_string(),
            Branch::Picked => "picked".to_string(),
            Branch::Rest => "rest".to_string(),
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
        Step::抽卡(s) => vec![(Branch::Picked, &s.选中), (Branch::Rest, &s.未中)],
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

// Visit every expression embedded in read-only inline positions of a step (excluding child blocks).
pub fn visit_inline_exprs(step: &Step, f: &mut impl FnMut(&Expr)) {
    match step {
        Step::加入(s) => s.值.visit_exprs(f),
        Step::移除(s) => {
            if let Some(v) = &s.值 {
                v.visit_exprs(f);
            }
        }
        Step::记录(v) => v.visit_exprs(f),
        Step::新建(s) => s.字段.values().for_each(|v| v.visit_exprs(f)),
        Step::说(s) => {
            s.对象.visit_exprs(f);
            s.内容.visit_exprs(f);
        }
        Step::探针(p) => p.话术.visit_exprs(f),
        Step::重问(r) => r.角色.visit_exprs(f),
        Step::推进回合(Some(spec)) => spec.延续.values().for_each(|e| e.visit(f)),
        Step::调用(CallTarget::Func { args, .. }) => args.iter().for_each(|a| a.expr().visit(f)),
        _ => {}
    }
}
