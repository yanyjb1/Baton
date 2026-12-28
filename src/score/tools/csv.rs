// Shared CSV reader for orch `roles.*.from` data, used by both `baton init` and `baton rehearsal --orch`.
use std::path::Path;

use anyhow::{Context, Result};

// Read a CSV file into records (header first), tolerating a BOM, quoted fields, and CRLF line endings.
pub fn read_csv(path: &Path) -> Result<Vec<Vec<String>>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading CSV `{}`", path.display()))?;
    Ok(parse(&text))
}

// Split CSV text into records: `""` escapes a quote, `\r` is dropped, blank lines are skipped.
fn parse(text: &str) -> Vec<Vec<String>> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut records = Vec::new();
    let mut record = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut has_content = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' => {
                in_quotes = true;
                has_content = true;
            }
            ',' => {
                record.push(std::mem::take(&mut field));
                has_content = true;
            }
            '\r' => {}
            '\n' => {
                if has_content || !field.is_empty() {
                    record.push(std::mem::take(&mut field));
                    records.push(std::mem::take(&mut record));
                }
                record.clear();
                has_content = false;
            }
            _ => {
                field.push(c);
                has_content = true;
            }
        }
    }
    if has_content || !field.is_empty() {
        record.push(field);
        records.push(record);
    }
    records
}
