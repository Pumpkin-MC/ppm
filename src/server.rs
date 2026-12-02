// Copyright (C) 2026 Pumpkin-MC Contributors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

use std::env;
use std::fs;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use clap::ValueEnum;
use colored::Colorize;
use futures_util::StreamExt;
use inquire::Confirm;
use reqwest::{Client, RequestBuilder, StatusCode};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;

use crate::installer::download_progress_bar;
use crate::ui;

const REPO: &str = "Pumpkin-MC/Pumpkin";
const GITHUB_API: &str = "https://api.github.com";
/// Upper bound on release list pages fetched from GitHub (100 releases each).
const MAX_RELEASE_PAGES: u32 = 10;

/// Operating system a Pumpkin build targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum TargetOs {
    Linux,
    #[value(alias = "mac", alias = "darwin")]
    Macos,
    #[value(alias = "win")]
    Windows,
    Android,
}

/// CPU architecture a Pumpkin build targets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum TargetArch {
    #[value(alias = "x86_64", alias = "amd64")]
    X64,
    #[value(alias = "aarch64")]
    Arm64,
}

/// Release channel of a Pumpkin build.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Channel {
    Stable,
    Nightly,
    Canary,
    Prerelease,
}

impl Channel {
    fn label(self) -> &'static str {
        match self {
            Channel::Stable => "Stable",
            Channel::Nightly => "Nightly",
            Channel::Canary => "Canary",
            Channel::Prerelease => "Pre-release",
        }
    }
}

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    html_url: String,
    published_at: Option<String>,
    body: Option<String>,
    assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Deserialize)]
struct ReleaseAsset {
    name: String,
    browser_download_url: String,
    /// Asset digest reported by GitHub, e.g. `sha256:<hex>`.
    digest: Option<String>,
    updated_at: Option<String>,
}

impl Release {
    fn channel(&self) -> Channel {
        match self.tag_name.as_str() {
            "nightly" => Channel::Nightly,
            "canary" => Channel::Canary,
            _ if self.prerelease => Channel::Prerelease,
            _ => Channel::Stable,
        }
    }

    /// Time the build was last uploaded. Rolling tags (nightly, canary) re-upload their assets
    /// without changing the release publish date.
    fn built_at(&self) -> Option<&str> {
        self.assets
            .iter()
            .filter_map(|a| a.updated_at.as_deref())
            .max()
            .or(self.published_at.as_deref())
    }

    /// Commit noted in the release body of rolling builds (`From commit: <sha>`).
    fn commit(&self) -> Option<&str> {
        self.body.as_deref()?.lines().find_map(|line| {
            line.trim()
                .strip_prefix("From commit:")
                .map(str::trim)
                .filter(|sha| !sha.is_empty())
        })
    }
}

/// A Pumpkin release as listed by `ppm server versions`.
#[derive(Debug, Serialize)]
pub struct ServerVersion {
    pub tag: String,
    pub channel: Channel,
    pub latest: bool,
    pub built_at: Option<String>,
    pub commit: Option<String>,
    pub url: String,
}

/// Options for `ppm server download`.
pub struct DownloadOptions {
    pub version: String,
    pub os: Option<TargetOs>,
    pub arch: Option<TargetArch>,
    pub musl: bool,
    pub output: Option<PathBuf>,
    pub force: bool,
}

/// Downloads a Pumpkin server binary from GitHub releases.
pub async fn download(options: DownloadOptions) -> Result<PathBuf> {
    let os = match options.os {
        Some(os) => os,
        None => host_os()?,
    };
    let arch = match options.arch {
        Some(arch) => arch,
        None => host_arch()?,
    };
    if options.musl && os != TargetOs::Linux {
        bail!("'--musl' is only available for Linux builds.");
    }
    let musl = options.musl || (os == TargetOs::Linux && options.os.is_none() && host_is_musl());

    let http = http_client()?;
    let release = resolve_release(&http, &options.version).await?;
    let wanted = asset_name(os, arch, musl)?;

    let asset = release
        .assets
        .iter()
        .find(|a| a.name == wanted)
        .with_context(|| {
            let available: Vec<&str> = release
                .assets
                .iter()
                .map(|a| a.name.as_str())
                .filter(|name| name.starts_with("pumpkin-"))
                .collect();
            format!(
                "Pumpkin {} has no build for this platform ('{wanted}').\n  Available builds: {}",
                release.tag_name,
                available.join(", ")
            )
        })?;

    let default_name = if os == TargetOs::Windows {
        "pumpkin.exe"
    } else {
        "pumpkin"
    };
    let dest = match options.output {
        Some(path)
            if path.is_dir() || path.to_string_lossy().ends_with(std::path::is_separator) =>
        {
            path.join(default_name)
        }
        Some(path) => path,
        None => PathBuf::from(default_name),
    };

    if dest.exists() && !options.force {
        let overwrite = std::io::stdin().is_terminal()
            && Confirm::new(&format!(
                "'{}' already exists. Overwrite it?",
                dest.display()
            ))
            .with_default(false)
            .prompt()?;
        if !overwrite {
            bail!(
                "Target file '{}' already exists. Use '--force' / '-f' to overwrite.",
                dest.display()
            );
        }
    }

    ui::info(format!(
        "Downloading Pumpkin {} ({})...",
        release.tag_name.bright_green(),
        asset.name.cyan()
    ));
    download_asset(&http, asset, &dest, os != TargetOs::Windows).await?;

    ui::success(format!(
        "Downloaded Pumpkin {} to {}",
        release.tag_name.bright_green().bold(),
        dest.display().to_string().cyan()
    ));

    Ok(dest)
}

