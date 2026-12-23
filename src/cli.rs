// Copyright (C) 2026 Pumpkin-MC Contributors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

use std::path::{Path, PathBuf};

use clap::{Args, Parser, Subcommand};

use crate::server::{TargetArch, TargetOs};

#[derive(Parser, Debug)]
#[command(
    name = "ppm",
    author = "Alexander Medvedev <lilalexmed@proton.me> & Pumpkin-MC Contributors",
    version,
    about = "Pumpkin Package Manager - Discover, download, and scaffold plugins for Pumpkin Minecraft server",
    long_about = "ppm is the official CLI tool and package manager for Pumpkin Minecraft server plugins.\n\
                  It allows searching and downloading WASM plugins from the Pumpkin Marketplace,\n\
                  managing locally installed plugins, and bootstrapping new plugins in Rust, Python, C#, C, Go, Kotlin, D, Zig, or TypeScript."
)]
pub struct Cli {
    /// Pumpkin Marketplace API base URL
    #[arg(
        long,
        global = true,
        env = "PUMPKIN_MARKET_URL",
        default_value = "https://market.pumpkinmc.org"
    )]
    pub market_url: String,

    /// Directory where plugins are installed (auto-detected if inside server root or plugins folder)
    #[arg(long, global = true, env = "PUMPKIN_PLUGINS_DIR")]
    pub plugins_dir: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Commands,
}

impl Cli {
    /// Resolves the effective plugins directory.
    ///
    /// - If explicitly set via CLI or `PUMPKIN_PLUGINS_DIR`, uses that value.
    /// - If executed inside a `plugins/` directory, uses `.` (the current directory).
    /// - If executed inside a Pumpkin server root (with `pumpkin.toml` or `plugins/`), uses `./plugins`.
    /// - Otherwise defaults to `./plugins`.
    pub fn resolved_plugins_dir(&self) -> PathBuf {
        resolve_plugins_dir(self.plugins_dir.as_deref())
    }
}

/// Automatically resolves the target plugins directory based on current working directory context.
pub fn resolve_plugins_dir(explicit: Option<&Path>) -> PathBuf {
    if let Some(dir) = explicit {
        return dir.to_path_buf();
    }

    if let Ok(env_dir) = std::env::var("PUMPKIN_PLUGINS_DIR")
        && !env_dir.trim().is_empty()
    {
        return PathBuf::from(env_dir);
    }

    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    // Check if we are directly inside the plugins directory
    let is_plugins_dir_name = cwd
        .file_name()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("plugins"))
        .unwrap_or(false);

    let parent_is_pumpkin_root = cwd
        .parent()
        .map(|p| p.join("pumpkin.toml").exists())
        .unwrap_or(false);

    if is_plugins_dir_name || parent_is_pumpkin_root {
        // We are already inside the plugins folder
        return PathBuf::from(".");
    }

    // Check if we are in pumpkin root directory
    if cwd.join("pumpkin.toml").exists() || cwd.join("plugins").is_dir() {
        return PathBuf::from("./plugins");
    }

    // Default fallback
    PathBuf::from("./plugins")
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Search plugins on the Pumpkin Marketplace
    #[command(visible_alias = "find")]
    Search(SearchArgs),

    /// View detailed information about a plugin
    #[command(visible_alias = "show")]
    Info(InfoArgs),

    /// Download and install a plugin (.wasm) into the plugins directory
    #[command(visible_alias = "add", visible_alias = "get")]
    Install(InstallArgs),

    /// Remove an installed plugin from the plugins directory
    #[command(visible_alias = "remove", visible_alias = "rm")]
    Uninstall(UninstallArgs),

    /// List plugins currently installed in the local plugins directory
    #[command(visible_alias = "list-installed", visible_alias = "ls")]
    Installed(InstalledArgs),

    /// Update installed plugin(s) to the latest version from the marketplace
    #[command(visible_alias = "upgrade")]
    Update(UpdateArgs),

    /// Scaffold a new plugin project template (interactive TUI or flag-driven)
    #[command(visible_alias = "init", visible_alias = "create")]
    New(NewArgs),

    /// Download Pumpkin server builds and list available versions
    Server(ServerArgs),

    /// Install ppm into your user/system PATH (~/.local/bin)
    #[command(visible_alias = "setup")]
    SelfInstall(SelfInstallArgs),

    /// Update ppm itself to the latest release published on GitHub
    SelfUpdate(SelfUpdateArgs),

    /// Print the shell completion script for the given shell to stdout
    Completions(CompletionsArgs),
}

#[derive(Args, Debug)]
pub struct SearchArgs {
    /// Search query (plugin name, keyword, or author)
    pub query: String,

    /// Filter by category (e.g., Utilities, Fun, Admin Tools, Economy)
    #[arg(short, long)]
    pub category: Option<String>,

    /// Filter by plugin type (free, paid, adwall)
    #[arg(short = 't', long = "type")]
    pub type_: Option<String>,

    /// Maximum number of plugins to return
    #[arg(short, long, default_value_t = 20)]
    pub limit: i64,

    /// Page number (starting at 1)
    #[arg(short, long, default_value_t = 1)]
    pub page: i64,

