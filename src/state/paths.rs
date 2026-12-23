use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::score::schema::SourceExpr;
use crate::state::checkpoint::Checkpoint;

// Scope holds merged local-frame bindings (`role`, loop vars, action slots).
pub type Scope = BTreeMap<String, Value>;

pub fn as_num(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
}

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
                for inner in chars.by_ref() {
                    if inner == ']' {
                        break;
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

// Resolve a data-position value (`记录`, `新建.字段`, `加入.值`, `移除.值`, `设.值`):
// only `{{...}}` is evaluated; bare or quoted strings without braces are always literals.
pub fn resolve_data_value(cp: &Checkpoint, v: &Value, scope: &Scope) -> Value {
    match v {
        Value::String(s) => {
            let trimmed = s.trim();
            if let Some(inner) = trimmed
                .strip_prefix("{{")
                .and_then(|r| r.strip_suffix("}}"))
            {
                if !inner.contains("{{") && !inner.contains("}}") {
                    let expr = inner.trim();
                    if let Some(val) = eval_call(cp, expr, scope) {
                        return val;
                    }
                    return read_path(cp, expr, scope);
                }
            }
            if !s.contains("{{") {
                return v.clone();
            }
            let mut out = String::with_capacity(s.len());
            let mut rest = s.as_str();
            while let Some(start) = rest.find("{{") {
                out.push_str(&rest[..start]);
                let after = &rest[start + 2..];
                let Some(end) = after.find("}}") else {
                    out.push_str(&rest[start..]);
                    return Value::String(out);
                };
                let expr = after[..end].trim();
                let val = eval_call(cp, expr, scope).unwrap_or_else(|| read_path(cp, expr, scope));
                out.push_str(&crate::exec::parse::value_to_display(&val));
                rest = &after[end + 2..];
            }
            out.push_str(rest);
            Value::String(out)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|x| resolve_data_value(cp, x, scope))
                .collect(),
        ),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, x)| (k.clone(), resolve_data_value(cp, x, scope)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

// Resolve a literal that may be a function call, path/local reference, array, or object.
pub fn resolve_value(cp: &Checkpoint, v: &Value, scope: &Scope) -> Value {
    match v {
        Value::String(s) => {
            let trimmed = s.trim();
            if let Some(val) = eval_call(cp, trimmed, scope) {
                return val;
            }
            if trimmed.contains('.')
                || trimmed.contains('[')
                || trimmed == "roles"
                || trimmed == "self"
                || scope.contains_key(trimmed)
            {
                let resolved = read_path(cp, trimmed, scope);
                if !resolved.is_null() {
                    return resolved;
                }
            }
            v.clone()
        }
        Value::Array(items) => {
            Value::Array(items.iter().map(|x| resolve_value(cp, x, scope)).collect())
        }
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, x)| (k.clone(), resolve_value(cp, x, scope)))
                .collect(),
        ),
        _ => v.clone(),
    }
}

// Evaluate a `函数(参数, ...)` call as a pure query or builtin operator; returns None when not a call.
pub fn eval_call(cp: &Checkpoint, text: &str, scope: &Scope) -> Option<Value> {
    let open = text.find('(')?;
    if !text.ends_with(')') {
        return None;
    }
    let func = text[..open].trim();
    if func.is_empty() || func.chars().any(|c| c == '.' || c == '[') {
        return None;
    }
    let inner = &text[open + 1..text.len() - 1];
    let raw_args = split_args(inner);
    if func == "筛选" || func == "filter" {
        return Some(eval_filter(cp, &raw_args, scope));
    }
    if func == "查找" || func == "find" {
        return Some(
            eval_filter(cp, &raw_args, scope)
                .as_array()
                .and_then(|a| a.first().cloned())
                .unwrap_or(Value::Null),
        );
    }
    let args: Vec<Value> = raw_args
        .iter()
        .map(|a| resolve_value(cp, &Value::String(a.trim().to_string()), scope))
        .collect();
    let mut rng = cp.rng.clone();
    Some(crate::exec::ops::call_builtin(func, &args, &mut rng))
}

// Turn a namespace value into candidate items; `inject_id` fills a missing `id` from the object key.
fn source_items(base: Value, inject_id: bool) -> Vec<Value> {
    match base {
        Value::Array(arr) => arr,
        Value::Object(map) => map
            .into_iter()
            .map(|(k, mut v)| {
                if inject_id {
                    if let Value::Object(o) = &mut v {
                        o.entry("id".to_string()).or_insert_with(|| json!(k));
                    }
                }
                v
            })
            .collect(),
        _ => Vec::new(),
    }
}

