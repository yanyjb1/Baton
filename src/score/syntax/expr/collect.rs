// Static traversal of an expression AST collecting every called function name, for non-executing checks.

use super::ast::{Expr, Expr::Call};

// Collect all called function names so `baton check` can reject inline RNG ops and detect recursion.
pub fn collect_expr_calls(expr: &Expr, out: &mut Vec<String>) {
    expr.visit(&mut |e| {
        if let Call { name, .. } = e {
            out.push(name.clone());
        }
    });
}
