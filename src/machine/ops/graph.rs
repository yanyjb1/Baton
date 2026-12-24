use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::{json, Value};

use crate::machine::ops::rng::Rng;
use crate::machine::ops::value::{as_num, str_list};
use crate::score::syntax::lexicon::OpId;

// Generic relation-graph operators: query, measure, transform, and rule-based edge creation.
// Non-graph `OpId`s (pure/query) map to `Value::Null`; callers dispatch through `call_op` first.
pub fn call_graph_op(op: OpId, args: &[Value], rng: &mut Rng) -> Value {
    match op {
        OpId::Reverse => in_neighbors(args),
        OpId::Mutual => mutual_neighbors(args),
        OpId::Common => common_neighbors(args),
        OpId::Reachable => k_hop_neighbors(args),
        OpId::OutDegree => out_degree(args),
        OpId::InDegree => in_degree(args),
        OpId::Distance => shortest_distance(args),
        OpId::Symmetrize => symmetrize(args),
        OpId::Transpose => transpose(args),
        OpId::Merge => merge_graphs(args, MergeMode::Union),
        OpId::Intersect => merge_graphs(args, MergeMode::Intersect),
        OpId::Subtract => merge_graphs(args, MergeMode::Diff),
        OpId::Rewire => rewire_graph(args, rng),
        OpId::ConnectByProb => connect_by_prob(args, rng),
        _ => Value::Null,
    }
}

enum MergeMode {
    Union,
    Intersect,
    Diff,
}

fn to_graph(v: Option<&Value>) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    let Some(map) = v.and_then(Value::as_object) else {
        return out;
    };
    for (k, val) in map {
        out.insert(k.clone(), str_list(val));
    }
    out
}

fn graph_to_json(g: BTreeMap<String, Vec<String>>) -> Value {
    let mut map = serde_json::Map::new();
    for (k, adj) in g {
        map.insert(k, Value::Array(adj.into_iter().map(|s| json!(s)).collect()));
    }
    Value::Object(map)
}

fn in_neighbors_vec(g: &BTreeMap<String, Vec<String>>, target: &str) -> Vec<String> {
    g.iter()
        .filter(|(_, tos)| tos.iter().any(|t| t == target))
        .map(|(from, _)| from.clone())
        .collect()
}

fn in_neighbors(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let target = args.get(1).and_then(Value::as_str).unwrap_or("");
    Value::Array(
        in_neighbors_vec(&g, target)
            .into_iter()
            .map(|s| json!(s))
            .collect(),
    )
}

fn mutual_neighbors(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let node = args.get(1).and_then(Value::as_str).unwrap_or("");
    let Some(outs) = g.get(node) else {
        return Value::Array(vec![]);
    };
    let out: Vec<Value> = outs
        .iter()
        .filter(|t| g.get(*t).is_some_and(|back| back.iter().any(|x| x == node)))
        .map(|t| json!(t))
        .collect();
    Value::Array(out)
}

fn common_neighbors(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let a = args.get(1).and_then(Value::as_str).unwrap_or("");
    let b = args.get(2).and_then(Value::as_str).unwrap_or("");
    let (Some(oa), Some(ob)) = (g.get(a), g.get(b)) else {
        return Value::Array(vec![]);
    };
    let set_b: BTreeSet<&str> = ob.iter().map(String::as_str).collect();
    let out: Vec<Value> = oa
        .iter()
        .filter(|x| set_b.contains(x.as_str()))
        .map(|x| json!(x))
        .collect();
    Value::Array(out)
}

fn k_hop_neighbors(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let start = args.get(1).and_then(Value::as_str).unwrap_or("");
    let k = args.get(2).and_then(as_num).unwrap_or(0.0).floor().max(0.0) as usize;
    if k == 0 || start.is_empty() {
        return Value::Array(vec![]);
    }
    let mut visited: BTreeSet<String> = BTreeSet::new();
    visited.insert(start.to_string());
    let mut queue: VecDeque<(String, usize)> = VecDeque::new();
    queue.push_back((start.to_string(), 0));
    let mut found = Vec::new();
    while let Some((cur, d)) = queue.pop_front() {
        if d >= k {
            continue;
        }
        if let Some(tos) = g.get(&cur) {
            for next in tos {
                if visited.insert(next.clone()) {
                    found.push(json!(next));
                    queue.push_back((next.clone(), d + 1));
                }
            }
        }
    }
    Value::Array(found)
}

