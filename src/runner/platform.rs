use anyhow::{Result, bail};

/// GitHub's names for this machine's operating system and CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Platform {
    pub os: &'static str,
    pub arch: &'static str,
}

impl Platform {
    pub fn current() -> Result<Self> {
        let os = match std::env::consts::OS {
            "linux" => "linux",
            "macos" => "osx",
            "windows" => "win",
            other => bail!("GitHub has no runner for operating system `{other}`"),
        };
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            "aarch64" => "arm64",
            other => bail!("unsupported CPU architecture `{other}`"),
        };
        Ok(Self { os, arch })
    }
}
