// Top-level `.score.yml` formatter: preserves comments and inner formatting while grouping sections into three layers.

const LAYER_HEADERS: [&str; 3] = [
    "# === I. PRELUDE ===",
    "# === II. CADENZA ===",
    "# === III. MOVEMENT ===",
];

#[derive(Debug)]
struct Section {
    layer: usize,
    rank: usize,
    orig_idx: usize,
    text: String,
}

// Reorder top-level sections into PRELUDE / CADENZA / MOVEMENTS with 1 blank line inside a layer and 2 between layers.
pub fn format_score_yaml(input: &str) -> String {
    let lines: Vec<&str> = input.lines().collect();
    let mut header_lines: Vec<&str> = Vec::new();
    let mut sections: Vec<Section> = Vec::new();
    let mut pending_comments: Vec<&str> = Vec::new();

    let mut i = 0;
    let mut seen_section = false;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim();
        if LAYER_HEADERS.contains(&trimmed) {
            i += 1;
            continue;
        }
        if let Some(key) = top_level_key(line) {
            let mut block: Vec<&str> = Vec::new();
            if seen_section {
                block.append(&mut pending_comments);
            }
            block.push(line);
            i += 1;
            while i < lines.len() {
                let next = lines[i];
                let next_trim = next.trim();
                if LAYER_HEADERS.contains(&next_trim) {
                    i += 1;
                    continue;
                }
                if top_level_key(next).is_some() {
                    break;
                }
                if next_trim.starts_with('#') && !next.starts_with(' ') && !next.starts_with('\t') {
                    // Hold column-0 comments in case they belong to the next top-level section.
                    let mut j = i;
                    let mut group = Vec::new();
                    while j < lines.len() {
                        let c = lines[j];
                        if c.trim().starts_with('#') && !c.starts_with(' ') && !c.starts_with('\t')
                        {
                            group.push(c);
                            j += 1;
                        } else {
                            break;
                        }
                    }
                    if j < lines.len() && top_level_key(lines[j]).is_some() {
                        pending_comments = group;
                        i = j;
                        break;
                    }
                    block.extend(group);
                    i = j;
                    continue;
                }
                block.push(next);
                i += 1;
            }
            trim_trailing_blanks(&mut block);
            let (layer, rank) = classify_key(key);
            sections.push(Section {
                layer,
                rank,
                orig_idx: sections.len(),
                text: block.join("\n"),
            });
            seen_section = true;
            continue;
        }
        if !seen_section {
            header_lines.push(line);
        }
        i += 1;
    }
    trim_trailing_blanks(&mut header_lines);

    sections.sort_by_key(|s| (s.layer, s.rank, s.orig_idx));

    let mut out = String::new();
    if !header_lines.is_empty() {
        out.push_str(&header_lines.join("\n"));
        out.push_str("\n\n");
    }

    let mut current_layer: Option<usize> = None;
    for sec in sections {
        match current_layer {
            None => {
                if let Some(hdr) = LAYER_HEADERS.get(sec.layer) {
                    out.push_str(hdr);
                    out.push('\n');
                }
            }
            Some(prev) if prev == sec.layer => {
                out.push_str("\n\n");
            }
            Some(_) => {
                out.push_str("\n\n\n");
                if let Some(hdr) = LAYER_HEADERS.get(sec.layer) {
                    out.push_str(hdr);
                    out.push('\n');
                }
            }
        }
        out.push_str(&sec.text);
        current_layer = Some(sec.layer);
    }
    out.push('\n');
    out
}

fn top_level_key(line: &str) -> Option<&str> {
    if line.is_empty() || line.starts_with(' ') || line.starts_with('\t') || line.starts_with('#') {
        return None;
    }
    let (key, _) = line.split_once(':')?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    Some(key)
}

fn classify_key(key: &str) -> (usize, usize) {
    match key {
        "引入" | "import" | "excerpt" => (0, 0),
        "角色" | "role" | "voice" => (0, 1),
        "回合" | "round" | "bar" => (0, 2),
        "关系" | "relation" | "chord" => (0, 3),
        "物" | "object" | "props" => (0, 4),
        "模板" | "template" | "sheet" => (1, 0),
        "动作" | "action" | "cue" => (1, 1),
        "流程" | "flow" | "phrase" => (1, 2),
        "大纲" | "outline" | "movement" => (2, 0),
        _ => (3, 0),
    }
}

fn trim_trailing_blanks(lines: &mut Vec<&str>) {
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_layers_preserves_comments_and_is_idempotent() {
        let raw = r#"# file header

大纲:
  - 结束: true

# comment on action
动作:
  发帖:
    格式: "POST: {{内容}}"
    执行: []

物:
  帖: {}

role:
  handle: ""
"#;
        let once = format_score_yaml(raw);
        assert!(once.contains("# file header\n\n# === I. PRELUDE ===\nrole:"));
        assert!(once.contains("\n\n物:\n"));
        assert!(once.contains("\n\n\n# === II. CADENZA ===\n# comment on action\n动作:"));
        assert!(once.contains("\n\n\n# === III. MOVEMENT ===\n大纲:"));
        assert_eq!(format_score_yaml(&once), once);
    }

    #[test]
    fn supports_orchestral_aliases() {
        let raw = "movement: []\nprops:\n  x: 1\ncue:\n  a: {}\nvoice:\n  hp: 1\n";
        let out = format_score_yaml(raw);
        let p_voice = out.find("voice:").unwrap();
        let p_props = out.find("props:").unwrap();
        let p_cue = out.find("cue:").unwrap();
        let p_mov = out.find("movement:").unwrap();
        assert!(p_voice < p_props && p_props < p_cue && p_cue < p_mov);
    }
}
