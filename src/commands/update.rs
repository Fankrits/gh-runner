//! `update`: download, verify and replace the gh-runner binary in place.

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use futures_util::StreamExt;
use serde::Deserialize;
use tokio::io::AsyncWriteExt;

use crate::{
    cli::UpdateArgs,
    runner::{
        extract,
        verify::{normalize_checksum, sha256_file},
    },
    ui::prompt,
};

const REPO: &str = "Fankrits/gh-runner";
const LATEST_RELEASE_URL: &str = "https://api.github.com/repos/Fankrits/gh-runner/releases/latest";
const BINARY_NAME: &str = "gh-runner";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

/// Removes its directory when dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(parent: &Path) -> Result<Self> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = parent.join(format!(".gh-runner-update-{}-{nanos}", std::process::id()));
        std::fs::create_dir(&path)
            .with_context(|| format!("cannot create temporary folder {}", path.display()))?;
        Ok(Self(path))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub async fn run(args: &UpdateArgs) -> Result<()> {
    let current = env!("CARGO_PKG_VERSION");
    let client = http_client(current)?;

    let tag = match &args.version {
        Some(tag) => {
            validate_tag(tag)?;
            tag.clone()
        }
        None => fetch_latest_tag(&client).await?,
    };
    let target = tag.strip_prefix('v').unwrap_or(&tag);

    if args.version.is_none() && target == current {
        println!("gh-runner {current} is already up to date");
        return Ok(());
    }

    let asset = asset_name(std::env::consts::OS, std::env::consts::ARCH)?;
    let base = format!("https://github.com/{REPO}/releases/download/{tag}");
    let asset_url = format!("{base}/{asset}");
    let sums_url = format!("{base}/SHA256SUMS");

    if args.dry_run {
        println!("current version: {current}");
        println!("target version:  {target}");
        println!("asset url:       {asset_url}");
        return Ok(());
    }

    if !prompt::confirm(
        &format!("Update gh-runner from {current} to {target}?"),
        args.yes,
    )? {
        return Ok(());
    }

    let exe = std::env::current_exe().context("cannot determine the current executable path")?;
    let parent = exe
        .parent()
        .context("current executable has no parent directory")?;
    let work = TempDir::new(parent)?;

    let sums_path = work.path().join("SHA256SUMS");
    let download_path = work.path().join(&asset);

    download_file(&client, &sums_url, &sums_path).await?;
    download_file(&client, &asset_url, &download_path).await?;

    let sums_text = tokio::fs::read_to_string(&sums_path)
        .await
        .with_context(|| format!("cannot read {}", sums_path.display()))?;
    let expected = lookup_checksum(&sums_text, &asset)?;
    let actual = sha256_file(&download_path)?;
    ensure!(
        actual == expected,
        "checksum mismatch for {asset}: expected {expected}, got {actual}"
    );

    let staged = work.path().join(if cfg!(windows) {
        "gh-runner.exe"
    } else {
        BINARY_NAME
    });

    if cfg!(windows) {
        std::fs::rename(&download_path, &staged)
            .with_context(|| format!("cannot move downloaded binary to {}", staged.display()))?;
    } else {
        let extract_dir = work.path().join("extract");
        extract::extract(&download_path, &extract_dir)?;
        let extracted = extract_dir.join(BINARY_NAME);
        ensure!(
            extracted.is_file(),
            "release archive did not contain `{BINARY_NAME}`"
        );
        std::fs::rename(&extracted, &staged)
            .with_context(|| format!("cannot move extracted binary to {}", staged.display()))?;
    }

    replace_executable(&staged, &exe)?;
    println!("updated gh-runner from {current} to {target}");
    Ok(())
}

fn http_client(version: &str) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(format!("gh-runner/{version}"))
        .timeout(REQUEST_TIMEOUT)
        .https_only(true)
        .build()
        .context("cannot build HTTP client")
}

async fn fetch_latest_tag(client: &reqwest::Client) -> Result<String> {
    let response = client
        .get(LATEST_RELEASE_URL)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .context("cannot reach GitHub releases API")?
        .error_for_status()
        .context("GitHub releases API returned an error")?;
    let release: Release = response
        .json()
        .await
        .context("cannot parse GitHub release response")?;
    validate_tag(&release.tag_name)?;
    Ok(release.tag_name)
}

