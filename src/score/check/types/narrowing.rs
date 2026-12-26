// Control-flow narrowing: refine local variable types inside `如果` branches from the condition shape.
use std::collections::BTreeMap;

use crate::score::syntax::expr::{BinOp, CallArg, Expr};
use crate::score::syntax::path::Path;

use super::env::TypeEnv;
use super::path::lookup_path;
use super::Ty;

pub(super) fn apply_narrowing(
    cond: &Expr,
    env: &TypeEnv,
    then_locals: &mut BTreeMap<String, Ty>,
    else_locals: &mut BTreeMap<String, Ty>,
) {
    match cond {
        Expr::Call { name, args }
            if crate::score::syntax::lexicon::QUERY_FUNCS[2].matches(name) =>
        {
            if let Some(CallArg::Expr(Expr::Path(p))) = args.first() {
                narrow_present(p, env, then_locals, else_locals);
            }
        }
        Expr::Binary { op, lhs, rhs } if matches!(op, BinOp::Ne | BinOp::Eq) => {
            if let (Expr::Path(p), Expr::Null) | (Expr::Null, Expr::Path(p)) =
                (lhs.as_ref(), rhs.as_ref())
            {
                if *op == BinOp::Ne {
                    narrow_present(p, env, then_locals, else_locals);
                } else {
                    narrow_present(p, env, else_locals, then_locals);
                }
            }
        }
        _ => {}
    }
}

fn narrow_present(
    p: &Path,
    env: &TypeEnv,
    present: &mut BTreeMap<String, Ty>,
    absent: &mut BTreeMap<String, Ty>,
) {
    let Some(name) = p.as_local() else {
        return;
    };
    let cur = lookup_path(p, env, present);
    present.insert(name.to_string(), cur.non_null());
    absent.insert(name.to_string(), Ty::Null);
}