// The one `筛选` core: role names when base is `roles`, otherwise items of the named namespace filtered by resolved conds.
pub fn apply_filter(
    cp: &Checkpoint,
    base_name: &str,
    conds: &BTreeMap<String, Value>,
    scope: &Scope,
    inject_id: bool,
) -> Value {
    if base_name == "roles" {
        let out: Vec<Value> = cp
            .ordered_roles()
            .into_iter()
            .filter(|n| cp.roles.get(n).is_some_and(|props| conds_match_resolved(props, conds)))
            .map(|n| json!(n))
            .collect();
        return Value::Array(out);
    }
    let items = source_items(read_path(cp, base_name, scope), inject_id);
    Value::Array(
        items
            .into_iter()
            .filter(|item| conds_match_resolved(item, conds))
            .collect(),
    )
}

// Parse `筛选(base, k = v, ...)` string args into resolved conditions, then filter.
fn eval_filter(cp: &Checkpoint, raw_args: &[&str], scope: &Scope) -> Value {
    let base_name = raw_args.first().map(|s| s.trim()).unwrap_or("");
    let mut conds: BTreeMap<String, Value> = BTreeMap::new();
    for pair in raw_args.iter().skip(1) {
        if let Some((k, v)) = pair.split_once('=') {
            let parsed = parse_literal(v.trim());
            conds.insert(k.trim().to_string(), resolve_value(cp, &parsed, scope));
        }
    }
    apply_filter(cp, base_name, &conds, scope, true)
}

// Parse a template source expression (`筛选(base, k = v, ...)` or a bare path/call).
pub fn parse_source_str(s: &str) -> SourceExpr {
    let s = s.trim();
    let filter_body = s
        .strip_prefix("筛选(")
        .or_else(|| s.strip_prefix("filter("))
        .and_then(|x| x.strip_suffix(')'));
    if let Some(inner) = filter_body {
        let parts = split_args(inner);
        let base = parts.first().map(|p| p.trim()).unwrap_or("").to_string();
        let mut conds = BTreeMap::new();
        for pair in parts.iter().skip(1) {
            if let Some((k, v)) = pair.split_once('=') {
                conds.insert(k.trim().to_string(), parse_literal(v.trim()));
            }
        }
        SourceExpr::Filter {
            筛选: base,
            条件: conds,
        }
    } else {
        SourceExpr::Path(s.to_string())
    }
}

// Split a call's arguments on top-level commas only so nested calls remain intact.
pub fn split_args(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    if s.trim().is_empty() {
        return out;
    }
    let mut depth = 0i32;
    let mut start = 0usize;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(&s[start..i]);
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(&s[start..]);
    out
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

// Expand a source expression into a list of items for `遍历` / `唤醒` / `探针`.
pub fn resolve_source(cp: &Checkpoint, src: &SourceExpr, scope: &Scope) -> Vec<Value> {
    match src {
        SourceExpr::Path(p) => {
            if let Some(v) = eval_call(cp, p, scope) {
                return v.as_array().cloned().unwrap_or_default();
            }
            if p == "roles" {
                cp.role_order.iter().map(|k| json!(k)).collect()
            } else {
                source_items(read_path(cp, p, scope), false)
            }
        }
        SourceExpr::Filter { 筛选, 条件 } => {
            let resolved: BTreeMap<String, Value> = 条件
                .iter()
                .map(|(k, v)| (k.clone(), resolve_value(cp, v, scope)))
                .collect();
            apply_filter(cp, 筛选, &resolved, scope, false)
                .as_array()
                .cloned()
                .unwrap_or_default()
        }
    }
}

fn conds_match_resolved(props: &Value, conds: &BTreeMap<String, Value>) -> bool {
    conds
        .iter()
        .all(|(k, want)| props.get(k).unwrap_or(&Value::Null) == want)
}

fn parse_literal(s: &str) -> Value {
    match s {
        "是" | "true" => Value::Bool(true),
        "否" | "false" => Value::Bool(false),
        _ => s
            .parse::<i64>()
            .map(Value::from)
            .unwrap_or_else(|_| Value::String(s.to_string())),
    }
}
