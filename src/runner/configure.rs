//! Runs the runner's own `config` script to register and unregister.

use std::{path::Path, process::Stdio};

use anyhow::{Context, Result, bail};
use tokio::process::Command;

use crate::github::{Scope, auth::Token};

/// The runner reads this variable, which keeps the token out of process lists.
const TOKEN_VARIABLE: &str = "ACTIONS_RUNNER_INPUT_TOKEN";

#[derive(Debug, Clone)]
pub struct Settings {
    pub name: String,
    pub labels: Vec<String>,
    pub group: Option<String>,
    pub replace: bool,
    pub disable_update: bool,
    /// Windows installs the service during configuration.
    pub windows_service: bool,
    pub windows_account: Option<String>,
}

impl Settings {
    fn arguments(&self, scope: &Scope) -> Vec<String> {
        let mut args: Vec<String> = ["--unattended", "--url", &scope.url(), "--name", &self.name]
            .map(String::from)
            .into();
        args.extend(["--work".into(), "_work".into()]);
        if !self.labels.is_empty() {
            args.extend(["--labels".into(), self.labels.join(",")]);
        }
        if let Some(group) = &self.group {
            args.extend(["--runnergroup".into(), group.clone()]);
        }
        if self.replace {
            args.push("--replace".into());
        }
        if self.disable_update {
            args.push("--disableupdate".into());
        }
        if self.windows_service {
            args.push("--runasservice".into());
            if let Some(account) = &self.windows_account {
                args.extend(["--windowslogonaccount".into(), account.clone()]);
            }
        }
        args
    }
}

pub async fn register(dir: &Path, scope: &Scope, settings: &Settings, token: &Token) -> Result<()> {
    run(dir, &settings.arguments(scope), Some(token)).await
}

/// Without a token only the local configuration is removed.
pub async fn unregister(dir: &Path, token: Option<&Token>) -> Result<()> {
    let mut args = vec!["remove".to_owned()];
    if token.is_none() {
        args.push("--local".into());
    }
    run(dir, &args, token).await
}

async fn run(dir: &Path, args: &[String], token: Option<&Token>) -> Result<()> {
    let script = dir.join(if cfg!(windows) {
        "config.cmd"
    } else {
        "config.sh"
    });
    let mut command = Command::new(&script);
    command
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN");
    if let Some(token) = token {
        command.env(TOKEN_VARIABLE, token.expose());
    }
    let output = command
        .output()
        .await
        .with_context(|| format!("cannot run {}", script.display()))?;
    if output.status.success() {
        return Ok(());
    }

    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let tail = lines[lines.len().saturating_sub(8)..].join("\n");
    bail!("config failed ({}):\n{tail}", output.status)
}
