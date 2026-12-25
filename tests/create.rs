//! `create` and `remove` against a mocked GitHub API and a fake runner package.
//! No services are installed.
#![cfg(unix)]

use std::{fs, os::unix::fs::PermissionsExt, path::Path, process};

use clap::Parser;
use gh_runner::{
    cli::{Cli, Command, CreateArgs},
    commands::{AppContext, create, remove, scopes},
    github::{GitHubClient, auth::Token},
    runner::{instance, platform::Platform, verify},
};
use wiremock::{
    Mock, MockServer, ResponseTemplate,
    matchers::{header, method, path},
};

const API_TOKEN: &str = "api-token";
const REGISTRATION_TOKEN: &str = "registration-token-value";

/// Records how it was called; fails for runner names ending in `-2`
/// when a `FAIL_SECOND` label is given.
const FAKE_CONFIG: &str = r#"#!/bin/sh
echo "$@" >> calls.txt
echo "$ACTIONS_RUNNER_INPUT_TOKEN" > token.txt
case "$*" in *FAIL_SECOND*) case "$*" in *test-2*) echo "boom"; exit 1;; esac;; esac
"#;

fn package(dir: &Path) -> Vec<u8> {
    let script = dir.join("config.sh");
    fs::write(&script, FAKE_CONFIG).unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();

    let archive = dir.join("fake.tar.gz");
    let encoder = flate2::write::GzEncoder::new(
        fs::File::create(&archive).unwrap(),
        flate2::Compression::fast(),
    );
    let mut builder = tar::Builder::new(encoder);
    builder.append_path_with_name(&script, "config.sh").unwrap();
    builder.into_inner().unwrap().finish().unwrap();
    fs::read(archive).unwrap()
}

