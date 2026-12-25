//! Fetches the runner package once and verifies it before use.

use std::{
    path::{Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use futures_util::StreamExt;
use indicatif::{ProgressBar, ProgressStyle};
use tokio::io::AsyncWriteExt;

use super::{platform::Platform, verify};
use crate::github::{GitHubClient, Scope, models::RunnerApp};

/// A runner package with a trusted checksum.
#[derive(Debug, Clone)]
pub struct Package {
    pub filename: String,
    pub url: String,
    pub sha256: String,
    pub version: String,
}

/// Asks GitHub which package this machine should use for the given scope.
pub async fn resolve(client: &GitHubClient, scope: &Scope, platform: Platform) -> Result<Package> {
    let app = client
        .downloads(scope)
        .await?
        .into_iter()
        .find(|a| a.os == platform.os && a.architecture == platform.arch)
        .with_context(|| format!("no runner for {}-{}", platform.os, platform.arch))?;
    let version = version_of(&app.filename)?;
    let sha256 = match app.sha256_checksum.as_deref().filter(|s| !s.is_empty()) {
        Some(value) => verify::normalize_checksum(value)?,
        None => checksum_from_release(client, &app, &version).await?,
    };
    Ok(Package {
        filename: app.filename,
        url: app.download_url,
        sha256,
        version,
    })
}

async fn checksum_from_release(
    client: &GitHubClient,
    app: &RunnerApp,
    version: &str,
) -> Result<String> {
    let release = client.runner_release(version).await?;
    let digest = release
        .assets
        .into_iter()
        .find(|a| a.name == app.filename)
        .and_then(|a| a.digest)
        .with_context(|| format!("no checksum published for {}; refusing it", app.filename))?;
    verify::normalize_checksum(&digest)
}

/// `actions-runner-linux-x64-2.339.1.tar.gz` -> `2.339.1`
fn version_of(filename: &str) -> Result<String> {
    // The name becomes a path, so reject anything with separators.
    ensure!(
        crate::github::scope::is_segment(filename),
        "unsafe package name `{filename}`"
    );
    let stem = filename
        .strip_suffix(".tar.gz")
        .or_else(|| filename.strip_suffix(".zip"));
    match stem.and_then(|s| s.rsplit_once('-')) {
        Some((_, version)) if version.split('.').all(|p| p.parse::<u32>().is_ok()) => {
            Ok(version.to_owned())
        }
        _ => bail!("cannot read the version from `{filename}`"),
    }
}

/// Ensures downloads use HTTPS, permitting HTTP only for loopback test servers.
fn validate_download_url(raw: &str) -> Result<reqwest::Url> {
    let url = reqwest::Url::parse(raw).with_context(|| format!("invalid download URL `{raw}`"))?;
    match url.scheme() {
        "https" => Ok(url),
        "http" if is_loopback_host(url.host_str()) => Ok(url),
        scheme => bail!("refusing insecure download URL scheme `{scheme}`"),
    }
}

fn is_loopback_host(host: Option<&str>) -> bool {
    let Some(host) = host else {
        return false;
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let bare = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(host);
    bare.parse::<std::net::IpAddr>()
        .is_ok_and(|ip| ip.is_loopback())
}

/// Returns the verified archive, downloading it only if the cache lacks it.
pub async fn fetch(package: &Package, cache: &Path) -> Result<PathBuf> {
    let target = cache.join(&package.filename);
    if target.is_file() && verify::sha256_file(&target)? == package.sha256 {
        return Ok(target);
    }
    tokio::fs::create_dir_all(cache).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(cache, std::fs::Permissions::from_mode(0o700)).await?;
    }
    let url = validate_download_url(&package.url)?;
    let partial = cache.join(format!("{}.partial", package.filename));

    // A separate client: the download host must never receive the token.
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(300))
        .build()
        .context("cannot build download client")?;
    let response = client
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .with_context(|| format!("cannot download {}", package.filename))?;

    let bar = ProgressBar::new(response.content_length().unwrap_or(0));
    bar.set_style(ProgressStyle::with_template(
        "{msg} {bar:30} {bytes}/{total_bytes} {eta}",
    )?);
    bar.set_message(format!("runner {}", package.version));

    let mut file = tokio::fs::File::create(&partial).await?;
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("download interrupted")?;
        file.write_all(&chunk).await?;
        bar.inc(chunk.len() as u64);
    }
    file.flush().await?;
    drop(file);
    bar.finish();

    let actual = verify::sha256_file(&partial)?;
    if actual != package.sha256 {
        tokio::fs::remove_file(&partial).await.ok();
        bail!(
            "checksum mismatch for {}: expected {}, got {actual}",
            package.filename,
            package.sha256
        );
    }
    tokio::fs::rename(&partial, &target).await?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_versions() {
        for name in [
            "actions-runner-linux-x64-2.339.1.tar.gz",
            "actions-runner-win-arm64-2.339.1.zip",
        ] {
            assert_eq!(version_of(name).unwrap(), "2.339.1");
        }
        assert!(version_of("../actions-runner-2.0.0.zip").is_err());
        assert!(version_of("runner.exe").is_err());
    }

    #[test]
    fn validates_download_urls() {
        assert!(
            validate_download_url("https://github.com/actions/runner/releases/a.tar.gz").is_ok()
        );
        assert!(validate_download_url("http://127.0.0.1:12345/a.tar.gz").is_ok());
        assert!(validate_download_url("http://localhost:8080/a.tar.gz").is_ok());
        assert!(validate_download_url("http://[::1]:8080/a.tar.gz").is_ok());
        assert!(validate_download_url("http://example.com/a.tar.gz").is_err());
        assert!(validate_download_url("file:///etc/passwd").is_err());
    }
}
