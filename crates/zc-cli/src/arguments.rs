//! Port of `apps/zcode-cli/packages/cli/src/arguments.ts` (231 lines): the global argument
//! table of the CLI, its strict parser and the `--disallowed-tools` extraction.
//!
//! The original hands its table to `node:util` `parseArgs` (strict, positionals allowed). This
//! file carries that parser (`parse_args`; hooks_trust_command.rs has a table of its own) and
//! the global table ([`parse_global_args`]): long options with `=` or
//! a following value, short options and short groups (`-cf`, `-phi`, `-cp x`), `--` ending the
//! options, repeated `multiple` options collected, other repeats keeping the last value. The
//! error texts are the ones the original prints (probed, lanes/t23/parse_args_probe.ts).

use zc_json::utf16;

/// The kind of value an option takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OptionKind {
    /// `type: "boolean"`.
    Boolean,
    /// `type: "string"`.
    String,
    /// `type: "string", multiple: true`.
    Strings,
}

/// One entry of the option table: long name, short letter, kind.
pub(crate) struct OptionSpec {
    long: &'static str,
    short: Option<char>,
    kind: OptionKind,
}

/// One entry of an option table.
pub(crate) const fn spec(long: &'static str, short: Option<char>, kind: OptionKind) -> OptionSpec {
    OptionSpec { long, short, kind }
}

/// The option table of `parseGlobalArgs`, in the original's order.
const OPTIONS: &[OptionSpec] = &[
    spec("help", Some('h'), OptionKind::Boolean),
    spec("json", None, OptionKind::Boolean),
    spec("output-format", None, OptionKind::String),
    spec("no-color", None, OptionKind::Boolean),
    spec("no-browser", None, OptionKind::Boolean),
    spec("browser-use", None, OptionKind::String),
    spec("browser-executable", None, OptionKind::String),
    spec("prompt", Some('p'), OptionKind::String),
    spec("memory-bench", None, OptionKind::Boolean),
    spec("attach", None, OptionKind::Strings),
    spec("cwd", None, OptionKind::String),
    spec("locale", None, OptionKind::String),
    spec("resume", None, OptionKind::String),
    spec("target", None, OptionKind::String),
    spec("target-replace", None, OptionKind::Boolean),
    spec("continue", Some('c'), OptionKind::Boolean),
    spec("force", Some('f'), OptionKind::Boolean),
    spec("toolsearch-mode", None, OptionKind::String),
    spec("force-mcs", None, OptionKind::Boolean),
    spec("mode", None, OptionKind::String),
    spec("verbose", None, OptionKind::Boolean),
    spec("version", Some('v'), OptionKind::Boolean),
    spec("prepare-storage", None, OptionKind::Boolean),
    spec("stdio", None, OptionKind::Boolean),
    spec("surface", None, OptionKind::String),
    spec("workflow-mode", None, OptionKind::String),
    // The flags of the `zcode plugins` subcommand: the strict parser wants them registered
    // globally; run.ts collects them and passes them on to plugins-command without changing the
    // meaning of other commands' options.
    spec("all", Some('a'), OptionKind::Boolean),
    spec("available", None, OptionKind::Boolean),
    spec("keep-data", None, OptionKind::Boolean),
    spec("scope", Some('s'), OptionKind::String),
    spec("sparse", None, OptionKind::Strings),
];

/// One parsed value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgValue {
    /// A boolean option that was given.
    Flag,
    /// A string option (the last one given).
    Text(String),
    /// A `multiple` string option (every value, in order).
    Texts(Vec<String>),
}

/// The result of [`parse_global_args`]: the values in the order they were first given (the
/// order of `parseArgs`' `values` object) and the positionals.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedGlobalArgs {
    /// `values`: long name and value.
    pub values: Vec<(String, ArgValue)>,
    /// `positionals`.
    pub positionals: Vec<String>,
}

impl ParsedGlobalArgs {
    fn entry(&self, name: &str) -> Option<&ArgValue> {
        self.values
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    }

    /// `values[name] === true`.
    pub fn flag(&self, name: &str) -> bool {
        matches!(self.entry(name), Some(ArgValue::Flag))
    }

