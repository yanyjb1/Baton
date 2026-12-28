// Type-navigating parsed `Path` ASTs: type lookup and existence/misspelling checks.
use std::collections::BTreeMap;

use crate::score::syntax::path::{Path, Root, Seg};

use super::edit_distance::closest_match;
use super::env::TypeEnv;
use super::Ty;

fn check_field(
    loc: &str,
    path: &Path,
    seg: &Seg,
    keys: Vec<&str>,
    kind: &str,
    prefix: &str,
    errors: &mut Vec<String>,
) {
    let Seg::Lit(field) = seg else {
        return;
    };
    if keys.contains(&field.as_str()) {
        return;
    }
    let hint = closest_match(field, &keys)
        .map(|s| format!("（你是不是想写 `{prefix}{s}`？）"))
        .unwrap_or_default();
    errors.push(format!("{loc}: 未声明的{kind} `{path}`{hint}"));
}

pub(super) fn check_path_exists(
    path: &Path,
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    loc: &str,
    errors: &mut Vec<String>,
) {
    match &path.root {
        Root::Round => {
            if let Some(seg) = path.segs.first() {
                check_field(
                    loc,
                    path,
                    seg,
                    env.round_fields.keys().map(String::as_str).collect(),
                    "回合字段",
                    "round.",
                    errors,
                );
            }
        }
        Root::Role => {
            if let Some(seg) = path.segs.first() {
                check_field(
                    loc,
                    path,
                    seg,
                    env.role_fields.keys().map(String::as_str).collect(),
                    "角色字段",
                    "role.",
                    errors,
                );
            }
        }
        Root::Relation => {
            if let Some(seg) = path.segs.first() {
                check_field(
                    loc,
                    path,
                    seg,
                    env.relations.iter().map(String::as_str).collect(),
                    "关系",
                    "关系.",
                    errors,
                );
            }
        }
        Root::Param => {
            if !env.param_fields.is_empty() {
                if let Some(seg) = path.segs.first() {
                    check_field(
                        loc,
                        path,
                        seg,
                        env.param_fields.keys().map(String::as_str).collect(),
                        "参数",
                        "matrix.",
                        errors,
                    );
                }
            }
        }
        Root::Object => {
            if let Some(seg) = path.segs.first() {
                check_field(
                    loc,
                    path,
                    seg,
                    env.objects.keys().map(String::as_str).collect(),
                    "物集合",
                    "物.",
                    errors,
                );
            }
        }
        Root::Roles => {
            if let Some(seg) = path.segs.get(1) {
                check_field(
                    loc,
                    path,
                    seg,
                    env.role_fields.keys().map(String::as_str).collect(),
                    "角色字段",
                    "",
                    errors,
                );
            }
        }
        Root::Local(first) => {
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

pub(super) fn lookup_path(path: &Path, env: &TypeEnv, locals: &BTreeMap<String, Ty>) -> Ty {
    let rest = path.segs.as_slice();
    match &path.root {
        Root::Round => lookup_field(&env.round_fields, rest),
        Root::Role => {
            if rest.is_empty() {
                Ty::Str
            } else {
                lookup_field(&env.role_fields, rest)
            }
        }
        Root::Roles => match rest {
            [] => Ty::List(Box::new(Ty::Str)),
            [_] => Ty::Record(env.role_fields.clone()),
            [_, Seg::Lit(f), tail @ ..] => env
                .role_fields
                .get(f)
                .map(|t| descend_ty(t, tail))
                .unwrap_or(Ty::Unknown),
            _ => Ty::Unknown,
        },
        Root::Object => lookup_field(&env.objects, rest),
        Root::Relation => match rest.len() {
            0 => Ty::Dict(Box::new(Ty::Graph)),
            1 => Ty::Graph,
            2 => Ty::List(Box::new(Ty::Str)),
            _ => Ty::Str,
        },
        Root::Param => match rest.split_first() {
            Some((Seg::Lit(k), tail)) => env
                .param_fields
                .get(k)
                .map(|t| descend_ty(t, tail))
                .unwrap_or(Ty::Unknown),
            Some((Seg::Dyn(_), _)) => Ty::Unknown,
            None if env.param_fields.is_empty() => Ty::Unknown,
            None => Ty::Record(env.param_fields.clone()),
        },
        Root::Local(first) => match locals.get(first) {
            Some(t) if rest.is_empty() => t.clone(),
            Some(t) if *t == Ty::Str => match rest.split_first() {
                Some((Seg::Lit(f), tail)) => env
                    .role_fields
                    .get(f)
                    .map(|ft| descend_ty(ft, tail))
                    .unwrap_or(Ty::Unknown),
                _ => Ty::Unknown,
            },
            Some(t) => descend_ty(t, rest),
            None => Ty::Unknown,
        },
    }
}

fn lookup_field(fields: &BTreeMap<String, Ty>, rest: &[Seg]) -> Ty {
    descend_ty(&Ty::Record(fields.clone()), rest)
}

fn descend_ty(cur: &Ty, segs: &[Seg]) -> Ty {
    let Some((head, tail)) = segs.split_first() else {
        return cur.clone();
    };
    match cur {
        Ty::List(elem) => descend_ty(elem, tail),
        Ty::Dict(val) => descend_ty(val, tail),
        Ty::Record(fields) => match head {
            Seg::Dyn(_) => {
                let mut acc: Option<Ty> = None;
                for v in fields.values() {
                    acc = Some(join_opt(acc, descend_ty(v, tail)));
                }
                acc.map(Ty::nullable).unwrap_or(Ty::Null)
            }
            Seg::Lit(k) => fields
                .get(k)
                .map(|t| descend_ty(t, tail))
                .unwrap_or(Ty::Unknown),
        },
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
