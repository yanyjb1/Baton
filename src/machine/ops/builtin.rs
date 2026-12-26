use serde_json::{json, Value};

use crate::machine::ops::rng::Rng;
use crate::machine::ops::value::{as_num, num_json};
use crate::score::syntax::lexicon::OpId;

// Pure built-in operators invoked through `设.调用` or inline `函数(...)` calls.
// RNG operators advance `cp.rng` when invoked via `设.调用`.
pub fn call_builtin(op: OpId, args: &[Value], rng: &mut Rng) -> Value {
    match op {
        OpId::Clamp => {
            let hi = num_arg(args, 2, 1.0);
            json!(num_arg(args, 0, 0.0).clamp(num_arg(args, 1, 0.0), hi))
        }
        OpId::Max => reduce_num(args, f64::max),
        OpId::Min => reduce_num(args, f64::min),
        OpId::Chance => json!(rng.chance(num_arg(args, 0, 0.0))),
        OpId::RandFloat => {
            let (lo, hi) = (num_arg(args, 0, 0.0), num_arg(args, 1, 1.0));
            if lo >= hi {
                json!(lo)
            } else {
                json!(lo + rng.next_f64() * (hi - lo))
            }
        }
        OpId::RandInt => {
            let lo = num_arg(args, 0, 0.0) as i64;
            let hi = num_arg(args, 1, lo as f64) as i64;
            if lo >= hi {
                json!(lo)
            } else {
                json!(lo + rng.gen_range(0, (hi - lo) as usize) as i64)
            }
        }
        OpId::Choose => {
            if args.len() >= 2 {
                let n = num_arg(args, 1, 1.0).max(0.0) as usize;
                let mut copy = list_arg(args, 0);
                rng.shuffle(&mut copy);
                copy.truncate(n);
                Value::Array(copy)
            } else {
                match args.first().and_then(Value::as_array) {
                    Some(arr) if !arr.is_empty() => arr[rng.gen_range(0, arr.len())].clone(),
                    _ => Value::Null,
                }
            }
        }
        OpId::Shuffle => {
            let mut copy = list_arg(args, 0);
            rng.shuffle(&mut copy);
            Value::Array(copy)
        }
        OpId::Count => json!(match args.first() {
            Some(Value::Array(arr)) => arr.len(),
            Some(Value::Object(map)) => map.len(),
            _ => 0,
        }),
        OpId::Take => {
            let n = num_arg(args, 1, 0.0).max(0.0) as usize;
            Value::Array(list_arg(args, 0).into_iter().take(n).collect())
        }
        OpId::TakeLast => {
            let n = num_arg(args, 1, 0.0).max(0.0) as usize;
            let items = list_arg(args, 0);
            let start = items.len().saturating_sub(n);
            Value::Array(items.into_iter().skip(start).collect())
        }
        OpId::Sort => sort_list(args),
        OpId::Contains => {
            let item = args.first().cloned().unwrap_or(Value::Null);
            json!(args
                .get(1)
                .and_then(Value::as_array)
                .is_some_and(|a| a.contains(&item)))
        }
        OpId::Difference => {
            let mut out = list_arg(args, 0);
            for rm in args.iter().skip(1) {
                match rm {
                    Value::Array(arr) => out.retain(|x| !arr.contains(x)),
                    scalar if !scalar.is_null() => out.retain(|x| x != scalar),
                    _ => {}
                }
            }
            Value::Array(out)
        }
        OpId::Floor => json!(num_arg(args, 0, 0.0).floor() as i64),
        OpId::Allocate => weighted_pool(args, rng),
        OpId::Concat => Value::String(
            args.iter()
                .filter(|a| !a.is_null())
                .map(|a| match a {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                })
                .collect(),
        ),
        OpId::Default => match args.first() {
            Some(v) if !v.is_null() => v.clone(),
            _ => args.get(1).cloned().unwrap_or(Value::Null),
        },
        OpId::ToInt => to_int(args.first()),
        OpId::ToFloat => to_float(args.first()),
        OpId::ToBool => to_bool(args.first()),
        OpId::Index => {
            let target = args.get(1).cloned().unwrap_or(Value::Null);
            let pos = args
                .first()
                .and_then(Value::as_array)
                .and_then(|arr| arr.iter().position(|x| *x == target));
            json!(pos.map(|i| i as i64).unwrap_or(-1))
        }
        _ => Value::Null,
    }
}

fn num_arg(args: &[Value], idx: usize, default: f64) -> f64 {
    args.get(idx).and_then(as_num).unwrap_or(default)
}

