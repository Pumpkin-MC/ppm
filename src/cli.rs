// Copyright (C) 2026 Pumpkin-MC Contributors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use clap::{Arg, ArgAction, Args, Command, CommandFactory, FromArgMatches, Parser, Subcommand};

use crate::server::{TargetArch, TargetOs};
use crate::tr;

mod i18n_output;

#[derive(Parser, Debug)]
#[command(
    name = "ppm",
    author = "Alexander Medvedev <lilalexmed@proton.me> & Pumpkin-MC Contributors",
    version,
    about = tr!("cli.about"),
    long_about = tr!("cli.long_about")
)]
pub struct Cli {
    #[arg(
        long,
        global = true,
        env = "PUMPKIN_MARKET_URL",
        default_value = "https://market.pumpkinmc.org",
        help = tr!("cli.arg.market_url")
    )]
    pub market_url: String,

    #[arg(long, global = true, env = "PUMPKIN_PLUGINS_DIR", help = tr!("cli.arg.plugins_dir"))]
    pub plugins_dir: Option<PathBuf>,

    #[arg(
        long,
        global = true,
        env = "PPM_LOCALE",
        help = tr!("cli.arg.locale", locales = crate::i18n::available_locales())
    )]
    pub locale: Option<String>,

    #[command(subcommand)]
    pub command: Commands,
}

impl Cli {
    /// Parses CLI arguments, exiting with localized help or error output.
    pub fn parse_localized() -> Self {
        let mut command = i18n_output::mark_descriptions(localized_command());
        match command.try_get_matches_from_mut(std::env::args_os()) {
            Ok(matches) => Self::from_arg_matches(&matches).unwrap_or_else(|e| e.exit()),
            Err(error) => {
                let to_stderr = error.use_stderr();
                let styled = should_style_stream(to_stderr);
                let rendered = i18n_output::render(&error, &command, styled);
                exit_with(&rendered, to_stderr, error.exit_code())
            }
        }
    }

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

/// Pre-scans raw CLI arguments for `--locale <VALUE>` or `--locale=<VALUE>` so that
/// i18n can be initialized before `clap` renders `--help` or validation messages.
pub fn extract_locale_from_args<I, T>(args: I) -> Option<String>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString>,
{
    let mut found = None;
    let mut iter = args.into_iter().skip(1);
    while let Some(arg) = iter.next() {
        let s = arg.into();
        let Some(text) = s.to_str() else {
            continue;
        };
        if text == "--" {
            break;
        }
        if text == "--locale" {
            if let Some(val) = iter.next()
                && let Some(val_str) = val.into().to_str()
            {
                found = Some(val_str.to_string());
            }
        } else if let Some(val) = text.strip_prefix("--locale=") {
            found = Some(val.to_string());
        }
    }
    found
}

/// Clap injects its own flags after derive, so supply translated replacements.
pub fn localized_command() -> Command {
    fn with_help(command: Command, help: &Arg) -> Command {
        command
            .mut_subcommands(|sub| with_help(sub, help))
            .arg(help.clone())
    }

    let help = Arg::new("help")
        .short('h')
        .long("help")
        .action(ArgAction::Help)
        .help(tr!("cli.arg.help"))
        .long_help(tr!("cli.arg.help_long"));
    let version = Arg::new("version")
        .short('V')
        .long("version")
        .action(ArgAction::Version)
        .help(tr!("cli.arg.version"));

    with_help(Cli::command().disable_help_flag(true), &help)
        .disable_version_flag(true)
        .arg(version)
}

/// Decides whether `clap`'s ANSI styling should be emitted on stdout/stderr,
/// honoring `CLICOLOR_FORCE`, `NO_COLOR`, `CLICOLOR`, `TERM=dumb`, and TTY status.
fn should_style_stream(to_stderr: bool) -> bool {
    use std::io::IsTerminal;

    let is_tty = if to_stderr {
        std::io::stderr().is_terminal()
    } else {
        std::io::stdout().is_terminal()
    };

    should_style_with_env(is_tty, |name| std::env::var(name).ok())
}

fn should_style_with_env(is_tty: bool, env_get: impl Fn(&str) -> Option<String>) -> bool {
    if env_get("CLICOLOR_FORCE").is_some_and(|v| !v.is_empty() && v != "0") {
        return true;
    }
    if env_get("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    if env_get("CLICOLOR").as_deref() == Some("0") {
        return false;
    }
    if env_get("TERM").as_deref() == Some("dumb") {
        return false;
    }
    is_tty
}

/// Writes output to the stream `clap` would have used and exits with `code`.
fn exit_with(text: &str, to_stderr: bool, code: i32) -> ! {
    if to_stderr {
        let mut stderr = std::io::stderr();
        let _ = std::io::Write::write_all(&mut stderr, text.as_bytes());
        let _ = std::io::Write::flush(&mut stderr);
    } else {
        let mut stdout = std::io::stdout();
        let _ = std::io::Write::write_all(&mut stdout, text.as_bytes());
        let _ = std::io::Write::flush(&mut stdout);
    }
    std::process::exit(code)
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
    #[command(visible_alias = "find", about = tr!("cli.cmd.search"))]
    Search(SearchArgs),

    #[command(visible_alias = "show", about = tr!("cli.cmd.info"))]
    Info(InfoArgs),

    #[command(visible_alias = "add", visible_alias = "get", about = tr!("cli.cmd.install"))]
    Install(InstallArgs),

    #[command(visible_alias = "remove", visible_alias = "rm", about = tr!("cli.cmd.uninstall"))]
    Uninstall(UninstallArgs),

    #[command(
        visible_alias = "list-installed",
        visible_alias = "ls",
        about = tr!("cli.cmd.installed")
    )]
    Installed(InstalledArgs),

    #[command(visible_alias = "upgrade", about = tr!("cli.cmd.update"))]
    Update(UpdateArgs),

    #[command(visible_alias = "init", visible_alias = "create", about = tr!("cli.cmd.new"))]
    New(NewArgs),

    #[command(about = tr!("cli.cmd.server"))]
    Server(ServerArgs),

    #[command(visible_alias = "setup", about = tr!("cli.cmd.self_install"))]
    SelfInstall(SelfInstallArgs),

    #[command(about = tr!("cli.cmd.self_update"))]
    SelfUpdate(SelfUpdateArgs),

    #[command(about = tr!("cli.cmd.completions"))]
    Completions(CompletionsArgs),
}

