// Public score loading pipeline shared by check / play / fmt / rehearsal: read, parse, imports, plugins.
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use crate::score::loading::import::apply_imports;
use crate::score::loading::plugin::apply_plugins;
use crate::score::schema::Score;

pub fn load_score(path: &str, enabled: &[String]) -> Result<Score> {
    let text = fs::read_to_string(path).with_context(|| format!("reading `{path}`"))?;
    let mut score = Score::from_yaml_str(&text).with_context(|| format!("parsing `{path}`"))?;
    apply_imports(&mut score, Path::new(path))?;
    if !enabled.is_empty() {
        apply_plugins(&mut score, Path::new(path), enabled)?;
    }
    Ok(score)
}
