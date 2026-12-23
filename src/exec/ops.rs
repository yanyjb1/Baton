use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

// Deterministic SplitMix64 PRNG serialized directly in checkpoint state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rng {
    pub state: u64,
}

impl Rng {
    pub fn from_seed(seed: u64) -> Self {
        Self { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    // Uniform f64 in [0.0, 1.0).
    pub fn next_f64(&mut self) -> f64 {
        let bits = self.next_u64() >> 11;
        (bits as f64) * (1.0 / ((1u64 << 53) as f64))
    }

    pub fn chance(&mut self, prob: f64) -> bool {
        if prob <= 0.0 {
            false
        } else if prob >= 1.0 {
            true
        } else {
            self.next_f64() < prob
        }
    }

    pub fn gen_range(&mut self, lo: usize, hi: usize) -> usize {
        if lo >= hi {
            return lo;
        }
        lo + (self.next_u64() as usize % (hi - lo))
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.gen_range(0, i + 1);
            items.swap(i, j);
        }
    }
}

// Pure built-in operators invoked through `设.调用` or inline `函数(...)` calls.
// RNG operators advance `cp.rng` when invoked via `设.调用`.
pub fn call_builtin(name: &str, args: &[Value], rng: &mut Rng) -> Value {
    match name {
        "限制范围" => {
            let v = args.first().and_then(as_num).unwrap_or(0.0);
            let lo = args.get(1).and_then(as_num).unwrap_or(0.0);
            let hi = args.get(2).and_then(as_num).unwrap_or(1.0);
            json!(v.clamp(lo, hi))
        }
        "概率" => {
            let p = args.first().and_then(as_num).unwrap_or(0.0);
            json!(rng.chance(p))
        }
        "加" => {
            let a = args.first().and_then(as_num).unwrap_or(0.0);
            let b = args.get(1).and_then(as_num).unwrap_or(0.0);
            num_json(a + b)
        }
        "减" => {
            let a = args.first().and_then(as_num).unwrap_or(0.0);
            let b = args.get(1).and_then(as_num).unwrap_or(0.0);
            num_json(a - b)
        }
        "乘" => {
            let a = args.first().and_then(as_num).unwrap_or(0.0);
            let b = args.get(1).and_then(as_num).unwrap_or(0.0);
            num_json(a * b)
        }
        "除" => {
            let a = args.first().and_then(as_num).unwrap_or(0.0);
            let b = args.get(1).and_then(as_num).unwrap_or(0.0);
            num_json(if b == 0.0 { 0.0 } else { a / b })
        }
        "取模" => {
            let a = args.first().and_then(as_num).unwrap_or(0.0) as i64;
            let b = args.get(1).and_then(as_num).unwrap_or(0.0) as i64;
            json!(if b == 0 { 0 } else { a.rem_euclid(b) })
        }
        "随机小数" => {
            let lo = args.first().and_then(as_num).unwrap_or(0.0);
            let hi = args.get(1).and_then(as_num).unwrap_or(1.0);
            if lo >= hi {
                json!(lo)
            } else {
                json!(lo + rng.next_f64() * (hi - lo))
            }
        }
        "随机整数" => {
            let lo = args.first().and_then(as_num).unwrap_or(0.0) as i64;
            let hi = args.get(1).and_then(as_num).unwrap_or(lo as f64) as i64;
            if lo >= hi {
                json!(lo)
            } else {
                let span = (hi - lo) as usize;
                json!(lo + rng.gen_range(0, span) as i64)
            }
        }
        "选一个" => match args.first() {
            Some(Value::Array(arr)) if !arr.is_empty() => {
                let idx = rng.gen_range(0, arr.len());
                arr[idx].clone()
            }
            _ => Value::Null,
        },
        "洗牌" => match args.first() {
            Some(Value::Array(arr)) => {
                let mut copy = arr.clone();
                rng.shuffle(&mut copy);
                Value::Array(copy)
            }
            _ => Value::Array(vec![]),
        },
        "计数" => match args.first() {
            Some(Value::Array(arr)) => json!(arr.len()),
            Some(Value::Object(map)) => json!(map.len()),
            _ => json!(0),
        },
        "取前" => {
            let n = args.get(1).and_then(as_num).unwrap_or(0.0).max(0.0) as usize;
            match args.first() {
                Some(Value::Array(arr)) => Value::Array(arr.iter().take(n).cloned().collect()),
                _ => Value::Array(vec![]),
            }
        }
        "排序" => {
            let mut items = args
                .first()
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let field = args.get(1).and_then(Value::as_str).unwrap_or("");
            let desc = args
                .get(2)
                .and_then(Value::as_str)
                .is_some_and(|s| s == "降序" || s.eq_ignore_ascii_case("desc"));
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
        "包含" => {
            let item = args.first().cloned().unwrap_or(Value::Null);
            let hit = args
                .get(1)
                .and_then(Value::as_array)
                .is_some_and(|a| a.contains(&item));
            json!(hit)
        }
        "差集" => {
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
        "取整" => {
            let v = args.first().and_then(as_num).unwrap_or(0.0);
            json!(v.floor() as i64)
        }
        "拼接" => {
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
        _ => Value::Null,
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

fn as_num(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_sort_orders_numeric_ids() {
        let mut v = vec![json!("P10"), json!("P2"), json!("P1"), json!("P21")];
        v.sort_by(compare_values);
        assert_eq!(
            v,
            vec![json!("P1"), json!("P2"), json!("P10"), json!("P21")]
        );
    }

    #[test]
    fn arithmetic_ops_keep_whole_numbers() {
        let mut rng = Rng::from_seed(1);
        assert_eq!(call_builtin("加", &[json!(2), json!(3)], &mut rng), json!(5));
        assert_eq!(call_builtin("减", &[json!(1), json!(3)], &mut rng), json!(-2));
        assert_eq!(call_builtin("乘", &[json!(3), json!(4)], &mut rng), json!(12));
        assert_eq!(call_builtin("除", &[json!(8), json!(2)], &mut rng), json!(4));
        assert_eq!(call_builtin("取模", &[json!(-1), json!(5)], &mut rng), json!(4));
        assert_eq!(call_builtin("加", &[json!("2"), json!("1")], &mut rng), json!(3));
    }
}