#[derive(Args, Debug)]
pub struct SearchArgs {
    #[arg(help = tr!("cli.search.query"))]
    pub query: String,

    #[arg(short, long, help = tr!("cli.search.category"))]
    pub category: Option<String>,

    #[arg(short = 't', long = "type", help = tr!("cli.search.type"))]
    pub type_: Option<String>,

    #[arg(short, long, default_value_t = 20, help = tr!("cli.search.limit"))]
    pub limit: i64,

    #[arg(short, long, default_value_t = 1, help = tr!("cli.search.page"))]
    pub page: i64,

    #[arg(long, help = tr!("cli.search.json"))]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct InfoArgs {
    #[arg(help = tr!("cli.info.plugin"))]
    pub plugin: String,

    #[arg(long, help = tr!("cli.info.json"))]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct InstallArgs {
    #[arg(num_args = 0.., help = tr!("cli.install.plugins"))]
    pub plugins: Vec<String>,

    #[arg(short, long, help = tr!("cli.install.output"))]
    pub output: Option<PathBuf>,

    #[arg(short, long, help = tr!("cli.install.force"))]
    pub force: bool,

    #[arg(long, env = "PPM_TOKEN", hide_env_values = true, help = tr!("cli.install.token"))]
    pub token: Option<String>,
}

#[derive(Args, Debug)]
pub struct UninstallArgs {
    #[arg(required = true, num_args = 1.., help = tr!("cli.uninstall.plugins"))]
    pub plugins: Vec<String>,

    #[arg(short, long, help = tr!("cli.uninstall.yes"))]
    pub yes: bool,
}

#[derive(Args, Debug)]
pub struct InstalledArgs {
    #[arg(long, help = tr!("cli.installed.json"))]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct UpdateArgs {
    #[arg(help = tr!("cli.update.plugin"))]
    pub plugin: Option<String>,

    #[arg(short = 'c', long = "check", help = tr!("cli.update.check"))]
    pub check: bool,

    #[arg(long, env = "PPM_TOKEN", hide_env_values = true, help = tr!("cli.update.token"))]
    pub token: Option<String>,
}

#[derive(Args, Debug)]
pub struct NewArgs {
    #[arg(help = tr!("cli.new.name"))]
    pub name: Option<String>,

    #[arg(short, long, help = tr!("cli.new.lang"))]
    pub lang: Option<String>,

    #[arg(short, long, help = tr!("cli.new.author"))]
    pub author: Option<String>,

    #[arg(long, help = tr!("cli.new.description"))]
    pub description: Option<String>,

    #[arg(short = 'd', long = "dir", help = tr!("cli.new.dir"))]
    pub dir: Option<PathBuf>,

    #[arg(short = 'y', long = "non-interactive", help = tr!("cli.new.non_interactive"))]
    pub non_interactive: bool,
}

#[derive(Args, Debug)]
pub struct ServerArgs {
    #[command(subcommand)]
    pub command: ServerCommand,
}

#[derive(Subcommand, Debug)]
pub enum ServerCommand {
    #[command(visible_alias = "get", about = tr!("cli.server.download"))]
    Download(ServerDownloadArgs),

