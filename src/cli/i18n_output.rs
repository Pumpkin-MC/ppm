use std::error::Error as StdError;
use std::fmt::{Display, Write as _};
use std::num::NonZeroU32;

use clap::Command;
use clap::builder::{Resettable, StyledStr, Styles};
use clap::error::{ContextKind, ContextValue, ErrorKind};

use crate::tr;

/// Keep pagination errors localizable without matching clap's English range messages.
pub(super) fn positive_u32(value: &str) -> Result<u32, String> {
    value
        .parse::<NonZeroU32>()
        .map(NonZeroU32::get)
        .map_err(|_| tr!("clap.err.positive_integer", max = u32::MAX))
}

// Clap combines descriptions and generated labels on the same line. NUL is
// forbidden in catalogs and argv, so it can delimit descriptions during rendering.
const DESCRIPTION_BOUNDARY: char = '\0';

pub(super) fn mark_descriptions(cmd: Command) -> Command {
    fn mark(text: Option<&StyledStr>) -> Resettable<StyledStr> {
        text.map(|s| {
            StyledStr::from(format!(
                "{DESCRIPTION_BOUNDARY}{}{DESCRIPTION_BOUNDARY}",
                s.ansi()
            ))
        })
        .into()
    }

    let about = mark(cmd.get_about());
    let long_about = mark(cmd.get_long_about());
    cmd.about(about)
        .long_about(long_about)
        .mut_args(|arg| {
            let help = mark(arg.get_help());
            let long_help = mark(arg.get_long_help());
            arg.help(help).long_help(long_help)
        })
        .mut_subcommands(mark_descriptions)
}

