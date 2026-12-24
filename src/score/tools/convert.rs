// Convert only built-in `.score.yml` keywords between `zh`, `en`, and `score` styles, driven by the
// keyword registry. User identifiers, comments, indentation, and plain text values stay untouched.
pub use crate::score::syntax::lexicon::Style;

use crate::score::syntax::brace::{self, Block};
use crate::score::syntax::lexicon::{self as keyword, Keyword};

// Convert built-in keywords in `input` to `style`, leaving comments and user data intact.
pub fn convert_keywords(input: &str, style: Style) -> String {
    let inner = keyword::inner_keys();
    let mut out = Vec::new();
    let mut skip_indent: Option<usize> = None;
    let mut in_static_section = false;

    for line in input.lines() {
        let indent = leading_spaces(line);
        let trimmed = line.trim();

        if let Some(base) = skip_indent {
            if trimmed.is_empty() || indent > base {
                out.push(rewrite_template_tags(line, style));
                continue;
            }
            skip_indent = None;
        }

        if trimmed.is_empty() || trimmed.starts_with('#') {
            out.push(line.to_string());
            continue;
        }

        let (code, comment) = split_trailing_comment(line);

        let rewritten = if indent == 0 && !trimmed.starts_with('-') {
            in_static_section = is_static_top_section(code);
            rewrite_key_on_line(code, keyword::TOP_KEYS, style)
        } else if in_static_section {
            code.to_string()
        } else {
            let step_rw = rewrite_key_on_line(code, &inner, style);
            let flow_rw = rewrite_flow_map_keys(&step_rw, &inner, style);
            rewrite_source_map_keys(&flow_rw, style)
        };
        let with_tags = rewrite_template_tags(&rewritten, style);
        let with_expr = if in_static_section {
            with_tags
        } else {
            rewrite_expr_keys_line(&with_tags, style)
        };
        out.push(format!("{with_expr}{comment}"));

        let code_trim = code.trim_end();
        if is_block_scalar(code_trim) || (!in_static_section && is_data_map_header(code_trim)) {
            skip_indent = Some(indent);
        }
    }

    let mut result = out.join("\n");
    if input.ends_with('\n') {
        result.push('\n');
    }
    result
}

fn leading_spaces(line: &str) -> usize {
    line.bytes().take_while(|b| *b == b' ').count()
}

fn lookup(table: &[Keyword], key: &str, style: Style) -> Option<&'static str> {
    table.iter().find(|k| k.matches(key)).map(|k| k.pick(style))
}

fn is_key_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn is_block_scalar(code_trim: &str) -> bool {
    matches!(
        code_trim
            .rsplit_once(':')
            .map(|(_, v)| v.trim())
            .unwrap_or(""),
        "|" | "|-" | "|+" | ">" | ">-" | ">+"
    )
}

// Parse the leading YAML mapping key (optionally after `- ` list prefix).
// Returns `(key_start, key, after_key)` where `after_key` starts with `:`.
fn leading_key(code: &str) -> Option<(usize, &str, &str)> {
    let bytes = code.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t') {
        pos += 1;
    }
    if code[pos..].starts_with("- ") {
        pos += 2;
        while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t') {
            pos += 1;
        }
    }
    let rest = &code[pos..];
    let key_len = rest
        .char_indices()
        .take_while(|(_, c)| is_key_char(*c))
        .map(|(i, c)| i + c.len_utf8())
        .last()?;
    let after = &rest[key_len..];
    after
        .starts_with(':')
        .then_some((pos, &rest[..key_len], after))
}

fn read_ident<'a>(
    line: &'a str,
    start: usize,
    first: char,
    chars: &mut std::iter::Peekable<std::str::CharIndices<'a>>,
) -> (&'a str, usize) {
    let mut end = start + first.len_utf8();
    while let Some(&(ni, nc)) = chars.peek() {
        if is_key_char(nc) {
            end = ni + nc.len_utf8();
            chars.next();
        } else {
            break;
        }
    }
    (&line[start..end], end)
}

// Rewrite the leading YAML mapping key (optionally after `- ` list prefix).
fn rewrite_key_on_line(code: &str, table: &[Keyword], style: Style) -> String {
    let Some((start, key, after)) = leading_key(code) else {
        return code.to_string();
    };
    match lookup(table, key, style) {
        Some(target) => format!("{}{}{}", &code[..start], target, after),
        None => code.to_string(),
    }
}

fn is_static_top_section(code: &str) -> bool {
    let Some((_, key, _)) = leading_key(code) else {
        return false;
    };
    keyword::TOP_KEYS
        .iter()
        .any(|k| k.matches(key) && matches!(k.zh, "参数" | "角色" | "回合" | "关系" | "物"))
}

