// Core role descriptors produced by the upstream `start` event (or orch file), consumed by init_checkpoint.
use std::collections::BTreeMap;

use serde::Deserialize;

#[derive(Debug, Default, Deserialize)]
pub struct RoleInfo {
    pub name: String,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub vars: BTreeMap<String, String>,
}
