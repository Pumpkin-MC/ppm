// Copyright (C) 2026 Pumpkin-MC Contributors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! Bundled translations with optional per-invocation JSON overrides.

mod catalog;
mod locale;

use std::env;
use std::fmt::{Display, Write};
use std::path::Path;
use std::sync::OnceLock;

use anyhow::{Context, Result};
use catalog::{DEFAULT, Part};

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

struct Translator {
    locales: String,
    bundled: &'static [&'static str],
    overrides: Vec<Option<String>>,
}

impl Translator {
    fn load(preferred: Option<&str>, dir: Option<&Path>) -> Self {
        let files = dir
            .map(|path| {
                catalog::discover(path, |error| {
                    eprintln!("ppm: {error}");
                    Ok(())
                })
                .unwrap_or_else(|error| {
                    eprintln!("ppm: {}: {error:#}", path.display());
                    Default::default()
                })
            })
            .unwrap_or_default();

        let mut available = CODES.to_vec();
        if !files.is_empty() {
            available.extend(files.keys().map(String::as_str));
            available.sort_unstable();
            available.dedup();
        }

        let selected = locale::resolve(preferred, &available);
        let index = CODES.binary_search(&selected).unwrap_or_else(|_| {
            let base = locale::best_match(selected, CODES).unwrap_or(DEFAULT);
            CODES
                .binary_search(&base)
                .expect("build.rs requires the default catalog")
        });
        let mut translator = Self {
            locales: available.join(", "),
            bundled: BUNDLED[index],
            overrides: Vec::new(),
        };
        if let Some(path) = files.get(selected)
            && let Err(error) = translator.load_overrides(path)
        {
            eprintln!("ppm: {}: {error:#}", path.display());
        }
        translator
    }

    fn load_overrides(&mut self, path: &Path) -> Result<()> {
        let mut overrides = vec![None; KEYS.len()];
        for (key, message) in catalog::load(path)? {
            let index = KEYS
                .binary_search(&key.as_str())
                .ok()
                .with_context(|| format!("unknown message key '{key}'"))?;
            catalog::validate(&key, &message, self.bundled[index])?;
            overrides[index] = Some(message);
        }
        // Only use the file after every entry has passed validation.
        self.overrides = overrides;
        Ok(())
    }

    fn message(&self, index: usize) -> &str {
        self.overrides
            .get(index)
            .and_then(Option::as_deref)
            .unwrap_or(self.bundled[index])
    }
}

static ACTIVE: OnceLock<Translator> = OnceLock::new();

pub fn init(preferred: Option<&str>) {
    ACTIVE.get_or_init(|| {
        let dir = env::var_os("PPM_LOCALES_DIR").filter(|s| !s.is_empty());
        Translator::load(preferred, dir.as_deref().map(Path::new))
    });
}

fn current() -> &'static Translator {
    ACTIVE.get_or_init(|| Translator::load(Some(DEFAULT), None))
}

pub fn available_locales() -> &'static str {
    &current().locales
}

pub fn translate(index: usize, args: &[(&str, &dyn Display)]) -> String {
    render(current().message(index), args)
}

fn render(template: &str, args: &[(&str, &dyn Display)]) -> String {
    if !template.contains(['{', '}']) {
        return template.to_owned();
    }
    let mut output = String::with_capacity(template.len());
    for part in catalog::parts(template) {
        match part {
            Part::Text(text) | Part::Invalid(text) => output.push_str(text),
            Part::Placeholder(name) => {
                if let Some((_, value)) = args.iter().find(|(key, _)| *key == name) {
                    let _ = write!(output, "{value}");
                } else {
                    let _ = write!(output, "{{{name}}}");
                }
            }
        }
    }
    output
}

/// Resolve a literal key at compile time and borrow the formatting arguments.
#[macro_export]
macro_rules! tr {
    ($key:tt $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::i18n::translate(
            $crate::i18n::message_index!($key),
            &[$((stringify!($name), &$value)),*],
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutions_are_literal_and_escape_braces_once() {
        assert_eq!(
            render(
                "{{{name}}} {error} {other}",
                &[("name", &"{error}"), ("error", &42)]
            ),
            "{{error}} 42 {other}"
        );
        assert_eq!(render("a }} {{b}}", &[]), "a } {b}");
        assert_eq!(render("Hello {name", &[]), "Hello {name");
    }
}
