//! `create`: plan first, then download once and set up instances in parallel.

use std::{collections::HashMap, path::PathBuf, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use futures_util::{StreamExt, stream};
use serde::Serialize;

use super::{AppContext, is_root, is_windows_admin, remove, scopes, wizard};
use crate::{
    cli::CreateArgs,
    github::{GitHubClient, Scope, auth::Token, scope::is_segment},
    runner::{
        action_cache,
        configure::{self, Settings},
        download::{self, Package},
        extract,
        instance::{self, Instance},
        platform::Platform,
    },
    service::{self, Action},
    ui::{output, prompt},
};

/// GitHub's limit for runner names.
const MAX_NAME: usize = 64;
const ONLINE_ATTEMPTS: u32 = 20;
const ONLINE_DELAY: Duration = Duration::from_secs(3);

/// What will be created for one repository or organization.
#[derive(Debug)]
pub struct TargetPlan {
    pub scope: Scope,
    pub package: Package,
    pub names: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Outcome {
    pub name: String,
    pub target: String,
    pub ok: bool,
    pub status: String,
    pub dir: PathBuf,
}

pub async fn run(context: &AppContext, mut args: CreateArgs) -> Result<()> {
    preflight(&args).await?;
    let ask = args.targets.repos.is_empty() && args.targets.orgs.is_empty();
    ensure!(
        !ask || prompt::interactive(),
        "give at least one --repo OWNER/NAME or --org ORG"
    );
    let client = context.client()?;
    if ask {
        wizard::fill(&client, &mut args).await?;
    }
    let scopes = scopes(&args.targets)?;
    ensure!(!scopes.is_empty(), "no repository or organization given");
    validate(&args, &scopes)?;

    let plans = plan(&client, context, &args, &scopes).await?;
    for p in &plans {
        eprintln!(
            "{}: runner {} -> {}",
            p.scope,
            p.package.version,
            p.names.join(", ")
        );
    }
    eprintln!("folder: {}", context.root.display());
    let total: usize = plans.iter().map(|p| p.names.len()).sum();
    // A damaged runner folder must not stop the creation of new ones.
    let existing = instance::discover(&context.root).map_or(0, |all| all.len());
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    if crowded(existing + total, cores) {
        eprintln!(
            "warning: {} runners will share {cores} CPU cores; builds that run at the same \
             time will slow each other down",
            existing + total
        );
    }
    if args.dry_run {
        return Ok(());
    }
    if !prompt::confirm(&format!("Create {total} runner(s)?"), args.yes)? {
        return Ok(());
    }

    let outcomes = apply(&client, context, &args, &plans).await?;
    output::rows(context.json, ["NAME", "TARGET", "RESULT"], &outcomes, |o| {
        [o.name.clone(), o.target.clone(), o.status.clone()]
    })?;
    if args.no_service && !context.json {
        let script = if cfg!(windows) { "run.cmd" } else { "run.sh" };
        for outcome in outcomes.iter().filter(|o| o.ok) {
            println!("start with: {}", outcome.dir.join(script).display());
        }
    }
    let failed = outcomes.iter().filter(|o| !o.ok).count();
    ensure!(failed == 0, "{failed} of {total} runner(s) failed");
    Ok(())
}

fn validate(args: &CreateArgs, scopes: &[Scope]) -> Result<()> {
    for label in &args.labels {
        ensure!(is_segment(label), "invalid label `{label}`");
    }
    if let Some(prefix) = &args.name_prefix {
        ensure!(is_segment(prefix), "invalid name prefix `{prefix}`");
    }
    if let Some(group) = &args.group {
        ensure!(
            !group.is_empty()
                && group
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || " -_.".contains(c)),
            "invalid runner group `{group}`"
        );
        ensure!(
            scopes.iter().all(|s| matches!(s, Scope::Org { .. })),
            "--group works only with --org"
        );
    }
    Ok(())
}

async fn preflight(args: &CreateArgs) -> Result<()> {
    if is_root().await {
        bail!("do not run as root; the runner refuses it. sudo is asked for only when needed");
    }
    if cfg!(windows) && !args.no_service && !is_windows_admin().await {
        bail!("installing Windows services needs an Administrator terminal (or use --no-service)");
    }
    Ok(())
}

/// Reads from GitHub and the disk only; changes nothing.
pub async fn plan(
    client: &GitHubClient,
    context: &AppContext,
    args: &CreateArgs,
    scopes: &[Scope],
) -> Result<Vec<TargetPlan>> {
    let platform = Platform::current()?;
    let host = hostname();
    let mut plans = Vec::new();
    for scope in scopes {
        if matches!(scope, Scope::Repo { .. }) && !client.repository(scope).await?.private {
            ensure!(
                args.allow_public,
                "{scope} is public: anyone's pull request could run code on this machine. \
                 Pass --allow-public only if you accept that."
            );
            eprintln!("warning: {scope} is public");
        }
        let taken: Vec<String> = if args.replace {
            Vec::new()
        } else {
            let remote = client.runners(scope).await?;
            remote.into_iter().map(|r| r.name).collect()
        };
        let prefix = args
            .name_prefix
            .clone()
            .unwrap_or_else(|| format!("{host}-{}", scope.short_name()));
        let prefix = &prefix[..prefix.len().min(MAX_NAME - 4)];
        let names = (1..)
            .map(|i| format!("{prefix}-{i}"))
            .filter(|name| {
                !taken.contains(name) && !Instance::dir_for(&context.root, scope, name).exists()
            })
            .take(args.count as usize)
            .collect();
        plans.push(TargetPlan {
            scope: scope.clone(),
            package: download::resolve(client, scope, platform).await?,
            names,
        });
    }
    Ok(plans)
}

/// More than one runner per four cores. A single runner is never too many.
// ponytail: rule of thumb for compile jobs; make it an option if it misleads.
fn crowded(runners: usize, cores: usize) -> bool {
    runners > 1 && runners * 4 > cores
}

fn hostname() -> String {
    let raw = std::process::Command::new("hostname")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let clean: String = raw
        .trim()
        .split('.')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    if clean.is_empty() {
        "runner".into()
    } else {
        clean
    }
}

struct Job<'a> {
    scope: &'a Scope,
    version: &'a str,
    archive: PathBuf,
    token: Token,
    name: &'a str,
}

