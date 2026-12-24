use reqwest::StatusCode;

/// Errors returned by the GitHub API, with a hint the user can act on.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("GitHub rejected the token (401). Check that it is valid and not expired.")]
    Unauthorized,

    #[error(
        "GitHub refused access to {path} (403): {message}\n\
         Needed: classic token `repo` (repository) or `admin:org` (organization); \
         fine-grained token `Administration: write` or `Self-hosted runners: write`.\n\
         With the GitHub CLI, organizations need: gh auth refresh -s admin:org"
    )]
    Forbidden { path: String, message: String },

    #[error("GitHub found nothing at {path} (404). Check the name and that you have admin access.")]
    NotFound { path: String },

    #[error("GitHub returned {status} for {path}: {message}")]
    Other {
        status: StatusCode,
        path: String,
        message: String,
    },
}