/// Only the labels emitted by clap itself need rewriting after rendering.
struct Translations {
    usage: String,
    headings: Vec<(&'static str, String)>,
    inline: Vec<(&'static str, String)>,
}

impl Translations {
    fn new() -> Self {
        let mut headings = vec![
            ("Commands:", tr!("clap.commands")),
            ("Arguments:", tr!("clap.arguments")),
            ("Options:", tr!("clap.options")),
        ];
        let mut inline = vec![
            (
                "Print this message or the help of the given subcommand(s)",
                tr!("cli.cmd.help"),
            ),
            ("Print help for the subcommand(s)", tr!("cli.help.command")),
            ("[aliases: ", tr!("clap.aliases")),
            ("[alias: ", tr!("clap.alias")),
            ("[env: ", tr!("clap.env")),
            ("[default: ", tr!("clap.default")),
            ("[possible values: ", tr!("clap.possible_values")),
            ("[subcommands: ", tr!("clap.subcommands")),
        ];
        for pairs in [&mut headings, &mut inline] {
            pairs.retain(|(source, target)| *source != target.as_str());
        }
        Self {
            usage: tr!("clap.usage"),
            headings,
            inline,
        }
    }

    fn apply(&self, mut text: String) -> String {
        if self.usage == "Usage:" && self.headings.is_empty() && self.inline.is_empty() {
            text.retain(|ch| ch != DESCRIPTION_BOUNDARY);
            return text;
        }
        let mut out = String::with_capacity(text.len());
        let mut parts = text.split(DESCRIPTION_BOUNDARY);
        while let Some(generated) = parts.next() {
            for (i, line) in generated.split('\n').enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                self.write_line(line, &mut out);
            }
            if let Some(description) = parts.next() {
                out.push_str(description);
            }
        }
        out
    }

    fn write_line(&self, mut line: &str, out: &mut String) {
        let start = skip_leading_ansi(line);
        let rest = &line[start..];
        if let Some(after) = rest.strip_prefix("Usage:") {
            let (reset, tail) = after.split_at(skip_leading_ansi(after));
            out.push_str(&line[..start]);
            out.push_str(&self.usage);
            out.push_str(reset);
            out.push_str(if ends_with_fullwidth_colon(&self.usage) {
                tail.strip_prefix(' ').unwrap_or(tail)
            } else {
                tail
            });
            return;
        }
        for (source, target) in &self.headings {
            if let Some(after) = rest.strip_prefix(source)
                && after[skip_leading_ansi(after)..]
                    .trim_end_matches('\r')
                    .is_empty()
            {
                out.push_str(&line[..start]);
                out.push_str(target);
                out.push_str(after);
                return;
            }
        }

        // Scan only the original text. A translation can itself contain
        // another clap label and must not be translated a second time.
        while let Some((offset, source, target)) = self
            .inline
            .iter()
            .filter_map(|(source, target)| line.find(source).map(|i| (i, source, target)))
            .min_by_key(|(i, _, _)| *i)
        {
            out.push_str(&line[..offset]);
            out.push_str(target);
            line = &line[offset + source.len()..];
        }
        out.push_str(line);
    }
}

/// Renders a `clap::Error` for display, localizing help, version, and failure text.
///
/// The returned text keeps `clap`'s ANSI styling only when `styled` is true, so
/// piped output and `NO_COLOR` environments stay plain.
pub(super) fn render(error: &clap::Error, cmd: &Command, styled: bool) -> String {
    match error.kind() {
        ErrorKind::DisplayVersion => styled_text(&error.render(), styled),
        ErrorKind::DisplayHelp | ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            // Plain StyledStr formatting also strips the description boundaries.
            let help = Translations::new().apply(error.render().ansi().to_string());
            if styled {
                help
            } else {
                StyledStr::from(help).to_string()
            }
        }
        _ => {
            let styles = cmd.get_styles();
            let prefix = tr!("clap.error_prefix");
            let mut out = paint(styles.get_error(), &prefix, styled);
            if !ends_with_fullwidth_colon(&prefix) {
                out.push(' ');
            }
            out.push_str(&describe(error, styles, styled));
            append_suggestions(&mut out, error, &tr!("clap.tip"), styles, styled);

            // Mirror clap's RichFormatter: emit Usage only when the error itself
            // carries one (e.g. missing/unknown args or subcommands, using the
            // exact failing subcommand's usage), never fabricating the root usage
            // on value-validation failures.
            if let Some(ContextValue::StyledStr(usage)) = error.get(ContextKind::Usage) {
                let usage = styled_text(usage, styled);
                if !usage.is_empty() {
                    out.push_str("\n\n");
                    out.push_str(&Translations::new().apply(usage));
                }
            }

            if let Some(flag) = help_flag(cmd) {
                out.push_str("\n\n");
                out.push_str(&tr!(
                    "clap.more_info",
                    flag = paint(styles.get_literal(), &flag, styled)
                ));
            }

            out.push('\n');
            out
        }
    }
}

/// Converts a `StyledStr` to text, preserving escape sequences only when styled.
fn styled_text(styled: &StyledStr, keep_style: bool) -> String {
    if keep_style {
        styled.ansi().to_string()
    } else {
        styled.to_string()
    }
}

/// Wraps `text` in an `anstyle::Style` when `styled` is true.
fn paint(style: impl Display, text: &str, styled: bool) -> String {
    if styled {
        format!("{style}{text}{style:#}")
    } else {
        text.to_string()
    }
}

/// Whether `label` already terminates with a full-width CJK colon that needs no
/// following ASCII space.
fn ends_with_fullwidth_colon(label: &str) -> bool {
    label.ends_with('：')
}

/// Returns the byte offset past any leading ANSI CSI sequences (`\x1b[...<final>`).
fn skip_leading_ansi(text: &str) -> usize {
    let bytes = text.as_bytes();
    let mut index = 0;

    while index + 1 < bytes.len() && bytes[index] == 0x1b && bytes[index + 1] == b'[' {
        let mut cursor = index + 2;
        while cursor < bytes.len() && !(0x40..=0x7e).contains(&bytes[cursor]) {
            cursor += 1;
        }
        if cursor < bytes.len() {
            index = cursor + 1;
        } else {
            break;
        }
    }

    index
}

