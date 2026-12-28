// Unified read/write state access over a `Checkpoint` from resolved `(Root, Vec<String>)` paths.
use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::machine::ops::value::str_list;
use crate::machine::state::checkpoint::Checkpoint;
use crate::score::syntax::lexicon::resolve_role_field;
use crate::score::syntax::path::{static_field_resolved, FieldRef, Root};

// Scope holds merged local-frame bindings (`role`, loop vars, action slots).
pub type Scope = BTreeMap<String, Value>;

// Concrete resolved path with local role-ID indirection normalized into `Root::Roles`.
#[derive(Debug, Clone)]
pub struct ResolvedPath {
    pub root: Root,
    pub segs: Vec<String>,
}

impl ResolvedPath {
    // Normalize a local variable holding a role ID (e.g. `人.精力`) into `Root::Roles([rname, "精力"])`,
    // so reads, writes, range clamping, and reset triggers all share one target.
    pub fn canonicalize(cp: &Checkpoint, root: Root, segs: Vec<String>, scope: &Scope) -> Self {
        if let Root::Local(name) = &root {
            if !segs.is_empty() {
                if let Some(rname) = scope.get(name).and_then(Value::as_str) {
                    if cp.roles.contains_key(rname) {
                        let mut full = Vec::with_capacity(segs.len() + 1);
                        full.push(rname.to_string());
                        full.extend(segs);
                        return Self {
                            root: Root::Roles,
                            segs: full,
                        };
                    }
                }
            }
        }
        Self { root, segs }
    }

    pub fn static_field(&self) -> Option<FieldRef<'_>> {
        static_field_resolved(&self.root, &self.segs)
    }
}

pub fn read_resolved(cp: &Checkpoint, path: &ResolvedPath, scope: &Scope) -> Value {
    let rest = path.segs.as_slice();
    match &path.root {
        Root::Round => {
            if rest.first().map(String::as_str) == Some("value") {
                return json!(cp.round);
            }
            match rest.split_first() {
                Some((k, tail)) => cp
                    .round_vars
                    .get(k)
                    .map(|v| descend_ref(v, tail))
                    .unwrap_or(Value::Null),
                None => Value::Object(cp.round_vars.clone().into_iter().collect()),
            }
        }
        Root::Role => {
            if rest.is_empty() {
                scope.get("role").cloned().unwrap_or(Value::Null)
            } else {
                scope
                    .get("role")
                    .and_then(Value::as_str)
                    .and_then(|n| cp.roles.get(n))
                    .map(|v| descend_role_ref(v, rest))
                    .unwrap_or(Value::Null)
            }
        }
        Root::Roles => {
            if rest.is_empty() {
                return Value::Array(cp.ordered_roles().into_iter().map(|k| json!(k)).collect());
            }
            cp.roles
                .get(&rest[0])
                .map(|v| descend_role_ref(v, &rest[1..]))
                .unwrap_or(Value::Null)
        }
        Root::Object => match rest.split_first() {
            Some((k, tail)) => cp
                .objects
                .get(k)
                .map(|v| descend_ref(v, tail))
                .unwrap_or(Value::Null),
            None => Value::Object(cp.objects.clone().into_iter().collect()),
        },
        Root::Relation => match rest.split_first() {
            Some((rel, tail)) => match cp.relations.get(rel) {
                Some(graph) if tail.is_empty() => {
                    serde_json::to_value(graph).unwrap_or(Value::Null)
                }
                Some(graph) => graph
                    .get(&tail[0])
                    .map(|adj| descend_ref(&json!(adj), &tail[1..]))
                    .unwrap_or(Value::Null),
                None => Value::Null,
            },
            None => serde_json::to_value(&cp.relations).unwrap_or(Value::Null),
        },
        Root::Param => match rest.split_first() {
            Some((k, tail)) => cp
                .params
                .get(k)
                .map(|v| descend_ref(v, tail))
                .unwrap_or(Value::Null),
            None => Value::Object(cp.params.clone().into_iter().collect()),
        },
        Root::Local(first) => match scope.get(first) {
            Some(lv) if !rest.is_empty() && lv.is_string() => {
                let id = lv.as_str().unwrap();
                descend_ref(&deref_object(cp, id), rest)
            }
            Some(lv) => descend_ref(lv, rest),
            None => Value::Null,
        },
    }
}

pub fn write_resolved(cp: &mut Checkpoint, path: &ResolvedPath, value: Value, scope: &mut Scope) {
    let rest = path.segs.as_slice();
    match &path.root {
        Root::Role => {
            if !rest.is_empty() {
                if let Some(rname) = scope.get("role").and_then(Value::as_str).map(String::from) {
                    if let Some(root) = cp.roles.get_mut(&rname) {
                        set_nested(root, &role_field_segs(rest), value);
                    }
                }
            }
        }
        Root::Roles => {
            if let Some((name, tail)) = rest.split_first() {
                if let Some(root) = cp.roles.get_mut(name) {
                    set_nested(root, &role_field_segs(tail), value);
                }
            }
        }
        Root::Round => write_into_map(&mut cp.round_vars, rest, value),
        Root::Object => write_into_map(&mut cp.objects, rest, value),
        Root::Relation => {
            if let Some((rel, tail)) = rest.split_first() {
                let graph = cp.relations.entry(rel.clone()).or_default();
                if tail.is_empty() {
                    if let Value::Object(map) = value {
                        graph.clear();
                        for (k, v) in map {
                            graph.insert(k, str_list(&v));
                        }
                    }
                } else {
                    graph.insert(tail[0].clone(), str_list(&value));
                }
            }
        }
        Root::Local(first) => {
            if rest.is_empty() {
                scope.insert(first.clone(), value);
            } else if let Some(existing) = scope.get_mut(first) {
                set_nested(existing, rest, value);
            }
        }
        Root::Param => {}
    }
}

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
    let Some((last, parents)) = segs.split_last() else {
        *root = value;
        return;
    };
    let mut cur = root;
    for s in parents {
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
    cur.as_object_mut().unwrap().insert(last.clone(), value);
}

fn deref_object(cp: &Checkpoint, id: &str) -> Value {
    for value in cp.objects.values() {
        if let Some(map) = value.as_object() {
            if let Some(rec) = map.get(id) {
                return rec.clone();
            }
        }
    }
    Value::Null
}
