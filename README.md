# Pumpkin Package Manager (`ppm`)

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-2024_edition-orange.svg)](https://www.rust-lang.org)
[![Pumpkin](https://img.shields.io/badge/Pumpkin-Server-ff7518.svg)](https://github.com/Pumpkin-MC/Pumpkin)

**`ppm`** is the official package and plugin manager for the [Pumpkin](https://github.com/Pumpkin-MC/Pumpkin) Minecraft server ecosystem.

It allows server administrators and developers to effortlessly search and download WebAssembly (`.wasm`) plugins from the [Pumpkin Marketplace](https://market.pumpkinmc.org), manage installed plugins directly inside server roots or `plugins/` folders, and scaffold new plugin projects across all supported languages with an interactive TUI wizard.

---

## Installation

### Arch Linux (AUR)

Prebuilt nightly binaries are published to the AUR as [`ppm-bin`](https://aur.archlinux.org/packages/ppm-bin):

```bash
paru -S ppm-bin   # or: yay -S ppm-bin
```

### From Source

Building from source requires Rust 1.88 or later and Cargo.

```bash
git clone https://github.com/Pumpkin-MC/ppm.git
cd ppm
cargo install --locked --path .
```

You can also build the release binary without installing it.

```bash
cargo build --locked --release
# Binary available at target/release/ppm
```

### Updating ppm

`ppm` can update itself to the latest release published on GitHub:

```bash
# Update to the latest stable release
ppm self-update

# Only check whether a newer version is available
ppm self-update --check

# Switch to (or update) the latest nightly build
ppm self-update --nightly

# Reinstall the latest build even if already up to date
ppm self-update --force
```

The downloaded binary is verified against the SHA-256 checksum reported by GitHub before replacing the running executable.

If `ppm` was installed through a package manager (pacman/AUR, apt, rpm, apk, Homebrew, Nix, Snap, Flatpak, Scoop, Chocolatey, winget or `cargo install`), `self-update` refuses to replace it and tells you to update it through that package manager instead. Pass `--break-system-package` to replace it anyway.

---

## Command Reference

### 1. Searching the Marketplace

Search plugins by keyword, name, or author:

```bash
# General search
ppm search AppleSkin

# Filter by category (e.g. Utilities, Fun, Admin Tools, Economy, Chat)
ppm search --category Utilities

# Filter by type (free, paid, adwall)
ppm search --type free

# Output as JSON
ppm search AppleSkin --json
```

### 2. Inspecting Plugin Details

View metadata, versions, author, and description:

```bash
ppm info AppleSkinPumpkin
# You can also query by public ID or database ID:
ppm info z0UPVzl8
```

### 3. Installing Plugins

Download and install a plugin directly:

```bash
# Executed in Pumpkin server root -> installs to ./plugins/
ppm install AppleSkinPumpkin

# Paste entire URL from marketplace
ppm install https://market.pumpkinmc.org/plugin/S1zisQxa

# Install from a direct external download URL (.wasm)
ppm install https://github.com/Pumpkin-MC/example/releases/download/v1.0.0/example.wasm

# Install by author namespace or unique public ID
ppm install alex/economy
ppm install S1zisQxa

# Restore all marketplace plugins recorded in .ppm.lock
ppm install

# Interactive ambiguity resolution:
# If multiple plugins share the same name, ppm interactively prompts
# you to select which one you want (displaying author, version, and downloads).

# Executed directly inside the plugins folder -> installs to ./
ppm install AppleSkinPumpkin

# Install multiple plugins in batch
ppm install AppleSkin Essentials Economy

# Install to custom plugins directory
ppm install AppleSkinPumpkin --plugins-dir /path/to/server/plugins

# Install with custom filename (single plugin)
ppm install AppleSkinPumpkin -o custom_appleskin.wasm

# Force overwrite existing file
ppm install AppleSkinPumpkin --force

# Install paid/private plugin with access token
ppm install PaidPlugin --token <YOUR_TOKEN>
```

#### Deterministic Lockfile (`.ppm.lock`)

When installing plugins from the Pumpkin Marketplace, `ppm` automatically tracks them in a `.ppm.lock` file inside your plugins directory.
- **Unambiguous Tracking:** Records the plugin's exact marketplace `public_id`, author, version, and local file name.
- **Marketplace Only:** Direct URL downloads (`http://` / `https://`) are installed directly and not tracked in the lockfile.
- **One-Command Restore:** Run `ppm install` with no arguments on a new server deployment or CI/CD pipeline to automatically install all plugins from `.ppm.lock`.
- **Automatic Sync:** Running `ppm uninstall <plugin>` cleanly removes the entry from `.ppm.lock`.

### 4. Managing Installed Plugins

List all WebAssembly plugins currently in your plugins directory:

```bash
ppm installed
# or using alias:
ppm ls
```

Remove installed plugin(s):

```bash
ppm uninstall AppleSkinPumpkin
# Remove multiple plugins at once:
ppm uninstall AppleSkin Essentials Economy -y
```

Check for available updates:

```bash
# Check all installed plugins for updates (utilizes .ppm.lock for exact IDs)
ppm update --check

# Upgrade a specific plugin
ppm update AppleSkinPumpkin

# Upgrade all installed plugins
ppm update
```

### 5. Creating New Plugins (`ppm new`)

Launch the interactive TUI wizard to scaffold a new plugin:

```bash
ppm new
```

The wizard prompts for:
1. **Plugin Name**
2. **Author Name** (auto-detected from `git config` when available)
3. **Description**
4. **Target Language** (Rust, Python, C#, C, Go, Kotlin, D, Zig, TypeScript)
5. **Sample Features** (Custom command handler, Player join event listener)

#### Non-Interactive / Scriptable Creation

You can also pass arguments directly to skip interactive prompts:

```bash
# Rust
ppm new my-plugin --lang rust -y

# Python
ppm new my-plugin --lang py -y

# C#
ppm new my-plugin --lang cs -y

# C
ppm new my-plugin --lang c -y

# Go
ppm new my-plugin --lang go -y

# Kotlin
ppm new my-plugin --lang kt -y

# D
ppm new my-plugin --lang d -y

# Zig
ppm new my-plugin --lang zig -y

# TypeScript
ppm new my-plugin --lang ts -y
```

### 6. Downloading the Pumpkin Server (`ppm server`)

Download a Pumpkin server binary from the official GitHub releases. By default `ppm` picks the latest stable build for the current OS and architecture and saves it as `./pumpkin`:

```bash
# Latest stable build for this machine
ppm server download

# Latest nightly (optimized daily build) or canary (built from every commit on master)
ppm server download -v nightly
ppm server download -v canary

# A specific version (exact tag or prefix, the newest match wins)
ppm server download -v 0.2.0
ppm server download -v 0.2.0+26.3-26.51

# Another platform (os: linux, macos, windows, android / arch: x64, arm64)
ppm server download --os windows --arch arm64
ppm server download --os linux --arch x64 --musl

# Custom output file or directory, overwrite without asking
ppm server download -o /srv/pumpkin/ -f
```

Every download is verified against the SHA-256 checksum reported by GitHub. Set `GITHUB_TOKEN` if you hit the GitHub API rate limit.

List the available versions (10 per page, newest first):

```bash
ppm server versions
ppm server versions --stable
ppm server versions --canary
ppm server versions --nightly
ppm server versions --page 2
ppm server versions --limit 20 --json
```

### 7. Automatic Shell Completions

Shell completions for **Bash**, **Zsh**, and **Fish** are **automatically installed and configured by default** whenever `ppm` runs or when you run `ppm self-install`. No manual commands or completion flags are required!

Completions are automatically placed into:
- **Bash:** `~/.local/share/bash-completion/completions/ppm` (and sourced via `~/.bashrc`)
- **Zsh:** `~/.zfunc/_ppm` (and loaded via `~/.zshrc`)
- **Fish:** `~/.config/fish/completions/ppm.fish` (automatically loaded by Fish)

---

## Configuration & Environment Variables

| Variable | CLI Flag | Default | Description |
|---|---|---|---|
| `PUMPKIN_MARKET_URL` | `--market-url <URL>` | `https://market.pumpkinmc.org` | Pumpkin Marketplace API base URL |
| `PUMPKIN_PLUGINS_DIR` | `--plugins-dir <DIR>` | Auto-detected | Directory where plugins are installed (auto-resolves server root vs plugins dir) |
| `PPM_TOKEN` | `--token <TOKEN>` | `None` | Authentication token for private/paid plugins |
| `GITHUB_TOKEN` | - | `None` | Optional GitHub token used by `ppm self-update` and `ppm server` to raise the API rate limit |
| `PPM_LOCALE` / `PPM_LANG` | `--locale <LOCALE>` | Auto-detected | Display language, including help and argument errors |
| `PPM_LOCALES_DIR` | - | Unset | Trusted directory of additional or customized JSON translations |

### Internationalization (i18n)

Use `ppm --locale zh_TW --help` to change the language for one invocation. The help text lists all available locales. Hyphens, underscores, case, and POSIX encodings are accepted, so `zh-CN` and `zh_CN.UTF-8` select the same catalog.

The locale also applies to nested help (`ppm --locale zh_CN server download --help`) and completion descriptions (`ppm --locale zh_TW completions fish`). The `completions` command writes the script to standard output without installing it. JSON keys and channel values from `ppm server versions --json` stay the same across locales.

ppm tries `--locale`, `PPM_LOCALE`, `PPM_LANG`, the colon-separated `LANGUAGE` list, `LC_ALL`, `LC_MESSAGES`, `LANG`, and the native OS preferences in order. If the effective POSIX locale is `C` or `POSIX`, only the explicit ppm overrides take precedence over English. The fallback language is `en_US`.

#### Add or override translations without rebuilding

Point `PPM_LOCALES_DIR` at a directory you trust. For example, save the following as `my-locales/fr_FR.json`.

```json
{
    "cli.long_about": "Gestionnaire de plugins pour Pumpkin",
    "cli.arg.locale": "Langues disponibles : {locales}"
}
```

```sh
PPM_LOCALES_DIR="$PWD/my-locales" ppm --locale fr-FR --help
```

ppm reads the selected file once per invocation. A partial file inherits missing messages from the closest bundled locale, or English for a new language. To change a single built-in translation, use the same file name, such as `zh_CN.json`. Without `PPM_LOCALES_DIR`, ppm uses only the catalogs inside the executable.

Use a language code with an optional script and region, such as `ja`, `pt_BR`, or `sr_Latn_RS`. Keep files within 1 MiB. Use keys from [en_US.json](locales/en_US.json) and preserve named placeholders such as `{name}`. Write `{{` and `}}` for literal braces. Invalid JSON, duplicate or unknown keys, empty messages, and invalid placeholders cause ppm to ignore the file and print a diagnostic to stderr. Avoid two names for the same locale, such as `fr_FR.json` and `fr-FR.json`.

#### Bundle translations in the executable

Copy [locales/en_US.json](locales/en_US.json) to `locales/<locale>.json`, translate every value, and run `cargo build --locked`. The build discovers all catalogs, checks that keys and placeholders match the English catalog, and embeds the messages. Adding a language requires no Rust changes.

---

## License

This project is licensed under the **GNU General Public License v3.0** (GPL-3.0-or-later) - see the [LICENSE](LICENSE) file for details.
