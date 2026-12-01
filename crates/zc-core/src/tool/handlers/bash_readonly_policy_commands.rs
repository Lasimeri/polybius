//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-commands.ts`: the
//! policy tables put together. The original's two `Map`s (git subcommands, multi-word commands)
//! are the concatenations of their entry lists; no key repeats, so the order and the lookups are
//! the same.

use super::bash_readonly_policy_git_subcommands_core::GIT_READONLY_SUBCOMMAND_POLICY_ENTRIES_CORE;
use super::bash_readonly_policy_git_subcommands_history::GIT_READONLY_SUBCOMMAND_POLICY_ENTRIES_HISTORY;
use super::bash_readonly_policy_multiword_core::READONLY_MULTIWORD_POLICY_ENTRIES_CORE;
use super::bash_readonly_policy_multiword_gh::READONLY_MULTIWORD_POLICY_ENTRIES_GH;
use super::bash_readonly_policy_types::BashReadonlyCommandPolicy;

pub use super::bash_readonly_policy_simple_commands::{
    GIT_GLOBAL_DANGEROUS_FLAGS, GIT_GLOBAL_NO_VALUE_FLAGS, GIT_GLOBAL_VALUE_FLAGS,
    READONLY_ALLOW_ANY_ARG_COMMAND_PREFIXES, READONLY_ALLOW_ANY_ARG_COMMANDS,
    READONLY_COMMAND_POLICIES,
};

/// `GIT_READONLY_SUBCOMMAND_POLICIES` in insertion order.
pub fn git_readonly_subcommand_policies()
-> impl Iterator<Item = &'static (&'static str, BashReadonlyCommandPolicy)> {
    GIT_READONLY_SUBCOMMAND_POLICY_ENTRIES_CORE
        .iter()
        .chain(GIT_READONLY_SUBCOMMAND_POLICY_ENTRIES_HISTORY.iter())
}

/// `READONLY_MULTIWORD_COMMAND_POLICIES` in insertion order.
pub fn readonly_multiword_command_policies()
-> impl Iterator<Item = &'static (&'static str, BashReadonlyCommandPolicy)> {
    READONLY_MULTIWORD_POLICY_ENTRIES_CORE
        .iter()
        .chain(READONLY_MULTIWORD_POLICY_ENTRIES_GH.iter())
}

/// `READONLY_COMMAND_POLICIES.get(name)`.
pub fn readonly_command_policy(name: &str) -> Option<&'static BashReadonlyCommandPolicy> {
    READONLY_COMMAND_POLICIES
        .iter()
        .find(|(command, _)| *command == name)
        .map(|(_, policy)| policy)
}
