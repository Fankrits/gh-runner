//! The questions `create` asks when no `--repo` or `--org` is given.

use anyhow::{Result, bail};
use inquire::{CustomType, MultiSelect, Select, Text, validator::Validation};

use crate::{cli::CreateArgs, github::GitHubClient};

const TYPE_IT: &str = "[type a name myself]";
const REPOSITORY: &str = "Repository";
const ORGANIZATION: &str = "Organization";

pub async fn fill(client: &GitHubClient, args: &mut CreateArgs) -> Result<()> {
    let kind = Select::new(
        "Where should the runners be registered?",
        vec![REPOSITORY, ORGANIZATION],
    )
    .prompt()?;
    if kind == REPOSITORY {
        let found = repositories(client, args.allow_public).await;
        args.targets.repos = choose("Repositories", "OWNER/NAME", found)?;
    } else {
        let found = client.admin_organizations().await;
        args.targets.orgs = choose("Organizations", "organization name", found)?;
    }
    args.count = CustomType::<u32>::new("Runners per target:")
        .with_default(args.count)
        .with_validator(|n: &u32| {
            Ok(if (1..=100).contains(n) {
                Validation::Valid
            } else {
                Validation::Invalid("choose 1 to 100".into())
            })
        })
        .prompt()?;
    let labels = Text::new("Extra labels (comma separated, optional):").prompt()?;
    args.labels = split(&labels);
    Ok(())
}

/// Names of repositories that can take runners. Public ones are left out
/// unless the user allowed them.
pub async fn repositories(client: &GitHubClient, allow_public: bool) -> Result<Vec<String>> {
    let all = client.admin_repositories().await?;
    let total = all.len();
    let names: Vec<String> = all
        .into_iter()
        .filter(|r| r.private || allow_public)
        .map(|r| r.full_name)
        .collect();
    let hidden = total - names.len();
    if hidden > 0 {
        eprintln!(
            "public repositories hidden: {hidden}, because self-hosted runners are unsafe \
             there (--allow-public shows them)"
        );
    }
    Ok(names)
}

/// A searchable list of what GitHub returned, with typing as the fallback.
fn choose(title: &str, hint: &str, found: Result<Vec<String>>) -> Result<Vec<String>> {
    let found = found.unwrap_or_else(|error| {
        eprintln!("cannot list them: {error:#}");
        Vec::new()
    });
    if found.is_empty() {
        eprintln!("nothing to pick from; type the name instead");
        return typed(title, hint);
    }

    let mut options = found;
    options.push(TYPE_IT.to_owned());
    let message = format!("{title} (type to search, space to select):");
    let mut chosen = MultiSelect::new(&message, options)
        .with_page_size(12)
        .prompt()?;
    if let Some(index) = chosen.iter().position(|c| c == TYPE_IT) {
        chosen.remove(index);
        chosen.extend(typed(title, hint)?);
    }
    if chosen.is_empty() {
        bail!("nothing selected");
    }
    Ok(chosen)
}

fn typed(title: &str, hint: &str) -> Result<Vec<String>> {
    let input = Text::new(&format!("{title} ({hint}, comma separated):")).prompt()?;
    Ok(split(&input))
}

fn split(input: &str) -> Vec<String> {
    input
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}
