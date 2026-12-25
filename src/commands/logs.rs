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

    let (lines, offset) = read_tail_lines(&log, args.lines)?;
    for line in &lines {
        println!("{line}");
    }

    if args.follow {
        follow(&diag, log, offset).await?;
    }
    Ok(())
}

/// Reads the last `count` lines from the end of `path` without loading the whole file.
fn read_tail_lines(path: &Path, count: usize) -> Result<(Vec<String>, u64)> {
    const CHUNK_SIZE: usize = 64 * 1024;

    let mut file = std::fs::File::open(path)?;
    let file_len = file.metadata()?.len();
    if file_len == 0 || count == 0 {
        return Ok((Vec::new(), file_len));
    }

    let mut pos = file_len;
    let mut chunks: Vec<Vec<u8>> = Vec::new();
    let mut newlines = 0usize;

    while pos > 0 && newlines <= count {
        let to_read = pos.min(CHUNK_SIZE as u64) as usize;
        pos -= to_read as u64;
        file.seek(SeekFrom::Start(pos))?;
        let mut chunk = vec![0u8; to_read];
        file.read_exact(&mut chunk)?;
        newlines += chunk.iter().filter(|&&b| b == b'\n').count();
        chunks.push(chunk);
    }

    chunks.reverse();
    let total: usize = chunks.iter().map(Vec::len).sum();
    let mut bytes = Vec::with_capacity(total);
    for chunk in chunks {
        bytes.extend_from_slice(&chunk);
    }

    let text = String::from_utf8_lossy(&bytes);
    let all_lines: Vec<&str> = text.lines().collect();
    let start = all_lines.len().saturating_sub(count);
    let lines = all_lines[start..].iter().map(|s| (*s).to_owned()).collect();
    Ok((lines, file_len))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tails_lines_across_chunks_and_reports_length() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Runner_test.log");

        // Larger than one 64 KiB chunk.
        let mut content = String::new();
        for i in 0..2000 {
            content.push_str(&format!(
                "line-{i:04}-padding-0123456789abcdef0123456789abcdef\n"
            ));
        }
        std::fs::write(&path, &content).unwrap();

        let (lines, len) = read_tail_lines(&path, 3).unwrap();
        assert_eq!(len, content.len() as u64);
        assert_eq!(
            lines,
            vec![
                "line-1997-padding-0123456789abcdef0123456789abcdef",
                "line-1998-padding-0123456789abcdef0123456789abcdef",
                "line-1999-padding-0123456789abcdef0123456789abcdef",
            ]
        );

        let (empty, empty_len) = read_tail_lines(&path, 0).unwrap();
        assert!(empty.is_empty());
        assert_eq!(empty_len, content.len() as u64);

        let short = dir.path().join("short.log");
        std::fs::write(&short, "one\ntwo").unwrap();
        let (lines, len) = read_tail_lines(&short, 5).unwrap();
        assert_eq!(lines, vec!["one", "two"]);
        assert_eq!(len, 7);
    }
}