    /// `values[name]` as a string (`undefined` = `None`).
    pub fn text(&self, name: &str) -> Option<&str> {
        match self.entry(name) {
            Some(ArgValue::Text(value)) => Some(value.as_str()),
            _ => None,
        }
    }

    /// `values[name]` of a `multiple` option (`undefined` = `None`).
    pub fn texts(&self, name: &str) -> Option<&[String]> {
        match self.entry(name) {
            Some(ArgValue::Texts(values)) => Some(values.as_slice()),
            _ => None,
        }
    }

    /// Whether the option was given at all.
    pub fn has(&self, name: &str) -> bool {
        self.entry(name).is_some()
    }

    fn set(&mut self, name: &str, value: ArgValue) {
        if let Some(slot) = self.values.iter_mut().find(|(key, _)| key == name) {
            match (&mut slot.1, value) {
                (ArgValue::Texts(values), ArgValue::Texts(more)) => values.extend(more),
                (slot, value) => *slot = value,
            }
        } else {
            self.values.push((name.to_string(), value));
        }
    }
}

/// `-p, --prompt` for an option with a short letter, `--json` otherwise.
fn short_and_long(spec: &OptionSpec) -> String {
    match spec.short {
        Some(short) => format!("-{short}, --{}", spec.long),
        None => format!("--{}", spec.long),
    }
}

fn unknown_option(raw: &str) -> String {
    format!(
        "Unknown option '{raw}'. To specify a positional argument starting with a '-', place it at the end of the command after '--', as in '-- \"{raw}\""
    )
}

fn missing_argument(spec: &OptionSpec) -> String {
    format!("Option '{} <value>' argument missing", short_and_long(spec))
}

/// The example names the short form only when the option was given by its letter (`raw` = `-p`,
/// or `p` inside a group: the original prints a letter of a group without its dash).
fn ambiguous_argument(spec: &OptionSpec, raw: &str) -> String {
    let example = if raw.starts_with("--") {
        format!("'--{}=-XYZ'", spec.long)
    } else {
        format!("'--{}=-XYZ' or '{raw}-XYZ'", spec.long)
    };
    format!(
        "Option '{raw}' argument is ambiguous.\nDid you forget to specify the option argument for '{raw}'?\nTo specify an option argument starting with a dash use {example}."
    )
}

/// `isOptionLikeValue`: more than one character and a leading dash.
fn is_option_like(value: &str) -> bool {
    value.len() > 1 && value.starts_with('-')
}

fn store(parsed: &mut ParsedGlobalArgs, spec: &OptionSpec, value: Option<String>) {
    match (spec.kind, value) {
        (OptionKind::Boolean, _) => parsed.set(spec.long, ArgValue::Flag),
        (OptionKind::String, Some(value)) => parsed.set(spec.long, ArgValue::Text(value)),
        (OptionKind::Strings, Some(value)) => parsed.set(spec.long, ArgValue::Texts(vec![value])),
        (_, None) => {}
    }
}

/// `parseGlobalArgs(argv)`: the strict parse of the global options. The error is the message
/// `parseArgs` throws.
pub fn parse_global_args(argv: &[String]) -> Result<ParsedGlobalArgs, String> {
    parse_args(OPTIONS, argv)
}

