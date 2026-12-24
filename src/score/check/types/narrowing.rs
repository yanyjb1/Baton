// Control-flow narrowing: refine local variable types inside `如果` branches from the condition shape.
use std::collections::BTreeMap;

use crate::score::syntax::expr::{BinOp, CallArg, Expr};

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
        Expr::Call { name, args } if name == "存在" || name == "exists" => {
            if let Some(CallArg::Expr(Expr::Path(p))) = args.first() {
                if !p.contains('.') && !p.contains('[') {
                    let cur = lookup_path(p, env, then_locals);
                    then_locals.insert(p.clone(), cur.non_null());
                    else_locals.insert(p.clone(), Ty::Null);
                }
            }
        }
        Expr::Binary {
            op: BinOp::Ne,
            lhs,
            rhs,
        } => {
            if let (Expr::Path(p), Expr::Null) | (Expr::Null, Expr::Path(p)) =
                (lhs.as_ref(), rhs.as_ref())
            {
                if !p.contains('.') && !p.contains('[') {
                    let cur = lookup_path(p, env, then_locals);
                    then_locals.insert(p.clone(), cur.non_null());
                    else_locals.insert(p.clone(), Ty::Null);
                }
            }
        }
        Expr::Binary {
            op: BinOp::Eq,
            lhs,
            rhs,
        } => {
            if let (Expr::Path(p), Expr::Null) | (Expr::Null, Expr::Path(p)) =
                (lhs.as_ref(), rhs.as_ref())
            {
                if !p.contains('.') && !p.contains('[') {
                    let cur = lookup_path(p, env, else_locals);
                    then_locals.insert(p.clone(), Ty::Null);
                    else_locals.insert(p.clone(), cur.non_null());
                }
            }
        }
        _ => {}
    }
}
