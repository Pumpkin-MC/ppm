// Copyright (C) 2026 Pumpkin-MC Contributors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

use std::collections::BTreeMap;
use std::env;
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, ensure};

#[path = "src/i18n/catalog.rs"]
mod catalog;

fn main() -> Result<()> {
    embed_commit();
    println!("cargo:rerun-if-changed=src/i18n/catalog.rs");
    println!("cargo:rerun-if-changed=locales");
    let files = catalog::discover(Path::new("locales"), Err)?;
    let mut catalogs = BTreeMap::new();
    for (code, path) in files {
        let messages = catalog::load(&path).with_context(|| path.display().to_string())?;
        catalogs.insert(code, messages);
    }
    let reference = catalogs
        .get(catalog::DEFAULT)
        .context("missing locales/en_US.json")?;

    // One shared key order lets tr! resolve literals at compile time. Only the
    // messages vary between locales, including partial overrides at runtime.
    // Some keys (e.g. executable permissions) only have callers on Unix.
    let mut output = String::from(
        "#[cfg_attr(all(test, unix), deny(unused_macro_rules))]\nmacro_rules! message_index {\n",
    );
    for (i, key) in reference.keys().enumerate() {
        writeln!(output, "    ({key:?}) => {{ {i}usize }};")?;
    }
    writeln!(output, "}}\npub(crate) use message_index;")?;
    let keys: Vec<_> = reference.keys().collect();
    let codes: Vec<_> = catalogs.keys().collect();
    writeln!(output, "const KEYS: &[&str] = &{keys:?};")?;
    writeln!(output, "const CODES: &[&str] = &{codes:?};")?;
    writeln!(output, "const BUNDLED: &[&[&str]] = &[")?;
    for (code, messages) in &catalogs {
        for (key, message) in messages {
            let original = reference
                .get(key)
                .with_context(|| format!("locale {code}: unknown key '{key}'"))?;
            catalog::validate(key, message, original).with_context(|| format!("locale {code}"))?;
        }
        for key in reference.keys() {
            ensure!(
                messages.contains_key(key),
                "locale {code}: missing key '{key}'"
            );
        }
        let values: Vec<_> = messages.values().collect();
        writeln!(output, "    &{values:?},")?;
    }
    writeln!(output, "];")?;
    fs::write(
        Path::new(&env::var_os("OUT_DIR").context("missing OUT_DIR")?).join("locales.rs"),
        output,
    )?;
    Ok(())
}

/// Embeds the git commit the binary is built from as `PPM_GIT_COMMIT` (empty when unavailable).
fn embed_commit() {
    let commit = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|sha| sha.trim().to_string())
        .unwrap_or_default();

    println!("cargo:rustc-env=PPM_GIT_COMMIT={commit}");
    println!("cargo:rerun-if-changed=build.rs");

    // A fresh clone keeps branch refs in packed-refs, so the heads directory is watched too.
    for path in [".git/HEAD", ".git/packed-refs", ".git/refs/heads"] {
        if Path::new(path).exists() {
            println!("cargo:rerun-if-changed={path}");
        }
    }
}