/// `parseArgs({ allowPositionals: true, args, options })` of `node:util`.
pub(crate) fn parse_args(
    options: &[OptionSpec],
    argv: &[String],
) -> Result<ParsedGlobalArgs, String> {
    let find_long = |name: &str| options.iter().find(|spec| spec.long == name);
    let find_short = |letter: char| options.iter().find(|spec| spec.short == Some(letter));
    let mut parsed = ParsedGlobalArgs::default();
    let mut index = 0;
    while index < argv.len() {
        let arg = &argv[index];
        index += 1;
        if arg == "--" {
            parsed.positionals.extend(argv[index..].iter().cloned());
            break;
        }
        if let Some(rest) = arg.strip_prefix("--") {
            // A leading `=` belongs to the name (`--=x` is the unknown option `--=x`).
            let (name, inline) = match rest.split_once('=') {
                Some((name, value)) if !name.is_empty() => (name, Some(value.to_string())),
                _ => (rest, None),
            };
            let raw = format!("--{name}");
            let spec = find_long(name).ok_or_else(|| unknown_option(&raw))?;
            if spec.kind == OptionKind::Boolean {
                if inline.is_some() {
                    return Err(format!(
                        "Option '{}' does not take an argument",
                        short_and_long(spec)
                    ));
                }
                store(&mut parsed, spec, None);
                continue;
            }
            let value = match inline {
                Some(value) => value,
                None => {
                    let Some(value) = argv.get(index) else {
                        return Err(missing_argument(spec));
                    };
                    if is_option_like(value) {
                        return Err(ambiguous_argument(spec, &raw));
                    }
                    index += 1;
                    value.clone()
                }
            };
            store(&mut parsed, spec, Some(value));
            continue;
        }
        if arg.len() > 1 && arg.starts_with('-') {
            // The original walks UTF-16 units; half of a surrogate pair prints as U+FFFD.
            let letters: Vec<char> = utf16::code_units(&arg[1..])
                .map(|unit| char::from_u32(u32::from(unit)).unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect();
            // More than one unit after the dash is a group unless its first letter takes a value.
            let takes_value = |letter: char| {
                find_short(letter).is_some_and(|spec| spec.kind != OptionKind::Boolean)
            };
            let dash = if letters.len() > 1 && !takes_value(letters[0]) {
                ""
            } else {
                "-"
            };
            let mut at = 0;
            while at < letters.len() {
                let letter = letters[at];
                let raw = format!("{dash}{letter}");
                let spec = find_short(letter).ok_or_else(|| unknown_option(&raw))?;
                at += 1;
                if spec.kind == OptionKind::Boolean {
                    store(&mut parsed, spec, None);
                    continue;
                }
                let value = if at < letters.len() {
                    utf16::slice_from(arg, at as i64 + 1)
                } else {
                    let Some(value) = argv.get(index) else {
                        return Err(missing_argument(spec));
                    };
                    if is_option_like(value) {
                        return Err(ambiguous_argument(spec, &raw));
                    }
                    index += 1;
                    value.clone()
                };
                store(&mut parsed, spec, Some(value));
                break;
            }
            continue;
        }
        parsed.positionals.push(arg.clone());
    }
    Ok(parsed)
}

/// `isProtocolServerInvocation(argv)`: the entry and the command routing share one argument
/// table, so the value of `--prompt` or `--cwd` is never taken for a protocol command.
pub fn is_protocol_server_invocation(argv: &[String]) -> bool {
    match parse_global_args(argv) {
        Ok(parsed) => {
            !parsed.has("prompt")
                && !parsed.has("target")
                && !parsed.flag("help")
                && !parsed.flag("version")
                && matches!(
                    parsed.positionals.first().map(String::as_str),
                    Some("app-server" | "agent-server")
                )
        }
        // Invalid arguments are formatted by run; an explicit protocol command still protects
        // standard output.
        Err(_) => matches!(
            argv.first().map(String::as_str),
            Some("app-server" | "agent-server")
        ),
    }
}

const DISALLOWED_TOOLS_FLAGS: [&str; 2] = ["--disallowedTools", "--disallowed-tools"];

/// The result of [`extract_disallowed_tools_args`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtractedDisallowedTools {
    /// `args`: the arguments without the `--disallowed-tools` flags and their values.
    pub args: Vec<String>,
    /// `toolDisallowlist`: the normalized rules, `None` when there are none.
    pub tool_disallowlist: Option<Vec<String>>,
}

/// `extractDisallowedToolsArgs(argv)`.
pub fn extract_disallowed_tools_args(argv: &[String]) -> Result<ExtractedDisallowedTools, String> {
    let mut args = Vec::new();
    let mut values = Vec::new();
    let mut index = 0;
    while index < argv.len() {
        let arg = &argv[index];
        let equals = DISALLOWED_TOOLS_FLAGS
            .iter()
            .find_map(|flag| {
                arg.strip_prefix(flag)
                    .and_then(|rest| rest.strip_prefix('='))
            })
            // `/^...=(.*)$/`: the dot stops at a line terminator, so such a value never matches.
            .filter(|value| !value.contains(['\n', '\r', '\u{2028}', '\u{2029}']));
        if let Some(value) = equals {
            values.push(value.to_string());
            index += 1;
            continue;
        }
        if !DISALLOWED_TOOLS_FLAGS.contains(&arg.as_str()) {
            args.push(arg.clone());
            index += 1;
            continue;
        }
        let mut consumed = false;
        while index + 1 < argv.len() && !is_cli_option_token(&argv[index + 1]) {
            values.push(argv[index + 1].clone());
            index += 1;
            consumed = true;
        }
        if !consumed {
            return Err(format!("{arg} requires at least one tool."));
        }
        index += 1;
    }
    Ok(ExtractedDisallowedTools {
        args,
        tool_disallowlist: normalize_cli_tool_rule_list(&values),
    })
}

