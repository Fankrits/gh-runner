//! One runner per folder: `<root>/<target>/<name>/instance.toml` is the only state.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::github::Scope;

const METADATA: &str = "instance.toml";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Instance {
    pub name: String,
    pub version: String,
    pub labels: Vec<String>,
    pub service: bool,
    pub scope: Scope,
    #[serde(skip)]
    pub dir: PathBuf,
}

impl Instance {
    pub fn dir_for(root: &Path, scope: &Scope, name: &str) -> PathBuf {
        root.join(scope.dir_name()).join(name)
    }

    pub fn save(&self) -> Result<()> {
        let path = self.dir.join(METADATA);
        std::fs::write(&path, toml::to_string_pretty(self)?)
            .with_context(|| format!("cannot write {}", path.display()))
    }

    /// The runner updates itself, so the installed version can be newer
    /// than the one recorded at creation.
    pub fn installed_version(&self) -> String {
        let prefix = "bin.";
        std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .filter_map(|n| n.strip_prefix(prefix).map(str::to_owned))
            .chain([self.version.clone()])
            .max_by_key(|v| {
                v.split('.')
                    .map(|p| p.parse().unwrap_or(0))
                    .collect::<Vec<u32>>()
            })
            .unwrap_or_default()
    }

    /// Name written by the runner's service installer.
    pub fn service_name(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.dir.join(".service")).ok()?;
        let text = text.trim();
        (!text.is_empty()).then(|| text.to_owned())
    }
}

/// Every instance under `root`, sorted by target and name.
pub fn discover(root: &Path) -> Result<Vec<Instance>> {
    let mut found = Vec::new();
    for target in subdirectories(root)? {
        for dir in subdirectories(&target)? {
            let path = dir.join(METADATA);
            if !path.is_file() {
                continue;
            }
            let text = std::fs::read_to_string(&path)?;
            let mut instance: Instance = toml::from_str(&text)
                .with_context(|| format!("damaged file {}", path.display()))?;
            instance.dir = dir;
            found.push(instance);
        }
    }
    found.sort_by_key(|i| (i.scope.to_string(), i.name.len(), i.name.clone()));
    Ok(found)
}

fn subdirectories(dir: &Path) -> Result<Vec<PathBuf>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", dir.display())),
    };
    Ok(entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .collect())
}
