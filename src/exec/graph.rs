use std::collections::{BTreeMap, BTreeSet, VecDeque};

use serde_json::{json, Value};

use crate::exec::ops::{as_num, Rng};

// Generic relation-graph operators: query, measure, transform, and rule-based edge creation.
pub fn call_graph_op(name: &str, args: &[Value], rng: &mut Rng) -> Option<Value> {
    match name {
        "反向" | "reverse" => Some(in_neighbors(args)),
        "双向" | "mutual" => Some(mutual_neighbors(args)),
        "共同连接" | "common" => Some(common_neighbors(args)),
        "几步可达" | "reachable" => Some(k_hop_neighbors(args)),
        "连出数" | "out_degree" => Some(out_degree(args)),
        "连入数" | "in_degree" => Some(in_degree(args)),
        "最短距离" | "distance" => Some(shortest_distance(args)),
        "变双向" | "symmetrize" => Some(symmetrize(args)),
        "反转" | "transpose" => Some(transpose(args)),
        "合并关系" | "merge" => Some(merge_graphs(args, MergeMode::Union)),
        "共同关系" | "intersect" => Some(merge_graphs(args, MergeMode::Intersect)),
        "减去关系" | "subtract" => Some(merge_graphs(args, MergeMode::Diff)),
        "随机重连" | "rewire" => Some(rewire_graph(args, rng)),
        "按概率连边" | "connect_by_prob" => Some(connect_by_prob(args, rng)),
        _ => None,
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
        out.insert(k.clone(), str_list(Some(val)));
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

fn str_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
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
    let candidates = str_list(args.get(1));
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
    let sources = str_list(args.first());
    let targets = str_list(args.get(1));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graph_queries_and_metrics_work() {
        let mut rng = Rng::from_seed(1);
        let g = json!({
            "a": ["b", "c"],
            "b": ["a", "d"],
            "c": ["d"],
            "d": []
        });
        assert_eq!(
            call_graph_op("反向", &[g.clone(), json!("d")], &mut rng).unwrap(),
            json!(["b", "c"])
        );
        assert_eq!(
            call_graph_op("双向", &[g.clone(), json!("a")], &mut rng).unwrap(),
            json!(["b"])
        );
        assert_eq!(
            call_graph_op("共同连接", &[g.clone(), json!("b"), json!("c")], &mut rng).unwrap(),
            json!(["d"])
        );
        assert_eq!(
            call_graph_op("几步可达", &[g.clone(), json!("a"), json!(2)], &mut rng).unwrap(),
            json!(["b", "c", "d"])
        );
        assert_eq!(
            call_graph_op("连出数", &[g.clone(), json!("a")], &mut rng).unwrap(),
            json!(2)
        );
        assert_eq!(
            call_graph_op("连入数", &[g.clone(), json!("d")], &mut rng).unwrap(),
            json!(2)
        );
        assert_eq!(
            call_graph_op("最短距离", &[g.clone(), json!("a"), json!("d")], &mut rng).unwrap(),
            json!(2)
        );
        assert_eq!(
            call_graph_op("最短距离", &[g, json!("d"), json!("a")], &mut rng).unwrap(),
            json!(-1)
        );
    }

    #[test]
    fn graph_transforms_and_prob_connect_work() {
        let mut rng = Rng::from_seed(42);
        let a = json!({ "r0": ["r1"], "r1": ["r2"], "r2": [] });
        let b = json!({ "r0": ["r1", "r2"], "r1": [], "r2": ["r0"] });

        let sym = call_graph_op("变双向", &[a.clone()], &mut rng).unwrap();
        assert_eq!(sym["r1"], json!(["r2", "r0"]));

        let rev = call_graph_op("反转", &[a.clone()], &mut rng).unwrap();
        assert_eq!(rev["r1"], json!(["r0"]));
        assert_eq!(rev["r2"], json!(["r1"]));

        let diff = call_graph_op("减去关系", &[b.clone(), a.clone()], &mut rng).unwrap();
        assert_eq!(diff["r0"], json!(["r2"]));

        let inter = call_graph_op("共同关系", &[b.clone(), a.clone()], &mut rng).unwrap();
        assert_eq!(inter["r0"], json!(["r1"]));

        let uni = call_graph_op("合并关系", &[b, a], &mut rng).unwrap();
        assert_eq!(uni["r0"], json!(["r1", "r2"]));

        let nodes = json!(["r0", "r1", "r2"]);
        let full = call_graph_op("按概率连边", &[nodes.clone(), nodes.clone(), json!(1.0)], &mut rng)
            .unwrap();
        assert_eq!(full["r0"], json!(["r1", "r2"]));

        let rewired =
            call_graph_op("随机重连", &[full, nodes, json!(0.5)], &mut rng).unwrap();
        assert_eq!(rewired["r0"].as_array().unwrap().len(), 2);
    }
}