async fn mock_github(private: bool, checksum: Option<&str>) -> MockServer {
    let server = MockServer::start().await;
    let work = tempfile::tempdir().unwrap();
    let bytes = package(work.path());
    let real = work.path().join("real");
    fs::write(&real, &bytes).unwrap();
    let checksum = checksum.map_or_else(|| verify::sha256_file(&real).unwrap(), str::to_owned);

    let platform = Platform::current().unwrap();
    let filename = format!(
        "actions-runner-{}-{}-2.339.1.tar.gz",
        platform.os, platform.arch
    );
    let auth = format!("Bearer {API_TOKEN}");
    let json = |body: serde_json::Value| ResponseTemplate::new(200).set_body_json(body);

    let routes = [
        (
            "GET",
            "/repos/me/app",
            json(serde_json::json!({"private": private})),
        ),
        (
            "GET",
            "/repos/me/app/actions/runners",
            json(serde_json::json!({"total_count": 0, "runners": []})),
        ),
        (
            "GET",
            "/repos/me/app/actions/runners/downloads",
            json(serde_json::json!([{
                "os": platform.os,
                "architecture": platform.arch,
                "download_url": format!("{}/package", server.uri()),
                "filename": filename,
                "sha256_checksum": checksum,
            }])),
        ),
        (
            "POST",
            "/repos/me/app/actions/runners/registration-token",
            json(serde_json::json!({"token": REGISTRATION_TOKEN})),
        ),
        (
            "POST",
            "/repos/me/app/actions/runners/remove-token",
            json(serde_json::json!({"token": "remove-token-value"})),
        ),
    ];
    for (verb, route, response) in routes {
        Mock::given(method(verb))
            .and(path(route))
            .and(header("authorization", auth.as_str()))
            .respond_with(response)
            .mount(&server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/package"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes))
        .mount(&server)
        .await;
    server
}

fn arguments(extra: &[&str]) -> CreateArgs {
    let base = [
        "gh-runner",
        "create",
        "--repo",
        "me/app",
        "--count",
        "2",
        "--name-prefix",
        "test",
        "--no-service",
    ];
    match Cli::parse_from(base.iter().chain(extra)).command {
        Command::Create(args) => args,
        other => panic!("unexpected command {other:?}"),
    }
}

fn setup(server: &MockServer, root: &Path) -> (GitHubClient, AppContext) {
    let client = GitHubClient::new(server.uri(), Token::new(API_TOKEN)).unwrap();
    let context = AppContext {
        root: root.to_owned(),
        json: false,
        token_stdin: false,
    };
    (client, context)
}

#[tokio::test]
async fn creates_then_removes_runners() {
    let server = mock_github(true, None).await;
    let root = tempfile::tempdir().unwrap();
    let (client, context) = setup(&server, root.path());
    let args = arguments(&["--labels", "gpu,build"]);

    let plans = create::plan(&client, &context, &args, &scopes(&args.targets).unwrap())
        .await
        .unwrap();
    assert_eq!(plans[0].names, ["test-1", "test-2"]);
    let outcomes = create::apply(&client, &context, &args, &plans)
        .await
        .unwrap();
    assert!(outcomes.iter().all(|o| o.ok), "{outcomes:?}");

    let calls = fs::read_to_string(outcomes[0].dir.join("calls.txt")).unwrap();
    assert!(calls.contains("--unattended --url https://github.com/me/app --name test-1"));
    assert!(calls.contains("--labels gpu,build"));
    assert!(!calls.contains(REGISTRATION_TOKEN), "token in arguments");
    let token = fs::read_to_string(outcomes[0].dir.join("token.txt")).unwrap();
    assert_eq!(token.trim(), REGISTRATION_TOKEN);

    let requests = server.received_requests().await.unwrap();
    let downloads: Vec<_> = requests
        .iter()
        .filter(|r| r.url.path() == "/package")
        .collect();
    assert_eq!(downloads.len(), 1, "download once for all instances");
    assert!(!downloads[0].headers.contains_key("authorization"));

    // A second plan must not reuse existing names.
    let again = create::plan(&client, &context, &args, &scopes(&args.targets).unwrap())
        .await
        .unwrap();
    assert_eq!(again[0].names, ["test-3", "test-4"]);

    let found = instance::discover(root.path()).unwrap();
    assert_eq!(found.len(), 2);
    for runner in &found {
        remove::teardown(Some(&client), runner).await.unwrap();
    }
    assert!(instance::discover(root.path()).unwrap().is_empty());
}

#[tokio::test]
async fn one_failure_is_rolled_back_alone() {
    let server = mock_github(true, None).await;
    let root = tempfile::tempdir().unwrap();
    let (client, context) = setup(&server, root.path());
    let args = arguments(&["--labels", "FAIL_SECOND"]);
    let plans = create::plan(&client, &context, &args, &scopes(&args.targets).unwrap())
        .await
        .unwrap();

    let outcomes = create::apply(&client, &context, &args, &plans)
        .await
        .unwrap();

    assert!(outcomes[0].ok);
    assert!(!outcomes[1].ok);
    assert!(
        outcomes[1].status.contains("boom"),
        "{}",
        outcomes[1].status
    );
    assert!(outcomes[0].dir.exists());
    assert!(!outcomes[1].dir.exists());
}

#[tokio::test]
async fn refuses_a_package_with_the_wrong_checksum() {
    let server = mock_github(true, Some(&"0".repeat(64))).await;
    let root = tempfile::tempdir().unwrap();
    let (client, context) = setup(&server, root.path());
    let args = arguments(&[]);
    let plans = create::plan(&client, &context, &args, &scopes(&args.targets).unwrap())
        .await
        .unwrap();

    let error = create::apply(&client, &context, &args, &plans)
        .await
        .unwrap_err();

    assert!(error.to_string().contains("checksum mismatch"), "{error}");
    assert!(instance::discover(root.path()).unwrap().is_empty());
    assert_eq!(fs::read_dir(root.path().join(".cache")).unwrap().count(), 0);
}

#[tokio::test]
async fn refuses_public_repositories_by_default() {
    let server = mock_github(false, None).await;
    let root = tempfile::tempdir().unwrap();
    let (client, context) = setup(&server, root.path());
    let args = arguments(&[]);
    let targets = scopes(&args.targets).unwrap();

    let error = create::plan(&client, &context, &args, &targets)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("--allow-public"));

    let args = arguments(&["--allow-public"]);
    assert!(
        create::plan(&client, &context, &args, &targets)
            .await
            .is_ok()
    );
}

/// Stands in for curl: records the URL and writes a small archive.
const FAKE_CURL: &str = r#"#!/bin/sh
while [ $# -gt 1 ]; do [ "$1" = -o ] && out=$2; shift; done
echo "$1" >> "$CURL_CALLS"
case "$1" in *private*) exit 22;; esac
cd "$(dirname "$0")" && tar -czf "$out" curl
"#;

#[tokio::test]
async fn saves_used_actions_after_a_job() {
    let server = mock_github(true, None).await;
    let root = tempfile::tempdir().unwrap();
    let (client, context) = setup(&server, root.path());
    let args = arguments(&[]);
    let plans = create::plan(&client, &context, &args, &scopes(&args.targets).unwrap())
        .await
        .unwrap();
    let outcomes = create::apply(&client, &context, &args, &plans)
        .await
        .unwrap();
    let dir = &outcomes[0].dir;
    let cache = root.path().join(".cache/actions");
    let hook = dir.join("cache-actions.sh");
    assert_eq!(
        fs::read_to_string(dir.join(".env")).unwrap(),
        format!(
            "ACTIONS_RUNNER_ACTION_ARCHIVE_CACHE={}\nACTIONS_RUNNER_HOOK_JOB_COMPLETED={}\n",
            cache.display(),
            hook.display()
        )
    );

    let sha = "a".repeat(40);
    let line = |action: &str| {
        format!(
            "[2026-12-25 08:00:00Z INFO ActionManager] Check if action archive \
             '{action}@{sha}' already exists in cache directory '/x'\n"
        )
    };
    fs::create_dir(dir.join("_diag")).unwrap();
    let log = line("actions/checkout") + &line("me/private") + &line("actions/checkout");
    fs::write(dir.join("_diag/Worker_1.log"), log).unwrap();

    let tools = tempfile::tempdir().unwrap();
    let curl = tools.path().join("curl");
    fs::write(&curl, FAKE_CURL).unwrap();
    fs::set_permissions(&curl, fs::Permissions::from_mode(0o755)).unwrap();
    let calls = tools.path().join("calls");
    let run = || {
        let path = format!("{}:{}", tools.path().display(), env!("PATH"));
        process::Command::new("sh")
            .arg("-e")
            .arg(&hook)
            .env("PATH", path)
            .env("CURL_CALLS", &calls)
            .env("ACTIONS_RUNNER_ACTION_ARCHIVE_CACHE", &cache)
            .status()
            .unwrap()
    };

    // The runner starts hooks with `-e`, so any failing command could end it.
    let locked = cache.join("locked");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let first = run();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        first.success(),
        "a problem in the cache must not fail the job"
    );
    let saved = cache.join(format!("actions_checkout/{sha}.tar.gz"));
    assert!(saved.is_file());
    assert_eq!(fs::read_dir(cache.join("me_private")).unwrap().count(), 0);

    fs::remove_file(&calls).unwrap();
    assert!(run().success());
    let calls = fs::read_to_string(&calls).unwrap();
    assert!(!calls.contains("actions/checkout"), "downloaded twice");
}
