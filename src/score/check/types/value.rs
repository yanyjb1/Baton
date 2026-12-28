// Inferring `Ty` from static JSON declarations, typed `DataVal` payloads, and `物` roots.
use std::collections::BTreeMap;

use serde_json::Value;

use crate::score::syntax::template::DataVal;

use super::env::TypeEnv;
use super::infer::infer_expr;
use super::Ty;

pub(super) fn infer_json(v: &Value) -> Ty {
    match v {
        Value::Null => Ty::Null,
        Value::Bool(_) => Ty::Bool,
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                Ty::Int
            } else {
                Ty::Float
            }
        }
        Value::String(_) => Ty::Str,
        Value::Array(arr) => {
            let mut elem: Option<Ty> = None;
            for item in arr {
                let t = infer_json(item);
                elem = Some(match elem {
                    Some(prev) => Ty::join(prev, t),
                    None => t,
                });
            }
            Ty::List(Box::new(elem.unwrap_or(Ty::Unknown)))
        }
        Value::Object(map) => {
            let mut fields = BTreeMap::new();
            for (k, val) in map {
                fields.insert(k.clone(), infer_json(val));
            }
            Ty::Record(fields)
        }
    }
}

pub(super) fn infer_data_val(
    v: &DataVal,
    env: &TypeEnv,
    locals: &BTreeMap<String, Ty>,
    errors: &mut Vec<String>,
) -> Ty {
    match v {
        DataVal::Null => Ty::Null,
        DataVal::Bool(_) => Ty::Bool,
        DataVal::Num(n) => {
            if n.is_i64() || n.is_u64() {
                Ty::Int
            } else {
                Ty::Float
            }
        }
        DataVal::Expr(e) => infer_expr(e, env, locals, "", errors),
        DataVal::Text(_) => Ty::Str,
        DataVal::Array(arr) => {
            let mut elem: Option<Ty> = None;
            for item in arr {
                let t = infer_data_val(item, env, locals, errors);
                elem = Some(match elem {
                    Some(prev) => Ty::join(prev, t),
                    None => t,
                });
            }
            Ty::List(Box::new(elem.unwrap_or(Ty::Unknown)))
        }
        DataVal::Object(map) => {
            let mut fields = BTreeMap::new();
            for (k, val) in map {
                fields.insert(k.clone(), infer_data_val(val, env, locals, errors));
            }
            Ty::Record(fields)
        }
    }
}

pub(super) fn infer_object_root(v: &Value) -> Ty {
    match v {
        Value::Object(map) if map.is_empty() => Ty::Dict(Box::new(Ty::Unknown)),
        Value::Object(map) if map.values().all(Value::is_object) => {
            let mut merged = BTreeMap::new();
            for sub in map.values() {
                if let Value::Object(fields) = sub {
                    for (fk, fv) in fields {
                        let ft = infer_json(fv);
                        merged
                            .entry(fk.clone())
                            .and_modify(|cur: &mut Ty| *cur = Ty::join(cur.clone(), ft.clone()))
                            .or_insert(ft);
                    }
                }
            }
            Ty::Dict(Box::new(Ty::Record(merged)))
        }
        other => infer_json(other),
    }
}
