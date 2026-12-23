// Reading and type-navigating `a.b[key]` paths: segment splitting, type lookup, and existence/misspelling checks.
use std::collections::BTreeMap;

use super::edit_distance::closest_match;
use super::env::TypeEnv;
use super::Ty;

pub(super) fn check_path_exists(
    path: &str,
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    loc: &str,
    errors: &mut Vec<String>,
) {
    let segs = static_segs(path);
    let Some(first) = segs.first().map(String::as_str) else {
        return;
    };
    let rest = &segs[1..];
    match first {
        "回合" | "round" | "bar" | "phase" => {
            if let Some(field) = rest.first() {
                if !env.round_fields.contains_key(field) && !is_dynamic_key(field) {
                    let keys: Vec<&str> = env.round_fields.keys().map(String::as_str).collect();
                    let hint = closest_match(field, &keys)
                        .map(|s| format!("（你是不是想写 `round.{s}`？）"))
                        .unwrap_or_default();
                    errors.push(format!("{loc}: 未声明的回合字段 `{path}`{hint}"));
                }
            }
        }
        "角色" | "role" | "voice" | "self" => {
            if first == "self" && rest.is_empty() {
                return;
            }
            if let Some(field) = rest.first() {
                if !env.role_fields.contains_key(field) && !is_dynamic_key(field) {
                    let keys: Vec<&str> = env.role_fields.keys().map(String::as_str).collect();
                    let hint = closest_match(field, &keys)
                        .map(|s| format!("（你是不是想写 `role.{s}`？）"))
                        .unwrap_or_default();
                    errors.push(format!("{loc}: 未声明的角色字段 `{path}`{hint}"));
                }
            }
        }
        "关系" | "chord" | "relation" => {
            if let Some(rel) = rest.first() {
                if !env.relations.contains(rel) && !is_dynamic_key(rel) {
                    let keys: Vec<&str> = env.relations.iter().map(String::as_str).collect();
                    let hint = closest_match(rel, &keys)
                        .map(|s| format!("（你是不是想写 `关系.{s}`？）"))
                        .unwrap_or_default();
                    errors.push(format!("{loc}: 未声明的关系 `{rel}`{hint}"));
                }
            }
        }
        "matrix" | "orch" => {
            if !env.param_fields.is_empty() {
                let sub = if first == "orch" && rest.first().map(String::as_str) == Some("matrix") {
                    &rest[1..]
                } else {
                    rest
                };
                if let Some(key) = sub.first() {
                    if !env.param_fields.contains_key(key) && !is_dynamic_key(key) {
                        let keys: Vec<&str> = env.param_fields.keys().map(String::as_str).collect();
                        let hint = closest_match(key, &keys)
                            .map(|s| format!("（你是不是想写 `matrix.{s}`？）"))
                            .unwrap_or_default();
                        errors.push(format!("{loc}: 未声明的参数 `{path}`{hint}"));
                    }
                }
            }
        }
        // `物` collection names are statically known (declared or created via 新建), so a misspelled one is caught here.
        "物" | "props" | "object" => {
            if let Some(coll) = rest.first() {
                if !is_dynamic_key(coll) && !env.objects.contains_key(coll) {
                    let keys: Vec<&str> = env.objects.keys().map(String::as_str).collect();
                    let hint = closest_match(coll, &keys)
                        .map(|s| format!("（你是不是想写 `物.{s}`？）"))
                        .unwrap_or_default();
                    errors.push(format!("{loc}: 未声明的物集合 `{path}`{hint}"));
                }
            }
        }
        "roles" => {
            if rest.len() >= 2 {
                let field = &rest[1];
                if !env.role_fields.contains_key(field) && !is_dynamic_key(field) {
                    let keys: Vec<&str> = env.role_fields.keys().map(String::as_str).collect();
                    let hint = closest_match(field, &keys)
                        .map(|s| format!("（你是不是想写 `{s}`？）"))
                        .unwrap_or_default();
                    errors.push(format!("{loc}: 未声明的角色字段 `{path}`{hint}"));
                }
            }
        }
        other => {
            if !locals.contains_key(other) && other != "序号" && other != "项" {
                let mut keys: Vec<&str> = locals.keys().map(String::as_str).collect();
                keys.push("self");
                keys.push("roles");
                let hint = closest_match(other, &keys)
                    .map(|s| format!("（你是不是想写 `{s}`？）"))
                    .unwrap_or_default();
                errors.push(format!("{loc}: 未定义的变量或路径 `{path}`{hint}"));
            }
        }
    }
}