/// Lists Pumpkin releases, newest first.
pub async fn versions(channel: Option<Channel>) -> Result<Vec<ServerVersion>> {
    let http = http_client()?;
    let releases = fetch_all_releases(&http).await?;
    let latest_tag = releases
        .iter()
        .find(|r| r.channel() == Channel::Stable)
        .map(|r| r.tag_name.clone());

    Ok(releases
        .iter()
        .filter(|r| channel.is_none_or(|c| r.channel() == c))
        .map(|r| ServerVersion {
            tag: r.tag_name.clone(),
            channel: r.channel(),
            latest: latest_tag.as_deref() == Some(r.tag_name.as_str()),
            built_at: r.built_at().map(str::to_string),
            commit: r.commit().map(str::to_string),
            url: r.html_url.clone(),
        })
        .collect())
}

impl ServerVersion {
    pub fn channel_label(&self) -> String {
        if self.latest {
            format!("{} (latest)", self.channel.label())
        } else {
            self.channel.label().to_string()
        }
    }

    /// Build date formatted as `YYYY-MM-DD HH:MM` (UTC).
    pub fn built_at_display(&self) -> String {
        match &self.built_at {
            Some(date) if date.len() >= 16 => date[..16].replace('T', " "),
            Some(date) => date.clone(),
            None => "-".to_string(),
        }
    }
}

async fn download_asset(
    http: &Client,
    asset: &ReleaseAsset,
    dest: &Path,
    executable: bool,
) -> Result<()> {
    let expected = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
        .with_context(|| {
            format!(
                "GitHub did not report a SHA-256 checksum for '{}', refusing to download an unverified binary",
                asset.name
            )
        })?;

    let resp = http
        .get(&asset.browser_download_url)
        .send()
        .await
        .context("Failed to connect to GitHub")?;
    if !resp.status().is_success() {
        bail!(
            "Failed to download '{}' ({})",
            asset.browser_download_url,
            resp.status()
        );
    }

    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create directory '{}'", parent.display()))?;
    }

    let temp_path = dest.with_extension("tmp.download");
    let pb = download_progress_bar(resp.content_length());
    let mut file = tokio::fs::File::create(&temp_path)
        .await
        .with_context(|| format!("Failed to create temporary file: {}", temp_path.display()))?;
    let mut hasher = Sha256::new();
    let mut stream = resp.bytes_stream();
    let mut downloaded: u64 = 0;

    let written: Result<()> = async {
        while let Some(item) = stream.next().await {
            let chunk = item.context("Error while downloading file stream")?;
            hasher.update(&chunk);
            file.write_all(&chunk)
                .await
                .context("Error writing chunk to file")?;
            downloaded += chunk.len() as u64;
            pb.set_position(downloaded);
        }
        file.flush().await.context("Failed to flush file")
    }
    .await;
    drop(file);
    pb.finish_and_clear();

    let actual = to_hex(&hasher.finalize());
    if let Err(err) = written {
        let _ = fs::remove_file(&temp_path);
        return Err(err);
    }
    if !actual.eq_ignore_ascii_case(expected) {
        let _ = fs::remove_file(&temp_path);
        bail!(
            "Checksum mismatch for '{}': expected {expected}, got {actual}",
            asset.name
        );
    }

    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        if let Err(err) = fs::set_permissions(&temp_path, fs::Permissions::from_mode(0o755)) {
            let _ = fs::remove_file(&temp_path);
            return Err(err).context("Failed to mark the downloaded binary as executable");
        }
    }
    #[cfg(not(unix))]
    let _ = executable;

    if let Err(err) = fs::rename(&temp_path, dest) {
        let _ = fs::remove_file(&temp_path);
        return Err(err)
            .with_context(|| format!("Failed to move downloaded file to '{}'", dest.display()));
    }

    Ok(())
}

