//! Controls runner services through each system's official mechanism.

mod unix;
mod windows;

use anyhow::{Context, Result, bail};
use tokio::process::Command;

use crate::runner::instance::Instance;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Install,
    Start,
    Stop,
    Uninstall,
}

pub async fn control(instance: &Instance, action: Action) -> Result<()> {
    if cfg!(windows) {
        windows::control(instance, action).await
    } else {
        unix::control(instance, action).await
    }
}

pub async fn is_running(instance: &Instance) -> bool {
    match instance.service_name() {
        Some(name) if cfg!(windows) => windows::is_running(&name).await,
        Some(name) => unix::is_running(&name).await,
        None => false,
    }
}

/// Asks for the sudo password once, before any service work.
pub async fn authorize() -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }
    let status = Command::new("sudo")
        .arg("-v")
        .status()
        .await
        .context("sudo is required to install services (or use --no-service)")?;
    if !status.success() {
        bail!("sudo authorization failed");
    }
    Ok(())
}