pub(super) fn lookup_path(path: &str, env: &TypeEnv, locals: &BTreeMap<String, Ty>) -> Ty {
    let segs = static_segs(path);
    let Some(first) = segs.first().map(String::as_str) else {
        return Ty::Unknown;
    };
    let rest = &segs[1..];
    match first {
        "回合" | "round" | "bar" | "phase" => match rest.split_first() {
            Some((k, tail)) => env
                .round_fields
                .get(k)
                .map(|t| descend_ty(t, tail))
                .unwrap_or(Ty::Unknown),
            None => Ty::Record(env.round_fields.clone()),
        },
        "角色" | "role" | "voice" | "self" => {
            if first == "self" && rest.is_empty() {
                return Ty::Str;
            }
            match rest.split_first() {
                Some((k, tail)) => env
                    .role_fields
                    .get(k)
                    .map(|t| descend_ty(t, tail))
                    .unwrap_or(Ty::Unknown),
                None => Ty::Record(env.role_fields.clone()),
            }
        }
        "roles" => {
            if rest.is_empty() {
                Ty::List(Box::new(Ty::Str))
            } else if rest.len() == 1 {
                Ty::Record(env.role_fields.clone())
            } else {
                env.role_fields
                    .get(&rest[1])
                    .map(|t| descend_ty(t, &rest[2..]))
                    .unwrap_or(Ty::Unknown)
            }
        }
        "物" | "props" | "object" => match rest.split_first() {
            Some((k, tail)) => env
                .objects
                .get(k)
                .map(|t| descend_ty(t, tail))
                .unwrap_or(Ty::Unknown),
            None => Ty::Record(env.objects.clone()),
        },
        "关系" | "chord" | "relation" => {
            if rest.is_empty() {
                Ty::Dict(Box::new(Ty::Graph))
            } else if rest.len() == 1 {
                Ty::Graph
            } else if rest.len() == 2 {
                Ty::List(Box::new(Ty::Str))
            } else {
                Ty::Str
            }
        }
        "matrix" | "orch" => {
            let sub = if first == "orch" && rest.first().map(String::as_str) == Some("matrix") {
                &rest[1..]
            } else {
                rest
            };
            match sub.split_first() {
                Some((k, tail)) => env
                    .param_fields
                    .get(k)
                    .map(|t| descend_ty(t, tail))
                    .unwrap_or(Ty::Unknown),
                None => {
                    if env.param_fields.is_empty() {
                        Ty::Unknown
                    } else {
                        Ty::Record(env.param_fields.clone())
                    }
                }
            }
        }
        other => match locals.get(other) {
            Some(t) => {
                if rest.is_empty() {
                    t.clone()
                } else if *t == Ty::Str {
                    // Runtime deref of a local string ID into roles or object collections.
                    env.role_fields
                        .get(&rest[0])
                        .map(|ft| descend_ty(ft, &rest[1..]))
                        .unwrap_or(Ty::Unknown)
                } else {
                    descend_ty(t, rest)
                }
            }
            None => Ty::Unknown,
        },
    }
}

fn descend_ty(cur: &Ty, segs: &[String]) -> Ty {
    if segs.is_empty() {
        return cur.clone();
    }
    let head = &segs[0];
    let tail = &segs[1..];
    match cur {
        Ty::List(elem) => descend_ty(elem, tail),
        Ty::Dict(val) => descend_ty(val, tail),
        Ty::Record(fields) => {
            if is_dynamic_key(head) {
                let mut acc: Option<Ty> = None;
                for v in fields.values() {
                    let next = descend_ty(v, tail);
                    acc = Some(match acc {
                        Some(prev) => Ty::join(prev, next),
                        None => next,
                    });
                }
                match acc {
                    Some(t) => Ty::nullable(t),
                    None => Ty::Null,
                }
            } else {
                fields
                    .get(head)
                    .map(|t| descend_ty(t, tail))
                    .unwrap_or(Ty::Unknown)
            }
        }
        Ty::Graph => {
            if tail.is_empty() {
                Ty::List(Box::new(Ty::Str))
            } else {
                Ty::Str
            }
        }
        Ty::Union(parts) => {
            let mut acc: Option<Ty> = None;
            for p in parts {
                if *p == Ty::Null {
                    continue;
                }
                let next = descend_ty(p, segs);
                acc = Some(match acc {
                    Some(prev) => Ty::join(prev, next),
                    None => next,
                });
            }
            acc.unwrap_or(Ty::Unknown)
        }
        _ => Ty::Unknown,
    }
}

pub(super) fn static_segs(path: &str) -> Vec<String> {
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
                segs.push(format!("[{}]", key.trim()));
            }
            _ => buf.push(c),
        }
    }
    if !buf.is_empty() {
        segs.push(buf);
    }
    segs
}

fn is_dynamic_key(seg: &str) -> bool {
    seg.starts_with('[') && seg.ends_with(']')
}