    /// Output results in JSON format
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct InfoArgs {
    /// Plugin name, database ID, public ID, author/plugin, or marketplace URL
    pub plugin: String,

    /// Output plugin details as JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct InstallArgs {
    /// Plugin name(s), database ID(s), public ID(s), author/plugin, marketplace URL(s), or direct .wasm URL(s).
    /// If omitted, restores all marketplace plugins from .ppm.lock
    #[arg(num_args = 0..)]
    pub plugins: Vec<String>,

    /// Custom output file name or path (only valid when installing a single plugin)
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Overwrite existing plugin file if already present
    #[arg(short, long)]
    pub force: bool,

    /// Account access token for paid or private marketplace plugins
    #[arg(long, env = "PPM_TOKEN")]
    pub token: Option<String>,
}

#[derive(Args, Debug)]
pub struct UninstallArgs {
    /// Plugin name(s), filename(s), ID(s), or marketplace URL(s) to remove
    #[arg(required = true, num_args = 1..)]
    pub plugins: Vec<String>,

    /// Skip confirmation prompt
    #[arg(short, long)]
    pub yes: bool,
}

#[derive(Args, Debug)]
pub struct InstalledArgs {
    /// Output installed plugins as JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct UpdateArgs {
    /// Specific plugin name or ID to update (updates all installed plugins if omitted)
    pub plugin: Option<String>,

    /// Only check for updates without downloading
    #[arg(short = 'c', long = "check")]
    pub check: bool,

    /// Account access token for paid plugins
    #[arg(long, env = "PPM_TOKEN")]
    pub token: Option<String>,
}

#[derive(Args, Debug)]
pub struct NewArgs {
    /// Plugin name (e.g. my-plugin)
    pub name: Option<String>,

    /// Programming language: rust, python (py), csharp (cs), c, go, kotlin (kt), d, zig, typescript (ts)
    #[arg(short, long)]
    pub lang: Option<String>,

    /// Author name
    #[arg(short, long)]
    pub author: Option<String>,

    /// Description of the plugin
    #[arg(long)]
    pub description: Option<String>,

    /// Target directory to generate the project in
    #[arg(short = 'd', long = "dir")]
    pub dir: Option<PathBuf>,

    /// Do not prompt interactively; use defaults for unspecified options
    #[arg(short = 'y', long = "non-interactive")]
    pub non_interactive: bool,
}

#[derive(Args, Debug)]
pub struct ServerArgs {
    #[command(subcommand)]
    pub command: ServerCommand,
}

#[derive(Subcommand, Debug)]
pub enum ServerCommand {
    /// Download a Pumpkin server binary (latest stable build for this platform by default)
    #[command(visible_alias = "get")]
    Download(ServerDownloadArgs),

    /// List available Pumpkin versions, newest first
    #[command(visible_alias = "ls")]
    Versions(ServerVersionsArgs),
}

#[derive(Args, Debug)]
pub struct ServerDownloadArgs {
    /// Version to download: latest, nightly, canary, an exact tag or a version prefix (e.g. 0.2.0)
    #[arg(short = 'v', long = "version", default_value = "latest")]
    pub version: String,

    /// Target operating system (defaults to the current one)
    #[arg(long, value_enum)]
    pub os: Option<TargetOs>,

    /// Target CPU architecture (defaults to the current one)
    #[arg(long, value_enum)]
    pub arch: Option<TargetArch>,

    /// Download the statically linked musl build (Linux only, auto-detected on Alpine unless --os is given)
    #[arg(long)]
    pub musl: bool,

    /// Output file or directory (defaults to ./pumpkin)
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Overwrite the output file without asking
    #[arg(short, long)]
    pub force: bool,
}

#[derive(Args, Debug)]
#[command(group = clap::ArgGroup::new("channel").args(["stable", "canary", "nightly"]))]
pub struct ServerVersionsArgs {
    /// Only show stable releases
    #[arg(long)]
    pub stable: bool,

    /// Only show canary builds (built from every commit on master)
    #[arg(long)]
    pub canary: bool,

    /// Only show nightly builds (optimized daily build)
    #[arg(long)]
    pub nightly: bool,

    /// Page number (starting at 1)
    #[arg(short, long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..))]
    pub page: u32,

    /// Number of versions per page
    #[arg(short, long, default_value_t = 10, value_parser = clap::value_parser!(u32).range(1..))]
    pub limit: u32,

    /// Output versions as JSON
    #[arg(long)]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct SelfInstallArgs {
    /// Custom target directory (defaults to ~/.local/bin)
    #[arg(short, long)]
    pub dir: Option<PathBuf>,

    /// Force overwrite existing binary if already present
    #[arg(short, long)]
    pub force: bool,
}

#[derive(Args, Debug)]
pub struct SelfUpdateArgs {
    /// Update to the latest nightly build instead of the latest stable release
    #[arg(long)]
    pub nightly: bool,

    /// Only check whether a newer version is available
    #[arg(short = 'c', long = "check", conflicts_with = "force")]
    pub check: bool,

    /// Reinstall the latest build even if already up to date
    #[arg(short, long)]
    pub force: bool,

    /// Replace ppm even if it was installed by a package manager (pacman, apt, Homebrew, ...)
    #[arg(long, alias = "break-system-packages")]
    pub break_system_package: bool,
}

#[derive(Args, Debug)]
pub struct CompletionsArgs {
    /// Target shell
    pub shell: clap_complete::Shell,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_plugins_dir_explicit() {
        let explicit = Path::new("/custom/plugins/path");
        let resolved = resolve_plugins_dir(Some(explicit));
        assert_eq!(resolved, PathBuf::from("/custom/plugins/path"));
    }
}
