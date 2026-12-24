//! Finds a GitHub token. The token is never written to disk.

use std::{fmt, io::IsTerminal, process::Command};

use anyhow::{Context, Result, bail};

/// A secret that does not appear in debug output.
#[derive(Clone)]
pub struct Token(String);

impl Token {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token(***)")
    }
}

/// Order: stdin, GH_TOKEN, GITHUB_TOKEN, `gh auth token`, then a hidden
/// prompt when `may_prompt` is set.
pub fn resolve(from_stdin: bool, may_prompt: bool) -> Result<Token> {
    if from_stdin {
        let mut line = String::new();
        std::io::stdin()
            .read_line(&mut line)
            .context("cannot read the token from stdin")?;
        return non_empty(&line).context("stdin did not contain a token");
    }

    let from_env = ["GH_TOKEN", "GITHUB_TOKEN"]
        .iter()
        .find_map(|name| std::env::var(name).ok().and_then(|v| non_empty(&v)));
    if let Some(token) = from_env.or_else(from_gh_cli) {
        return Ok(token);
    }

    if may_prompt && std::io::stdin().is_terminal() {
        let value = inquire::Password::new("GitHub token:")
            .without_confirmation()
            .prompt()?;
        return non_empty(&value).context("no token entered");
    }

    bail!("no GitHub token found; set GH_TOKEN, run `gh auth login`, or use --token-stdin")
}

fn from_gh_cli() -> Option<Token> {
    let output = Command::new("gh").args(["auth", "token"]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    non_empty(&String::from_utf8(output.stdout).ok()?)
}

fn non_empty(value: &str) -> Option<Token> {
    let value = value.trim();
    (!value.is_empty()).then(|| Token::new(value))
}
