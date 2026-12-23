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
            rewrite_flow_map_keys(&step_rw, &inner, style)
        };
        let with_tags = rewrite_template_tags(&rewritten, style);
        out.push(format!("{with_tags}{comment}"));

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
        } else if let Some(cond) = tag
            .strip_prefix("如果 ")
            .or_else(|| tag.strip_prefix("if "))
        {
            format!("{if_kw} {cond}")
        } else if let Some(body) = tag
            .strip_prefix("遍历 ")
            .or_else(|| tag.strip_prefix("each "))
        {
            format!("{each_kw} {body}")
        } else {
            raw_tag.to_string()
        };
        out.push_str("{{");
        out.push_str(&new_tag);
        out.push_str("}}");
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    out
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