/// Resolves `latest`/`stable`, `nightly`, `canary`, an exact tag or a version prefix to a release.
async fn resolve_release(http: &Client, version: &str) -> Result<Release> {
    let version = version.trim();
    let url = match version.to_ascii_lowercase().as_str() {
        "latest" | "stable" => Some(format!("{GITHUB_API}/repos/{REPO}/releases/latest")),
        tag @ ("nightly" | "canary") => {
            Some(format!("{GITHUB_API}/repos/{REPO}/releases/tags/{tag}"))
        }
        _ => None,
    };
    if let Some(url) = url {
        return send_api(http.get(&url))
            .await?
            .json()
            .await
            .context("Failed to parse GitHub release response");
    }

    let releases = fetch_all_releases(http).await?;
    let tags: Vec<&str> = releases.iter().map(|r| r.tag_name.as_str()).collect();
    let tag = match_version(&tags, version)
        .with_context(|| {
            format!(
                "No Pumpkin release matches '{version}'. Run 'ppm server versions' to see the available ones."
            )
        })?
        .to_string();

    let release = releases
        .into_iter()
        .find(|r| r.tag_name == tag)
        .expect("matched tag comes from the release list");
    if !release.tag_name.eq_ignore_ascii_case(version) {
        ui::info(format!(
            "Resolved '{}' to Pumpkin {}",
            version,
            release.tag_name.bright_green()
        ));
    }
    Ok(release)
}

/// Picks the release matching `version`: an exact tag first, otherwise the newest tag that starts
/// with it at a version boundary (`0.2` matches `0.2.0+26.3-26.51` but not `0.20.0`).
fn match_version<'a>(tags: &[&'a str], version: &str) -> Option<&'a str> {
    let version = version.strip_prefix('v').unwrap_or(version);
    if let Some(tag) = tags.iter().find(|t| t.eq_ignore_ascii_case(version)) {
        return Some(tag);
    }

    tags.iter().copied().find(|tag| {
        tag.strip_prefix(version)
            .and_then(|rest| rest.chars().next())
            .is_some_and(|next| matches!(next, '.' | '+' | '-'))
    })
}

async fn fetch_all_releases(http: &Client) -> Result<Vec<Release>> {
    let mut releases = Vec::new();
    for page in 1..=MAX_RELEASE_PAGES {
        let url = format!("{GITHUB_API}/repos/{REPO}/releases?per_page=100&page={page}");
        let batch: Vec<Release> = send_api(http.get(&url))
            .await?
            .json()
            .await
            .context("Failed to parse GitHub releases response")?;
        let last_page = batch.len() < 100;
        releases.extend(batch.into_iter().filter(|r| !r.draft));
        if last_page {
            break;
        }
    }
    Ok(releases)
}

fn http_client() -> Result<Client> {
    Client::builder()
        .user_agent(format!(
            "ppm/{} (Pumpkin Package Manager)",
            env!("CARGO_PKG_VERSION")
        ))
        .connect_timeout(Duration::from_secs(30))
        .read_timeout(Duration::from_secs(60))
        .build()
        .context("Failed to initialize HTTP client")
}

/// Sends a GitHub API request, authenticating with `GITHUB_TOKEN` when it is set.
async fn send_api(request: RequestBuilder) -> Result<reqwest::Response> {
    let request = match env::var("GITHUB_TOKEN") {
        Ok(token) if !token.trim().is_empty() => request.bearer_auth(token.trim()),
        _ => request,
    };

    let resp = request
        .send()
        .await
        .context("Failed to connect to the GitHub API")?;

    match resp.status() {
        status if status.is_success() => Ok(resp),
        StatusCode::FORBIDDEN | StatusCode::TOO_MANY_REQUESTS => bail!(
            "GitHub API rate limit reached ({}). Try again later or set GITHUB_TOKEN to raise the limit.",
            resp.status()
        ),
        StatusCode::NOT_FOUND => bail!("Release not found on https://github.com/{REPO}/releases"),
        status => {
            let text = resp.text().await.unwrap_or_default();
            bail!("GitHub API error ({status}): {text}")
        }
    }
}

