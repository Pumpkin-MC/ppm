// Copyright (C) 2026 Pumpkin-MC Contributors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.

//! Match POSIX and BCP 47 preferences against the discovered file names.

use std::env;

use super::catalog::{DEFAULT, locale_code};

fn base(value: &str) -> &str {
    value.split(['.', '@']).next().unwrap_or_default().trim()
}

fn posix(value: &str) -> bool {
    let name = base(value);
    name.eq_ignore_ascii_case("C") || name.eq_ignore_ascii_case("POSIX")
}

pub fn resolve<'a>(preferred: Option<&str>, available: &[&'a str]) -> &'a str {
    select(
        preferred,
        available,
        |name| env::var(name).ok(),
        sys_locale::get_locales,
    )
}

fn select<'a, I: Iterator<Item = String>>(
    preferred: Option<&str>,
    available: &[&'a str],
    env_get: impl Fn(&str) -> Option<String>,
    native: impl FnOnce() -> I,
) -> &'a str {
    let pick = |tag: &str| best_match(tag, available);
    if let Some(code) = preferred.and_then(pick) {
        return code;
    }
    for key in ["PPM_LOCALE", "PPM_LANG"] {
        if let Some(code) = env_get(key).as_deref().and_then(pick) {
            return code;
        }
    }

    // gettext ignores LANGUAGE and the OS fallback under C/POSIX.
    let vars = ["LC_ALL", "LC_MESSAGES", "LANG"].map(&env_get);
    let mut effective = vars
        .iter()
        .flatten()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .peekable();
    if effective.peek().is_some_and(|s| posix(s)) {
        return DEFAULT;
    }
    env_get("LANGUAGE")
        .and_then(|list| list.split(':').find_map(pick))
        .or_else(|| effective.find_map(pick))
        .or_else(|| native().find_map(|tag| pick(&tag)))
        .unwrap_or(DEFAULT)
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Match {
    Exact,
    ScriptAndRegion,
    PreferredScriptRegion,
    Script,
    Region,
    LanguageOnly,
    PreferredLanguageRegion,
    Language,
}

#[derive(PartialEq, Eq)]
struct Tag<'a> {
    language: &'a str,
    script: Option<&'a str>,
    region: Option<&'a str>,
}

impl<'a> Tag<'a> {
    fn parse(code: &'a str) -> Self {
        let mut parts = code.split('_').peekable();
        let language = parts.next().unwrap_or_default();
        let script = parts.next_if(|s| s.len() == 4);
        Self {
            language,
            script,
            region: parts.next(),
        }
    }

    fn writing_system(&self) -> Option<&str> {
        self.script.or(match (self.language, self.region) {
            ("zh", Some("TW" | "HK" | "MO")) => Some("Hant"),
            ("zh", Some("CN" | "SG")) => Some("Hans"),
            _ => None,
        })
    }

    fn rank(&self, code: &str) -> Option<Match> {
        let other = Tag::parse(code);
        if other.language != self.language {
            return None;
        }
        if self == &other {
            return Some(Match::Exact);
        }
        // Explicit scripts outrank conflicting regions, but keep the requested
        // region when both use the same script (zh-Hant-HK vs zh-Hant-TW).
        if let Some(script) = self.writing_system()
            && other.writing_system() == Some(script)
        {
            return Some(if self.region.is_some() && self.region == other.region {
                Match::ScriptAndRegion
            } else if matches!(
                (self.language, script, other.region),
                ("zh", "Hans", Some("CN")) | ("zh", "Hant", Some("TW"))
            ) {
                Match::PreferredScriptRegion
            } else {
                Match::Script
            });
        }
        Some(if self.region.is_some() && self.region == other.region {
            Match::Region
        } else if other.region.is_none() && other.script.is_none() {
            Match::LanguageOnly
        } else if code == DEFAULT || (self.language == "zh" && other.region == Some("CN")) {
            Match::PreferredLanguageRegion
        } else {
            Match::Language
        })
    }
}

