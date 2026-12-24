//! `doctor`: tells the user what would stop `create` before they run it.

use std::path::Path;

use anyhow::{Result, ensure};
use serde::Serialize;
use tokio::process::Command;

use super::{AppContext, is_root, is_windows_admin, scopes};
use crate::{
    cli::Targets,
    github::{GitHubClient, Scope},
    runner::{instance, platform::Platform},
    ui::output,
};

/// An extracted runner is several hundred MB before any job runs.
const MIN_FREE_GB: u64 = 2;

#[derive(Serialize)]
struct Check {
    check: String,
    result: &'static str,
    detail: String,
}

#[derive(Default)]
struct Report(Vec<Check>);

impl Report {
    fn add(&mut self, check: impl Into<String>, ok: bool, detail: impl Into<String>) {
        self.push(check, if ok { "ok" } else { "FAIL" }, detail);
    }

    fn push(&mut self, check: impl Into<String>, result: &'static str, detail: impl Into<String>) {
        self.0.push(Check {
            check: check.into(),
            result,
            detail: detail.into(),
        });
    }
}

pub async fn run(context: &AppContext, targets: &Targets) -> Result<()> {
    let mut report = Report::default();
    check_machine(&mut report, &context.root).await;

    match context.client() {
        Err(error) => report.add("token", false, format!("{error:#}")),
        Ok(client) => {
            report.add("token", true, "found");
            for scope in scopes(targets)? {
                check_scope(&mut report, &client, &scope).await;
            }
            for i in instance::discover(&context.root)? {
                let version = i.installed_version();
                if let Ok(d) = client.deprecation(&i.scope, &version).await
                    && let Some(date) = d.runtime_deprecates_at
                {
                    let detail = format!("{version} stops receiving jobs after {date}");
                    report.push(i.name, "warn", detail);
                }
            }
        }
    }

    output::rows(
        context.json,
        ["CHECK", "RESULT", "DETAIL"],
        &report.0,
        |c| [c.check.clone(), c.result.into(), c.detail.clone()],
    )?;
    let failed = report.0.iter().filter(|c| c.result == "FAIL").count();
    ensure!(failed == 0, "{failed} check(s) failed");
    Ok(())
}

async fn check_machine(report: &mut Report, root: &Path) {
    match Platform::current() {
        Ok(p) => report.add("platform", true, format!("{}-{}", p.os, p.arch)),
        Err(e) => report.add("platform", false, e.to_string()),
    }
    if cfg!(windows) {
        let admin = is_windows_admin().await;
        report.add("administrator", admin, "needed to install services");
    } else {
        let root_user = is_root().await;
        report.add("not root", !root_user, "the runner refuses to run as root");
    }
    if let Some(free) = free_space(root) {
        let gb = free / 1_000_000_000;
        report.add("disk space", gb >= MIN_FREE_GB, format!("{gb} GB free"));
    }
    if cfg!(target_os = "linux") {
        for tool in ["systemctl", "sudo"] {
            let found = succeeds(tool, "--version").await;
            report.add(tool, found, "needed for services");
        }
        let icu = Command::new("sh")
            .args(["-c", "PATH=\"$PATH:/sbin\" ldconfig -p | grep -q libicu"])
            .status()
            .await
            .is_ok_and(|s| s.success());
        report.add(
            "libicu",
            icu,
            "if missing, run bin/installdependencies.sh in a runner folder",
        );
    }
    for (tool, use_) in [("git", "actions/checkout"), ("docker", "container jobs")] {
        let found = succeeds(tool, "--version").await;
        let result = if found { "ok" } else { "warn" };
        report.push(tool, result, format!("used by {use_}"));
    }
}

/// Creating a registration token proves write access; the token is discarded.
async fn check_scope(report: &mut Report, client: &GitHubClient, scope: &Scope) {
    match client.registration_token(scope).await {
        Ok(_) => report.add(scope.to_string(), true, "can register runners"),
        Err(e) => return report.add(scope.to_string(), false, format!("{e:#}")),
    }
    if matches!(scope, Scope::Repo { .. })
        && let Ok(repository) = client.repository(scope).await
        && !repository.private
    {
        report.push(scope.to_string(), "warn", "public repository: unsafe");
    }
}

/// Free bytes on the disk that holds `path`.
fn free_space(path: &Path) -> Option<u64> {
    let existing = path.ancestors().find(|p| p.exists())?.canonicalize().ok()?;
    sysinfo::Disks::new_with_refreshed_list()
        .ok()?
        .iter()
        .filter(|d| existing.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().as_os_str().len())
        .map(|d| d.available_space())
}

async fn succeeds(program: &str, arg: &str) -> bool {
    Command::new(program)
        .arg(arg)
        .output()
        .await
        .is_ok_and(|o| o.status.success())
}