fn is_data_key(key: &str) -> bool {
    matches!(key, "fields" | "字段" | "value" | "值" | "log" | "记录")
}

fn is_flow_data_key(key: &str) -> bool {
    is_data_key(key) || matches!(key, "where" | "条件")
}

// True when a line opens a multi-line user-data mapping (`fields:`, `字段:`, `value:`, `值:`, `log:`, `记录:`).
fn is_data_map_header(code_trim: &str) -> bool {
    leading_key(code_trim).is_some_and(|(_, key, after)| after == ":" && is_data_key(key))
}

// Rewrite keys inside inline YAML flow maps, skipping user-data maps.
fn rewrite_flow_map_keys(line: &str, table: &[Keyword], style: Style) -> String {
    if !line.contains('{') {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let mut chars = line.char_indices().peekable();
    let mut in_quote: Option<char> = None;
    let mut skip_stack: Vec<bool> = Vec::new();
    let mut expect_key = false;
    let mut prev_key: Option<&str> = None;

    while let Some((idx, c)) = chars.next() {
        if let Some(q) = in_quote {
            out.push(c);
            if c == q {
                in_quote = None;
            }
            continue;
        }
        let brace_depth = skip_stack.len();
        match c {
            '"' | '\'' => {
                in_quote = Some(c);
                expect_key = false;
                prev_key = None;
                out.push(c);
            }
            '{' => {
                let parent_skip = skip_stack.last().copied().unwrap_or(false);
                skip_stack.push(parent_skip || prev_key.is_some_and(is_flow_data_key));
                expect_key = true;
                prev_key = None;
                out.push(c);
            }
            '}' => {
                skip_stack.pop();
                expect_key = false;
                prev_key = None;
                out.push(c);
            }
            ',' if brace_depth > 0 => {
                expect_key = true;
                prev_key = None;
                out.push(c);
            }
            ':' | ' ' | '\t' => {
                out.push(c);
            }
            _ if is_key_char(c) && (brace_depth == 0 || expect_key) => {
                let (word, end) = read_ident(line, idx, c, &mut chars);
                let is_key = line[end..].starts_with(':');
                prev_key = is_key.then_some(word);
                let in_data = skip_stack.last().copied().unwrap_or(false);
                if brace_depth > 0 && is_key && !in_data {
                    out.push_str(lookup(table, word, style).unwrap_or(word));
                } else {
                    out.push_str(word);
                }
                expect_key = false;
            }
            _ => {
                expect_key = false;
                prev_key = None;
                out.push(c);
            }
        }
    }
    out
}

// Convert a `筛选`/`filter` source key and its sibling `条件`/`where` key together; bare if-step conditions are left alone.
fn rewrite_source_map_keys(line: &str, style: Style) -> String {
    if !line.contains('{') {
        return line.to_string();
    }
    let filter_key = match style {
        Style::Zh => "筛选",
        Style::Score => "filter",
        Style::En => "filter",
    };
    let where_key = match style {
        Style::Zh => "条件",
        Style::Score => "where",
        Style::En => "where",
    };
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    let mut depth = 0i32;
    let mut filter_depth: Option<i32> = None;
    loop {
        let candidates = ["筛选:", "filter:", "条件:", "condition:", "where:"];
        let next = candidates
            .iter()
            .filter_map(|k| rest.find(k).map(|i| (i, k.len())))
            .min_by_key(|(i, _)| *i);
        let Some((i, len)) = next else {
            out.push_str(rest);
            break;
        };
        depth += rest[..i].matches('{').count() as i32 - rest[..i].matches('}').count() as i32;
        let is_filter = rest[i..i + len] == *"筛选:" || rest[i..i + len] == *"filter:";
        out.push_str(&rest[..i]);
        if is_filter {
            filter_depth = Some(depth);
            out.push_str(filter_key);
            out.push(':');
        } else if filter_depth == Some(depth) {
            out.push_str(where_key);
            out.push(':');
            filter_depth = None;
        } else {
            out.push_str(&rest[i..i + len]);
        }
        rest = &rest[i + len..];
    }
    out
}

// Rewrite built-in prefixes and block keywords inside `{{...}}` tags.
fn rewrite_template_tags(line: &str, style: Style) -> String {
    if !line.contains("{{") {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    for piece in brace::pieces(line) {
        out.push_str(piece.text);
        let Some(tag) = piece.tag else {
            break;
        };
        let new_tag = if let Some(name) = brace::action_name(tag) {
            format!("{}.{name}", brace::prefix_kw("动作", style))
        } else if let Some(name) = brace::template_name(tag) {
            format!("{}.{name}", brace::prefix_kw("模板", style))
        } else {
            match brace::block(tag) {
                Some(Block::Close("如果")) => format!("/{}", brace::block_kw("如果", style)),
                Some(Block::Close("遍历")) => format!("/{}", brace::block_kw("遍历", style)),
                Some(Block::Else) => brace::block_kw("否则", style).to_string(),
                Some(Block::If(cond)) => {
                    format!(
                        "{} {}",
                        brace::block_kw("如果", style),
                        rewrite_expr_funcs(cond, style)
                    )
                }
                Some(Block::Each(body)) => {
                    format!(
                        "{} {}",
                        brace::block_kw("遍历", style),
                        rewrite_expr_funcs(body, style)
                    )
                }
                _ => rewrite_expr_funcs(piece.raw, style),
            }
        };
        out.push_str("{{");
        out.push_str(&new_tag);
        out.push_str("}}");
    }
    out
}

// Rewrite bare builtin function names in expression text: identifiers followed by `(` outside quotes.
fn rewrite_expr_funcs(text: &str, style: Style) -> String {
    if !text.contains('(') {
        return text.to_string();
    }
    let tables = [keyword::OPERATORS, keyword::GRAPH_OPS, keyword::QUERY_FUNCS];
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();
    let mut in_quote: Option<char> = None;
    while let Some((idx, c)) = chars.next() {
        if let Some(q) = in_quote {
            out.push(c);
            if c == q {
                in_quote = None;
            }
            continue;
        }
        if c == '"' || c == '\'' {
            in_quote = Some(c);
            out.push(c);
            continue;
        }
        if is_key_char(c) {
            let (word, _) = read_ident(text, idx, c, &mut chars);
            if matches!(chars.peek(), Some(&(_, '('))) {
                match tables.iter().find_map(|t| lookup(t, word, style)) {
                    Some(target) => out.push_str(target.split('|').next().unwrap_or(target)),
                    None => out.push_str(word),
                }
            } else {
                out.push_str(word);
            }
            continue;
        }
        out.push(c);
    }
    out
}

// Rewrite builtin function names in the scalar value of an expression-bearing YAML key.
fn rewrite_expr_keys_line(code: &str, style: Style) -> String {
    let rest = code.trim_start();
    // `each` loop header: `<bind> in <source>:` where source may hold builtin calls.
    if let Some(idx) = rest.find(" in ") {
        if rest.ends_with(':') && idx > 0 && rest[..idx].chars().all(is_key_char) {
            let lead = &code[..code.len() - rest.len()];
            let bind = &rest[..idx];
            let source = &rest[idx + 4..rest.len() - 1];
            return format!("{lead}{bind} in {}:", rewrite_expr_funcs(source, style));
        }
    }
    let Some((start, key, after)) = leading_key(code) else {
        return code.to_string();
    };
    if !matches!(key, "设" | "set" | "算" | "expr" | "条件" | "condition") {
        return code.to_string();
    }
    format!(
        "{}{}:{}",
        &code[..start],
        key,
        rewrite_expr_value(&after[1..], style)
    )
}

// Peel one pair of wrapping YAML quotes, rewrite builtin calls inside, then restore the quotes.
fn rewrite_expr_value(value: &str, style: Style) -> String {
    let trimmed = value.trim_start();
    let lead = &value[..value.len() - trimmed.len()];
    let (quote, inner) = if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"')
    {
        (Some('"'), &trimmed[1..trimmed.len() - 1])
    } else if trimmed.len() >= 2 && trimmed.starts_with('\'') && trimmed.ends_with('\'') {
        (Some('\''), &trimmed[1..trimmed.len() - 1])
    } else {
        (None, trimmed)
    };
    let rewritten = rewrite_expr_funcs(inner, style);
    match quote {
        Some(q) => format!("{lead}{q}{rewritten}{q}"),
        None => format!("{lead}{rewritten}"),
    }
}

// Split off a trailing `# comment` outside quotes and `{{...}}`.
fn split_trailing_comment(line: &str) -> (&str, &str) {
    let mut in_quote: Option<char> = None;
    let mut chars = line.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if let Some(q) = in_quote {
            if c == q {
                in_quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => in_quote = Some(c),
            '#' if i == 0 || line[..i].ends_with(' ') || line[..i].ends_with('\t') => {
                return (&line[..i], &line[i..]);
            }
            _ => {}
        }
    }
    (line, "")
}
