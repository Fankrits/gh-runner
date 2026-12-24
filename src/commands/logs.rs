//! `logs`: the newest listener log in the runner's `_diag` folder.

use std::{
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail};

use super::{AppContext, select};
use crate::cli::{LogsArgs, Selection};

pub async fn run(context: &AppContext, args: &LogsArgs) -> Result<()> {
    let selection = Selection {
        names: vec![args.name.clone()],
        all: false,
        targets: args.targets.clone(),
    };
    let instances = select(&context.root, &selection)?;
    let [instance] = instances.as_slice() else {
        bail!(
            "`{}` matches {} runners; add --repo or --org",
            args.name,
            instances.len()
        );
    };
    let diag = instance.dir.join("_diag");
    let log = newest_log(&diag).context("no log yet; has the runner been started?")?;

    let text = String::from_utf8_lossy(&std::fs::read(&log)?).into_owned();
    let lines: Vec<&str> = text.lines().collect();
    for line in &lines[lines.len().saturating_sub(args.lines)..] {
        println!("{line}");
    }

    if args.follow {
        follow(&diag, log, text.len() as u64).await?;
    }
    Ok(())
}

/// Prints new text until the user presses Ctrl-C.
async fn follow(diag: &Path, mut log: PathBuf, mut offset: u64) -> Result<()> {
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if let Some(newer) = newest_log(diag)
            && newer != log
        {
            (log, offset) = (newer, 0);
        }
        let mut file = std::fs::File::open(&log)?;
        file.seek(SeekFrom::Start(offset))?;
        let mut added = Vec::new();
        offset += file.read_to_end(&mut added)? as u64;
        std::io::stdout().write_all(&added)?;
        std::io::stdout().flush()?;
    }
}

/// File names carry a timestamp, so the greatest name is the newest.
fn newest_log(diag: &Path) -> Option<PathBuf> {
    std::fs::read_dir(diag)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("Runner_"))
        .map(|e| e.path())
        .max()
}