/// Downloads, configures and starts everything in the plan. One failure does
/// not stop the others; a failed runner is rolled back.
pub async fn apply(
    client: &GitHubClient,
    context: &AppContext,
    args: &CreateArgs,
    plans: &[TargetPlan],
) -> Result<Vec<Outcome>> {
    let cache = context.root.join(".cache");
    let mut archives: HashMap<&str, PathBuf> = HashMap::new();
    let mut jobs = Vec::new();
    for target in plans {
        let filename = target.package.filename.as_str();
        if !archives.contains_key(filename) {
            let path = download::fetch(&target.package, &cache).await?;
            archives.insert(filename, path);
        }
        // Valid for one hour and reusable for every runner of the target.
        let token = client.registration_token(&target.scope).await?;
        jobs.extend(target.names.iter().map(|name| Job {
            scope: &target.scope,
            version: &target.package.version,
            archive: archives[filename].clone(),
            token: token.clone(),
            name,
        }));
    }

    if !args.no_service && !cfg!(windows) {
        service::authorize().await?;
    }

    let results: Vec<(Outcome, Option<Instance>)> = stream::iter(jobs)
        .map(|job| async move {
            let mut outcome = Outcome {
                name: job.name.to_owned(),
                target: job.scope.to_string(),
                ok: true,
                status: "configured".into(),
                dir: Instance::dir_for(&context.root, job.scope, job.name),
            };
            eprintln!("setting up {} ...", job.name);
            match set_up(client, context, args, &job).await {
                Ok(instance) => (outcome, Some(instance)),
                Err(error) => {
                    outcome.ok = false;
                    outcome.status = format!("failed: {error:#}");
                    (outcome, None)
                }
            }
        })
        .buffered(args.jobs as usize)
        .collect()
        .await;

    // Services are installed one at a time so sudo output stays readable.
    let mut outcomes = Vec::new();
    for (mut outcome, instance) in results {
        if let Some(instance) = instance
            && instance.service
        {
            match start(client, &instance).await {
                Ok(status) => outcome.status = status,
                Err(error) => {
                    outcome.ok = false;
                    outcome.status = format!("failed: {error:#}");
                    if let Err(e) = remove::teardown(Some(client), &instance).await {
                        outcome.status = format!("{}; cleanup failed: {e:#}", outcome.status);
                    }
                }
            }
        }
        outcomes.push(outcome);
    }
    Ok(outcomes)
}

async fn set_up(
    client: &GitHubClient,
    context: &AppContext,
    args: &CreateArgs,
    job: &Job<'_>,
) -> Result<Instance> {
    let dir = Instance::dir_for(&context.root, job.scope, job.name);
    let parent = dir.parent().context("runner folder has no parent")?;
    tokio::fs::create_dir_all(parent).await?;
    // Fails if the folder exists, so cleanup below only deletes our own work.
    tokio::fs::create_dir(&dir)
        .await
        .with_context(|| format!("cannot create {}", dir.display()))?;

    let instance = Instance {
        name: job.name.to_owned(),
        version: job.version.to_owned(),
        labels: args.labels.clone(),
        service: !args.no_service,
        scope: job.scope.clone(),
        dir: dir.clone(),
    };
    let settings = Settings {
        name: job.name.to_owned(),
        labels: args.labels.clone(),
        group: args.group.clone(),
        replace: args.replace,
        disable_update: args.disable_update,
        windows_service: cfg!(windows) && !args.no_service,
        windows_account: args.windows_account.clone(),
    };

    let result = async {
        let (archive, destination) = (job.archive.clone(), dir.clone());
        tokio::task::spawn_blocking(move || extract::extract(&archive, &destination)).await??;
        action_cache::install(&dir, &context.root.join(".cache/actions"))?;
        configure::register(&dir, job.scope, &settings, &job.token).await?;
        if let Err(error) = instance.save() {
            let token = client.remove_token(job.scope).await?;
            configure::unregister(&dir, Some(&token)).await?;
            return Err(error);
        }
        Ok(())
    }
    .await;

    match result {
        Ok(()) => Ok(instance),
        Err(error) => {
            tokio::fs::remove_dir_all(&dir).await.ok();
            Err(error)
        }
    }
}

/// Installs and starts the service, then waits for GitHub to see the runner.
async fn start(client: &GitHubClient, instance: &Instance) -> Result<String> {
    // Windows installs and starts the service during configuration.
    if !cfg!(windows) {
        service::control(instance, Action::Install).await?;
        service::control(instance, Action::Start).await?;
    }
    for _ in 0..ONLINE_ATTEMPTS {
        // A failed check must not undo a working runner.
        match client.runners(&instance.scope).await {
            Ok(runners) => {
                if runners
                    .iter()
                    .any(|r| r.name == instance.name && r.status == "online")
                {
                    return Ok("online".into());
                }
            }
            Err(error) => return Ok(format!("started; cannot check GitHub: {error:#}")),
        }
        tokio::time::sleep(ONLINE_DELAY).await;
    }
    Ok("started, not online yet (see `gh-runner logs`)".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warns_only_when_cores_are_short() {
        assert!(!crowded(1, 2));
        assert!(!crowded(2, 8));
        assert!(crowded(3, 10));
    }
}
