//! `uninstall`: remove the gh-runner binary and optionally its cache folder.

use anyhow::{Context, Result};

use super::AppContext;
use crate::{cli::UninstallArgs, runner::instance, ui::prompt};

pub async fn run(context: &AppContext, args: &UninstallArgs) -> Result<()> {
    let runners = instance::discover(&context.root)?;
    if !runners.is_empty() {
        eprintln!(
            "warning: {} configured runner(s) remain under {}; run `gh-runner remove --all` to unregister them first",
            runners.len(),
            context.root.display()
        );
    }

    let exe = std::env::current_exe().context("cannot determine the current executable path")?;
    let cache_dir = context.root.join(".cache");
    let remove_cache = args.remove_cache && cache_dir.exists();

    println!("binary: {}", exe.display());
    if remove_cache {
        println!("cache:  {}", cache_dir.display());
    }

    if args.dry_run || !prompt::confirm("Uninstall gh-runner?", args.yes)? {
        return Ok(());
    }

    remove_executable(&exe)?;

    if remove_cache {
        std::fs::remove_dir_all(&cache_dir)
            .with_context(|| format!("cannot remove {}", cache_dir.display()))?;
        println!("removed {}", cache_dir.display());
    }

    println!("uninstalled gh-runner");
    Ok(())
}

#[cfg(unix)]
fn remove_executable(exe: &std::path::Path) -> Result<()> {
    std::fs::remove_file(exe).with_context(|| format!("cannot remove {}", exe.display()))
}

#[cfg(windows)]
fn remove_executable(exe: &std::path::Path) -> Result<()> {
    let old = std::path::PathBuf::from(format!("{}.old", exe.display()));
    let _ = std::fs::remove_file(&old);
    std::fs::rename(exe, &old)
        .with_context(|| format!("cannot rename running binary {}", exe.display()))?;
    eprintln!(
        "note: Windows locks running executables; delete {} after this command exits",
        old.display()
    );
    Ok(())
}