pub fn best_match<'a>(value: &str, available: &[&'a str]) -> Option<&'a str> {
    if posix(value) {
        return Some(DEFAULT);
    }
    // OS tags can append variants and extensions, e.g. zh-Hant-HK-u-nu-hanidec.
    // A catalog identifies just the language, script and region.
    let raw = base(value);
    let mut parts = raw.split(['-', '_']);
    let mut end = parts.next()?.len();
    for part in parts {
        if part.len() == 1
            || part.len() >= 5
            || (part.len() == 4 && part.starts_with(|c: char| c.is_ascii_digit()))
        {
            break;
        }
        end += 1 + part.len();
    }
    let code = locale_code(&raw[..end])?;
    let mut requested = Tag::parse(&code);
    if requested.script.is_none()
        && let Some((_, modifier)) = value.split_once('@')
    {
        requested.script = match modifier.trim().to_ascii_lowercase().as_str() {
            "latin" | "latn" => Some("Latn"),
            "cyrillic" | "cyrl" => Some("Cyrl"),
            "hans" | "simplified" => Some("Hans"),
            "hant" | "traditional" => Some("Hant"),
            _ => None,
        };
    }
    available
        .iter()
        .filter_map(|&code| requested.rank(code).map(|rank| (rank, code)))
        .min()
        .map(|(_, code)| code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_regional_and_posix_fallbacks() {
        let codes = [
            "en_US", "zh_CN", "zh_TW", "zh_HK", "es_419", "sr_Cyrl", "sr_Latn",
        ];
        for (input, expected) in [
            ("zh", "zh_CN"),
            ("zh-Hans-CN", "zh_CN"),
            ("zh_SG", "zh_CN"),
            ("zh-Hant", "zh_TW"),
            ("zh-Hant-TW", "zh_TW"),
            ("zh-Hant-HK", "zh_HK"),
            ("zh-Hant-HK-u-nu-hanidec", "zh_HK"),
            ("zh-Hant-CN", "zh_TW"),
            ("zh-Hans-TW", "zh_CN"),
            ("ZH_hk.UTF-8", "zh_HK"),
            ("zh_MO", "zh_TW"),
            ("en_GB", "en_US"),
            ("ES-419", "es_419"),
            ("sr_RS.UTF-8@latin", "sr_Latn"),
            ("C.UTF-8", "en_US"),
            ("POSIX", "en_US"),
        ] {
            assert_eq!(best_match(input, &codes), Some(expected), "{input}");
        }
        assert_eq!(best_match("zh_HK", &["zh_CN", "zh_TW"]), Some("zh_TW"));
        assert_eq!(best_match("ja", &["en_US", "ja_JP"]), Some("ja_JP"));
        assert_eq!(best_match("419", &codes), None);
    }

    #[test]
    fn preferences_stop_at_first_match_and_respect_c_locale() {
        let codes = ["en_US", "zh_CN", "zh_TW", "zh_HK"];
        let choose = |vars: &[(&str, &str)]| {
            select(
                None,
                &codes,
                |name| {
                    vars.iter()
                        .find(|(k, _)| *k == name)
                        .map(|(_, v)| v.to_string())
                },
                || ["zh-HK".to_owned()].into_iter(),
            )
        };
        assert_eq!(
            choose(&[("LC_ALL", "C"), ("LANGUAGE", "zh_TW"), ("LANG", "zh_CN")]),
            DEFAULT
        );
        assert_eq!(choose(&[("PPM_LANG", "zh_HK"), ("LC_ALL", "C")]), "zh_HK");
        assert_eq!(
            choose(&[("LANGUAGE", "fr:zh_TW"), ("LC_ALL", "zh_CN")]),
            "zh_TW"
        );
        assert_eq!(
            choose(&[("LC_ALL", ""), ("LC_MESSAGES", "zh_TW"), ("LANG", "zh_CN")]),
            "zh_TW"
        );
        assert_eq!(choose(&[("LANGUAGE", "C:zh_CN")]), DEFAULT);
        assert_eq!(choose(&[]), "zh_HK");
    }
}