async fn download_file(client: &reqwest::Client, url: &str, dest: &Path) -> Result<()> {
    let response = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("cannot download {url}"))?
        .error_for_status()
        .with_context(|| format!("failed to download {url}"))?;

    let mut file = tokio::fs::File::create(dest)
        .await
        .with_context(|| format!("cannot create {}", dest.display()))?;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let bytes = chunk.with_context(|| format!("download interrupted for {url}"))?;
        file.write_all(&bytes)
            .await
            .with_context(|| format!("cannot write {}", dest.display()))?;
    }
    file.flush().await?;
    Ok(())
}

fn validate_tag(tag: &str) -> Result<()> {
    let rest = tag.strip_prefix('v').with_context(|| {
        format!("invalid version tag `{tag}`: expected format vMAJOR.MINOR.PATCH")
    })?;
    let (core, pre) = match rest.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (rest, None),
    };
    let mut parts = core.split('.');
    let valid_core = matches!(
        (parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(a), Some(b), Some(c), None)
            if !a.is_empty()
                && !b.is_empty()
                && !c.is_empty()
                && a.bytes().all(|ch| ch.is_ascii_digit())
                && b.bytes().all(|ch| ch.is_ascii_digit())
                && c.bytes().all(|ch| ch.is_ascii_digit())
    );
    let valid_pre = pre.is_none_or(|p| {
        !p.is_empty()
            && p.bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == b'.' || ch == b'-')
    });
    ensure!(
        valid_core && valid_pre,
        "invalid version tag `{tag}`: expected format vMAJOR.MINOR.PATCH[-PRERELEASE]"
    );
    Ok(())
}

fn asset_name(os: &str, arch: &str) -> Result<String> {
    let arch = match arch {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => bail!("unsupported CPU architecture `{other}`"),
    };
    match os {
        "linux" => Ok(format!("gh-runner-linux-{arch}.tar.gz")),
        "macos" => Ok(format!("gh-runner-macos-{arch}.tar.gz")),
        "windows" => Ok(format!("gh-runner-windows-{arch}.exe")),
        other => bail!("unsupported operating system `{other}`"),
    }
}

fn lookup_checksum(contents: &str, asset: &str) -> Result<String> {
    for line in contents.lines() {
        let mut fields = line.split_ascii_whitespace();
        let Some(hash) = fields.next() else {
            continue;
        };
        let Some(name) = fields.next() else {
            continue;
        };
        if name.trim_start_matches('*') == asset {
            return normalize_checksum(hash);
        }
    }
    bail!("SHA256SUMS has no entry for `{asset}`")
}

#[cfg(unix)]
fn replace_executable(staged: &Path, exe: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;

    std::fs::set_permissions(staged, std::fs::Permissions::from_mode(0o755))
        .with_context(|| format!("cannot set permissions on {}", staged.display()))?;
    std::fs::rename(staged, exe).with_context(|| format!("cannot replace {}", exe.display()))?;
    Ok(())
}

#[cfg(windows)]
fn replace_executable(staged: &Path, exe: &Path) -> Result<()> {
    let backup = PathBuf::from(format!("{}.old", exe.display()));
    let _ = std::fs::remove_file(&backup);
    std::fs::rename(exe, &backup)
        .with_context(|| format!("cannot move existing binary {} aside", exe.display()))?;
    if let Err(error) = std::fs::rename(staged, exe) {
        let _ = std::fs::rename(&backup, exe);
        return Err(error)
            .with_context(|| format!("cannot install new binary at {}", exe.display()));
    }
    let _ = std::fs::remove_file(&backup);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_version_tags() {
        assert!(validate_tag("v0.2.0").is_ok());
        assert!(validate_tag("v1.12.3-rc.1").is_ok());
        assert!(validate_tag("0.2.0").is_err());
        assert!(validate_tag("v0.2").is_err());
        assert!(validate_tag("v0.2.0-").is_err());
        assert!(validate_tag("v0.2.0/../../bad").is_err());
    }

    #[test]
    fn builds_expected_asset_names() {
        assert_eq!(
            asset_name("linux", "x86_64").unwrap(),
            "gh-runner-linux-x64.tar.gz"
        );
        assert_eq!(
            asset_name("macos", "aarch64").unwrap(),
            "gh-runner-macos-arm64.tar.gz"
        );
        assert_eq!(
            asset_name("windows", "x86_64").unwrap(),
            "gh-runner-windows-x64.exe"
        );
    }

    #[test]
    fn looks_up_checksums_with_optional_star() {
        let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let sums = format!("{hash} *gh-runner-linux-x64.tar.gz\n");
        assert_eq!(
            lookup_checksum(&sums, "gh-runner-linux-x64.tar.gz").unwrap(),
            hash
        );
        assert!(lookup_checksum(&sums, "gh-runner-macos-arm64.tar.gz").is_err());
    }
}
