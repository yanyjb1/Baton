// Single entry for running a built-in operator by `OpId`. Exhaustive over every variant so adding
// a new operator fails to compile until it is routed here. Query ops are handled in the expression
// layer (they need checkpoint access), so they are inert here.
use serde_json::Value;

use crate::machine::ops::rng::Rng;
use crate::machine::ops::{builtin, graph};
use crate::score::syntax::lexicon::OpId;

pub fn call_op(op: OpId, args: &[Value], rng: &mut Rng) -> Value {
    match op {
        OpId::Clamp
        | OpId::Max
        | OpId::Min
        | OpId::Chance
        | OpId::RandFloat
        | OpId::RandInt
        | OpId::Choose
        | OpId::Shuffle
        | OpId::Count
        | OpId::Take
        | OpId::TakeLast
        | OpId::Sort
        | OpId::Contains
        | OpId::Difference
        | OpId::Floor
        | OpId::Allocate
        | OpId::Concat
        | OpId::Default
        | OpId::ToInt
        | OpId::ToFloat
        | OpId::Index
        | OpId::ToBool => builtin::call_builtin(op, args, rng),
        OpId::Reverse
        | OpId::Mutual
        | OpId::Common
        | OpId::Reachable
        | OpId::OutDegree
        | OpId::InDegree
        | OpId::Distance
        | OpId::Symmetrize
        | OpId::Transpose
        | OpId::Merge
        | OpId::Intersect
        | OpId::Subtract
        | OpId::Rewire
        | OpId::ConnectByProb => graph::call_graph_op(op, args, rng),
        OpId::Filter | OpId::Find | OpId::Exists => Value::Null,
    }
}