/// `isCliOptionToken`: `--`, or `/^-[^-]?|^--/` (any leading dash).
fn is_cli_option_token(value: &str) -> bool {
    value == "--" || value.starts_with('-')
}

fn normalize_cli_tool_rule_list(values: &[String]) -> Option<Vec<String>> {
    let mut normalized: Vec<String> = Vec::new();
    for value in values {
        for part in split_cli_tool_rules(value) {
            let rule = normalize_cli_tool_rule(&part);
            if rule.is_empty() || normalized.contains(&rule) {
                continue;
            }
            normalized.push(rule);
        }
    }
    (!normalized.is_empty()).then_some(normalized)
}

fn split_cli_tool_rules(value: &str) -> Vec<String> {
    let mut rules = Vec::new();
    let mut current = String::new();
    let mut in_tool_args = false;
    let flush = |current: &mut String, rules: &mut Vec<String>| {
        let rule = current.trim();
        if !rule.is_empty() {
            rules.push(rule.to_string());
        }
        current.clear();
    };
    for ch in value.chars() {
        match ch {
            '(' => {
                in_tool_args = true;
                current.push(ch);
            }
            ')' => {
                in_tool_args = false;
                current.push(ch);
            }
            ',' | ' ' if !in_tool_args => flush(&mut current, &mut rules),
            _ => current.push(ch),
        }
    }
    flush(&mut current, &mut rules);
    rules
}