fn string_ctx(error: &clap::Error, kind: ContextKind) -> Option<&str> {
    match error.get(kind) {
        Some(ContextValue::String(value)) => Some(value.as_str()),
        _ => None,
    }
}

fn number_ctx(error: &clap::Error, kind: ContextKind) -> Option<isize> {
    match error.get(kind) {
        Some(ContextValue::Number(value)) => Some(*value),
        _ => None,
    }
}

/// Appends a bracketed list such as `  [possible values: a, b]` when values exist.
fn append_values_list(
    out: &mut String,
    prefix: &str,
    values: Option<&ContextValue>,
    styles: &Styles,
    styled: bool,
) {
    let Some(ContextValue::Strings(items)) = values else {
        return;
    };
    if items.is_empty() {
        return;
    }

    let valid = styles.get_valid();
    out.push_str("\n  ");
    out.push_str(prefix);
    for (idx, item) in items.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        out.push_str(&paint(valid, item, styled));
    }
    out.push(']');
}

/// Appends localized "tip: did you mean …" suggestions carried on `error`.
fn append_suggestions(
    out: &mut String,
    error: &clap::Error,
    tip_label: &str,
    styles: &Styles,
    styled: bool,
) {
    let valid = styles.get_valid();
    let tip_prefix = if ends_with_fullwidth_colon(tip_label) {
        paint(valid, tip_label, styled)
    } else {
        format!("{} ", paint(valid, tip_label, styled))
    };

    let mut had_tip = false;
    for kind in [
        ContextKind::SuggestedSubcommand,
        ContextKind::SuggestedArg,
        ContextKind::SuggestedValue,
    ] {
        let Some(suggestion) = error.get(kind) else {
            continue;
        };

        let formatted = match suggestion {
            ContextValue::String(value) => Some(paint(valid, value, styled)),
            ContextValue::Strings(values) if !values.is_empty() => Some(
                values
                    .iter()
                    .map(|value| paint(valid, value, styled))
                    .collect::<Vec<_>>()
                    .join("', '"),
            ),
            _ => None,
        };

        if let Some(value) = formatted {
            out.push_str(if had_tip { "\n" } else { "\n\n" });
            had_tip = true;
            let _ = write!(
                out,
                "  {tip_prefix}{}",
                tr!("clap.did_you_mean", value = value)
            );
        }
    }

    if let Some(ContextValue::StyledStrs(tips)) = error.get(ContextKind::Suggested) {
        for tip in tips {
            out.push_str(if had_tip { "\n" } else { "\n\n" });
            had_tip = true;
            let localized = localize_suggested_tip(tip, styles, styled);
            let _ = write!(out, "  {tip_prefix}{localized}");
        }
    }
}

/// Translates clap's built-in `ContextKind::Suggested` recovery instructions
/// while preserving their argument/command syntax and ANSI styles.
fn localize_suggested_tip(tip: &StyledStr, styles: &Styles, styled: bool) -> String {
    let plain = tip.to_string();
    let invalid = styles.get_invalid();
    let valid = styles.get_valid();

    // `to pass '<arg>' as a value, use '-- <arg>'`
    if let Some(rest) = plain.strip_prefix("to pass '")
        && let Some((arg, cmd_rest)) = rest.split_once("' as a value, use '")
        && let Some(cmd) = cmd_rest.strip_suffix('\'')
    {
        return tr!(
            "clap.tip.pass_as_value",
            arg = paint(invalid, arg, styled),
            cmd = paint(valid, cmd, styled)
        );
    }

    // `subcommand '<subcmd>' exists; to use it, remove the '--' before it`
    if let Some(rest) = plain.strip_prefix("subcommand '")
        && let Some(sub) = rest.strip_suffix("' exists; to use it, remove the '--' before it")
    {
        return tr!(
            "clap.tip.remove_double_dash",
            sub = paint(valid, sub, styled),
            dash = paint(invalid, "--", styled)
        );
    }

    // `'<subcmd> <flag>' exists`
    if let Some(rest) = plain.strip_prefix('\'')
        && let Some(cmd) = rest.strip_suffix("' exists")
    {
        return tr!(
            "clap.tip.subcommand_flag_exists",
            cmd = paint(valid, cmd, styled)
        );
    }

    styled_text(tip, styled)
}

