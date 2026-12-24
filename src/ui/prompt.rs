use std::io::IsTerminal;

use anyhow::{Result, bail};
use inquire::Confirm;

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