fn out_degree(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let node = args.get(1).and_then(Value::as_str).unwrap_or("");
    json!(g.get(node).map(Vec::len).unwrap_or(0))
}

fn in_degree(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let node = args.get(1).and_then(Value::as_str).unwrap_or("");
    json!(in_neighbors_vec(&g, node).len())
}

// Directed BFS shortest path length; returns -1 when unreachable.
fn shortest_distance(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let start = args.get(1).and_then(Value::as_str).unwrap_or("");
    let goal = args.get(2).and_then(Value::as_str).unwrap_or("");
    if start.is_empty() || goal.is_empty() {
        return json!(-1);
    }
    if start == goal {
        return json!(0);
    }
    let mut visited: BTreeSet<String> = BTreeSet::new();
    visited.insert(start.to_string());
    let mut queue: VecDeque<(String, i64)> = VecDeque::new();
    queue.push_back((start.to_string(), 0));
    while let Some((cur, d)) = queue.pop_front() {
        if let Some(tos) = g.get(&cur) {
            for next in tos {
                if next == goal {
                    return json!(d + 1);
                }
                if visited.insert(next.clone()) {
                    queue.push_back((next.clone(), d + 1));
                }
            }
        }
    }
    json!(-1)
}

fn symmetrize(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let mut out = g.clone();
    for (u, tos) in &g {
        out.entry(u.clone()).or_default();
        for v in tos {
            let back = out.entry(v.clone()).or_default();
            if !back.contains(u) {
                back.push(u.clone());
            }
        }
    }
    graph_to_json(out)
}

fn transpose(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for u in g.keys() {
        out.entry(u.clone()).or_default();
    }
    for (u, tos) in g {
        for v in tos {
            let rev = out.entry(v).or_default();
            if !rev.contains(&u) {
                rev.push(u.clone());
            }
        }
    }
    graph_to_json(out)
}

fn merge_graphs(args: &[Value], mode: MergeMode) -> Value {
    let a = to_graph(args.first());
    let b = to_graph(args.get(1));
    let mut keys: BTreeSet<String> = a.keys().cloned().collect();
    if matches!(mode, MergeMode::Union) {
        keys.extend(b.keys().cloned());
    }
    let mut out = BTreeMap::new();
    for u in keys {
        let la = a.get(&u).cloned().unwrap_or_default();
        let lb = b.get(&u).cloned().unwrap_or_default();
        let merged = match mode {
            MergeMode::Union => {
                let mut res = la;
                for x in lb {
                    if !res.contains(&x) {
                        res.push(x);
                    }
                }
                res
            }
            MergeMode::Intersect => la.into_iter().filter(|x| lb.contains(x)).collect(),
            MergeMode::Diff => la.into_iter().filter(|x| !lb.contains(x)).collect(),
        };
        out.insert(u, merged);
    }
    graph_to_json(out)
}

// Randomly rewire each existing directed edge with probability p to an unconnected node from `candidates`.
fn rewire_graph(args: &[Value], rng: &mut Rng) -> Value {
    let g = to_graph(args.first());
    let candidates = args.get(1).map(str_list).unwrap_or_default();
    let p = args.get(2).and_then(as_num).unwrap_or(0.0);
    let mut out = BTreeMap::new();
    for (from, mut adj) in g {
        let snapshot = adj.clone();
        for target in snapshot {
            if !rng.chance(p) {
                continue;
            }
            let pool: Vec<&String> = candidates
                .iter()
                .filter(|c| *c != &from && !adj.contains(*c))
                .collect();
            if !pool.is_empty() {
                let pick = pool[rng.gen_range(0, pool.len())].clone();
                adj.retain(|x| x != &target);
                adj.push(pick);
            }
        }
        out.insert(from, adj);
    }
    graph_to_json(out)
}

// Connect each ordered pair (u != v) from `sources` x `targets` independently with probability p.
fn connect_by_prob(args: &[Value], rng: &mut Rng) -> Value {
    let sources = args.first().map(str_list).unwrap_or_default();
    let targets = args.get(1).map(str_list).unwrap_or_default();
    let p = args.get(2).and_then(as_num).unwrap_or(0.0);
    let mut out = BTreeMap::new();
    for u in &sources {
        let mut adj = Vec::new();
        for v in &targets {
            if v != u && rng.chance(p) && !adj.contains(v) {
                adj.push(v.clone());
            }
        }
        out.insert(u.clone(), adj);
    }
    graph_to_json(out)
}
