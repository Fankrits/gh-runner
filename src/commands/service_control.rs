//! `start`, `stop` and `restart`.

use anyhow::{Result, ensure};

use super::{AppContext, require_selection, select};
use crate::{
    cli::Selection,
    service::{self, Action},
};

pub async fn run(context: &AppContext, selection: &Selection, actions: &[Action]) -> Result<()> {
    require_selection(selection)?;
    let instances = select(&context.root, selection)?;
    let (managed, unmanaged): (Vec<_>, Vec<_>) = instances.iter().partition(|i| i.service);
    for instance in unmanaged {
        eprintln!("skipped {}: created with --no-service", instance.name);
    }
    if !managed.is_empty() && !cfg!(windows) {
        service::authorize().await?;
    }

    let mut failed = 0;
    for instance in managed {
        for &action in actions {
            if let Err(error) = service::control(instance, action).await {
                failed += 1;
                eprintln!("error: {}: {error:#}", instance.name);
                break;
            }
            println!("{action:?}: {}", instance.name);
        }
    }
    ensure!(failed == 0, "{failed} runner(s) failed");
    Ok(())
}
