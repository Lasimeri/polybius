//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-argv.ts`: the
//! read-only verdict for one simple command.
//!
//! `process.platform === "win32"` (the `xargs` exception) is false here: the port runs on POSIX
//! systems.

use super::bash_command_parser::BashCommandInvocation;
use super::bash_readonly_policy_argv_direct::{
    evaluate_direct_readonly_argv, is_find_write_option,
};
use super::bash_readonly_policy_argv_flags::is_argv_allowed_by_policy;
use super::bash_readonly_policy_argv_git::{
    has_dangerous_git_global_option, is_git_read_only_command,
};
use super::bash_readonly_policy_argv_io::{
    are_env_assignments_allowed, are_redirects_allowed, is_unsafe_windows_unc_path,
    strip_safe_command_wrappers,
};
use super::bash_readonly_policy_callbacks::{is_sed_in_place_option, js_regex};
use super::bash_readonly_policy_commands::{
    READONLY_ALLOW_ANY_ARG_COMMANDS, readonly_command_policy, readonly_multiword_command_policies,
};
use super::bash_readonly_policy_types::BashReadonlyCommandPolicy;

/// `evaluateBashReadonlyPolicy`: `Some(true)` read-only, `Some(false)` not, `None` unknown.
pub fn evaluate_bash_readonly_policy(command_part: &BashCommandInvocation) -> Option<bool> {
    if !are_env_assignments_allowed(command_part) {
        return Some(false);
    }
    if !are_redirects_allowed(command_part) {
        return Some(false);
    }
    let argv = strip_safe_command_wrappers(&command_part.argv);
    let Some(name) = argv.first().map(String::as_str) else {
        return Some(false);
    };
    if argv.iter().any(|word| is_unsafe_windows_unc_path(word)) {
        return Some(false);
    }
    if name == "git" {
        return Some(is_git_read_only_command(&argv));
    }
    if let Some(verdict) = evaluate_direct_readonly_argv(&argv) {
        return Some(verdict);
    }
    if let Some(verdict) = evaluate_readonly_prefix_policy(&argv, &command_part.command_text) {
        return Some(verdict);
    }
    if READONLY_ALLOW_ANY_ARG_COMMANDS.contains(&name) {
        return Some(true);
    }
    let policy = readonly_command_policy(name)?;
    if name == "cd" && argv.len() > 2 {
        return Some(false);
    }
    if policy
        .additional_command_is_dangerous_callback
        .is_some_and(|callback| callback(&command_part.command_text, &argv[1..]))
    {
        return Some(false);
    }
    if !is_argv_allowed_by_policy(&argv, policy, name, 1) {
        return Some(false);
    }
    if let Some(regex) = policy.regex
        && !js_regex(regex, "").is_match(&command_part.command_text)
    {
        return Some(false);
    }
    Some(true)
}

/// `hasKnownBashWriteOption`: `sed -i`, a writing `find` action, `tree -o`, git's dangerous
/// global options.
pub fn has_known_bash_write_option(command_part: &BashCommandInvocation) -> bool {
    let argv = strip_safe_command_wrappers(&command_part.argv);
    match argv.first().map(String::as_str) {
        Some("sed") => argv.iter().any(|word| is_sed_in_place_option(word)),
        Some("find") => argv.iter().any(|word| is_find_write_option(word)),
        Some("tree") => tree_argv_has_output_option(&argv),
        Some("git") => has_dangerous_git_global_option(&argv),
        _ => false,
    }
}

fn evaluate_readonly_prefix_policy(argv: &[String], command_text: &str) -> Option<bool> {
    for (command_prefix, policy) in sorted_read_only_multiword_policies() {
        let prefix_words: Vec<&str> = command_prefix.split(' ').collect();
        let matches = prefix_words
            .iter()
            .enumerate()
            .all(|(index, word)| argv.get(index).is_some_and(|value| value == word));
        if !matches {
            continue;
        }
        let args = argv.get(prefix_words.len()..).unwrap_or(&[]);
        if args_contain_unsafe_safe_flag_text(args) {
            return Some(false);
        }
        if policy
            .additional_command_is_dangerous_callback
            .is_some_and(|callback| callback(command_prefix, args))
        {
            return Some(false);
        }
        if !is_argv_allowed_by_policy(argv, policy, &argv[0], prefix_words.len()) {
            return Some(false);
        }
        if let Some(regex) = policy.regex
            && !js_regex(regex, "").is_match(command_text)
        {
            return Some(false);
        }
        return Some(true);
    }
    None
}

/// The multi-word policies, longest prefix first (stable among equal lengths).
fn sorted_read_only_multiword_policies() -> Vec<&'static (&'static str, BashReadonlyCommandPolicy)>
{
    let mut policies: Vec<_> = readonly_multiword_command_policies().collect();
    policies.sort_by_key(|(prefix, _)| std::cmp::Reverse(prefix.split(' ').count()));
    policies
}

fn args_contain_unsafe_safe_flag_text(args: &[String]) -> bool {
    args.iter().any(|arg| {
        arg.contains('$') || (arg.contains('{') && (arg.contains(',') || arg.contains("..")))
    })
}

fn tree_argv_has_output_option(argv: &[String]) -> bool {
    for word in argv.iter().skip(1) {
        if word.is_empty() {
            continue;
        }
        if word == "--" {
            return false;
        }
        if word == "-o" || word == "--output" || word.starts_with("--output=") {
            return true;
        }
        if word.starts_with('-') && !word.starts_with("--") && word[1..].contains('o') {
            return true;
        }
    }
    false
}
