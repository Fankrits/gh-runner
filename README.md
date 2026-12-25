# gh-runner

Create and manage many GitHub Actions self-hosted runners with one command.
It downloads the official runner, verifies its SHA-256, extracts, configures and
starts it, on Linux, macOS and Windows.

## Install

Linux and macOS:

```bash
curl -fsSL https://raw.githubusercontent.com/Fankrits/gh-runner/main/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://raw.githubusercontent.com/Fankrits/gh-runner/main/install.ps1 | iex
```

Both installers check the SHA-256 of what they download. They need a published
release; set `GH_RUNNER_VERSION` to pick one, or `GH_RUNNER_INSTALL_DIR` to
change the folder.

From source, with Rust installed:

```bash
cargo install --git https://github.com/Fankrits/gh-runner
```

## Quick start

```bash
gh auth login
```

```bash
gh-runner doctor --repo me/app
```

```bash
gh-runner create --repo me/app --count 3
```

Run `gh-runner create` with no options for a step-by-step wizard. It lists the
repositories and organizations you administer; type to filter, press space to
select and enter to confirm. You can also type a name yourself.

To pick organizations with a GitHub CLI login, grant the scope once:

```bash
gh auth refresh -s admin:org
```

## Commands

| Command | Does |
|---|---|
| `create --repo O/R [--count N]` | Repository runners (repeat `--repo` for several) |
| `create --org ORG [--group G]` | Organization runners |
| `list` | Local service state, GitHub state, version |
| `start`, `stop`, `restart` | Control services: names, `--repo`, `--org` or `--all` |
| `remove` | Stop, unregister and delete |
| `logs NAME [-f]` | Show a runner's log |
| `doctor` | Check the machine and token |
| `update` | Download and install a newer version of `gh-runner` |
| `uninstall` | Remove the `gh-runner` binary (optionally `--remove-cache`) |
| `completions SHELL` | Shell completion script |

`create --help` lists every option, including `--labels`, `--dry-run`, `--yes`,
`--no-service` and `--jobs`.

GitHub has runners for repositories, organizations and enterprises, not for user
accounts. For a personal account, pass each repository with `--repo`. Enterprise
runners are not supported yet.

## Token

Looked up in this order: `--token-stdin`, `GH_TOKEN`, `GITHUB_TOKEN`,
`gh auth token`, then a hidden prompt. It is never written to disk.

| Token | Repository | Organization |
|---|---|---|
| Classic PAT | `repo` | `admin:org` (plus `repo` for private repos) |
| Fine-grained PAT or GitHub App | Administration: write | Self-hosted runners: write |

## Where things live

| System | Default folder | Service | Needs |
|---|---|---|---|
| Linux | `~/.local/share/gh-runner` | systemd | `sudo` for services |
| macOS | `~/actions-runners` | launchd | a logged-in user |
| Windows | `C:\actions-runners` | Windows service | Administrator |

Change it with `--root` or `GH_RUNNER_ROOT`. The path must not contain spaces.
Each runner has its own folder and copy of the runner software.

## Faster jobs

A self-hosted runner keeps its disk between jobs, but `actions/checkout` deletes
build output by default and `actions/cache` downloads it again from GitHub. Keep
it on disk instead:

```yaml
steps:
  - uses: actions/checkout@v7
    with:
      clean: false
  # Delete everything git does not track, except build output.
  - run: git clean -ffdx -e target -e node_modules
  # Only GitHub's own machines need the remote cache.
  - uses: Swatinem/rust-cache@v2
    if: runner.environment == 'github-hosted'
```

- The same `if` works for `actions/cache`. For `setup-node` use
  `cache: ${{ runner.environment == 'github-hosted' && 'npm' || '' }}`.
- Build releases without `clean: false`, so old output cannot reach users.
- Each runner has its own workspace. The first job on each one is slow, and each
  one needs disk space for its own build output.
- To start fresh, stop the runner, delete its `_work` folder and start it again.
- On Windows, antivirus scanning can slow builds. Consider a Dev Drive for `--root`.
- More runners let more jobs run at once, but builds then share the CPU. Start
  with one runner per four cores.

On Linux and macOS, `create` also turns on the runner's action cache. After each
job, a hook saves the public actions the job used in `<root>/.cache/actions`, and
the next job reads them from disk. Copies are deleted after 30 days. To turn it
off, delete the two lines that `create` added to `.env` in the runner folder and
restart the runner. Runners made by an older version need `remove` and `create`.

## Security

- **Do not use self-hosted runners on public repositories.** A pull request can
  run code on your machine. `create` refuses unless you pass `--allow-public`.
- Runners under one OS user are **not isolated** from each other: they share
  files, caches and Docker.
- Downloads without a matching checksum are refused, and the registration token
  is not passed on the command line.
- Releases after v0.2.0 are signed by the workflow that built them. To check a
  file from the releases page:

  ```bash
  gh attestation verify gh-runner-linux-x64.tar.gz --repo Fankrits/gh-runner
  ```

## Development

```bash
cargo fmt --check
```

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
cargo test
```

Tests use a mocked GitHub API and a fake runner package. Service installation is
not covered by them; try it on a private test repository.

## Not yet

Ephemeral (just-in-time) runners, enterprise scope, GitHub Enterprise Server.
