//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-argv-git.ts`:
//! whether a git command is a read-only subcommand with safe arguments.

use super::bash_readonly_policy_argv_flags::is_argv_allowed_by_policy;
use super::bash_readonly_policy_commands::{
    GIT_GLOBAL_DANGEROUS_FLAGS, GIT_GLOBAL_NO_VALUE_FLAGS, GIT_GLOBAL_VALUE_FLAGS,
    git_readonly_subcommand_policies,
};
use super::bash_readonly_policy_types::BashReadonlyCommandPolicy;

const GIT_ATTACHED_DANGEROUS_SHORT_FLAGS: [&str; 2] = ["-c", "-C"];

/// `isGitReadOnlyCommand`.
pub fn is_git_read_only_command(argv: &[String]) -> bool {
    let Some(normalized) = normalize_git_argv(argv) else {
        return false;
    };
    for (command_prefix, policy) in sorted_git_policies() {
        let prefix_words: Vec<&str> = command_prefix.split(' ').collect();
        let matches = prefix_words
            .iter()
            .enumerate()
            .all(|(index, word)| normalized.get(index).is_some_and(|value| value == word));
        if !matches {
            continue;
        }
        let rest = normalized.get(prefix_words.len()..).unwrap_or(&[]);
        if policy
            .additional_command_is_dangerous_callback
            .is_some_and(|callback| callback(command_prefix, rest))
        {
            return false;
        }
        return is_argv_allowed_by_policy(&normalized, policy, "git", prefix_words.len());
    }
    false
}

/// `git` followed by the subcommand and its arguments, global flags removed; `None` for a
/// dangerous or unknown global flag.
fn normalize_git_argv(argv: &[String]) -> Option<Vec<String>> {
    let mut normalized = vec!["git".to_string()];
    let mut index = 1;
    while index < argv.len() {
        let word = argv[index].as_str();
        if word.is_empty() {
            index += 1;
            continue;
        }
        if GIT_GLOBAL_NO_VALUE_FLAGS.contains(&word) {
            index += 1;
            continue;
        }
        if has_dangerous_git_global_option_word(word) {
            return None;
        }
        if GIT_GLOBAL_VALUE_FLAGS.contains(&word) {
            index += 1;
            if argv.get(index).is_none_or(|value| value.is_empty()) {
                return None;
            }
            index += 1;
            continue;
        }
        if word.starts_with('-') {
            return None;
        }
        normalized.extend(argv[index..].iter().cloned());
        return Some(normalized);
    }
    None
}

/// `hasDangerousGitGlobalOption`.
pub fn has_dangerous_git_global_option(argv: &[String]) -> bool {
    argv.iter()
        .any(|word| has_dangerous_git_global_option_word(word))
}

fn has_dangerous_git_global_option_word(word: &str) -> bool {
    if has_dangerous_attached_git_short_option_word(word) {
        return true;
    }
    if GIT_GLOBAL_DANGEROUS_FLAGS.contains(&word) {
        return true;
    }
    GIT_GLOBAL_DANGEROUS_FLAGS
        .iter()
        .any(|flag| word.starts_with(&format!("{flag}=")))
}

fn has_dangerous_attached_git_short_option_word(word: &str) -> bool {
    GIT_ATTACHED_DANGEROUS_SHORT_FLAGS.iter().any(|flag| {
        zc_json::utf16::len(word) > flag.len()
            && word.starts_with(flag)
            && (*flag == "-C" || word.as_bytes().get(flag.len()) != Some(&b'-'))
    })
}

/// The git policies, longest prefix (in words) first; a stable sort keeps the table order among
/// prefixes of the same length.
fn sorted_git_policies() -> Vec<&'static (&'static str, BashReadonlyCommandPolicy)> {
    let mut policies: Vec<_> = git_readonly_subcommand_policies().collect();
    policies.sort_by_key(|(prefix, _)| std::cmp::Reverse(prefix.split(' ').count()));
    policies
}
