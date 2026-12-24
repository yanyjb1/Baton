// Read/write values across every data namespace from already-resolved segment strings; never
// evaluates expressions itself, so it stays a pure state container over a `Checkpoint`.
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::machine::ops::value::str_list;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::syntax::lexicon::resolve_role_field;

// Scope holds merged local-frame bindings (`role`, loop vars, action slots).
pub type Scope = BTreeMap<String, Value>;

// Read a value by already-resolved segments across round / role / roles / 物 / 关系 / matrix, then locals.
pub fn read_segs(cp: &Checkpoint, segs: &[String], scope: &Scope) -> Value {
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
                Some(v) => descend_role_ref(v, rest),
                None => Value::Null,
            }
        }
        "roles" => {
            if rest.is_empty() {
                return Value::Array(cp.ordered_roles().into_iter().map(|k| json!(k)).collect());
            }
            match cp.roles.get(&rest[0]) {
                Some(v) => descend_role_ref(v, &rest[1..]),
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
                if cp.roles.contains_key(rname) {
                    descend_role_ref(&cp.roles[rname], rest)
                } else {
                    descend_ref(&deref_local(cp, rname), rest)
                }
            }
            Some(lv) => descend_ref(lv, rest),
            None => Value::Null,
        },
    }
}

// Like `descend_ref`, but accepts zh/en/score aliases on the top-level built-in role field.
fn descend_role_ref(cur: &Value, segs: &[String]) -> Value {
    let Some((first, tail)) = segs.split_first() else {
        return cur.clone();
    };
    let key = resolve_role_field(first).unwrap_or(first.as_str());
    match cur.as_object().and_then(|m| m.get(key)) {
        Some(v) => descend_ref(v, tail),
        None => Value::Null,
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

// Write a value back through the same namespaces a read could address.
pub fn write_segs(cp: &mut Checkpoint, segs: &[String], value: Value, scope: &mut Scope) {
    if segs.is_empty() {
        return;
    }
    match segs[0].as_str() {
        "角色" | "role" | "voice" | "self" => {
            if let Some(rname) = scope.get("role").and_then(Value::as_str).map(String::from) {
                if let Some(root) = cp.roles.get_mut(&rname) {
                    set_nested(root, &role_field_segs(&segs[1..]), value);
                }
            }
        }
        "roles" => {
            if let Some(name) = segs.get(1) {
                if let Some(root) = cp.roles.get_mut(name) {
                    set_nested(root, &role_field_segs(&segs[2..]), value);
                }
            }
        }
        "回合" | "round" | "bar" | "phase" => {
            write_into_map(&mut cp.round_vars, &segs[1..], value);
        }
        "物" | "props" | "object" => {
            write_into_map(&mut cp.objects, &segs[1..], value);
        }
        "关系" | "chord" | "relation" => {
            if segs.len() >= 2 {
                let rel = segs[1].clone();
                let graph = cp.relations.entry(rel).or_default();
                if segs.len() == 2 {
                    if let Value::Object(map) = value {
                        graph.clear();
                        for (k, v) in map {
                            graph.insert(k, str_list(&v));
                        }
                    }
                } else {
                    let from = segs[2].clone();
                    graph.insert(from, str_list(&value));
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

// Write `value` under `segs` inside a namespace map in place, without cloning the whole table.
fn write_into_map(map: &mut BTreeMap<String, Value>, segs: &[String], value: Value) {
    match segs.split_first() {
        Some((k, tail)) => {
            let slot = map.entry(k.clone()).or_insert(Value::Null);
            set_nested(slot, tail, value);
        }
        None => {
            if let Value::Object(obj) = value {
                *map = obj.into_iter().collect();
            }
        }
    }
}

// Canonicalize the first role-field segment (名/组/显示 → name/group/label), leaving the rest intact.
fn role_field_segs(segs: &[String]) -> Vec<String> {
    let Some((first, tail)) = segs.split_first() else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(segs.len());
    out.push(
        resolve_role_field(first)
            .unwrap_or(first.as_str())
            .to_string(),
    );
    out.extend(tail.iter().cloned());
    out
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
