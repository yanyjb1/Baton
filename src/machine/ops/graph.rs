use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::{json, Value};

use crate::machine::ops::rng::Rng;
use crate::machine::ops::value::{as_num, str_list};
use crate::score::syntax::lexicon::OpId;

// Generic relation-graph operators: query, measure, transform, and rule-based edge creation.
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

type Graph = BTreeMap<String, Vec<String>>;

fn str_arg(args: &[Value], idx: usize) -> &str {
    args.get(idx).and_then(Value::as_str).unwrap_or("")
}

fn json_strings(items: impl Iterator<Item = String>) -> Value {
    Value::Array(items.map(|s| json!(s)).collect())
}

fn to_graph(v: Option<&Value>) -> Graph {
    let Some(map) = v.and_then(Value::as_object) else {
        return Graph::new();
    };
    map.iter()
        .map(|(k, val)| (k.clone(), str_list(val)))
        .collect()
}

fn graph_to_json(g: Graph) -> Value {
    let map: serde_json::Map<String, Value> = g
        .into_iter()
        .map(|(k, adj)| (k, json_strings(adj.into_iter())))
        .collect();
    Value::Object(map)
}

fn in_neighbors_vec(g: &Graph, target: &str) -> Vec<String> {
    g.iter()
        .filter(|(_, tos)| tos.iter().any(|t| t == target))
        .map(|(from, _)| from.clone())
        .collect()
}

fn in_neighbors(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    json_strings(in_neighbors_vec(&g, str_arg(args, 1)).into_iter())
}

fn mutual_neighbors(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let node = str_arg(args, 1);
    let Some(outs) = g.get(node) else {
        return json_strings(std::iter::empty());
    };
    let out: Vec<String> = outs
        .iter()
        .filter(|t| g.get(*t).is_some_and(|back| back.iter().any(|x| x == node)))
        .cloned()
        .collect();
    json_strings(out.into_iter())
}

fn common_neighbors(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let (Some(oa), Some(ob)) = (g.get(str_arg(args, 1)), g.get(str_arg(args, 2))) else {
        return json_strings(std::iter::empty());
    };
    let set_b: BTreeSet<&str> = ob.iter().map(String::as_str).collect();
    let out: Vec<String> = oa
        .iter()
        .filter(|x| set_b.contains(x.as_str()))
        .cloned()
        .collect();
    json_strings(out.into_iter())
}

fn k_hop_neighbors(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let start = str_arg(args, 1);
    let k = args.get(2).and_then(as_num).unwrap_or(0.0).floor().max(0.0) as usize;
    if k == 0 || start.is_empty() {
        return json_strings(std::iter::empty());
    }
    let mut visited: BTreeSet<String> = BTreeSet::from([start.to_string()]);
    let mut queue: VecDeque<(String, usize)> = VecDeque::from([(start.to_string(), 0)]);
    let mut found = Vec::new();
    while let Some((cur, d)) = queue.pop_front() {
        if d >= k {
            continue;
        }
        if let Some(tos) = g.get(&cur) {
            for next in tos {
                if visited.insert(next.clone()) {
                    found.push(next.clone());
                    queue.push_back((next.clone(), d + 1));
                }
            }
        }
    }
    json_strings(found.into_iter())
}

fn out_degree(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    json!(g.get(str_arg(args, 1)).map(Vec::len).unwrap_or(0))
}

fn in_degree(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    json!(in_neighbors_vec(&g, str_arg(args, 1)).len())
}

// Directed BFS shortest path length; returns -1 when unreachable.
fn shortest_distance(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let (start, goal) = (str_arg(args, 1), str_arg(args, 2));
    if start.is_empty() || goal.is_empty() {
        return json!(-1);
    }
    if start == goal {
        return json!(0);
    }
    let mut visited: BTreeSet<String> = BTreeSet::from([start.to_string()]);
    let mut queue: VecDeque<(String, i64)> = VecDeque::from([(start.to_string(), 0)]);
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

// Add the reverse of every edge, keeping existing adjacency entries.
fn add_reverse_edges(g: &Graph) -> Graph {
    let mut out = g.clone();
    for (u, tos) in g {
        out.entry(u.clone()).or_default();
        for v in tos {
            let back = out.entry(v.clone()).or_default();
            if !back.contains(u) {
                back.push(u.clone());
            }
        }
    }
    out
}

fn symmetrize(args: &[Value]) -> Value {
    graph_to_json(add_reverse_edges(&to_graph(args.first())))
}

fn transpose(args: &[Value]) -> Value {
    let g = to_graph(args.first());
    let mut out: Graph = Graph::new();
    for (u, tos) in g {
        out.entry(u.clone()).or_default();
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
    let mut out = Graph::new();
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
    let mut out = Graph::new();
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
    let mut out = Graph::new();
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
