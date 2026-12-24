//! A small client for the few REST endpoints this tool needs.

use anyhow::{Context, Result};
use reqwest::{Method, StatusCode, header};
use serde::de::DeserializeOwned;

use super::{Scope, auth::Token, models::*};
use crate::error::ApiError;

pub const API_URL: &str = "https://api.github.com";
const PAGE_SIZE: usize = 100;
const API_VERSION: &str = "2026-03-10";
const USER_AGENT: &str = concat!("gh-runner/", env!("CARGO_PKG_VERSION"));

pub struct GitHubClient {
    http: reqwest::Client,
    base: String,
    token: Token,
}

impl GitHubClient {
    pub fn new(base: impl Into<String>, token: Token) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .context("cannot create the HTTP client")?;
        Ok(Self {
            http,
            base: base.into(),
            token,
        })
    }

    pub async fn registration_token(&self, scope: &Scope) -> Result<Token> {
        self.runner_token(scope, "registration-token").await
    }

    pub async fn remove_token(&self, scope: &Scope) -> Result<Token> {
        self.runner_token(scope, "remove-token").await
    }

    async fn runner_token(&self, scope: &Scope, kind: &str) -> Result<Token> {
        let path = format!("{}/actions/runners/{kind}", scope.api_path());
        let response: TokenResponse = self.request(Method::POST, &path).await?;
        Ok(Token::new(response.token))
    }

    pub async fn downloads(&self, scope: &Scope) -> Result<Vec<RunnerApp>> {
        let path = format!("{}/actions/runners/downloads", scope.api_path());
        self.request(Method::GET, &path).await
    }

    pub async fn runners(&self, scope: &Scope) -> Result<Vec<RemoteRunner>> {
        let mut all = Vec::new();
        for page in 1.. {
            let path = format!(
                "{}/actions/runners?per_page=100&page={page}",
                scope.api_path()
            );
            let body: RunnerPage = self.request(Method::GET, &path).await?;
            let last = body.runners.is_empty();
            all.extend(body.runners);
            if last || all.len() >= body.total_count {
                break;
            }
        }
        Ok(all)
    }

    pub async fn repository(&self, scope: &Scope) -> Result<Repository> {
        self.request(Method::GET, &scope.api_path()).await
    }

    pub async fn deprecation(&self, scope: &Scope, version: &str) -> Result<Deprecation> {
        let path = format!(
            "{}/actions/runners/deprecations/{version}",
            scope.api_path()
        );
        self.request(Method::GET, &path).await
    }

    /// Repositories where the user can add runners (admin, not archived),
    /// most recently pushed first.
    pub async fn admin_repositories(&self) -> Result<Vec<UserRepository>> {
        let repositories: Vec<UserRepository> = self
            .pages("user/repos?affiliation=owner,collaborator,organization_member&sort=pushed")
            .await?;
        Ok(repositories
            .into_iter()
            .filter(|r| r.permissions.admin && !r.archived)
            .collect())
    }

    /// Organizations where the user is an owner.
    pub async fn admin_organizations(&self) -> Result<Vec<String>> {
        let memberships: Vec<OrgMembership> =
            self.pages("user/memberships/orgs?state=active").await?;
        Ok(memberships
            .into_iter()
            .filter(|m| m.role == "admin")
            .map(|m| m.organization.login)
            .collect())
    }

    /// Reads every page of a list endpoint. `path` must already have a query.
    async fn pages<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
        let mut all = Vec::new();
        for page in 1.. {
            let path = format!("{path}&per_page={PAGE_SIZE}&page={page}");
            let items: Vec<T> = self.request(Method::GET, &path).await?;
            let last = items.len() < PAGE_SIZE;
            all.extend(items);
            if last {
                break;
            }
        }
        Ok(all)
    }

    /// Used only when the downloads endpoint gives no checksum.
    pub async fn runner_release(&self, version: &str) -> Result<Release> {
        let path = format!("repos/actions/runner/releases/tags/v{version}");
        self.request(Method::GET, &path).await
    }

    async fn request<T: DeserializeOwned>(&self, method: Method, path: &str) -> Result<T> {
        let response = self
            .http
            .request(method, format!("{}/{path}", self.base))
            .bearer_auth(self.token.expose())
            .header(header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", API_VERSION)
            .send()
            .await
            .with_context(|| format!("cannot reach GitHub for {path}"))?;

        let status = response.status();
        if status.is_success() {
            return response
                .json()
                .await
                .with_context(|| format!("unexpected response from {path}"));
        }

        let message = response
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|body| body["message"].as_str().map(str::to_owned))
            .unwrap_or_default();
        let path = path.to_owned();
        Err(match status {
            StatusCode::UNAUTHORIZED => ApiError::Unauthorized,
            StatusCode::FORBIDDEN => ApiError::Forbidden { path, message },
            StatusCode::NOT_FOUND => ApiError::NotFound { path },
            status => ApiError::Other {
                status,
                path,
                message,
            },
        }
        .into())
    }
}
