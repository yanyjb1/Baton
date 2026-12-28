// Pure JSON value primitives shared across evaluation and operators: numeric coercion, string lists,
// integer-friendly number output, display formatting, and truthiness.
use serde_json::{json, Value};

// Keep whole-number arithmetic results as JSON integers and strip IEEE-754 trailing noise
// (e.g. `506 - 9.9 - 9.9 = 486.20000000000005` -> `486.2`) so displayed balances and comparisons stay clean.
pub fn num_json(v: f64) -> Value {
    if !v.is_finite() {
        return json!(v);
    }
    let clean = if v == 0.0 {
        0.0
    } else {
        format!("{v:.12e}").parse::<f64>().unwrap_or(v)
    };
    if clean.fract() == 0.0 && clean >= i64::MIN as f64 && clean <= i64::MAX as f64 {
        json!(clean as i64)
    } else {
        json!(clean)
    }
}

pub fn as_num(v: &Value) -> Option<f64> {
    v.as_f64()
}

// Extract the string elements of a JSON array, dropping non-string items.
pub fn str_list(v: &Value) -> Vec<String> {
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

pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|x| x != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}
