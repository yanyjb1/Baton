// Path tree: split `a.b[key]` into segments and read/write values across every data namespace.
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::state::checkpoint::Checkpoint;

// Scope holds merged local-frame bindings (`role`, loop vars, action slots).
pub type Scope = BTreeMap<String, Value>;

// Split `a.b[key].c` into path segments, resolving bracket keys through scope locals or nested paths.
pub fn parse_segments(cp: &Checkpoint, path: &str, scope: &Scope) -> Vec<String> {
    let mut segs = Vec::new();
    let mut buf = String::new();
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '.' => {
                if !buf.is_empty() {
                    segs.push(std::mem::take(&mut buf));
                }
            }
            '[' => {
                if !buf.is_empty() {
                    segs.push(std::mem::take(&mut buf));
                }
                let mut key = String::new();
                let mut depth = 1i32;
                for inner in chars.by_ref() {
                    if inner == '[' {
                        depth += 1;
                    } else if inner == ']' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    key.push(inner);
                }
                let k = key.trim();
                let resolved = match scope.get(k) {
                    Some(Value::String(s)) => s.clone(),
                    Some(Value::Number(n)) => n.to_string(),
                    _ if k == "self" => scope
                        .get("role")
                        .and_then(Value::as_str)
                        .unwrap_or(k)
                        .to_string(),
                    _ if k.contains(|c: char| {
                        matches!(c, '+' | '-' | '*' | '/' | '%' | '(' | ')' | ' ')
                    }) => match crate::lang::core::eval::eval_expr_str(cp, k, scope) {
                        Value::String(s) => s,
                        Value::Number(n) => n.to_string(),
                        _ => k.to_string(),
                    },
                    _ if k.contains('.') => match read_path(cp, k, scope) {
                        Value::String(s) => s,
                        Value::Number(n) => n.to_string(),
                        _ => k.to_string(),
                    },
                    _ => k.to_string(),
                };
                segs.push(resolved);
            }
            _ => buf.push(c),
        }
    }
    if !buf.is_empty() {
        segs.push(buf);
    }
    segs
}

// Read a value by path across round / role / roles / 物 / 关系 / matrix namespaces, then locals.
pub fn read_path(cp: &Checkpoint, path: &str, scope: &Scope) -> Value {
    let segs = parse_segments(cp, path, scope);
    let Some(first) = segs.first().map(String::as_str) else {
        return Value::Null;
    };
    let rest = &segs[1..];
    // Each namespace arm returns a borrowed subtree and lets `descend_ref` walk the rest without cloning whole collections.
    match first {
        "回合" | "round" | "bar" | "phase" => {
            if rest.first().map(String::as_str) == Some("value") {
                return json!(cp.round);
            }
            match rest.split_first() {
                Some((k, tail)) => match cp.round_vars.get(k) {
                    Some(v) => descend_ref(v, tail),
                    None => Value::Null,
                },
                None => Value::Object(cp.round_vars.clone().into_iter().collect()),
            }
        }
        "角色" | "role" | "voice" | "self" => {
            if first == "self" && rest.is_empty() {
                return scope.get("role").cloned().unwrap_or(Value::Null);
            }
            let name = scope.get("role").and_then(Value::as_str);
            match name.and_then(|n| cp.roles.get(n)) {
                Some(v) => descend_ref(v, rest),
                None => Value::Null,
            }
        }
        "roles" => {
            if rest.is_empty() {
                return Value::Array(cp.ordered_roles().into_iter().map(|k| json!(k)).collect());
            }
            match cp.roles.get(&rest[0]) {
                Some(v) => descend_ref(v, &rest[1..]),
                None => Value::Null,
            }
        }
        "物" | "props" | "object" => match rest.split_first() {
            Some((k, tail)) => match cp.objects.get(k) {
                Some(v) => descend_ref(v, tail),
                None => Value::Null,
            },
            None => Value::Object(cp.objects.clone().into_iter().collect()),
        },
        "关系" | "chord" | "relation" => match rest.split_first() {
            Some((rel, tail)) => match cp.relations.get(rel) {
                Some(graph) => {
                    if tail.is_empty() {
                        serde_json::to_value(graph).unwrap_or(Value::Null)
                    } else {
                        match graph.get(&tail[0]) {
                            Some(adj) => descend_ref(&json!(adj), &tail[1..]),
                            None => Value::Null,
                        }
                    }
                }
                None => Value::Null,
            },
            None => serde_json::to_value(&cp.relations).unwrap_or(Value::Null),
        },
        "matrix" | "orch" => {
            let sub = if first == "orch" && rest.first().map(String::as_str) == Some("matrix") {
                &rest[1..]
            } else {
                rest
            };
            match sub.split_first() {
                Some((k, tail)) => match cp.params.get(k) {
                    Some(v) => descend_ref(v, tail),
                    None => Value::Null,
                },
                None => Value::Object(cp.params.clone().into_iter().collect()),
            }
        }
        other => match scope.get(other) {
            Some(lv) if !rest.is_empty() && lv.is_string() => {
                let rname = lv.as_str().unwrap();
                descend(deref_local(cp, rname), rest)
            }
            Some(lv) => descend_ref(lv, rest),
            None => Value::Null,
        },
    }
}

