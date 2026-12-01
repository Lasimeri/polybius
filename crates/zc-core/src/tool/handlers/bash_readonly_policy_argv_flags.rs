//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-argv-flags.ts`:
//! whether the flags and operands of a command fit its policy.

use super::bash_readonly_policy_callbacks::{XARGS_TARGET_COMMANDS, js_test};
use super::bash_readonly_policy_flags::OPTION_PATTERN;
use super::bash_readonly_policy_types::{BashReadonlyCommandPolicy, FlagSet, SafeFlagValue};

/// `isArgvAllowedByPolicy(argv, policy, commandName, startIndex = 1)`.
pub fn is_argv_allowed_by_policy(
    argv: &[String],
    policy: &BashReadonlyCommandPolicy,
    command_name: &str,
    start_index: usize,
) -> bool {
    if argv.is_empty() {
        return false;
    }
    if policy.allow_any_args {
        return true;
    }
    if policy.command_only {
        return argv.len() == start_index;
    }
    if let Some(safe_flags) = policy.safe_flags {
        return flags_and_positionals_allowed(argv, policy, safe_flags, command_name, start_index);
    }
    false
}

fn flags_and_positionals_allowed(
    argv: &[String],
    policy: &BashReadonlyCommandPolicy,
    safe_flags: &FlagSet,
    command_name: &str,
    start_index: usize,
) -> bool {
    let mut index = start_index;
    while index < argv.len() {
        let word = argv[index].as_str();
        if word.is_empty() {
            index += 1;
            continue;
        }
        if command_name == "xargs" && (!word.starts_with('-') || word == "--") {
            let target = if word == "--" {
                argv.get(index + 1).map(String::as_str)
            } else {
                Some(word)
            };
            match target {
                Some(target) if !target.is_empty() && XARGS_TARGET_COMMANDS.contains(&target) => {
                    break;
                }
                _ => return false,
            }
        }
        if word == "--" {
            if policy.respects_double_dash == Some(false) {
                index += 1;
                continue;
            }
            break;
        }
        if is_head_tail_compact_count_flag(command_name, word) {
            index += 1;
            continue;
        }
        if policy.allow_compact_numeric_count_flag && js_test(r"^-\d+$", word) {
            index += 1;
            continue;
        }
        if word.starts_with('-') && zc_json::utf16::len(word) > 1 && js_test(OPTION_PATTERN, word) {
            let (flag, inline_value) = parse_option_word(word);
            let Some(flag_value) = safe_flags.get(flag) else {
                if let Some((short_flag, kind, value)) =
                    parse_short_flag_with_attached_value(word, safe_flags)
                {
                    if !is_option_like_string_value_allowed(value, command_name, short_flag) {
                        return false;
                    }
                    if !matches_flag_value_kind(value, kind) {
                        return false;
                    }
                    index += 1;
                    continue;
                }
                if is_short_flag_cluster_allowed(flag, safe_flags) {
                    index += 1;
                    continue;
                }
                return false;
            };
            if flag_value == SafeFlagValue::None {
                if inline_value.is_some() {
                    return false;
                }
                index += 1;
                continue;
            }
            if flag_value == SafeFlagValue::OptionalString {
                // Only a separate argv word that looks like an option is stopped, so that the
                // next operand is not swallowed.
                index += 1;
                continue;
            }
            let Some(value) = inline_value.or_else(|| argv.get(index + 1).map(String::as_str))
            else {
                return false;
            };
            if flag_value == SafeFlagValue::String
                && inline_value.is_none()
                && !is_option_like_string_value_allowed(value, command_name, flag)
            {
                return false;
            }
            if !matches_flag_value_kind(value, flag_value) {
                return false;
            }
            index += if inline_value.is_some() { 1 } else { 2 };
            continue;
        }
        index += 1;
    }
    true
}

/// `-Xvalue` where `-X` takes a value.
fn parse_short_flag_with_attached_value<'w>(
    word: &'w str,
    safe_flags: &FlagSet,
) -> Option<(&'w str, SafeFlagValue, &'w str)> {
    if !word.starts_with('-') || word.starts_with("--") || zc_json::utf16::len(word) <= 2 {
        return None;
    }
    let split = word.char_indices().nth(2).map_or(word.len(), |(at, _)| at);
    let flag = &word[..split];
    let kind = safe_flags.get(flag)?;
    if kind == SafeFlagValue::None {
        return None;
    }
    Some((flag, kind, &word[split..]))
}

fn is_head_tail_compact_count_flag(command_name: &str, word: &str) -> bool {
    (command_name == "head" || command_name == "tail") && js_test(r"^-\d+$", word)
}

/// `parseOptionWord`: the flag, and the value after `=` when there is one.
fn parse_option_word(word: &str) -> (&str, Option<&str>) {
    match word.find('=') {
        Some(equals) => (&word[..equals], Some(&word[equals + 1..])),
        None => (word, None),
    }
}

/// `-abc` where every letter is a flag without value.
fn is_short_flag_cluster_allowed(flag: &str, safe_flags: &FlagSet) -> bool {
    if !flag.starts_with('-') || flag.starts_with("--") || zc_json::utf16::len(flag) <= 2 {
        return false;
    }
    flag[1..]
        .encode_utf16()
        .map(|unit| format!("-{}", String::from_utf16_lossy(&[unit])))
        .all(|name| safe_flags.get(&name) == Some(SafeFlagValue::None))
}

fn is_option_like_string_value_allowed(value: &str, command_name: &str, flag: &str) -> bool {
    if !value.starts_with('-') || zc_json::utf16::len(value) <= 1 || !js_test(OPTION_PATTERN, value)
    {
        return true;
    }
    command_name == "git" && flag == "--sort" && js_test("^-[a-zA-Z]", value)
}

fn matches_flag_value_kind(value: &str, kind: SafeFlagValue) -> bool {
    match kind {
        SafeFlagValue::None => false,
        SafeFlagValue::Number => js_test(r"^\d+$", value),
        SafeFlagValue::OptionalString | SafeFlagValue::String => true,
        SafeFlagValue::Char => zc_json::utf16::len(value) == 1,
        SafeFlagValue::Braces => value == "{}",
        SafeFlagValue::Eof => value == "EOF",
    }
}