fn list_arg(args: &[Value], idx: usize) -> Vec<Value> {
    args.get(idx)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn reduce_num(args: &[Value], f: fn(f64, f64) -> f64) -> Value {
    args.iter()
        .filter_map(as_num)
        .reduce(f)
        .map(num_json)
        .unwrap_or(Value::Null)
}

fn sort_list(args: &[Value]) -> Value {
    let mut items = list_arg(args, 0);
    let field = args.get(1).and_then(Value::as_str).unwrap_or("");
    let desc = args.get(2).and_then(Value::as_str).is_some_and(|s| {
        s == "降序" || s.eq_ignore_ascii_case("desc") || s.eq_ignore_ascii_case("descending")
    });
    items.sort_by(|a, b| {
        let pick = |v: &Value| {
            if field.is_empty() {
                v.clone()
            } else {
                v.get(field).cloned().unwrap_or(Value::Null)
            }
        };
        let ord = compare_values(&pick(a), &pick(b));
        if desc {
            ord.reverse()
        } else {
            ord
        }
    });
    Value::Array(items)
}

fn to_int(v: Option<&Value>) -> Value {
    let parsed = match v {
        Some(Value::Number(n)) => n.as_i64().or_else(|| {
            n.as_f64()
                .filter(|f| f.is_finite() && f.fract() == 0.0)
                .map(|f| f as i64)
        }),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    };
    parsed.map(|i| json!(i)).unwrap_or(Value::Null)
}

fn to_float(v: Option<&Value>) -> Value {
    let parsed = match v {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    parsed
        .filter(|f| f.is_finite())
        .map(|f| json!(f))
        .unwrap_or(Value::Null)
}

fn to_bool(v: Option<&Value>) -> Value {
    match v {
        Some(Value::Bool(b)) => json!(b),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "是" | "1" => json!(true),
            "false" | "否" | "0" => json!(false),
            _ => Value::Null,
        },
        _ => Value::Null,
    }
}

// Build a shuffled pool of `total` items matching the given weight map; remainder goes to `fallback` (or highest-weight key).
fn weighted_pool(args: &[Value], rng: &mut Rng) -> Value {
    let total = num_arg(args, 0, 0.0).floor().max(0.0) as usize;
    let Some(weights) = args.get(1).and_then(Value::as_object) else {
        return Value::Array(vec![]);
    };
    let sum: f64 = weights
        .values()
        .filter_map(as_num)
        .filter(|w| *w > 0.0)
        .sum();
    if total == 0 || sum <= 0.0 {
        return Value::Array(vec![]);
    }
    let mut counts: Vec<(String, usize)> = Vec::with_capacity(weights.len());
    let mut used = 0usize;
    let mut best_idx = 0usize;
    let mut best_w = f64::NEG_INFINITY;
    for (k, v) in weights {
        let w = as_num(v).unwrap_or(0.0).max(0.0);
        if w > best_w {
            best_w = w;
            best_idx = counts.len();
        }
        let n = ((total as f64) * (w / sum)).floor() as usize;
        used += n;
        counts.push((k.clone(), n));
    }
    let rem = total.saturating_sub(used);
    if rem > 0 {
        let fallback = args.get(2).and_then(scalar_key);
        let idx = fallback
            .and_then(|fk| counts.iter().position(|(k, _)| k == &fk))
            .unwrap_or(best_idx);
        counts[idx].1 += rem;
    }
    let mut pool = Vec::with_capacity(total);
    for (k, n) in counts {
        let val = parse_pool_key(&k);
        pool.extend(std::iter::repeat_n(val, n));
    }
    rng.shuffle(&mut pool);
    Value::Array(pool)
}

fn scalar_key(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

fn parse_pool_key(k: &str) -> Value {
    if let Ok(i) = k.parse::<i64>() {
        json!(i)
    } else if let Ok(f) = k.parse::<f64>() {
        json!(f)
    } else if k == "true" || k == "false" {
        json!(k == "true")
    } else {
        json!(k)
    }
}

fn compare_values(a: &Value, b: &Value) -> std::cmp::Ordering {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal),
        _ => natural_cmp(a.as_str().unwrap_or(""), b.as_str().unwrap_or("")),
    }
}

// Order "P10" after "P2" by splitting into digit / non-digit runs.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let na: String =
                    std::iter::from_fn(|| ai.next_if(|c| c.is_ascii_digit())).collect();
                let nb: String =
                    std::iter::from_fn(|| bi.next_if(|c| c.is_ascii_digit())).collect();
                let (ia, ib) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let cmp = ia.len().cmp(&ib.len()).then_with(|| ia.cmp(ib));
                if cmp != Ordering::Equal {
                    return cmp;
                }
            }
            (Some(ca), Some(cb)) => {
                ai.next();
                bi.next();
                let cmp = ca.cmp(&cb);
                if cmp != Ordering::Equal {
                    return cmp;
                }
            }
        }
    }
}
