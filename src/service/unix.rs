//! systemd (Linux) and launchd (macOS), both through the runner's `svc.sh`.

use std::path::Path;

use anyhow::{Context, Result, bail};
use tokio::process::Command;

use super::Action;
use crate::runner::instance::Instance;

pub(super) async fn control(instance: &Instance, action: Action) -> Result<()> {
    let installed = instance.service_name().is_some();
    let verb = match action {
        Action::Install if installed => return Ok(()),
        Action::Install => "install",
        Action::Uninstall if !installed => return Ok(()),
        Action::Uninstall => "uninstall",
        Action::Start => "start",
        Action::Stop => "stop",
    };

    // Linux services are system units; macOS launch agents belong to the user.
    let mut command = if cfg!(target_os = "linux") {
        let mut command = Command::new("sudo");
        command.arg("./svc.sh");
        command
    } else {
        Command::new("./svc.sh")
    };
    command.arg(verb).current_dir(&instance.dir);
    if action == Action::Install && cfg!(target_os = "linux") {
        command.arg(current_user().await?);
    }

    let output = command.output().await.context("cannot run svc.sh")?;
    if !output.status.success() {
        bail!(
            "svc.sh {verb} failed: {}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(())
}

pub(super) async fn is_running(service: &str) -> bool {
    if cfg!(target_os = "linux") {
        return Command::new("systemctl")
            .args(["is-active", "--quiet", service])
            .status()
            .await
            .is_ok_and(|s| s.success());
    }
    // On macOS `.service` holds the plist path; the label is its file name.
    let Some(label) = Path::new(service).file_stem() else {
        return false;
    };
    Command::new("launchctl")
        .arg("list")
        .arg(label)
        .output()
        .await
        .is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("\"PID\""))
}

async fn current_user() -> Result<String> {
    let output = Command::new("id").arg("-un").output().await?;
    let user = String::from_utf8(output.stdout)?.trim().to_owned();
    if user.is_empty() {
        bail!("cannot find the current user name");
    }
    Ok(user)
}
