// Reading and type-navigating `a.b[key]` paths: segment splitting, type lookup, and existence/misspelling checks.
use std::collections::BTreeMap;

use crate::score::syntax::lexicon::namespace_root;

use super::edit_distance::closest_match;
use super::env::TypeEnv;
use super::Ty;

// Report an undeclared field of a namespace, suggesting the closest declared key.
fn check_field(
    loc: &str,
    path: &str,
    field: &str,
    keys: Vec<&str>,
    kind: &str,
    prefix: &str,
    errors: &mut Vec<String>,
) {
    if keys.contains(&field) || is_dynamic_key(field) {
        return;
    }
    let hint = closest_match(field, &keys)
        .map(|s| format!("（你是不是想写 `{prefix}{s}`？）"))
        .unwrap_or_default();
    errors.push(format!("{loc}: 未声明的{kind} `{path}`{hint}"));
}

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

    match namespace_root(first) {
        Some("回合") => {
            if let Some(field) = rest.first() {
                check_field(
                    loc,
                    path,
                    field,
                    env.round_fields.keys().map(String::as_str).collect(),
                    "回合字段",
                    "round.",
                    errors,
                );
            }
        }
        Some("角色") => {
            if first == "self" && rest.is_empty() {
                return;
            }
            if let Some(field) = rest.first() {
                check_field(
                    loc,
                    path,
                    field,
                    env.role_fields.keys().map(String::as_str).collect(),
                    "角色字段",
                    "role.",
                    errors,
                );
            }
        }
        Some("关系") => {
            if let Some(rel) = rest.first() {
                check_field(
                    loc,
                    path,
                    rel,
                    env.relations.iter().map(String::as_str).collect(),
                    "关系",
                    "关系.",
                    errors,
                );
            }
        }
        Some("matrix" | "orch") => {
            if !env.param_fields.is_empty() {
                if let Some(key) = matrix_tail(first, rest).first() {
                    check_field(
                        loc,
                        path,
                        key,
                        env.param_fields.keys().map(String::as_str).collect(),
                        "参数",
                        "matrix.",
                        errors,
                    );
                }
            }
        }
        // `物` collection names are statically known (declared or created via 新建), so a misspelled one is caught here.
        Some("物") => {
            if let Some(coll) = rest.first() {
                check_field(
                    loc,
                    path,
                    coll,
                    env.objects.keys().map(String::as_str).collect(),
                    "物集合",
                    "物.",
                    errors,
                );
            }
        }
        Some("roles") => {
            if rest.len() >= 2 {
                check_field(
                    loc,
                    path,
                    &rest[1],
                    env.role_fields.keys().map(String::as_str).collect(),
                    "角色字段",
                    "",
                    errors,
                );
            }
        }
        _ => {
            if !locals.contains_key(first) && first != "序号" && first != "项" {
                let mut keys: Vec<&str> = locals.keys().map(String::as_str).collect();
                keys.push("self");
                keys.push("roles");
                let hint = closest_match(first, &keys)
                    .map(|s| format!("（你是不是想写 `{s}`？）"))
                    .unwrap_or_default();
                errors.push(format!("{loc}: 未定义的变量或路径 `{path}`{hint}"));
            }
        }
    }
}

// Drop the redundant `matrix` segment of an `orch.matrix.*` path.
fn matrix_tail<'a>(first: &str, rest: &'a [String]) -> &'a [String] {
    if first == "orch" && rest.first().map(String::as_str) == Some("matrix") {
        &rest[1..]
    } else {
        rest
    }
}

pub(super) fn lookup_path(path: &str, env: &TypeEnv, locals: &BTreeMap<String, Ty>) -> Ty {
    let segs = static_segs(path);
    let Some(first) = segs.first().map(String::as_str) else {
        return Ty::Unknown;
    };
    let rest = &segs[1..];

    match namespace_root(first) {
        Some("回合") => lookup_field(&env.round_fields, rest),
        Some("角色") => {
            if first == "self" && rest.is_empty() {
                return Ty::Str;
            }
            lookup_field(&env.role_fields, rest)
        }
        Some("roles") => match rest.len() {
            0 => Ty::List(Box::new(Ty::Str)),
            1 => Ty::Record(env.role_fields.clone()),
            _ => env
                .role_fields
                .get(&rest[1])
                .map(|t| descend_ty(t, &rest[2..]))
                .unwrap_or(Ty::Unknown),
        },
        Some("物") => lookup_field(&env.objects, rest),
        Some("关系") => match rest.len() {
            0 => Ty::Dict(Box::new(Ty::Graph)),
            1 => Ty::Graph,
            2 => Ty::List(Box::new(Ty::Str)),
            _ => Ty::Str,
        },
        Some("matrix" | "orch") => match matrix_tail(first, rest).split_first() {
            Some((k, tail)) => env
                .param_fields
                .get(k)
                .map(|t| descend_ty(t, tail))
                .unwrap_or(Ty::Unknown),
            None if env.param_fields.is_empty() => Ty::Unknown,
            None => Ty::Record(env.param_fields.clone()),
        },
        _ => match locals.get(first) {
            Some(t) if rest.is_empty() => t.clone(),
            // Runtime deref of a local string ID into roles or object collections.
            Some(t) if *t == Ty::Str => env
                .role_fields
                .get(&rest[0])
                .map(|ft| descend_ty(ft, &rest[1..]))
                .unwrap_or(Ty::Unknown),
            Some(t) => descend_ty(t, rest),
            None => Ty::Unknown,
        },
    }
}

fn lookup_field(fields: &BTreeMap<String, Ty>, rest: &[String]) -> Ty {
    match rest.split_first() {
        Some((k, tail)) => fields
            .get(k)
            .map(|t| descend_ty(t, tail))
            .unwrap_or(Ty::Unknown),
        None => Ty::Record(fields.clone()),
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
                    acc = Some(join_opt(acc, descend_ty(v, tail)));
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
        Ty::Graph if tail.is_empty() => Ty::List(Box::new(Ty::Str)),
        Ty::Graph => Ty::Str,
        Ty::Union(parts) => {
            let mut acc: Option<Ty> = None;
            for p in parts {
                if *p == Ty::Null {
                    continue;
                }
                acc = Some(join_opt(acc, descend_ty(p, segs)));
            }
            acc.unwrap_or(Ty::Unknown)
        }
        _ => Ty::Unknown,
    }
}

fn join_opt(acc: Option<Ty>, next: Ty) -> Ty {
    match acc {
        Some(prev) => Ty::join(prev, next),
        None => next,
    }
}

pub(super) use crate::score::syntax::path::static_segs;

fn is_dynamic_key(seg: &str) -> bool {
    seg.starts_with('[') && seg.ends_with(']')
}
