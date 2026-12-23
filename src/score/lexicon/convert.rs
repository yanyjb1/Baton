// Convert only built-in `.score.yml` keywords between `zh`, `en`, and `score` styles, driven by the
// keyword registry. User identifiers, comments, indentation, and plain text values stay untouched.
pub use crate::score::lexicon::keyword::Style;

use crate::score::lexicon::keyword::{self, Keyword};

// Convert built-in keywords in `input` to `style`, leaving comments and user data intact.
pub fn convert_keywords(input: &str, style: Style) -> String {
    let inner = keyword::inner_keys();
    let mut out = Vec::new();
    let mut block_indent: Option<usize> = None;

    for line in input.lines() {
        let indent = leading_spaces(line);
        let trimmed = line.trim();

        if let Some(base) = block_indent {
            if trimmed.is_empty() || indent > base {
                out.push(rewrite_template_tags(line, style));
                continue;
            }
            block_indent = None;
        }

        if trimmed.is_empty() || trimmed.starts_with('#') {
            out.push(line.to_string());
            continue;
        }

        let (code, comment) = split_trailing_comment(line);
        let rewritten = if indent == 0 && !trimmed.starts_with('-') {
            rewrite_key_on_line(code, keyword::TOP_KEYS, style)
        } else {
            let step_rw = rewrite_key_on_line(code, &inner, style);
            let flow_rw = rewrite_flow_map_keys(&step_rw, &inner, style);
            rewrite_source_map_keys(&flow_rw, style)
        };
        let with_tags = rewrite_template_tags(&rewritten, style);
        let with_expr = rewrite_expr_keys_line(&with_tags, style);
        out.push(format!("{with_expr}{comment}"));

        let code_trim = code.trim_end();
        if code_trim.ends_with('|')
            || code_trim.ends_with("|-")
            || code_trim.ends_with("|+")
            || code_trim.ends_with('>')
            || code_trim.ends_with(">-")
            || code_trim.ends_with(">+")
        {
            block_indent = Some(indent);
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

// Rewrite the leading YAML mapping key (optionally after `- ` list prefix).
fn rewrite_key_on_line(code: &str, table: &[Keyword], style: Style) -> String {
    let bytes = code.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() && (bytes[pos] == b' ' || bytes[pos] == b'\t') {
        pos += 1;
    }
    if code[pos..].starts_with("- ") {
        pos += 2;
        while pos < bytes.len() && (bytes[pos] == b' ' || bytes[pos] == b'\t') {
            pos += 1;
        }
    }
    let start = pos;
    let rest = &code[start..];
    let key_len = rest
        .char_indices()
        .take_while(|(_, c)| is_key_char(*c))
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .unwrap_or(0);
    if key_len == 0 {
        return code.to_string();
    }
    let after = &rest[key_len..];
    if !after.starts_with(':') {
        return code.to_string();
    }
    let key = &rest[..key_len];
    if let Some(target) = lookup(table, key, style) {
        format!("{}{}{}", &code[..start], target, after)
    } else {
        code.to_string()
    }
}

// Rewrite keys inside inline YAML flow maps such as `{ 对象: roles, 模板: 开局 }`.
fn rewrite_flow_map_keys(line: &str, table: &[Keyword], style: Style) -> String {
    if !line.contains('{') {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let mut chars = line.char_indices().peekable();
    let mut in_quote: Option<char> = None;
    let mut brace_depth = 0usize;
    let mut expect_key = false;

    while let Some((idx, c)) = chars.next() {
        if let Some(q) = in_quote {
            out.push(c);
            if c == q {
                in_quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => {
                in_quote = Some(c);
                expect_key = false;
                out.push(c);
            }
            '{' => {
                brace_depth += 1;
                expect_key = true;
                out.push(c);
            }
            '}' => {
                brace_depth = brace_depth.saturating_sub(1);
                expect_key = false;
                out.push(c);
            }
            ',' if brace_depth > 0 => {
                expect_key = true;
                out.push(c);
            }
            ' ' | '\t' => {
                out.push(c);
            }
            _ if brace_depth > 0 && expect_key && is_key_char(c) => {
                let mut end = idx + c.len_utf8();
                while let Some(&(ni, nc)) = chars.peek() {
                    if is_key_char(nc) {
                        end = ni + nc.len_utf8();
                        chars.next();
                    } else {
                        break;
                    }
                }
                let word = &line[idx..end];
                let rest = &line[end..];
                if rest.starts_with(':') {
                    if let Some(target) = lookup(table, word, style) {
                        out.push_str(target);
                    } else {
                        out.push_str(word);
                    }
                } else {
                    out.push_str(word);
                }
                expect_key = false;
            }
            _ => {
                expect_key = false;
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
    let mut rest = line;

    let act_prefix = match style {
        Style::Zh => "动作.",
        Style::En => "action.",
        Style::Score => "cue.",
    };
    let tpl_prefix = match style {
        Style::Zh => "模板.",
        Style::En => "template.",
        Style::Score => "sheet.",
    };
    let if_kw = if style == Style::Zh { "如果" } else { "if" };
    let each_kw = if style == Style::Zh { "遍历" } else { "each" };

    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            return out;
        };
        let raw_tag = &after[..end];
        let tag = raw_tag.trim();
        let new_tag = if let Some(name) = tag
            .strip_prefix("动作.")
            .or_else(|| tag.strip_prefix("action."))
            .or_else(|| tag.strip_prefix("cue."))
        {
            format!("{act_prefix}{name}")
        } else if let Some(name) = tag
            .strip_prefix("模板.")
            .or_else(|| tag.strip_prefix("template."))
            .or_else(|| tag.strip_prefix("sheet."))
        {
            format!("{tpl_prefix}{name}")
        } else if tag == "/如果" || tag == "/if" {
            format!("/{if_kw}")
        } else if tag == "/遍历" || tag == "/each" {
            format!("/{each_kw}")
        } else if tag == "否则" || tag == "else" {
            if style == Style::Zh { "否则".to_string() } else { "else".to_string() }
        } else if let Some(cond) = tag
            .strip_prefix("如果 ")
            .or_else(|| tag.strip_prefix("if "))
        {
            format!("{if_kw} {}", rewrite_expr_funcs(cond, style))
        } else if let Some(body) = tag
            .strip_prefix("遍历 ")
            .or_else(|| tag.strip_prefix("each "))
        {
            format!("{each_kw} {}", rewrite_expr_funcs(body, style))
        } else {
            rewrite_expr_funcs(raw_tag, style)
        };
        out.push_str("{{");
        out.push_str(&new_tag);
        out.push_str("}}");
        rest = &after[end + 2..];
    }
    out.push_str(rest);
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
            let start = idx;
            let mut end = idx + c.len_utf8();
            while let Some(&(ni, nc)) = chars.peek() {
                if is_key_char(nc) {
                    end = ni + nc.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            let word = &text[start..end];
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
    let bytes = code.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() && (bytes[pos] == b' ' || bytes[pos] == b'\t') {
        pos += 1;
    }
    if code[pos..].starts_with("- ") {
        pos += 2;
        while pos < bytes.len() && (bytes[pos] == b' ' || bytes[pos] == b'\t') {
            pos += 1;
        }
    }
    let rest = &code[pos..];
    // `each` loop header: `<bind> in <source>:` where source may hold builtin calls.
    if let Some(idx) = rest.find(" in ") {
        if rest.ends_with(':') && idx > 0 && rest[..idx].chars().all(is_key_char) {
            let head = &code[..pos];
            let bind = &rest[..idx];
            let source = &rest[idx + 4..rest.len() - 1];
            return format!("{head}{bind} in {}:", rewrite_expr_funcs(source, style));
        }
    }
    let key_len = rest
        .char_indices()
        .take_while(|(_, c)| is_key_char(*c))
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .unwrap_or(0);
    if key_len == 0 {
        return code.to_string();
    }
    let after = &rest[key_len..];
    if !after.starts_with(':') {
        return code.to_string();
    }
    let key = &rest[..key_len];
    if !matches!(key, "设" | "set" | "算" | "expr" | "条件" | "condition") {
        return code.to_string();
    }
    format!("{}:{}", &code[..pos + key_len], rewrite_expr_value(&after[1..], style))
}

// Peel one pair of wrapping YAML quotes, rewrite builtin calls inside, then restore the quotes.
fn rewrite_expr_value(value: &str, style: Style) -> String {
    let trimmed = value.trim_start();
    let lead = &value[..value.len() - trimmed.len()];
    let (quote, inner) = if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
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
