//! Windows services. `config.cmd` installs and removes them; `sc.exe` controls them.

use anyhow::{Context, Result, bail};
use tokio::process::Command;

use super::Action;
use crate::runner::instance::Instance;

/// `sc.exe` exit codes for "already in the requested state".
const ALREADY_RUNNING: i32 = 1056;
const NOT_RUNNING: i32 = 1062;

pub(super) async fn control(instance: &Instance, action: Action) -> Result<()> {
    let verb = match action {
        Action::Start => "start",
        Action::Stop => "stop",
        Action::Install | Action::Uninstall => return Ok(()),
    };
    let name = instance
        .service_name()
        .with_context(|| format!("{} has no service", instance.name))?;
    let output = Command::new("sc.exe").args([verb, &name]).output().await?;
    let code = output.status.code();
    if !output.status.success() && code != Some(ALREADY_RUNNING) && code != Some(NOT_RUNNING) {
        bail!(
            "sc {verb} failed: {}",
            String::from_utf8_lossy(&output.stdout)
        );
    }
    Ok(())
}

pub(super) async fn is_running(service: &str) -> bool {
    Command::new("sc.exe")
        .args(["query", service])
        .output()
        .await
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("RUNNING"))
}
