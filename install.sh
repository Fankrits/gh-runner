#!/bin/sh
# Installs gh-runner on Linux or macOS:
#   curl -fsSL https://raw.githubusercontent.com/Fankrits/gh-runner/main/install.sh | sh
#
# Optional environment variables:
#   GH_RUNNER_VERSION      release tag such as v0.1.0 (default: latest)
#   GH_RUNNER_INSTALL_DIR  default: ~/.local/bin
set -eu

fail() {
    echo "error: $1" >&2
    exit 1
}

# Everything runs inside main, so a cut-off download executes nothing.
main() {
    case "$(uname -s)" in
        Linux) os=linux ;;
        Darwin) os=macos ;;
        *) fail "unsupported system; on Windows use install.ps1" ;;
    esac
    case "$(uname -m)" in
        x86_64 | amd64) arch=x64 ;;
        aarch64 | arm64) arch=arm64 ;;
        *) fail "unsupported CPU: $(uname -m)" ;;
    esac
    asset="gh-runner-$os-$arch.tar.gz"

    releases=https://github.com/Fankrits/gh-runner/releases
    if [ -n "${GH_RUNNER_BASE_URL:-}" ]; then
        base=$GH_RUNNER_BASE_URL
    elif [ -n "${GH_RUNNER_VERSION:-}" ]; then
        case "$GH_RUNNER_VERSION" in
            *'
'*) fail "invalid GH_RUNNER_VERSION: $GH_RUNNER_VERSION" ;;
        esac
        printf '%s\n' "$GH_RUNNER_VERSION" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?$' \
            || fail "invalid GH_RUNNER_VERSION: $GH_RUNNER_VERSION"
        base=$releases/download/$GH_RUNNER_VERSION
    else
        base=$releases/latest/download
    fi
    dir=${GH_RUNNER_INSTALL_DIR:-$HOME/.local/bin}

    temp=$(mktemp -d)
    trap 'rm -rf "$temp"' EXIT
    curl -fsSL -o "$temp/$asset" "$base/$asset" || fail "cannot download $asset"
    curl -fsSL -o "$temp/SHA256SUMS" "$base/SHA256SUMS" || fail "cannot download SHA256SUMS"

    expected=$(awk -v name="$asset" '{ sub(/^\*/, "", $2); if ($2 == name) print $1 }' "$temp/SHA256SUMS")
    [ -n "$expected" ] || fail "no checksum published for $asset"
    if command -v sha256sum >/dev/null 2>&1; then
        actual=$(sha256sum "$temp/$asset")
    else
        actual=$(shasum -a 256 "$temp/$asset")
    fi
    [ "${actual%% *}" = "$expected" ] || fail "checksum mismatch for $asset"

    tar -xzf "$temp/$asset" -C "$temp" gh-runner
    mkdir -p "$dir"
    install -m 755 "$temp/gh-runner" "$dir/gh-runner"
    echo "installed $("$dir/gh-runner" --version) to $dir"
    case ":$PATH:" in
        *":$dir:"*) ;;
        *) echo "add it to your PATH:  export PATH=\"$dir:\$PATH\"" ;;
    esac
}

main
