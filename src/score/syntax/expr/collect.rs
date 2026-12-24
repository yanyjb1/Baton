// Static traversal of an expression AST collecting every called function name, for non-executing checks.

use super::ast::{CallArg, Expr};

// Collect all called function names so `baton check` can reject inline RNG ops and detect recursion.
pub fn collect_expr_calls(expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::Call { name, args } => {
            out.push(name.clone());
            for arg in args {
                match arg {
                    CallArg::Expr(e) | CallArg::Named { value: e, .. } => {
                        collect_expr_calls(e, out)
                    }
                }
            }
        }
        Expr::List(items) => {
            for e in items {
                collect_expr_calls(e, out);
            }
        }
        Expr::Unary { rhs, .. } => collect_expr_calls(rhs, out),
        Expr::Binary { lhs, rhs, .. } => {
            collect_expr_calls(lhs, out);
            collect_expr_calls(rhs, out);
        }
        _ => {}
    }
}
