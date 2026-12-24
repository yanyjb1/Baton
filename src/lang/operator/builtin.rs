use serde_json::{json, Value};

pub use crate::state::rng::Rng;

// Pure built-in operators invoked through `设.调用` or inline `函数(...)` calls.
// RNG operators advance `cp.rng` when invoked via `设.调用`.
pub fn call_builtin(name: &str, args: &[Value], rng: &mut Rng) -> Value {
    match name {
        "限制范围" | "clamp" => {
            let v = args.first().and_then(as_num).unwrap_or(0.0);
            let lo = args.get(1).and_then(as_num).unwrap_or(0.0);
            let hi = args.get(2).and_then(as_num).unwrap_or(1.0);
            json!(v.clamp(lo, hi))
        }
        "最大" | "max" => match args.iter().filter_map(as_num).reduce(f64::max) {
            Some(v) => num_json(v),
            None => Value::Null,
        },
        "最小" | "min" => match args.iter().filter_map(as_num).reduce(f64::min) {
            Some(v) => num_json(v),
            None => Value::Null,
        },
        "概率" | "chance" => {
            let p = args.first().and_then(as_num).unwrap_or(0.0);
            json!(rng.chance(p))
        }
        "随机小数" | "rand_float" => {
            let lo = args.first().and_then(as_num).unwrap_or(0.0);
            let hi = args.get(1).and_then(as_num).unwrap_or(1.0);
            if lo >= hi {
                json!(lo)
            } else {
                json!(lo + rng.next_f64() * (hi - lo))
            }
        }
        "随机整数" | "rand_int" => {
            let lo = args.first().and_then(as_num).unwrap_or(0.0) as i64;
            let hi = args.get(1).and_then(as_num).unwrap_or(lo as f64) as i64;
            if lo >= hi {
                json!(lo)
            } else {
                let span = (hi - lo) as usize;
                json!(lo + rng.gen_range(0, span) as i64)
            }
        }
        "选一个" | "choose" | "pick" => match args.first() {
            Some(Value::Array(arr)) if !arr.is_empty() => {
                let idx = rng.gen_range(0, arr.len());
                arr[idx].clone()
            }
            _ => Value::Null,
        },
        "洗牌" | "shuffle" => match args.first() {
            Some(Value::Array(arr)) => {
                let mut copy = arr.clone();
                rng.shuffle(&mut copy);
                Value::Array(copy)
            }
            _ => Value::Array(vec![]),
        },
        "计数" | "count" => match args.first() {
            Some(Value::Array(arr)) => json!(arr.len()),
            Some(Value::Object(map)) => json!(map.len()),
            _ => json!(0),
        },
        "取前" | "take" => {
            let n = args.get(1).and_then(as_num).unwrap_or(0.0).max(0.0) as usize;
            match args.first() {
                Some(Value::Array(arr)) => Value::Array(arr.iter().take(n).cloned().collect()),
                _ => Value::Array(vec![]),
            }
        }
        "排序" | "sort" => {
            let mut items = args
                .first()
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let field = args.get(1).and_then(Value::as_str).unwrap_or("");
            let desc = args.get(2).and_then(Value::as_str).is_some_and(|s| {
                s == "降序"
                    || s.eq_ignore_ascii_case("desc")
                    || s.eq_ignore_ascii_case("descending")
            });
            items.sort_by(|a, b| {
                let va = if field.is_empty() {
                    a
                } else {
                    a.get(field).unwrap_or(&Value::Null)
                };
                let vb = if field.is_empty() {
                    b
                } else {
                    b.get(field).unwrap_or(&Value::Null)
                };
                let ord = compare_values(va, vb);
                if desc {
                    ord.reverse()
                } else {
                    ord
                }
            });
            Value::Array(items)
        }
        "包含" | "contains" => {
            let item = args.first().cloned().unwrap_or(Value::Null);
            let hit = args
                .get(1)
                .and_then(Value::as_array)
                .is_some_and(|a| a.contains(&item));
            json!(hit)
        }
        "差集" | "difference" => {
            let mut out: Vec<Value> = args
                .first()
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for rm in args.iter().skip(1) {
                match rm {
                    Value::Array(arr) => out.retain(|x| !arr.contains(x)),
                    scalar if !scalar.is_null() => out.retain(|x| x != scalar),
                    _ => {}
                }
            }
            Value::Array(out)
        }
        "取整" | "floor" => {
            let v = args.first().and_then(as_num).unwrap_or(0.0);
            json!(v.floor() as i64)
        }
        "按比例分配" | "allocate" => weighted_pool(args, rng),
        "拼接" | "concat" | "join" => {
            let mut out = String::new();
            for a in args {
                match a {
                    Value::Null => {}
                    Value::String(s) => out.push_str(s),
                    Value::Number(n) => out.push_str(&n.to_string()),
                    Value::Bool(b) => out.push_str(&b.to_string()),
                    other => out.push_str(&other.to_string()),
                }
            }
            Value::String(out)
        }
        "缺省" | "default" => match args.first() {
            Some(v) if !v.is_null() => v.clone(),
            _ => args.get(1).cloned().unwrap_or(Value::Null),
        },
        "转整数" | "to_int" => match args.first() {
            Some(Value::Number(n)) => {
                if let Some(i) = n.as_i64() {
                    json!(i)
                } else if let Some(f) = n.as_f64() {
                    if f.is_finite()
                        && f.fract() == 0.0
                        && f >= i64::MIN as f64
                        && f <= i64::MAX as f64
                    {
                        json!(f as i64)
                    } else {
                        Value::Null
                    }
                } else {
                    Value::Null
                }
            }
            Some(Value::String(s)) => s
                .trim()
                .parse::<i64>()
                .map(|i| json!(i))
                .unwrap_or(Value::Null),
            _ => Value::Null,
        },
        "转小数" | "to_float" => match args.first() {
            Some(Value::Number(n)) => n
                .as_f64()
                .filter(|f| f.is_finite())
                .map(|f| json!(f))
                .unwrap_or(Value::Null),
            Some(Value::String(s)) => s
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|f| f.is_finite())
                .map(|f| json!(f))
                .unwrap_or(Value::Null),
            _ => Value::Null,
        },
        "转布尔" | "to_bool" => match args.first() {
            Some(Value::Bool(b)) => json!(b),
            Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "是" | "1" => json!(true),
                "false" | "否" | "0" => json!(false),
                _ => Value::Null,
            },
            _ => Value::Null,
        },
        other => {
            crate::lang::operator::graph::call_graph_op(other, args, rng).unwrap_or(Value::Null)
        }
    }
}

