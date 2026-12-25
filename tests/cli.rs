use assert_cmd::Command;
use predicates::str::contains;

fn gh_runner(root: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_gh-runner"));
    command.arg("--root").arg(root);
    command
}

#[test]
fn lists_nothing_in_an_empty_folder() {
    let root = tempfile::tempdir().unwrap();
    gh_runner(root.path())
        .arg("list")
        .assert()
        .success()
        .stdout(contains("no runners"));
}

#[test]
fn destructive_commands_need_a_selection() {
    let root = tempfile::tempdir().unwrap();
    for command in ["remove", "stop", "start", "restart"] {
        gh_runner(root.path())
            .arg(command)
            .assert()
            .failure()
            .stderr(contains("--all"));
    }
}

#[test]
fn rejects_a_root_with_spaces() {
    let root = tempfile::tempdir().unwrap();
    gh_runner(&root.path().join("has space"))
        .arg("list")
        .assert()
        .failure()
        .stderr(contains("spaces"));
}

#[test]
fn prints_completions() {
    let root = tempfile::tempdir().unwrap();
    gh_runner(root.path())
        .args(["completions", "bash"])
        .assert()
        .success()
        .stdout(contains("gh-runner"));
}

#[test]
fn update_dry_run_shows_target_and_rejects_bad_tag() {
    let root = tempfile::tempdir().unwrap();
    gh_runner(root.path())
        .args(["update", "--version", "v9.9.9", "--dry-run"])
        .assert()
        .success()
        .stdout(contains("target version:  9.9.9"))
        .stdout(contains("releases/download/v9.9.9/"));

    gh_runner(root.path())
        .args(["update", "--version", "bad-tag", "--dry-run"])
        .assert()
        .failure()
        .stderr(contains("invalid version tag"));
}

#[test]
fn uninstall_dry_run_succeeds_without_removing_anything() {
    let root = tempfile::tempdir().unwrap();
    gh_runner(root.path())
        .args(["uninstall", "--dry-run"])
        .assert()
        .success()
        .stdout(contains("binary:"));
}
