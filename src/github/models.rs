use serde::Deserialize;

/// A runner package offered by GitHub.
#[derive(Debug, Clone, Deserialize)]
pub struct RunnerApp {
    pub os: String,
    pub architecture: String,
    pub download_url: String,
    pub filename: String,
    #[serde(default)]
    pub sha256_checksum: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RemoteRunner {
    pub id: u64,
    pub name: String,
    pub status: String,
    pub busy: bool,
}

#[derive(Debug, Deserialize)]
pub struct RunnerPage {
    pub total_count: usize,
    pub runners: Vec<RemoteRunner>,
}

#[derive(Debug, Deserialize)]
pub struct TokenResponse {
    pub token: String,
}

#[derive(Debug, Deserialize)]
pub struct Repository {
    pub private: bool,
}

#[derive(Debug, Deserialize)]
pub struct Deprecation {
    pub registration_deprecates_at: Option<String>,
    pub runtime_deprecates_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Release {
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub digest: Option<String>,
}