fn normalize_cli_tool_rule(rule: &str) -> String {
    if rule == "web_search" {
        return "WebSearch".to_string();
    }
    if let Some(rest) = rule.strip_prefix("web_search(") {
        return format!("WebSearch({rest}");
    }
    rule.to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    /// Every row of lanes/t23/parse_args_probe.ts, as the original printed it.
    #[test]
    fn the_parser_answers_as_the_original() {
        let run = |items: &[&str]| -> Result<(ParsedGlobalArgs, Option<Vec<String>>), String> {
            let extracted = extract_disallowed_tools_args(&argv(items))?;
            Ok((
                parse_global_args(&extracted.args)?,
                extracted.tool_disallowlist,
            ))
        };
        let ok = |items: &[&str]| run(items).expect("parses");
        let err = |items: &[&str]| run(items).expect_err("fails");

        assert_eq!(ok(&["-p", "hi"]).0.text("prompt"), Some("hi"));
        let (both, _) = ok(&["--prompt=hi", "--json"]);
        assert_eq!(both.text("prompt"), Some("hi"));
        assert!(both.flag("json"));
        assert_eq!(ok(&["-phi"]).0.text("prompt"), Some("hi"));
        assert_eq!(
            err(&["-p"]),
            "Option '-p, --prompt <value>' argument missing"
        );
        assert_eq!(
            err(&["--prompt"]),
            "Option '-p, --prompt <value>' argument missing"
        );
        let ambiguous = "Option '-p' argument is ambiguous.\nDid you forget to specify the option argument for '-p'?\nTo specify an option argument starting with a dash use '--prompt=-XYZ' or '-p-XYZ'.";
        assert_eq!(err(&["-p", "--json"]), ambiguous);
        assert_eq!(err(&["-p", "-x"]), ambiguous);
        assert_eq!(ok(&["-p", "-"]).0.text("prompt"), Some("-"));
        assert_eq!(
            err(&["--bogus"]),
            "Unknown option '--bogus'. To specify a positional argument starting with a '-', place it at the end of the command after '--', as in '-- \"--bogus\""
        );
        assert_eq!(
            err(&["-z"]),
            "Unknown option '-z'. To specify a positional argument starting with a '-', place it at the end of the command after '--', as in '-- \"-z\""
        );
        assert_eq!(
            err(&["--json=1"]),
            "Option '--json' does not take an argument"
        );
        assert_eq!(ok(&["-p", "a", "-p", "b"]).0.text("prompt"), Some("b"));
        let (group, _) = ok(&["-cf", "-p", "x"]);
        assert!(group.flag("continue") && group.flag("force"));
        assert_eq!(group.text("prompt"), Some("x"));
        let (group, _) = ok(&["-cp", "x"]);
        assert!(group.flag("continue"));
        assert_eq!(group.text("prompt"), Some("x"));
        let (rest, _) = ok(&["tui", "extra", "--", "-p", "y"]);
        assert!(rest.values.is_empty());
        assert_eq!(rest.positionals, argv(&["tui", "extra", "-p", "y"]));
        let (attach, _) = ok(&["--attach", "a.png", "--attach=b.txt", "-p", "x"]);
        assert_eq!(
            attach.texts("attach"),
            Some(argv(&["a.png", "b.txt"]).as_slice())
        );
        let ordered = ok(&[
            "--no-color",
            "-p",
            "x",
            "--mode",
            "plan",
            "--output-format",
            "json",
        ])
        .0;
        let names: Vec<&str> = ordered
            .values
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert_eq!(names, ["no-color", "prompt", "mode", "output-format"]);
        let (tools, disallow) = ok(&[
            "-p",
            "x",
            "--disallowed-tools",
            "Bash",
            "web_search(a, b)",
            "--json",
        ]);
        assert!(tools.flag("json"));
        assert_eq!(disallow, Some(argv(&["Bash", "WebSearch(a, b)"])));
        assert_eq!(
            err(&["-p", "x", "--disallowedTools"]),
            "--disallowedTools requires at least one tool."
        );
        assert_eq!(
            ok(&["-p", "x", "--disallowedTools=Read,Write Bash(ls -la),Read"]).1,
            Some(argv(&["Read", "Write", "Bash(ls -la)"]))
        );
    }

    fn values_json(parsed: &ParsedGlobalArgs) -> Value {
        Value::Object(
            parsed
                .values
                .iter()
                .map(|(name, value)| {
                    let value = match value {
                        ArgValue::Flag => json!(true),
                        ArgValue::Text(text) => json!(text),
                        ArgValue::Texts(texts) => json!(texts),
                    };
                    (name.clone(), value)
                })
                .collect(),
        )
    }

    /// Every `args` and `protocol` row of lanes/t23/parse_args_probe.out, compared as text (so
    /// the order of the values counts).
    #[test]
    fn every_recorded_command_line_gives_the_recorded_answer() {
        let record = include_str!("../../../lanes/t23/parse_args_probe.out");
        let (mut args_rows, mut protocol_rows) = (0, 0);
        for line in record.lines() {
            let row: Value = serde_json::from_str(line).expect("a recorded row");
            let argv: Vec<String> = match serde_json::from_value(row[1].clone()) {
                Ok(argv) => argv,
                Err(_) => continue,
            };
            let answer = match row[0].as_str() {
                Some("args") => {
                    args_rows += 1;
                    let outcome = extract_disallowed_tools_args(&argv).and_then(|extracted| {
                        parse_global_args(&extracted.args)
                            .map(|parsed| (parsed, extracted.tool_disallowlist))
                    });
                    match outcome {
                        Ok((parsed, disallow)) => json!({
                            "values": values_json(&parsed),
                            "positionals": parsed.positionals,
                            "disallow": disallow,
                        }),
                        Err(error) => json!({ "error": error }),
                    }
                }
                Some("protocol") => {
                    protocol_rows += 1;
                    json!(is_protocol_server_invocation(&argv))
                }
                _ => continue,
            };
            assert_eq!(answer.to_string(), row[2].to_string(), "row {line}");
        }
        assert_eq!((args_rows, protocol_rows), (69, 12));
    }

    #[test]
    fn protocol_invocations_are_recognized_from_the_shared_table() {
        assert!(is_protocol_server_invocation(&argv(&["app-server"])));
        assert!(!is_protocol_server_invocation(&argv(&[
            "--prompt",
            "app-server"
        ])));
        assert!(is_protocol_server_invocation(&argv(&[
            "agent-server",
            "--bogus"
        ])));
    }
}
