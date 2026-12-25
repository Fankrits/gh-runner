//! Turns on the runner's own action cache, which GitHub leaves empty and off.

use std::path::Path;

use anyhow::{Context, Result};

const HOOK: &str = include_str!("cache-actions.sh");

/// Must run before `config`: on Windows that already starts the service, and
/// the runner reads `.env` only when it starts.
pub fn install(dir: &Path, cache: &Path) -> Result<()> {
    // ponytail: Linux and macOS only; Windows needs a PowerShell hook.
    if cfg!(windows) {
        return Ok(());
    }
    std::fs::create_dir_all(cache)?;
    let hook = dir.join("cache-actions.sh");
    std::fs::write(&hook, HOOK)?;
    let env = format!(
        "ACTIONS_RUNNER_ACTION_ARCHIVE_CACHE={}\nACTIONS_RUNNER_HOOK_JOB_COMPLETED={}\n",
        cache.display(),
        hook.display()
    );
    std::fs::write(dir.join(".env"), env).context("cannot write the runner's .env file")
}