fn host_os() -> Result<TargetOs> {
    Ok(match env::consts::OS {
        "linux" => TargetOs::Linux,
        "macos" => TargetOs::Macos,
        "windows" => TargetOs::Windows,
        "android" => TargetOs::Android,
        other => bail!("Pumpkin has no builds for '{other}'. Pick one with '--os'."),
    })
}

fn host_arch() -> Result<TargetArch> {
    Ok(match env::consts::ARCH {
        "x86_64" => TargetArch::X64,
        "aarch64" => TargetArch::Arm64,
        other => bail!("Pumpkin has no builds for '{other}'. Pick one with '--arch'."),
    })
}

fn host_is_musl() -> bool {
    cfg!(target_env = "musl") || Path::new("/etc/alpine-release").exists()
}

/// Name of the Pumpkin release asset for the given platform.
fn asset_name(os: TargetOs, arch: TargetArch, musl: bool) -> Result<String> {
    let arch_name = match arch {
        TargetArch::X64 => "X64",
        TargetArch::Arm64 => "ARM64",
    };
    Ok(match os {
        TargetOs::Linux if musl => format!("pumpkin-{arch_name}-Linux-musl"),
        TargetOs::Linux => format!("pumpkin-{arch_name}-Linux"),
        TargetOs::Macos => format!("pumpkin-{arch_name}-macOS"),
        TargetOs::Windows => format!("pumpkin-{arch_name}-Windows.exe"),
        TargetOs::Android if arch == TargetArch::Arm64 => "pumpkin-aarch64-android".to_string(),
        TargetOs::Android => bail!("Pumpkin only publishes ARM64 builds for Android."),
    })
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAGS: &[&str] = &[
        "canary",
        "nightly",
        "0.2.0+26.3-26.51",
        "0.1.0-dev+26.2-26.45",
    ];

    #[test]
    fn matches_exact_tag() {
        assert_eq!(
            match_version(TAGS, "0.2.0+26.3-26.51"),
            Some("0.2.0+26.3-26.51")
        );
        assert_eq!(
            match_version(TAGS, "v0.2.0+26.3-26.51"),
            Some("0.2.0+26.3-26.51")
        );
    }

    #[test]
    fn matches_version_prefix() {
        assert_eq!(match_version(TAGS, "0.2.0"), Some("0.2.0+26.3-26.51"));
        assert_eq!(match_version(TAGS, "0.2"), Some("0.2.0+26.3-26.51"));
        assert_eq!(match_version(TAGS, "0.1.0"), Some("0.1.0-dev+26.2-26.45"));
        assert_eq!(match_version(TAGS, "0"), Some("0.2.0+26.3-26.51"));
    }

    #[test]
    fn prefix_needs_version_boundary() {
        assert_eq!(match_version(&["0.20.0"], "0.2"), None);
        assert_eq!(match_version(TAGS, "0.3"), None);
    }

    #[test]
    fn builds_asset_names() {
        let name = |os, arch, musl| asset_name(os, arch, musl).unwrap();
        assert_eq!(
            name(TargetOs::Linux, TargetArch::X64, false),
            "pumpkin-X64-Linux"
        );
        assert_eq!(
            name(TargetOs::Linux, TargetArch::Arm64, true),
            "pumpkin-ARM64-Linux-musl"
        );
        assert_eq!(
            name(TargetOs::Macos, TargetArch::Arm64, false),
            "pumpkin-ARM64-macOS"
        );
        assert_eq!(
            name(TargetOs::Windows, TargetArch::X64, false),
            "pumpkin-X64-Windows.exe"
        );
        assert_eq!(
            name(TargetOs::Android, TargetArch::Arm64, false),
            "pumpkin-aarch64-android"
        );
        assert!(asset_name(TargetOs::Android, TargetArch::X64, false).is_err());
    }

    #[test]
    fn reads_rolling_build_commit() {
        let release = Release {
            tag_name: "nightly".into(),
            prerelease: true,
            draft: false,
            html_url: String::new(),
            published_at: Some("2026-03-25T15:30:45Z".into()),
            body: Some("From commit: b57d821\nGenerated on: 2026-10-17 03:59 UTC".into()),
            assets: vec![ReleaseAsset {
                name: "pumpkin-X64-Linux".into(),
                browser_download_url: String::new(),
                digest: None,
                updated_at: Some("2026-10-17T03:59:49Z".into()),
            }],
        };
        assert_eq!(release.channel(), Channel::Nightly);
        assert_eq!(release.commit(), Some("b57d821"));
        assert_eq!(release.built_at(), Some("2026-10-17T03:59:49Z"));
    }
}
