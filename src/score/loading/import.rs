use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde_json::Value;

use crate::score::schema::Score;

// Load and merge every `引入` / `import` / `excerpt` YAML file into `score` recursively.
// Files are resolved relative to the declaring file's directory; the declaring file wins on conflicts.
pub fn apply_imports(score: &mut Score, score_path: &Path) -> Result<()> {
    let mut visiting = HashSet::new();
    let root_id = normalize_path(score_path);
    visiting.insert(root_id.clone());
    let result = apply_imports_inner(score, score_path, &mut visiting);
    visiting.remove(&root_id);
    result
}

fn apply_imports_inner(
    score: &mut Score,
    current_path: &Path,
    visiting: &mut HashSet<PathBuf>,
) -> Result<()> {
    let imports = std::mem::take(&mut score.imports);
    if imports.is_empty() {
        return Ok(());
    }

    let base_dir = current_path.parent().unwrap_or_else(|| Path::new("."));
    let mut merged = Score {
        imports: Vec::new(),
        params: BTreeMap::new(),
        role: BTreeMap::new(),
        round: BTreeMap::new(),
        relations: BTreeMap::new(),
        objects: BTreeMap::new(),
        templates: BTreeMap::new(),
        funcs: BTreeMap::new(),
        actions: BTreeMap::new(),
        segments: BTreeMap::new(),
        outline: Vec::new(),
    };

    for rel in imports {
        let target = resolve_import_path(base_dir, &rel);
        let target_id = normalize_path(&target);
        if visiting.contains(&target_id) {
            bail!(
                "检测到循环引入 `{}` (from `{}`)",
                target.display(),
                current_path.display()
            );
        }
        let text = fs::read_to_string(&target)
            .with_context(|| format!("reading import `{rel}` from `{}`", target.display()))?;
        let mut child = Score::from_yaml_str(&text)
            .with_context(|| format!("parsing import `{rel}` from `{}`", target.display()))?;
        visiting.insert(target_id.clone());
        let nested = apply_imports_inner(&mut child, &target, visiting);
        visiting.remove(&target_id);
        nested?;
        merge_score(&mut merged, child);
    }

    // Current file always overrides values coming from its imports.
    let current = std::mem::replace(score, merged);
    merge_score(score, current);
    Ok(())
}

fn resolve_import_path(base_dir: &Path, raw: &str) -> PathBuf {
    let p = Path::new(raw);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

// Overlay `higher` onto `lower`, with `higher` winning on key conflicts.
fn merge_score(lower: &mut Score, higher: Score) {
    lower.params.extend(higher.params);
    lower.role.extend(higher.role);
    lower.round.extend(higher.round);
    lower.relations.extend(higher.relations);
    merge_objects_overlay(&mut lower.objects, higher.objects);
    lower.templates.extend(higher.templates);
    lower.funcs.extend(higher.funcs);
    lower.actions.extend(higher.actions);
    lower.segments.extend(higher.segments);
    if !higher.outline.is_empty() {
        lower.outline = higher.outline;
    }
}

fn merge_objects_overlay(lower: &mut BTreeMap<String, Value>, higher: BTreeMap<String, Value>) {
    for (col, val) in higher {
        match (lower.get_mut(&col), val) {
            (Some(Value::Object(dst)), Value::Object(src)) => {
                for (k, v) in src {
                    dst.insert(k, v);
                }
            }
            (_, v) => {
                lower.insert(col, v);
            }
        }
    }
}
