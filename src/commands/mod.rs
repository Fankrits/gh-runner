//! One module per command, plus what they share.

pub mod create;
pub mod doctor;
pub mod list;
pub mod logs;
pub mod remove;
pub mod service_control;
pub mod uninstall;
pub mod update;
pub mod wizard;

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use clap::CommandFactory;

use crate::{
    cli::{Cli, Command, Selection, Targets},
    github::{GitHubClient, Scope, auth, client::API_URL},
    runner::instance::{self, Instance},
    service::Action,
};

/// Options shared by every command.
pub struct AppContext {
    pub root: PathBuf,
    pub json: bool,
    pub token_stdin: bool,
}

impl AppContext {
    pub fn client(&self) -> Result<GitHubClient> {
        GitHubClient::new(API_URL, auth::resolve(self.token_stdin, true)?)
    }

    /// A client only if a token is available without asking.
    pub fn optional_client(&self) -> Option<GitHubClient> {
        let token = auth::resolve(self.token_stdin, false).ok()?;
        GitHubClient::new(API_URL, token).ok()
    }
}

pub async fn dispatch(cli: Cli) -> Result<()> {
    if let Command::Completions { shell } = cli.command {
        let mut command = Cli::command();
        clap_complete::generate(shell, &mut command, "gh-runner", &mut std::io::stdout());
        return Ok(());
    }
    let context = AppContext {
        root: resolve_root(cli.root)?,
        json: cli.json,
        token_stdin: cli.token_stdin,
    };
    match cli.command {
        Command::Create(args) => create::run(&context, args).await,
        Command::List(selection) => list::run(&context, &selection).await,
        Command::Start(s) => service_control::run(&context, &s, &[Action::Start]).await,
        Command::Stop(s) => service_control::run(&context, &s, &[Action::Stop]).await,
        Command::Restart(s) => {
            service_control::run(&context, &s, &[Action::Stop, Action::Start]).await
        }
        Command::Remove(args) => remove::run(&context, &args).await,
        Command::Logs(args) => logs::run(&context, &args).await,
        Command::Doctor(targets) => doctor::run(&context, &targets).await,
        Command::Completions { .. } => unreachable!("handled above"),
        Command::Update(args) => update::run(&args).await,
        Command::Uninstall(args) => uninstall::run(&context, &args).await,
    }
}

pub fn scopes(targets: &Targets) -> Result<Vec<Scope>> {
    let repos = targets.repos.iter().map(|r| Scope::repo(r));
    let orgs = targets.orgs.iter().map(|o| Scope::org(o));
    let mut scopes = Vec::new();
    for scope in repos.chain(orgs) {
        let scope = scope?;
        if !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }
    Ok(scopes)
}

/// Local instances matching the selection. An empty selection matches all.
pub fn select(root: &Path, selection: &Selection) -> Result<Vec<Instance>> {
    let wanted = scopes(&selection.targets)?;
    let all = instance::discover(root)?;
    if let Some(missing) = selection
        .names
        .iter()
        .find(|n| !all.iter().any(|i| &i.name == *n))
    {
        bail!("no local runner named `{missing}`");
    }
    Ok(all
        .into_iter()
        .filter(|i| selection.names.is_empty() || selection.names.contains(&i.name))
        .filter(|i| wanted.is_empty() || wanted.contains(&i.scope))
        .collect())
}

/// Commands that change state must say what they act on.
pub fn require_selection(selection: &Selection) -> Result<()> {
    ensure!(
        selection.all || !selection.is_empty(),
        "choose runners by name, --repo, --org or --all"
    );
    Ok(())
}

fn resolve_root(explicit: Option<PathBuf>) -> Result<PathBuf> {
    let root = match explicit {
        Some(path) => std::path::absolute(path)?,
        None => default_root()?,
    };
    // Build tools inside runner jobs often break on spaces.
    ensure!(
        !root.to_string_lossy().contains(' '),
        "the runner folder `{}` contains spaces; choose another with --root",
        root.display()
    );
    Ok(root)
}

fn default_root() -> Result<PathBuf> {
    // Windows services run as a system account that cannot read user profiles.
    if cfg!(windows) {
        return Ok(PathBuf::from(r"C:\actions-runners"));
    }
    let dirs = directories::BaseDirs::new().context("cannot find your home folder")?;
    Ok(if cfg!(target_os = "macos") {
        dirs.home_dir().join("actions-runners")
    } else {
        dirs.data_dir().join("gh-runner")
    })
}

/// True when running as root on Linux or macOS.
pub async fn is_root() -> bool {
    !cfg!(windows)
        && tokio::process::Command::new("id")
            .arg("-u")
            .output()
            .await
            .is_ok_and(|o| o.stdout.trim_ascii() == b"0")
}

/// True when the Windows shell has administrator rights.
pub async fn is_windows_admin() -> bool {
    tokio::process::Command::new("net")
        .arg("session")
        .output()
        .await
        .is_ok_and(|o| o.status.success())
}
