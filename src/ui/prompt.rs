use std::io::IsTerminal;

use anyhow::{Result, bail};
use inquire::{Confirm, CustomType, Select, Text};

use crate::cli::CreateArgs;

pub fn interactive() -> bool {
    std::io::stdin().is_terminal()
}

/// Returns false if the user declines. Fails when nobody can be asked.
pub fn confirm(question: &str, yes: bool) -> Result<bool> {
    if yes {
        return Ok(true);
    }
    if !interactive() {
        bail!("confirmation needed; pass --yes to continue without a terminal");
    }
    Ok(Confirm::new(question).with_default(false).prompt()?)
}

/// Fills in the options of `create` when no target was given.
pub fn wizard(args: &mut CreateArgs) -> Result<()> {
    if !interactive() {
        bail!("give at least one --repo OWNER/NAME or --org ORG");
    }
    let repository = "Repository";
    let kind = Select::new(
        "Where should the runners be registered?",
        vec![repository, "Organization"],
    )
    .prompt()?;
    if kind == repository {
        let input = Text::new("Repositories (OWNER/NAME, comma separated):").prompt()?;
        args.targets.repos = split(&input);
    } else {
        let input = Text::new("Organization name:").prompt()?;
        args.targets.orgs = split(&input);
    }
    args.count = CustomType::<u32>::new("Runners per target:")
        .with_default(args.count)
        .prompt()?;
    let labels = Text::new("Extra labels (comma separated, optional):").prompt()?;
    args.labels = split(&labels);
    Ok(())
}

fn split(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