/// Builds the localized explanation for a parse failure.
fn describe(error: &clap::Error, styles: &Styles, styled: bool) -> String {
    let invalid = styles.get_invalid();
    let valid = styles.get_valid();
    let literal = styles.get_literal();

    match error.kind() {
        ErrorKind::UnknownArgument => string_ctx(error, ContextKind::InvalidArg).map(|arg| {
            tr!(
                "clap.err.unexpected_argument",
                arg = paint(invalid, arg, styled)
            )
        }),
        ErrorKind::InvalidSubcommand => {
            string_ctx(error, ContextKind::InvalidSubcommand).map(|sub| {
                tr!(
                    "clap.err.unrecognized_subcommand",
                    sub = paint(invalid, sub, styled)
                )
            })
        }
        ErrorKind::MissingSubcommand => {
            string_ctx(error, ContextKind::InvalidSubcommand).map(|cmd| {
                let mut msg = tr!(
                    "clap.err.missing_subcommand",
                    cmd = paint(invalid, cmd, styled)
                );
                append_values_list(
                    &mut msg,
                    &tr!("clap.subcommands"),
                    error.get(ContextKind::ValidSubcommand),
                    styles,
                    styled,
                );
                msg
            })
        }
        ErrorKind::MissingRequiredArgument => match error.get(ContextKind::InvalidArg) {
            Some(ContextValue::Strings(items)) if !items.is_empty() => {
                let mut msg = tr!("clap.err.missing_required");
                for item in items {
                    let _ = write!(msg, "\n  {}", paint(valid, item, styled));
                }
                Some(msg)
            }
            Some(ContextValue::String(item)) => Some(format!(
                "{}\n  {}",
                tr!("clap.err.missing_required"),
                paint(valid, item, styled)
            )),
            _ => None,
        },
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => match (
            string_ctx(error, ContextKind::InvalidArg),
            string_ctx(error, ContextKind::InvalidValue),
        ) {
            (Some(arg), Some(value)) => {
                let validation = error.kind() == ErrorKind::ValueValidation;
                let mut msg = if value.is_empty() && !validation {
                    tr!("clap.err.value_required", arg = paint(invalid, arg, styled))
                } else {
                    tr!(
                        "clap.err.invalid_value",
                        arg = paint(literal, arg, styled),
                        value = paint(invalid, value, styled)
                    )
                };
                if validation {
                    if let Some(source) = StdError::source(error) {
                        let _ = write!(msg, ": {source}");
                    }
                } else {
                    append_values_list(
                        &mut msg,
                        &tr!("clap.possible_values"),
                        error.get(ContextKind::ValidValue),
                        styles,
                        styled,
                    );
                }
                Some(msg)
            }
            _ => None,
        },
        ErrorKind::ArgumentConflict => string_ctx(error, ContextKind::InvalidArg).map(|raw_arg| {
            let arg = paint(invalid, raw_arg, styled);
            match error.get(ContextKind::PriorArg) {
                Some(ContextValue::String(prior)) if prior == raw_arg => {
                    tr!("clap.err.argument_duplicate", arg = arg)
                }
                Some(ContextValue::String(prior)) => format!(
                    "{} '{}'",
                    tr!("clap.err.argument_conflict", arg = arg),
                    paint(invalid, prior, styled)
                ),
                Some(ContextValue::Strings(priors)) => {
                    let mut msg = tr!("clap.err.argument_conflict", arg = arg);
                    for prior in priors {
                        let _ = write!(msg, "\n  {}", paint(invalid, prior, styled));
                    }
                    msg
                }
                _ => tr!("clap.err.argument_conflict", arg = arg),
            }
        }),
        ErrorKind::TooManyValues => match (
            string_ctx(error, ContextKind::InvalidArg),
            string_ctx(error, ContextKind::InvalidValue),
        ) {
            (Some(arg), Some(value)) => Some(tr!(
                "clap.err.too_many_values",
                arg = paint(literal, arg, styled),
                value = paint(invalid, value, styled)
            )),
            _ => None,
        },
        ErrorKind::TooFewValues | ErrorKind::WrongNumberOfValues => {
            let bound_kind = if error.kind() == ErrorKind::TooFewValues {
                ContextKind::MinValues
            } else {
                ContextKind::ExpectedNumValues
            };
            match (
                string_ctx(error, ContextKind::InvalidArg),
                number_ctx(error, ContextKind::ActualNumValues),
                number_ctx(error, bound_kind),
            ) {
                (Some(arg), Some(actual), Some(bound)) => {
                    let arg = paint(literal, arg, styled);
                    let actual = paint(invalid, &actual.to_string(), styled);
                    let bound = paint(valid, &bound.to_string(), styled);
                    Some(if error.kind() == ErrorKind::TooFewValues {
                        tr!(
                            "clap.err.too_few_values",
                            arg = arg,
                            actual = actual,
                            min = bound
                        )
                    } else {
                        tr!(
                            "clap.err.wrong_number_values",
                            arg = arg,
                            actual = actual,
                            expected = bound
                        )
                    })
                }
                _ => None,
            }
        }
        ErrorKind::NoEquals => string_ctx(error, ContextKind::InvalidArg)
            .map(|arg| tr!("clap.err.no_equals", arg = paint(invalid, arg, styled))),
        _ => None,
    }
    .unwrap_or_else(|| tr!("clap.err.fallback"))
}

