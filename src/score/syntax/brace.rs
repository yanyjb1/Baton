// Scan `{{...}}` template bodies into text runs and tags, plus the keyword-neutral tag classifiers
// (action / template / block prefixes) shared by render, check, format and menu expansion.
use crate::score::syntax::lexicon::{self as keyword, Style};

// One scanned piece: literal text before the tag, the tag's trimmed inner, and its raw inner (spacing kept).
pub struct Piece<'a> {
    pub text: &'a str,
    pub tag: Option<&'a str>,
    pub raw: &'a str,
}

// Yield `(text, Some(tag))` for each `{{tag}}`, finally `(tail, None)`. An unclosed `{{` folds its
// remainder into the tail so no bytes are lost.
pub fn pieces(body: &str) -> impl Iterator<Item = Piece<'_>> {
    std::iter::from_fn({
        let mut rest = body;
        let mut done = false;
        move || {
            if done {
                return None;
            }
            match rest.find("{{") {
                Some(start) => {
                    let after = &rest[start + 2..];
                    match after.find("}}") {
                        Some(end) => {
                            let inner = &after[..end];
                            let piece = Piece {
                                text: &rest[..start],
                                tag: Some(inner.trim()),
                                raw: inner,
                            };
                            rest = &after[end + 2..];
                            Some(piece)
                        }
                        None => {
                            done = true;
                            let tail = &rest[start..];
                            Some(Piece {
                                text: tail,
                                tag: None,
                                raw: tail,
                            })
                        }
                    }
                }
                None => {
                    done = true;
                    Some(Piece {
                        text: rest,
                        tag: None,
                        raw: rest,
                    })
                }
            }
        }
    })
}

// Strip a leading keyword prefix in any style; returns the remainder after the matched spelling.
fn strip_kw<'a>(tag: &'a str, table: &[keyword::Keyword]) -> Option<&'a str> {
    table.iter().find_map(|k| {
        tag.strip_prefix(k.zh)
            .or_else(|| tag.strip_prefix(k.en))
            .or_else(|| tag.strip_prefix(k.score))
    })
}

// `NAME` from an `动作.NAME` / `action.NAME` / `cue.NAME` tag, or None.
pub fn action_name(tag: &str) -> Option<&str> {
    strip_kw(tag, &keyword::TEMPLATE_PREFIXES[..1])?.strip_prefix('.')
}

// `NAME` from a `模板.NAME` / `template.NAME` / `sheet.NAME` tag, or None.
pub fn template_name(tag: &str) -> Option<&str> {
    strip_kw(tag, &keyword::TEMPLATE_PREFIXES[1..])?.strip_prefix('.')
}

// A template block tag recognised in any style; `Close` carries the zh keyword it closes.
pub enum Block<'a> {
    If(&'a str),
    Each(&'a str),
    Else,
    Close(&'static str),
}

fn tag_kw(zh: &str) -> &'static keyword::Keyword {
    keyword::TEMPLATE_TAGS
        .iter()
        .find(|k| k.zh == zh)
        .expect("template tag keyword")
}

// Classify `如果`/`if`, `遍历`/`each`, `否则`/`else`, and their `/`-closing forms. Openers (如果/遍历)
// accept a trailing header; closers and `否则` match the bare spelling exactly.
pub fn block(tag: &str) -> Option<Block<'_>> {
    if let Some(rest) = tag.strip_prefix('/') {
        let kw = [tag_kw("如果"), tag_kw("遍历")]
            .into_iter()
            .find(|k| rest == k.zh || rest == k.en)?;
        return Some(Block::Close(kw.zh));
    }
    let else_kw = tag_kw("否则");
    if tag == else_kw.zh || tag == else_kw.en {
        return Some(Block::Else);
    }
    for zh in ["如果", "遍历"] {
        let kw = tag_kw(zh);
        let Some(head) = tag.strip_prefix(kw.zh).or_else(|| tag.strip_prefix(kw.en)) else {
            continue;
        };
        return Some(if zh == "如果" {
            Block::If(head.trim())
        } else {
            Block::Each(head.trim())
        });
    }
    None
}

// The spelled form of a template prefix keyword in `style` (`动作`/`action`/`cue`, `模板`/`template`/`sheet`).
pub fn prefix_kw(zh: &str, style: Style) -> &'static str {
    keyword::TEMPLATE_PREFIXES
        .iter()
        .find(|k| k.zh == zh)
        .map(|k| k.pick(style))
        .unwrap_or("")
}

// The spelled form of a template block keyword in `style` (`如果`/`if`, `遍历`/`each`, `否则`/`else`).
pub fn block_kw(zh: &str, style: Style) -> &'static str {
    tag_kw(zh).pick(style)
}

// Extract all action names from `{{动作.NAME}}`, `{{action.NAME}}`, or `{{cue.NAME}}` placeholders inside a template.
pub fn action_refs(template: &str) -> Vec<String> {
    let mut out = Vec::new();
    for piece in pieces(template) {
        let Some(tag) = piece.tag else {
            break;
        };
        if let Some(name) = action_name(tag) {
            let name = name.trim();
            if !name.is_empty() && !out.iter().any(|s| s == name) {
                out.push(name.to_string());
            }
        }
    }
    out
}
