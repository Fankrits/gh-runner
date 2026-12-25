//! Command line definitions. No logic lives here.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use clap_complete::Shell;

#[derive(Debug, Parser)]
#[command(name = "gh-runner", version, about)]
pub struct Cli {
    /// Folder that holds all runner instances.
    #[arg(long, global = true, env = "GH_RUNNER_ROOT")]
    pub root: Option<PathBuf>,

    /// Read the GitHub token from standard input.
    #[arg(long, global = true)]
    pub token_stdin: bool,

    /// Print machine-readable JSON where supported.
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Download, verify, configure and start new runners.
    Create(CreateArgs),
    /// List local runners and their state on GitHub.
    #[command(visible_alias = "status")]
    List(Selection),
    /// Start runner services.
    Start(Selection),
    /// Stop runner services.
    Stop(Selection),
    /// Restart runner services.
    Restart(Selection),
    /// Unregister runners and delete their folders.
    Remove(RemoveArgs),
    /// Show the log of one runner.
    Logs(LogsArgs),
    /// Check that this machine and your token are ready.
    Doctor(Targets),
    /// Print a shell completion script.
    Completions { shell: Shell },
    /// Download and install a newer version of gh-runner.
    Update(UpdateArgs),
    /// Remove the gh-runner binary from this machine.
    Uninstall(UninstallArgs),
}

/// Where runners are registered.
#[derive(Debug, Clone, Default, Args)]
pub struct Targets {
    /// Repository as owner/name. Repeat for several repositories.
    #[arg(long = "repo", value_name = "OWNER/NAME")]
    pub repos: Vec<String>,

    /// Organization name. Repeat for several organizations.
    #[arg(long = "org", value_name = "ORG")]
    pub orgs: Vec<String>,
}

#[derive(Debug, Clone, Args)]
pub struct CreateArgs {
    #[command(flatten)]
    pub targets: Targets,

    /// Number of runners to create for each target.
    #[arg(long, short, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=100))]
    pub count: u32,

    /// Extra labels, comma separated.
    #[arg(long, value_delimiter = ',')]
    pub labels: Vec<String>,

    /// Runner group (organization runners only).
    #[arg(long)]
    pub group: Option<String>,

    /// Runner name prefix. Default: <hostname>-<target>.
    #[arg(long)]
    pub name_prefix: Option<String>,

    /// Replace runners on GitHub that have the same name.
    #[arg(long)]
    pub replace: bool,

    /// Only configure; do not install a service.
    #[arg(long)]
    pub no_service: bool,

    /// Turn off the runner's automatic updates.
    #[arg(long)]
    pub disable_update: bool,

    /// Allow runners on public repositories (unsafe).
    #[arg(long)]
    pub allow_public: bool,

    /// Windows: account that runs the service. Password comes from
    /// ACTIONS_RUNNER_INPUT_WINDOWSLOGONPASSWORD.
    #[arg(long)]
    pub windows_account: Option<String>,

    /// How many runners to set up at the same time.
    #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u32).range(1..=16))]
    pub jobs: u32,

    /// Show what would be done, then stop.
    #[arg(long)]
    pub dry_run: bool,

    /// Do not ask for confirmation.
    #[arg(long, short)]
    pub yes: bool,
}

/// Which local runners a command applies to. Empty means all.
#[derive(Debug, Clone, Default, Args)]
pub struct Selection {
    /// Runner names.
    pub names: Vec<String>,

    /// Select every runner.
    #[arg(long, conflicts_with_all = ["names", "repos", "orgs"])]
    pub all: bool,

    #[command(flatten)]
    pub targets: Targets,
}

impl Selection {
    pub fn is_empty(&self) -> bool {
        self.names.is_empty() && self.targets.repos.is_empty() && self.targets.orgs.is_empty()
    }
}

#[derive(Debug, Clone, Args)]
pub struct RemoveArgs {
    #[command(flatten)]
    pub selection: Selection,

    /// Remove runners even if they are running a job.
    #[arg(long)]
    pub force: bool,

    /// Only delete local files and services; do not call GitHub.
    #[arg(long)]
    pub local: bool,

    /// Show what would be removed, then stop.
    #[arg(long)]
    pub dry_run: bool,

    /// Do not ask for confirmation.
    #[arg(long, short)]
    pub yes: bool,
}

#[derive(Debug, Clone, Args)]
pub struct LogsArgs {
    /// Runner name.
    pub name: String,

    /// Keep printing new lines.
    #[arg(long, short)]
    pub follow: bool,

    /// Number of lines to show.
    #[arg(long, short = 'n', default_value_t = 50)]
    pub lines: usize,

    #[command(flatten)]
    pub targets: Targets,
}

#[derive(Debug, Clone, Args)]
pub struct UpdateArgs {
    /// Release tag to install, such as v0.3.0. Defaults to the latest release.
    #[arg(long)]
    pub version: Option<String>,

    /// Show what would be updated, then stop.
    #[arg(long)]
    pub dry_run: bool,

    /// Do not ask for confirmation.
    #[arg(long, short)]
    pub yes: bool,
}

#[derive(Debug, Clone, Args)]
pub struct UninstallArgs {
    /// Also delete the downloaded runner archive cache.
    #[arg(long)]
    pub remove_cache: bool,

    /// Show what would be removed, then stop.
    #[arg(long)]
    pub dry_run: bool,

    /// Do not ask for confirmation.
    #[arg(long, short)]
    pub yes: bool,
}