// Walk a borrowed value down `segs`, cloning only the requested leaf, never the enclosing collection.
fn descend_ref(mut cur: &Value, segs: &[String]) -> Value {
    for s in segs {
        cur = match cur {
            Value::Object(map) => match map.get(s) {
                Some(v) => v,
                None => return Value::Null,
            },
            Value::Array(arr) => match s.parse::<usize>().ok().and_then(|i| arr.get(i)) {
                Some(v) => v,
                None => return Value::Null,
            },
            _ => return Value::Null,
        };
    }
    cur.clone()
}

fn descend(cur: Value, segs: &[String]) -> Value {
    descend_ref(&cur, segs)
}

// Write a value back through the same namespaces a read could address.
pub fn write_path(cp: &mut Checkpoint, path: &str, value: Value, scope: &mut Scope) {
    let segs = parse_segments(cp, path, scope);
    if segs.is_empty() {
        return;
    }
    match segs[0].as_str() {
        "角色" | "role" | "voice" | "self" => {
            if let Some(rname) = scope.get("role").and_then(Value::as_str).map(String::from) {
                if let Some(root) = cp.roles.get_mut(&rname) {
                    set_nested(root, &segs[1..], value);
                }
            }
        }
        "roles" => {
            if let Some(name) = segs.get(1) {
                if let Some(root) = cp.roles.get_mut(name) {
                    set_nested(root, &segs[2..], value);
                }
            }
        }
        "回合" | "round" | "bar" | "phase" => {
            let mut root = Value::Object(cp.round_vars.clone().into_iter().collect());
            set_nested(&mut root, &segs[1..], value);
            if let Value::Object(map) = root {
                cp.round_vars = map.into_iter().collect();
            }
        }
        "物" | "props" | "object" => {
            let mut root = Value::Object(cp.objects.clone().into_iter().collect());
            set_nested(&mut root, &segs[1..], value);
            if let Value::Object(map) = root {
                cp.objects = map.into_iter().collect();
            }
        }
        "关系" | "chord" | "relation" => {
            if segs.len() >= 2 {
                let rel = segs[1].clone();
                let graph = cp.relations.entry(rel).or_default();
                if segs.len() == 2 {
                    if let Value::Object(map) = value {
                        graph.clear();
                        for (k, v) in map {
                            graph.insert(k, string_list(&v));
                        }
                    }
                } else {
                    let from = segs[2].clone();
                    graph.insert(from, string_list(&value));
                }
            }
        }
        other => {
            if segs.len() == 1 {
                scope.insert(other.to_string(), value);
            } else if let Some(existing) = scope.get_mut(other) {
                set_nested(existing, &segs[1..], value);
            }
        }
    }
}

fn string_list(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn set_nested(root: &mut Value, segs: &[String], value: Value) {
    if segs.is_empty() {
        *root = value;
        return;
    }
    let mut cur = root;
    for s in &segs[..segs.len() - 1] {
        if !cur.is_object() {
            *cur = Value::Object(Default::default());
        }
        cur = cur
            .as_object_mut()
            .unwrap()
            .entry(s.clone())
            .or_insert_with(|| Value::Object(Default::default()));
    }
    if !cur.is_object() {
        *cur = Value::Object(Default::default());
    }
    cur.as_object_mut()
        .unwrap()
        .insert(segs[segs.len() - 1].clone(), value);
}

fn deref_local(cp: &Checkpoint, id: &str) -> Value {
    if let Some(role) = cp.roles.get(id) {
        return role.clone();
    }
    for value in cp.objects.values() {
        if let Some(map) = value.as_object() {
            if let Some(rec) = map.get(id) {
                return rec.clone();
            }
        }
    }
    Value::Null
}