    #[command(visible_alias = "ls", about = tr!("cli.server.versions"))]
    Versions(ServerVersionsArgs),
}

#[derive(Args, Debug)]
pub struct ServerDownloadArgs {
    #[arg(
        short = 'v',
        long = "version",
        default_value = "latest",
        help = tr!("cli.server.download.version")
    )]
    pub version: String,

    #[arg(long, value_enum, help = tr!("cli.server.download.os"))]
    pub os: Option<TargetOs>,

    #[arg(long, value_enum, help = tr!("cli.server.download.arch"))]
    pub arch: Option<TargetArch>,

    #[arg(long, help = tr!("cli.server.download.musl"))]
    pub musl: bool,

    #[arg(short, long, help = tr!("cli.server.download.output"))]
    pub output: Option<PathBuf>,

    #[arg(short, long, help = tr!("cli.server.download.force"))]
    pub force: bool,
}

#[derive(Args, Debug)]
#[command(group = clap::ArgGroup::new("channel").args(["stable", "canary", "nightly"]))]
pub struct ServerVersionsArgs {
    #[arg(long, help = tr!("cli.server.versions.stable"))]
    pub stable: bool,

    #[arg(long, help = tr!("cli.server.versions.canary"))]
    pub canary: bool,

    #[arg(long, help = tr!("cli.server.versions.nightly"))]
    pub nightly: bool,

    #[arg(
        short,
        long,
        default_value_t = 1,
        value_parser = i18n_output::positive_u32,
        help = tr!("cli.server.versions.page")
    )]
    pub page: u32,

    #[arg(
        short,
        long,
        default_value_t = 10,
        value_parser = i18n_output::positive_u32,
        help = tr!("cli.server.versions.limit")
    )]
    pub limit: u32,

    #[arg(long, help = tr!("cli.server.versions.json"))]
    pub json: bool,
}

#[derive(Args, Debug)]
pub struct SelfInstallArgs {
    #[arg(short, long, help = tr!("cli.self_install.dir"))]
    pub dir: Option<PathBuf>,

    #[arg(short, long, help = tr!("cli.self_install.force"))]
    pub force: bool,
}

#[derive(Args, Debug)]
pub struct SelfUpdateArgs {
    #[arg(long, help = tr!("cli.self_update.nightly"))]
    pub nightly: bool,

    #[arg(
        short = 'c',
        long = "check",
        conflicts_with = "force",
        help = tr!("cli.self_update.check")
    )]
    pub check: bool,

    #[arg(short, long, help = tr!("cli.self_update.force"))]
    pub force: bool,

    #[arg(
        long,
        alias = "break-system-packages",
        help = tr!("cli.self_update.break_system_package")
    )]
    pub break_system_package: bool,
}

#[derive(Args, Debug)]
pub struct CompletionsArgs {
    #[arg(help = tr!("cli.completions.shell"))]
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

    #[test]
    fn test_localized_command_valid() {
        localized_command().debug_assert();
    }

    #[test]
    fn test_extract_locale_from_args() {
        assert_eq!(
            extract_locale_from_args(["ppm", "--locale", "zh_CN", "installed"]),
            Some("zh_CN".into())
        );
        assert_eq!(
            extract_locale_from_args(["ppm", "search", "--locale=zh_TW", "foo"]),
            Some("zh_TW".into())
        );
        assert_eq!(
            extract_locale_from_args(["ppm", "search", "--", "--locale", "zh_CN"]),
            None
        );
        assert_eq!(extract_locale_from_args(["ppm", "installed"]), None);
    }

    #[test]
    fn test_should_style_with_env() {
        assert!(should_style_with_env(true, |_| None));
        assert!(!should_style_with_env(false, |_| None));

        // NO_COLOR disables ANSI even on a terminal (empty NO_COLOR is ignored per spec).
        assert!(!should_style_with_env(true, |k| {
            (k == "NO_COLOR").then(|| "1".into())
        }));
        assert!(should_style_with_env(true, |k| {
            (k == "NO_COLOR").then(String::new)
        }));

        // CLICOLOR=0 and TERM=dumb disable ANSI on a terminal.
        assert!(!should_style_with_env(true, |k| {
            (k == "CLICOLOR").then(|| "0".into())
        }));
        assert!(!should_style_with_env(true, |k| {
            (k == "TERM").then(|| "dumb".into())
        }));

        // CLICOLOR_FORCE forces ANSI even when piped.
        assert!(should_style_with_env(false, |k| {
            (k == "CLICOLOR_FORCE").then(|| "1".into())
        }));
        assert!(!should_style_with_env(false, |k| {
            (k == "CLICOLOR_FORCE").then(|| "0".into())
        }));
    }
}
