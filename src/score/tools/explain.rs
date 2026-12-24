// Generate SYNTAX.md from the keyword registry: every textual keyword with its three style
// spellings and a one-line description. Default emits all three languages; a style flag narrows it.
use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::score::syntax::lexicon::{self as keyword, Category, Keyword, Style};

pub fn write_syntax(style: Option<Style>) -> Result<String> {
    let body = render(style);
    let path = PathBuf::from("SYNTAX.md");
    fs::write(&path, body).with_context(|| "writing SYNTAX.md")?;
    Ok("SYNTAX.md".to_string())
}

fn render(style: Option<Style>) -> String {
    let mut out = String::new();
    out.push_str("# baton 谱面关键字\n\n");
    out.push_str("本文件由 `baton explain` 依据关键字注册表生成，请勿手改。\n\n");
    out.push_str(&match style {
        None => "每个关键字给出 中文 / English / Score 三种写法与说明。\n\n".to_string(),
        Some(Style::Zh) => "仅列出中文写法。\n\n".to_string(),
        Some(Style::En) => "仅列出 English 写法。\n\n".to_string(),
        Some(Style::Score) => "仅列出 Score（orchestral）写法。\n\n".to_string(),
    });

    for cat in keyword::CATEGORIES {
        render_category(&mut out, cat, style);
    }

    out.push_str("## 表达式运算符\n\n");
    out.push_str("表达式语法（`设` 算式、`如果` 条件、`{{...}}`）支持：\n\n");
    out.push_str("- 算术：`+ - * / %`\n");
    out.push_str("- 比较：`== != < <= > >=`\n");
    out.push_str("- 逻辑与成员：`and or not in`（`not in`）\n");
    out.push_str("- 结构：列表 `[a, b]`、括号分组、函数调用 `名(参数, k = v)`\n\n");
    out.push_str("## 上游透传说明\n\n");
    out.push_str("运行期 `start` 事件（`orch` 或 `baton rehearsal --orch`）会自动填充上面表里的内置角色字段，同时：\n\n");
    out.push_str("- `roles[].vars`（含 `from` CSV 列）会自动叠到角色属性上；谱面 `角色:` 里已声明为数字/布尔的同名字段会按对应类型解析\n");
    out.push_str("- `params` 会自动带上上游的 `seed` 与 `max_rounds`\n\n");
    out
}

fn render_category(out: &mut String, cat: &Category, style: Option<Style>) {
    out.push_str(&format!("## {}\n\n", cat.title));
    match style {
        None => {
            out.push_str("| 中文 | English | Score | 说明 |\n");
            out.push_str("| --- | --- | --- | --- |\n");
            for k in cat.items {
                out.push_str(&row_all(k));
            }
        }
        Some(s) => {
            let head = style_header(s);
            out.push_str(&format!("| {head} | 说明 |\n"));
            out.push_str("| --- | --- |\n");
            for k in cat.items {
                out.push_str(&format!("| `{}` | {} |\n", k.pick(s), k.desc));
            }
        }
    }
    out.push('\n');
}

fn row_all(k: &Keyword) -> String {
    let zh = cell(k.zh);
    let en = cell(k.en);
    let score = cell(k.score);
    format!("| {zh} | {en} | {score} | {} |\n", k.desc)
}

// Render a spelling cell; a `|`-joined alias string is split into backticked parts.
fn cell(raw: &str) -> String {
    let parts: Vec<String> = raw.split('|').map(|p| format!("`{}`", p.trim())).collect();
    parts.join(" / ")
}

fn style_header(style: Style) -> &'static str {
    match style {
        Style::Zh => "中文",
        Style::En => "English",
        Style::Score => "Score",
    }
}
