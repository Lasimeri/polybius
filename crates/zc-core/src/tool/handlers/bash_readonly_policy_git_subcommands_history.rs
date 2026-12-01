//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-git-subcommands-history.ts`:
//! read-only git subcommands (ls-remote to worktree list). Generated from the original's values
//! (flag spreads resolved) by lanes/t2/readonly_tables_gen.ts; the inline callback of
//! `git remote` is `git_remote_list_command_is_dangerous` here.

use super::bash_readonly_policy_callbacks::{
    git_ls_remote_command_is_dangerous, git_reflog_command_is_dangerous,
    git_remote_show_command_is_dangerous, git_revision_format_command_is_dangerous,
    git_tag_command_is_dangerous,
};
use super::bash_readonly_policy_flags::{GIT_SHOW_SAFE_FLAGS, GIT_STATUS_SAFE_FLAGS};
use super::bash_readonly_policy_types::{FlagSet, P};

/// The inline callback of `git remote`: any argument but `-v`/`--verbose`.
fn git_remote_list_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    args.iter().any(|arg| arg != "-v" && arg != "--verbose")
}

pub const GIT_READONLY_SUBCOMMAND_POLICY_ENTRIES_HISTORY: &[(&str, P)] = &[
    (
        "git ls-remote",
        P {
            additional_command_is_dangerous_callback: Some(git_ls_remote_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                none: "-b -h -q -t --branches --exit-code --get-url --heads --quiet --refs --symref --tags",
                string: "--sort",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git merge-base",
        P {
            safe_flags: Some(&FlagSet {
                none: "--all --fork-point --independent --is-ancestor --octopus",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git reflog",
        P {
            additional_command_is_dangerous_callback: Some(git_reflog_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "--date --after --before --since --until --grep",
                none: "--decorate --graph --no-decorate --oneline --relative-date --all --branches --remotes --tags --name-only --name-status --numstat --shortstat --stat",
                number: "-n --max-count",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git remote show",
        P {
            additional_command_is_dangerous_callback: Some(git_remote_show_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                none: "-n",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git remote",
        P {
            additional_command_is_dangerous_callback: Some(git_remote_list_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                none: "-v --verbose",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git rev-list",
        P {
            additional_command_is_dangerous_callback: Some(
                git_revision_format_command_is_dangerous,
            ),
            safe_flags: Some(&FlagSet {
                none: "--all --branches --remotes --tags --abbrev-commit --ancestry-path --count --dense --first-parent --full-history --graph --merges --no-max-parents --no-merges --no-min-parents --oneline --reverse --source --sparse --walk-reflogs",
                string: "--after --before --since --until --format --grep --pretty",
                number: "-n --max-count --abbrev --max-age --max-parents --min-age --min-parents --skip",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git rev-parse",
        P {
            safe_flags: Some(&FlagSet {
                none: "--abbrev-ref --absolute-git-dir --git-common-dir --git-dir --is-bare-repository --is-inside-git-dir --is-inside-work-tree --is-shallow-repository --is-shallow-update --path-prefix --show-cdup --show-prefix --show-superproject-working-tree --show-toplevel --symbolic --symbolic-full-name --verify",
                string: "--short",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git shortlog",
        P {
            additional_command_is_dangerous_callback: Some(
                git_revision_format_command_is_dangerous,
            ),
            safe_flags: Some(&FlagSet {
                none: "--all --branches --remotes --tags -c -e -n -s --committer --email --no-merges --numbered --summary",
                string: "--after --before --since --until --author --format --group",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git show",
        P {
            additional_command_is_dangerous_callback: Some(
                git_revision_format_command_is_dangerous,
            ),
            safe_flags: Some(&GIT_SHOW_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "git stash list",
        P {
            safe_flags: Some(&FlagSet {
                string: "--date",
                none: "--decorate --graph --no-decorate --oneline --relative-date --all --branches --remotes --tags",
                number: "-n --max-count",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git stash show",
        P {
            safe_flags: Some(&FlagSet {
                none: "--name-only --name-status --numstat --shortstat --stat --color --no-color -p -s --no-ext-diff --no-patch --patch --word-diff",
                number: "--abbrev",
                string: "--diff-filter --word-diff-regex",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git status",
        P {
            safe_flags: Some(&GIT_STATUS_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "git tag",
        P {
            additional_command_is_dangerous_callback: Some(git_tag_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                none: "-i -l --column --ignore-case --list --no-column",
                number: "-n",
                string: "--contains --format --merged --no-contains --no-merged --points-at --sort",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git worktree list",
        P {
            safe_flags: Some(&FlagSet {
                none: "-v --porcelain --verbose",
                string: "--expire",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
];
