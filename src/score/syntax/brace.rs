// Scan `{{...}}` template bodies into text runs and tags, plus the keyword-neutral tag classifiers
// (action / template / block prefixes) shared by render, check, format and menu expansion.
use crate::score::syntax::lexicon::{self as keyword, Keyword, Style};

// One scanned piece: literal text before the tag, the tag's trimmed inner, and its raw inner (spacing kept).
pub struct Piece<'a> {
    pub text: &'a str,
    pub tag: Option<&'a str>,
    pub raw: &'a str,
}

// Yield `(text, Some(tag))` for each `{{tag}}`, finally `(tail, None)`. An unclosed `{{` folds its
// remainder into the tail so no bytes are lost.
pub fn pieces(body: &str) -> impl Iterator<Item = Piece<'_>> {
    let mut rest = body;
    let mut done = false;
    std::iter::from_fn(move || {
        if done {
            return None;
        }
        let tail = Piece {
            text: rest,
            tag: None,
            raw: rest,
        };
        let Some(start) = rest.find("{{") else {
            done = true;
            return Some(tail);
        };
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            done = true;
            return Some(Piece {
                text: &rest[start..],
                tag: None,
                raw: &rest[start..],
            });
        };
        let inner = &after[..end];
        let piece = Piece {
            text: &rest[..start],
            tag: Some(inner.trim()),
            raw: inner,
        };
        rest = &after[end + 2..];
        Some(piece)
    })
}

// Strip a leading keyword spelling in any style, returning the remainder after the matched prefix.
fn strip_kw<'a>(tag: &'a str, table: &[Keyword]) -> Option<&'a str> {
    table
        .iter()
        .flat_map(Keyword::aliases)
        .find_map(|spelling| tag.strip_prefix(spelling))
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
    ElseIf(&'a str),
    Else,
    Close(&'static str),
}

fn tag_kw(zh: &str) -> &'static Keyword {
    keyword::TEMPLATE_TAGS
        .iter()
        .find(|k| k.zh == zh)
        .expect("template tag keyword")
}

// Classify `如果`/`if`, `遍历`/`each`, `否则`/`else`, and their `/`-closing forms. Openers (如果/遍历)
// accept a trailing header; closers and `否则` match the bare spelling exactly.
pub fn block(tag: &str) -> Option<Block<'_>> {
    let bare = |kw: &Keyword, s: &str| kw.aliases().any(|a| a == s);
    if let Some(rest) = tag.strip_prefix('/') {
        let kw = [tag_kw("如果"), tag_kw("遍历")]
            .into_iter()
            .find(|k| bare(k, rest))?;
        return Some(Block::Close(kw.zh));
    }
    if bare(tag_kw("否则"), tag) {
        return Some(Block::Else);
    }
    if let Some(head) = tag_kw("否则如果").aliases().find_map(|a| tag.strip_prefix(a)) {
        return Some(Block::ElseIf(head.trim()));
    }
    for zh in ["如果", "遍历"] {
        let kw = tag_kw(zh);
        let Some(head) = kw.aliases().find_map(|a| tag.strip_prefix(a)) else {
            continue;
        };
        let head = head.trim();
        return Some(if zh == "如果" {
            Block::If(head)
        } else {
            Block::Each(head)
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
    let mut out: Vec<String> = Vec::new();
    for tag in pieces(template).filter_map(|p| p.tag) {
        let Some(name) = action_name(tag).map(str::trim) else {
            continue;
        };
        if !name.is_empty() && !out.iter().any(|s| s == name) {
            out.push(name.to_string());
        }
    }
    out
}