// Build a shuffled pool of `total` items matching the given weight map; remainder goes to `fallback` (or highest-weight key).
fn weighted_pool(args: &[Value], rng: &mut Rng) -> Value {
    let total = args
        .first()
        .and_then(as_num)
        .unwrap_or(0.0)
        .floor()
        .max(0.0) as usize;
    let Some(weights) = args.get(1).and_then(Value::as_object) else {
        return Value::Array(vec![]);
    };
    if total == 0 || weights.is_empty() {
        return Value::Array(vec![]);
    }
    let sum: f64 = weights
        .values()
        .filter_map(as_num)
        .filter(|w| *w > 0.0)
        .sum();
    if sum <= 0.0 {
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
        let fallback_key = args.get(2).and_then(scalar_key);
        let idx = fallback_key
            .and_then(|fk| counts.iter().position(|(k, _)| k == &fk))
            .unwrap_or(best_idx);
        counts[idx].1 += rem;
    }
    let mut pool = Vec::with_capacity(total);
    for (k, n) in counts {
        let val = parse_pool_key(&k);
        for _ in 0..n {
            pool.push(val.clone());
        }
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
    } else if k == "true" {
        json!(true)
    } else if k == "false" {
        json!(false)
    } else {
        json!(k)
    }
}

// Keep whole-number arithmetic results as JSON integers so array indexing and `取模` work cleanly.
pub fn num_json(v: f64) -> Value {
    if v.is_finite() && v.fract() == 0.0 && v >= i64::MIN as f64 && v <= i64::MAX as f64 {
        json!(v as i64)
    } else {
        json!(v)
    }
}

pub(crate) fn as_num(v: &Value) -> Option<f64> {
    v.as_f64()
}

// Extract the string elements of a JSON array, dropping non-string items.
pub(crate) fn str_list(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

// Format a JSON value cleanly for prompt templates.
pub fn value_to_display(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => if *b { "是" } else { "否" }.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        Value::Array(arr) => arr
            .iter()
            .map(value_to_display)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(_) => v.to_string(),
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
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (Some(ca), Some(cb)) if ca.is_ascii_digit() && cb.is_ascii_digit() => {
                let na: String =
                    std::iter::from_fn(|| ai.next_if(|c| c.is_ascii_digit())).collect();
                let nb: String =
                    std::iter::from_fn(|| bi.next_if(|c| c.is_ascii_digit())).collect();
                let (ia, ib) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let cmp = ia.len().cmp(&ib.len()).then_with(|| ia.cmp(ib));
                if cmp != std::cmp::Ordering::Equal {
                    return cmp;
                }
            }
            (Some(ca), Some(cb)) => {
                ai.next();
                bi.next();
                let cmp = ca.cmp(&cb);
                if cmp != std::cmp::Ordering::Equal {
                    return cmp;
                }
            }
        }
    }
}
