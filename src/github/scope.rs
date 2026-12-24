use std::fmt;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

/// The level a runner is registered at. GitHub has no user-account level.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Scope {
    Repo { owner: String, name: String },
    Org { name: String },
}

impl Scope {
    pub fn repo(input: &str) -> Result<Self> {
        match input.split_once('/') {
            Some((owner, name)) if is_segment(owner) && is_segment(name) => Ok(Self::Repo {
                owner: owner.into(),
                name: name.into(),
            }),
            _ => bail!("`{input}` is not a repository; use OWNER/NAME"),
        }
    }

    pub fn org(input: &str) -> Result<Self> {
        if !is_segment(input) {
            bail!("`{input}` is not a valid organization name");
        }
        Ok(Self::Org { name: input.into() })
    }

    /// Prefix of the REST endpoints for this scope.
    pub fn api_path(&self) -> String {
        match self {
            Self::Repo { owner, name } => format!("repos/{owner}/{name}"),
            Self::Org { name } => format!("orgs/{name}"),
        }
    }

    /// URL passed to the runner's `config` script.
    pub fn url(&self) -> String {
        match self {
            Self::Repo { owner, name } => format!("https://github.com/{owner}/{name}"),
            Self::Org { name } => format!("https://github.com/{name}"),
        }
    }

    /// Folder name under the root directory.
    pub fn dir_name(&self) -> String {
        match self {
            Self::Repo { owner, name } => format!("repo_{owner}_{name}"),
            Self::Org { name } => format!("org_{name}"),
        }
    }

    pub fn short_name(&self) -> &str {
        match self {
            Self::Repo { name, .. } | Self::Org { name } => name,
        }
    }
}

impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Repo { owner, name } => write!(f, "{owner}/{name}"),
            Self::Org { name } => write!(f, "org:{name}"),
        }
    }
}

/// A safe single path and URL segment.
pub fn is_segment(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_repository() {
        let scope = Scope::repo("me/app.rs").unwrap();
        assert_eq!(scope.api_path(), "repos/me/app.rs");
        assert_eq!(scope.url(), "https://github.com/me/app.rs");
    }

    #[test]
    fn rejects_unsafe_input() {
        for input in ["me", "me/", "/app", "me/../x", "me/..", "a b/c", "me/a?x=1"] {
            assert!(Scope::repo(input).is_err(), "{input}");
        }
        assert!(Scope::org("..").is_err());
    }
}
