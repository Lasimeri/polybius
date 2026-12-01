//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-git-subcommands-core.ts`:
//! read-only git subcommands (blame to ls-files). Generated from the original's values (flag
//! spreads resolved) by lanes/t2/readonly_tables_gen.ts.

use super::bash_readonly_policy_callbacks::{
    git_branch_command_is_dangerous, git_revision_format_command_is_dangerous,
};
use super::bash_readonly_policy_flags::{
    GIT_DIFF_SAFE_FLAGS, GIT_GREP_SAFE_FLAGS, GIT_LOG_SAFE_FLAGS,
};
use super::bash_readonly_policy_types::{FlagSet, P};

pub const GIT_READONLY_SUBCOMMAND_POLICY_ENTRIES_CORE: &[(&str, P)] = &[
    (
        "git blame",
        P {
            safe_flags: Some(&FlagSet {
                none: "--color --no-color -C -M -e -f -l -n -p -s -t -w --incremental --line-porcelain --porcelain --root --score-debug --show-email --show-name --show-number --show-stats",
                string: "-L --date --ignore-rev --ignore-revs-file",
                number: "--abbrev",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git branch",
        P {
            additional_command_is_dangerous_callback: Some(git_branch_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                none: "-a -i -l -r -v -vv --all --color --column --ignore-case --list --merged --no-abbrev --no-color --no-column --no-merged --remotes --show-current --verbose",
                number: "--abbrev",
                string: "--contains --no-contains --points-at --sort",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git cat-file",
        P {
            safe_flags: Some(&FlagSet {
                none: "-e -p -s -t --allow-undetermined-type --batch-check",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git config --get",
        P {
            safe_flags: Some(&FlagSet {
                none: "-z --bool --bool-or-int --expiry-date --global --int --local --name-only --null --path --show-origin --show-scope --system --worktree",
                string: "--default --type",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git describe",
        P {
            safe_flags: Some(&FlagSet {
                number: "--abbrev --candidates",
                none: "--always --broken --contains --dirty --exact-match --first-match --long --tags",
                string: "--exclude --match",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git diff",
        P {
            safe_flags: Some(&GIT_DIFF_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "git for-each-ref",
        P {
            additional_command_is_dangerous_callback: Some(
                git_revision_format_command_is_dangerous,
            ),
            safe_flags: Some(&FlagSet {
                string: "--contains --format --merged --no-contains --no-merged --points-at --sort",
                number: "--count",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "git grep",
        P {
            safe_flags: Some(&GIT_GREP_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "git log",
        P {
            allow_compact_numeric_count_flag: true,
            additional_command_is_dangerous_callback: Some(
                git_revision_format_command_is_dangerous,
            ),
            safe_flags: Some(&GIT_LOG_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "git ls-files",
        P {
            safe_flags: Some(&FlagSet {
                none: "-c -d -f -i -k -m -o -s -t -u -v -z --cached --debug --deleted --directory --eol --error-unmatch --exclude-standard --full-name --ignored --killed --modified --no-empty-directory --others --recurse-submodules --stage --unmerged",
                string: "-x -X --exclude --exclude-from --exclude-per-directory",
                number: "--abbrev",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
];
