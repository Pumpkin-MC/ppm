// Copyright (C) 2026 Pumpkin-MC Contributors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! File and template rules shared by build.rs and the CLI.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, ensure};
use serde::de::{self, Deserializer, MapAccess, Visitor};

pub const DEFAULT: &str = "en_US";
const MAX_FILE_SIZE: u64 = 1024 * 1024;

pub type Messages = BTreeMap<String, String>;

/// Normalize file names so e.g. pt-br.json and pt_BR.json cannot compete.
pub fn locale_code(stem: &str) -> Option<String> {
    let mut parts = stem.split(['-', '_']);
    let language = parts.next()?;
    let letters = |s: &str| s.bytes().all(|c| c.is_ascii_alphabetic());
    if !(2..=8).contains(&language.len())
        || !letters(language)
        || language.eq_ignore_ascii_case("posix")
    {
        return None;
    }
    let mut code = language.to_ascii_lowercase();
    let mut region = false;
    let mut script = false;
    for part in parts {
        code.push('_');
        match part.len() {
            4 if !region && !script && letters(part) => {
                script = true;
                code.push_str(&part[..1].to_ascii_uppercase());
                code.push_str(&part[1..].to_ascii_lowercase());
            }
            2 if !region && letters(part) => {
                region = true;
                code.push_str(&part.to_ascii_uppercase());
            }
            3 if !region && part.bytes().all(|c| c.is_ascii_digit()) => {
                region = true;
                code.push_str(part);
            }
            _ => return None,
        }
    }
    Some(code)
}

/// Bundled catalogs fail the build on naming errors. At runtime, report and
/// skip just the invalid or ambiguous codes, independent of directory order.
pub fn discover(
    dir: &Path,
    mut report: impl FnMut(anyhow::Error) -> Result<()>,
) -> Result<BTreeMap<String, PathBuf>> {
    let mut files = BTreeMap::new();
    let mut duplicates = BTreeSet::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_none_or(|ext| ext != "json") || !entry.file_type()?.is_file() {
            continue;
        }
        let Some(code) = path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(locale_code)
        else {
            report(anyhow!("invalid locale filename {}", path.display()))?;
            continue;
        };
        if files.insert(code.clone(), path).is_some() {
            report(anyhow!("duplicate locale {code}"))?;
            duplicates.insert(code);
        }
    }
    for code in duplicates {
        files.remove(&code);
    }
    Ok(files)
}

pub fn load(path: &Path) -> Result<Messages> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_FILE_SIZE + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_FILE_SIZE,
        "catalog exceeds {MAX_FILE_SIZE} bytes"
    );
    let mut json = serde_json::Deserializer::from_slice(&bytes);
    let messages = json.deserialize_map(CatalogVisitor)?;
    json.end()?;
    ensure!(!messages.is_empty(), "empty catalog");
    Ok(messages)
}

// Deserializing straight into a map would silently overwrite duplicate keys.
struct CatalogVisitor;

impl<'de> Visitor<'de> for CatalogVisitor {
    type Value = Messages;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a JSON object mapping message keys to strings")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Messages, M::Error> {
        let mut messages = Messages::new();
        while let Some((key, value)) = map.next_entry::<String, String>()? {
            if key.trim().is_empty() || value.trim().is_empty() {
                return Err(de::Error::custom(format!(
                    "empty key or message for '{key}'"
                )));
            }
            if messages.contains_key(&key) {
                return Err(de::Error::custom(format!("duplicate key '{key}'")));
            }
            messages.insert(key, value);
        }
        Ok(messages)
    }
}

pub enum Part<'a> {
    Text(&'a str),
    Placeholder(&'a str),
    Invalid(&'a str),
}

/// Split before substitution so arguments containing braces stay literal.
pub fn parts(mut text: &str) -> impl Iterator<Item = Part<'_>> {
    std::iter::from_fn(move || {
        if text.is_empty() {
            return None;
        }
        let (part, len) = match text.find(['{', '}']) {
            Some(0) if text.starts_with("{{") || text.starts_with("}}") => {
                (Part::Text(&text[..1]), 2)
            }
            Some(0) if text.starts_with('{') => {
                let Some(end) = text.find('}') else {
                    return Some(Part::Invalid(std::mem::take(&mut text)));
                };
                let name = &text[1..end];
                if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    (Part::Invalid(&text[..=end]), end + 1)
                } else {
                    (Part::Placeholder(name), end + 1)
                }
            }
            Some(0) => (Part::Invalid(&text[..1]), 1),
            offset => {
                let len = offset.unwrap_or(text.len());
                (Part::Text(&text[..len]), len)
            }
        };
        text = &text[len..];
        Some(part)
    })
}

fn placeholders(text: &str) -> Result<BTreeSet<&str>> {
    let mut names = BTreeSet::new();
    for part in parts(text) {
        match part {
            Part::Text(value) => ensure!(
                !value
                    .chars()
                    .any(|c| c.is_control() && !matches!(c, '\n' | '\t')),
                "unexpected control character"
            ),
            Part::Placeholder(name) => {
                names.insert(name);
            }
            Part::Invalid(raw) => anyhow::bail!("invalid placeholder or unescaped brace: {raw:?}"),
        }
    }
    Ok(names)
}

pub fn validate(key: &str, message: &str, reference: &str) -> Result<()> {
    let actual = placeholders(message).with_context(|| format!("invalid message '{key}'"))?;
    let expected = placeholders(reference)?;
    ensure!(
        actual == expected,
        "placeholders for '{key}': expected {expected:?}, got {actual:?}"
    );
    Ok(())
}
