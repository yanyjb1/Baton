// Canonical `.score.yml` formatter: keeps the leading `#` header comments, orders top-level
// sections into the lexicon's canonical order grouped by PRELUDE / CADENZA / MOVEMENT, then re-emits via serde_yaml.
use anyhow::Result;
use serde_yaml::{Mapping, Value};

use crate::score::syntax::lexicon::{self, Style};
use crate::score::tools::convert;

const LAYER_HEADERS: [&str; 3] = [
    "# === I. PRELUDE ===",
    "# === II. CADENZA ===",
    "# === III. MOVEMENT ===",
];

// Exclusive end positions in `TOP_KEYS` where each layer ends; the remaining keys land in OTHER.
const LAYER_ENDS: [usize; 3] = [6, 10, 11];

pub fn format_score(input: &str, style: Option<Style>) -> Result<String> {
    let header_lines = extract_header_comments(input);
    let mut doc: Value = serde_yaml::from_str(input)?;
    if let Some(s) = style {
        convert::convert_value(&mut doc, s);
    }

    let mut out = String::new();
    if !header_lines.is_empty() {
        out.push_str(&header_lines.join("\n"));
        out.push_str("\n\n");
    }

    let Some(map) = doc.as_mapping() else {
        out.push_str(&serde_yaml::to_string(&doc)?);
        return Ok(out);
    };

    let mut sections: Vec<(usize, usize, usize, &Value, &Value)> = map
        .iter()
        .enumerate()
        .map(|(idx, (k, v))| {
            let pos = k
                .as_str()
                .and_then(|s| lexicon::TOP_KEYS.iter().position(|kw| kw.matches(s)));
            let layer = pos.map(layer_of).unwrap_or(3);
            (layer, pos.unwrap_or(usize::MAX), idx, k, v)
        })
        .collect();
    sections.sort_by_key(|&(layer, rank, idx, _, _)| (layer, rank, idx));

    let mut current_layer: Option<usize> = None;
    for (layer, _, _, k, v) in sections {
        match current_layer {
            None => push_layer_header(&mut out, layer, 0),
            Some(prev) if prev == layer => out.push('\n'),
            Some(_) => push_layer_header(&mut out, layer, 1),
        }
        let mut single = Mapping::new();
        single.insert(k.clone(), v.clone());
        out.push_str(&serde_yaml::to_string(&single)?);
        current_layer = Some(layer);
    }
    Ok(out)
}

fn layer_of(pos: usize) -> usize {
    LAYER_ENDS.iter().position(|end| pos < *end).unwrap_or(2)
}

fn push_layer_header(out: &mut String, layer: usize, blank_before: usize) {
    for _ in 0..blank_before {
        out.push('\n');
    }
    if let Some(hdr) = LAYER_HEADERS.get(layer) {
        out.push_str(hdr);
        out.push('\n');
    }
}

// Keep only consecutive `#` comment lines at the very top of the file (excluding layer headers).
fn extract_header_comments(input: &str) -> Vec<&str> {
    let mut out = Vec::new();
    for line in input.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || !trimmed.starts_with('#') {
            break;
        }
        if LAYER_HEADERS.contains(&trimmed) {
            continue;
        }
        out.push(line);
    }
    out
}
