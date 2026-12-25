# Installs gh-runner on Windows:
#   irm https://raw.githubusercontent.com/Fankrits/gh-runner/main/install.ps1 | iex
#
# Optional environment variables:
#   GH_RUNNER_VERSION      release tag such as v0.1.0 (default: latest)
#   GH_RUNNER_INSTALL_DIR  default: %LOCALAPPDATA%\Programs\gh-runner

# A script block keeps variables out of the caller's shell. Errors are thrown,
# never `exit`, because `exit` would close the window under `iex`.
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol =
        [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $cpu = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
    $arch = switch ($cpu) {
        'AMD64' { 'x64' }
        'ARM64' { 'arm64' }
        default { throw "unsupported CPU: $cpu" }
    }
    $asset = "gh-runner-windows-$arch.exe"

    $releases = 'https://github.com/Fankrits/gh-runner/releases'
    $base = if ($env:GH_RUNNER_BASE_URL) { $env:GH_RUNNER_BASE_URL }
        elseif ($env:GH_RUNNER_VERSION) {
            if ($env:GH_RUNNER_VERSION -cnotmatch '^v[0-9]+\.[0-9]+\.[0-9]+([.-][0-9A-Za-z.-]+)?\z') {
                throw "invalid GH_RUNNER_VERSION: $env:GH_RUNNER_VERSION"
            }
            "$releases/download/$env:GH_RUNNER_VERSION"
        }
        else { "$releases/latest/download" }
    $dir = if ($env:GH_RUNNER_INSTALL_DIR) { $env:GH_RUNNER_INSTALL_DIR }
        else { Join-Path $env:LOCALAPPDATA 'Programs\gh-runner' }

    $temp = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
    New-Item -ItemType Directory -Path $temp | Out-Null
    try {
        $download = Join-Path $temp $asset
        $sums = Join-Path $temp 'SHA256SUMS'
        Invoke-WebRequest -UseBasicParsing "$base/$asset" -OutFile $download
        Invoke-WebRequest -UseBasicParsing "$base/SHA256SUMS" -OutFile $sums

        $line = Get-Content $sums | Where-Object {
            $parts = $_ -split '\s+'
            $parts.Length -ge 2 -and $parts[1].TrimStart('*') -eq $asset
        }
        if (-not $line) { throw "no checksum published for $asset" }
        $expected = ($line -split '\s+')[0]
        $actual = (Get-FileHash -Algorithm SHA256 $download).Hash
        if ($actual -ne $expected) { throw "checksum mismatch for $asset" }

        New-Item -ItemType Directory -Force -Path $dir | Out-Null
        Copy-Item -Force $download (Join-Path $dir 'gh-runner.exe')
    }
    finally {
        Remove-Item -Recurse -Force $temp
    }

    $userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($userPath -split ';') -notcontains $dir) {
        $newPath = (@($userPath, $dir) | Where-Object { $_ }) -join ';'
        [Environment]::SetEnvironmentVariable('Path', $newPath, 'User')
    }
    if (($env:Path -split ';') -notcontains $dir) { $env:Path = "$env:Path;$dir" }

    Write-Host "installed $(& (Join-Path $dir 'gh-runner.exe') --version) to $dir"
}
