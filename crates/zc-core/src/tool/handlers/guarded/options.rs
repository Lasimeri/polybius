//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/guarded/options.ts`: a small option
//! grammar for the guarded matcher (flags, options with a value, options with an optional value)
//! and the scan policies of wrappers and target commands.

use std::collections::HashMap;

use super::word::CommandWord;

/// How many values an option takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OptionArity {
    /// None.
    Flag,
    /// Exactly one (attached or the next word).
    Value,
    /// Only an attached one.
    Optional,
}

/// The known options of a command.
pub type OptionTable = HashMap<&'static str, OptionArity>;

/// What a scan found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedOptions {
    /// The recognised options, in order.
    pub flags: Vec<String>,
    /// The operands.
    pub operands: Vec<CommandWord>,
    /// An unknown option (or a missing value) was seen.
    pub unsupported: bool,
}

/// Where operands may stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OptionOrdering {
    /// Options end at the first operand (wrappers, leading arguments).
    StopAtOperand,
    /// Options and operands mix (the target command itself).
    Interspersed,
}

/// What an unknown option does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnknownOption {
    /// The scan gives up (a wrapper cannot tell where the real command starts).
    Abort,
    /// The scan marks itself unsupported and goes on, consuming no value and recording no flag.
    Continue,
}

/// A scan policy; callers always state it (there is no default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OptionScanPolicy {
    /// Where operands may stand.
    pub ordering: OptionOrdering,
    /// What an unknown option does.
    pub unknown: UnknownOption,
}

/// The policy of wrappers and leading arguments.
pub const WRAPPER_SCAN: OptionScanPolicy = OptionScanPolicy {
    ordering: OptionOrdering::StopAtOperand,
    unknown: UnknownOption::Abort,
};

/// The policy of a target command: options anywhere, unknown ones only noted, so that a known
/// dangerous option is not lost because one unknown word follows it.
pub const COMMAND_SCAN: OptionScanPolicy = OptionScanPolicy {
    ordering: OptionOrdering::Interspersed,
    unknown: UnknownOption::Continue,
};

/// Scans `words` with a finite option grammar: values of declared arity are consumed; an
/// unknown option's arity is never guessed.
pub fn parse_options(
    words: &[CommandWord],
    table: &OptionTable,
    policy: OptionScanPolicy,
) -> ParsedOptions {
    let mut result = ParsedOptions::default();
    let mut ended = false;
    let mut index = 0;
    while index < words.len() {
        let word = &words[index];
        if !ended && !word.dynamic && word.value == "--" {
            ended = true;
            index += 1;
            continue;
        }
        if ended || word.dynamic || !word.value.starts_with('-') || word.value == "-" {
            result.operands.push(word.clone());
            if policy.ordering == OptionOrdering::StopAtOperand {
                result.operands.extend(words[index + 1..].iter().cloned());
                break;
            }
            index += 1;
            continue;
        }
        let long = word.value.starts_with("--");
        let equals = word.value.find('=');
        let names: Vec<String> = if long {
            vec![match equals {
                Some(at) => word.value[..at].to_string(),
                None => word.value.clone(),
            }]
        } else {
            // `Array.from(value.slice(1))` iterates code points.
            word.value[1..].chars().map(|c| format!("-{c}")).collect()
        };
        for (position, name) in names.iter().enumerate() {
            let arity = table.get(name.as_str()).copied();
            let attached = if long {
                equals.is_some()
            } else {
                position < names.len() - 1
            };
            // An unknown option must not discard the options already recognised in the same
            // word (`rm -rfx`); only wrappers and leading arguments abort.
            if arity.is_none() || (arity == Some(OptionArity::Flag) && long && attached) {
                result.unsupported = true;
                if policy.unknown == UnknownOption::Abort {
                    return result;
                }
                continue;
            }
            let arity = arity.expect("a known option has an arity");
            result.flags.push(name.clone());
            if arity == OptionArity::Value && !attached {
                index += 1;
                if index >= words.len() {
                    result.unsupported = true;
                }
            }
            if arity != OptionArity::Flag {
                break;
            }
        }
        index += 1;
    }
    result
}

/// A table from space-separated lists of flags, value options and optional-value options.
pub fn option_table(
    flags: &'static str,
    values: &'static str,
    optional: &'static str,
) -> OptionTable {
    let mut table = OptionTable::new();
    for (list, arity) in [
        (flags, OptionArity::Flag),
        (values, OptionArity::Value),
        (optional, OptionArity::Optional),
    ] {
        for name in list.split_whitespace() {
            table.insert(name, arity);
        }
    }
    table
}

/// Whether the last of `yes` and `no` among `flags` is a `yes`.
pub fn enabled(flags: &[String], yes: &[&str], no: &[&str]) -> bool {
    let mut result = false;
    for flag in flags {
        if yes.contains(&flag.as_str()) {
            result = true;
        }
        if no.contains(&flag.as_str()) {
            result = false;
        }
    }
    result
}

/// A rule's outcome: matched, supported and not matched, or beyond the grammar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuleMatch {
    /// The rule (without the `safety.bash.` prefix).
    Matched(&'static str),
    /// Supported and not matched (`false`).
    NotMatched,
    /// Beyond the current command or option grammar (`undefined`).
    Unsupported,
}

/// Hit first: a reliable hit is the rule; otherwise an unknown option makes it unsupported,
/// else it is a supported miss.
pub fn settle_rule(rule: Option<&'static str>, parsed: &ParsedOptions) -> RuleMatch {
    match rule {
        Some(rule) => RuleMatch::Matched(rule),
        None if parsed.unsupported => RuleMatch::Unsupported,
        None => RuleMatch::NotMatched,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::handlers::guarded::word::literal_posix_word;

    fn words(text: &str) -> Vec<CommandWord> {
        text.split(' ')
            .map(|word| literal_posix_word(word, 0, word.len()))
            .collect()
    }

    #[test]
    fn clusters_values_and_unknown_options() {
        let table = option_table("-r -f", "-o --out", "--color");
        let parsed = parse_options(
            &words("-rfx a -o b --out=c --color=never --color d"),
            &table,
            COMMAND_SCAN,
        );
        assert_eq!(
            parsed.flags,
            ["-r", "-f", "-o", "--out", "--color", "--color"]
        );
        assert_eq!(
            parsed
                .operands
                .iter()
                .map(|w| w.value.as_str())
                .collect::<Vec<_>>(),
            ["a", "d"]
        );
        assert!(parsed.unsupported);
        let wrapper = parse_options(&words("-x rm -rf"), &table, WRAPPER_SCAN);
        assert!(wrapper.unsupported && wrapper.operands.is_empty());
        let stop = parse_options(&words("-r cmd -f"), &table, WRAPPER_SCAN);
        assert_eq!(stop.operands.len(), 2);
        assert!(enabled(
            &["-f".to_string(), "--no-force".to_string()],
            &["-f"],
            &[]
        ));
        assert!(!enabled(
            &["-f".to_string(), "--no-force".to_string()],
            &["-f"],
            &["--no-force"]
        ));
        assert_eq!(settle_rule(None, &stop), RuleMatch::NotMatched);
    }
}
