//! `remove`: stop the service, unregister, then delete the folder.

use anyhow::{Context, Result, ensure};

use super::{AppContext, require_selection, select};
use crate::{
    cli::RemoveArgs,
    github::GitHubClient,
    runner::{configure, instance::Instance},
    service::{self, Action},
    ui::prompt,
};

pub async fn run(context: &AppContext, args: &RemoveArgs) -> Result<()> {
    require_selection(&args.selection)?;
    let instances = select(&context.root, &args.selection)?;
    if instances.is_empty() {
        eprintln!("nothing to remove");
        return Ok(());
    }
    for i in &instances {
        eprintln!("{} ({})", i.name, i.scope);
    }
    if args.dry_run
        || !prompt::confirm(&format!("Remove {} runner(s)?", instances.len()), args.yes)?
    {
        return Ok(());
    }

    let client = if args.local {
        None
    } else {
        Some(context.client()?)
    };
    if instances.iter().any(|i| i.service) && !cfg!(windows) {
        service::authorize().await?;
    }

    let mut failed = 0;
    for instance in &instances {
        let result = async {
            if let Some(client) = &client
                && !args.force
            {
                let busy = client
                    .runners(&instance.scope)
                    .await?
                    .iter()
                    .any(|r| r.name == instance.name && r.busy);
                ensure!(!busy, "it is running a job; use --force to remove anyway");
            }
            teardown(client.as_ref(), instance).await
        }
        .await;
        match result {
            Ok(()) => println!("removed {}", instance.name),
            Err(error) => {
                failed += 1;
                eprintln!("error: {}: {error:#}", instance.name);
            }
        }
    }
    ensure!(failed == 0, "{failed} runner(s) could not be removed");
    Ok(())
}

/// Without a client only local state is removed. The folder is kept if any
/// earlier step fails, so the command can be run again.
pub async fn teardown(client: Option<&GitHubClient>, instance: &Instance) -> Result<()> {
    service::control(instance, Action::Uninstall).await?;
    let token = match client {
        Some(client) => Some(client.remove_token(&instance.scope).await?),
        None => None,
    };
    configure::unregister(&instance.dir, token.as_ref()).await?;
    tokio::fs::remove_dir_all(&instance.dir)
        .await
        .with_context(|| format!("cannot delete {}", instance.dir.display()))
}
