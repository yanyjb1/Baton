// Convert only built-in `.score.yml` keywords between `zh`, `en`, and `score` (orchestral) styles.
// User identifiers, comments, indentation, and plain text values stay untouched.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Zh,
    En,
    Score,
}

impl Style {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "zh" => Some(Self::Zh),
            "en" => Some(Self::En),
            "score" => Some(Self::Score),
            _ => None,
        }
    }
}

struct Entry {
    zh: &'static str,
    en: &'static str,
    score: &'static str,
}

impl Entry {
    fn matches(&self, key: &str) -> bool {
        key == self.zh || key == self.en || key == self.score
    }
    fn pick(&self, style: Style) -> &'static str {
        match style {
            Style::Zh => self.zh,
            Style::En => self.en,
            Style::Score => self.score,
        }
    }
}

const TOP_KEYS: &[Entry] = &[
    Entry { zh: "引入", en: "import", score: "excerpt" },
    Entry { zh: "角色", en: "role", score: "voice" },
    Entry { zh: "回合", en: "round", score: "bar" },
    Entry { zh: "关系", en: "relation", score: "chord" },
    Entry { zh: "物", en: "object", score: "props" },
    Entry { zh: "模板", en: "template", score: "sheet" },
    Entry { zh: "动作", en: "action", score: "cue" },
    Entry { zh: "流程", en: "flow", score: "phrase" },
    Entry { zh: "大纲", en: "outline", score: "movement" },
    Entry { zh: "插件", en: "plugin", score: "interlude" },
];

// Step keywords and sub-fields; plain control flow stays English in `score` style.
const INNER_KEYS: &[Entry] = &[
    // Control & mutation steps
    Entry { zh: "设", en: "set", score: "set" },
    Entry { zh: "加入", en: "add", score: "add" },
    Entry { zh: "移除", en: "remove", score: "remove" },
    Entry { zh: "新建", en: "create", score: "create" },
    Entry { zh: "如果", en: "if", score: "if" },
    Entry { zh: "重复", en: "repeat", score: "repeat" },
    Entry { zh: "遍历", en: "each", score: "each" },
    Entry { zh: "调用", en: "call", score: "call" },
    Entry { zh: "记录", en: "log", score: "log" },
    // Conductor steps (orchestral flavor in `score` style)
    Entry { zh: "唤醒", en: "wake", score: "downbeat" },
    Entry { zh: "说", en: "say", score: "recite" },
    Entry { zh: "探针", en: "probe", score: "listen" },
    Entry { zh: "推进回合", en: "next_round", score: "next_bar" },
    Entry { zh: "重问", en: "retry", score: "encore" },
    Entry { zh: "结束", en: "stop", score: "fine" },
    // Sub-fields
    Entry { zh: "参数", en: "params", score: "params" },
    Entry { zh: "正文", en: "body", score: "body" },
    Entry { zh: "格式", en: "format", score: "format" },
    Entry { zh: "说明", en: "description", score: "description" },
    Entry { zh: "别名", en: "aliases", score: "aliases" },
    Entry { zh: "必填", en: "required", score: "required" },
    Entry { zh: "执行", en: "execute", score: "execute" },
    Entry { zh: "目标", en: "target", score: "target" },
    Entry { zh: "值", en: "value", score: "value" },
    Entry { zh: "算", en: "expr", score: "expr" },
    Entry { zh: "条件", en: "condition", score: "condition" },
    Entry { zh: "那么", en: "then", score: "then" },
    Entry { zh: "否则", en: "else", score: "else" },
    Entry { zh: "次数", en: "times", score: "times" },
    Entry { zh: "步骤", en: "steps", score: "steps" },
    Entry { zh: "来源", en: "source", score: "source" },
    Entry { zh: "记为", en: "bind", score: "bind" },
    Entry { zh: "集合", en: "collection", score: "collection" },
    Entry { zh: "前缀", en: "prefix", score: "prefix" },
    Entry { zh: "字段", en: "fields", score: "fields" },
    Entry { zh: "对象", en: "targets", score: "targets" },
    Entry { zh: "模板", en: "template", score: "sheet" },
    Entry { zh: "内容", en: "text", score: "text" },
    Entry { zh: "结算顺序", en: "order", score: "order" },
    Entry { zh: "发完清空", en: "clear", score: "clear" },
    Entry { zh: "话术", en: "prompt", score: "prompt" },
    Entry { zh: "延续", en: "carry", score: "carry" },
    Entry { zh: "概率", en: "probability", score: "probability" },
];

// Convert built-in keywords in `input` to `style`, leaving comments and user data intact.
pub fn convert_keywords(input: &str, style: Style) -> String {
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
            rewrite_key_on_line(code, TOP_KEYS, style)
        } else {
            let step_rw = rewrite_key_on_line(code, INNER_KEYS, style);
            rewrite_flow_map_keys(&step_rw, INNER_KEYS, style)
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

fn lookup(table: &[Entry], key: &str, style: Style) -> Option<&'static str> {
    table.iter().find(|e| e.matches(key)).map(|e| e.pick(style))
}

fn is_key_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

// Rewrite the leading YAML mapping key (optionally after `- ` list prefix).
fn rewrite_key_on_line(code: &str, table: &[Entry], style: Style) -> String {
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
fn rewrite_flow_map_keys(line: &str, table: &[Entry], style: Style) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_between_zh_en_and_score_styles() {
        let src = r#"# comment kept
角色:
  金钱: 100
模板:
  开局:
    正文: |
      {{如果 金钱 > 0}}
      {{动作.发帖}}
      {{/如果}}
动作:
  发帖:
    格式: "POST: {{内容}}"
    执行:
      - 设: "role.金钱 = role.金钱 - 1"
大纲:
  - 唤醒: { 对象: roles, 模板: 开局 }
  - 说:
      对象: all
      内容: "hi"
  - 探针: { 对象: roles, 话术: "ok?" }
  - 推进回合: {}
  - 结束: true
"#;
        let en = convert_keywords(src, Style::En);
        assert!(en.contains("# comment kept\nrole:\n  金钱: 100"));
        assert!(en.contains("{{if 金钱 > 0}}"));
        assert!(en.contains("{{action.发帖}}"));
        assert!(en.contains("outline:\n  - wake: { targets: roles, template: 开局 }"));
        assert!(en.contains("- next_round: {}"));
        assert!(en.contains("- stop: true"));

        let score = convert_keywords(&en, Style::Score);
        assert!(score.contains("voice:\n  金钱: 100"));
        assert!(score.contains("sheet:"));
        assert!(score.contains("{{cue.发帖}}"));
        assert!(score.contains("cue:"));
        assert!(score.contains("movement:\n  - downbeat:"));
        assert!(score.contains("- recite:"));
        assert!(score.contains("- listen:"));
        assert!(score.contains("- next_bar: {}"));
        assert!(score.contains("- fine: true"));

        let back = convert_keywords(&score, Style::Zh);
        assert!(back.contains("角色:\n  金钱: 100"));
        assert!(back.contains("{{动作.发帖}}"));
        assert!(back.contains("大纲:\n  - 唤醒:"));
        assert!(back.contains("- 结束: true"));
    }
}
