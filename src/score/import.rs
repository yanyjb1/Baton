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
        role: BTreeMap::new(),
        round: BTreeMap::new(),
        relations: BTreeMap::new(),
        objects: BTreeMap::new(),
        templates: BTreeMap::new(),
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
    lower.role.extend(higher.role);
    lower.round.extend(higher.round);
    lower.relations.extend(higher.relations);
    merge_objects_overlay(&mut lower.objects, higher.objects);
    lower.templates.extend(higher.templates);
    lower.actions.extend(higher.actions);
    lower.segments.extend(higher.segments);
    if !higher.outline.is_empty() {
        lower.outline = higher.outline;
    }
}

fn merge_objects_overlay(
    lower: &mut BTreeMap<String, Value>,
    higher: BTreeMap<String, Value>,
) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("baton_import_{tag}_{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn merges_imports_with_main_score_priority_and_nested_object_merge() {
        let dir = temp_dir("merge");
        let texts = dir.join("texts.score.yml");
        let main = dir.join("main.score.yml");

        fs::write(
            &texts,
            r#"
role:
  金钱: 100
  体力: 80
物:
  任务:
    d1: "day 1"
    d2: "day 2"
模板:
  日常:
    参数: [人]
    正文: "imported {{人.金钱}}"
大纲:
  - 记录: { type: from_import }
"#,
        )
        .unwrap();

        fs::write(
            &main,
            r#"
引入:
  - texts.score.yml
role:
  金钱: 200
物:
  任务:
    d2: "day 2 override"
    d3: "day 3"
大纲:
  - 结束: true
"#,
        )
        .unwrap();

        let mut score = Score::from_yaml_str(&fs::read_to_string(&main).unwrap()).unwrap();
        apply_imports(&mut score, &main).unwrap();

        assert_eq!(score.role["金钱"], 200);
        assert_eq!(score.role["体力"], 80);
        assert_eq!(score.objects["任务"]["d1"], "day 1");
        assert_eq!(score.objects["任务"]["d2"], "day 2 override");
        assert_eq!(score.objects["任务"]["d3"], "day 3");
        assert!(score.templates.contains_key("日常"));
        assert_eq!(score.outline.len(), 1);
        assert!(matches!(score.outline[0], crate::score::schema::Step::结束(_)));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn supports_nested_imports_and_english_aliases() {
        let dir = temp_dir("nested");
        let leaf = dir.join("leaf.score.yml");
        let mid = dir.join("mid.score.yml");
        let main = dir.join("main.score.yml");

        fs::write(&leaf, "object:\n  items:\n    tea: 10\n").unwrap();
        fs::write(
            &mid,
            "import:\n  - leaf.score.yml\nobject:\n  items:\n    coffee: 20\n",
        )
        .unwrap();
        fs::write(
            &main,
            "excerpt:\n  - mid.score.yml\noutline:\n  - stop: true\n",
        )
        .unwrap();

        let mut score = Score::from_yaml_str(&fs::read_to_string(&main).unwrap()).unwrap();
        apply_imports(&mut score, &main).unwrap();

        assert_eq!(score.objects["items"]["tea"], 10);
        assert_eq!(score.objects["items"]["coffee"], 20);
        assert_eq!(score.outline.len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_cyclic_imports() {
        let dir = temp_dir("cycle");
        let a = dir.join("a.score.yml");
        let b = dir.join("b.score.yml");

        fs::write(&a, "引入:\n  - b.score.yml\n").unwrap();
        fs::write(&b, "引入:\n  - a.score.yml\n").unwrap();

        let mut score = Score::from_yaml_str(&fs::read_to_string(&a).unwrap()).unwrap();
        let err = apply_imports(&mut score, &a).unwrap_err();
        assert!(err.to_string().contains("循环引入"));

        let _ = fs::remove_dir_all(&dir);
    }
}