/// The help flag `clap` advertises in its "for more information" hint.
///
/// `clap` derives this from its built-in help argument, but that one is disabled
/// here in favour of a translated replacement, so the configured argument is
/// inspected instead.
fn help_flag(cmd: &Command) -> Option<String> {
    use clap::ArgAction;

    let help_arg = cmd.get_arguments().find(|arg| {
        matches!(
            arg.get_action(),
            ArgAction::Help | ArgAction::HelpShort | ArgAction::HelpLong
        )
    });

    if let Some(arg) = help_arg {
        if let Some(long) = arg.get_long() {
            return Some(format!("--{long}"));
        }
        if let Some(short) = arg.get_short() {
            return Some(format!("-{short}"));
        }
    }

    if cmd.has_subcommands() && !cmd.is_disable_help_subcommand_set() {
        Some("help".to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{Translations, positive_u32};

    #[test]
    fn pagination_accepts_only_positive_u32_values() {
        assert_eq!(positive_u32("1"), Ok(1));
        assert_eq!(positive_u32("4294967295"), Ok(u32::MAX));
        for invalid in ["0", "-1", "4294967296", "abc"] {
            assert!(positive_u32(invalid).is_err());
        }
    }

    #[test]
    fn test_headings_are_only_rewritten_at_line_start() {
        let mut translations = Translations::new();
        translations.headings = vec![
            ("Options:", "选项：".into()),
            ("Commands:", "命令：".into()),
        ];
        let sample =
            "Description mentioning Options: mid-line\nOptions:\n\x1b[1m\x1b[4mCommands:\x1b[0m\n";
        assert_eq!(
            translations.apply(sample.to_owned()),
            "Description mentioning Options: mid-line\n选项：\n\x1b[1m\x1b[4m命令：\x1b[0m\n"
        );
    }
}
