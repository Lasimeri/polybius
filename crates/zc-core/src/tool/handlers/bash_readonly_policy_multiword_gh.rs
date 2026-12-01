//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-multiword-gh.ts`:
//! read-only `gh` commands. Generated from the original's values (flag spreads resolved) by
//! lanes/t2/readonly_tables_gen.ts.

use super::bash_readonly_policy_callbacks::gh_command_is_dangerous;
use super::bash_readonly_policy_flags::GH_JSON_REPO_FLAGS;
use super::bash_readonly_policy_types::{FlagSet, P};

pub const READONLY_MULTIWORD_POLICY_ENTRIES_GH: &[(&str, P)] = &[
    (
        "gh issue list",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json -s --app --assignee --author --label --milestone --search --state",
                number: "-L --limit",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh issue status",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&GH_JSON_REPO_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "gh issue view",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json",
                none: "--comments",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh label list",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json -S --order --search --sort",
                number: "-L --limit",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh pr checks",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json",
                none: "--fail-fast --required --watch",
                number: "--interval",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh pr diff",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo --color",
                none: "--name-only --patch",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh pr list",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json -s --app --assignee --author --base --head --label --search --state",
                number: "-L --limit",
                none: "--draft",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh pr status",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json",
                none: "-c --conflict-status",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh pr view",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json",
                none: "--comments",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh release list",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json -O --order",
                number: "-L --limit",
                none: "--exclude-drafts --exclude-pre-releases",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh release view",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&GH_JSON_REPO_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "gh repo view",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "--json",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh run list",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json -b -c -e -s -u -w --branch --commit --created --event --status --user --workflow",
                number: "-L --limit",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh run view",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json -j --job",
                number: "-a --attempt",
                none: "-v --exit-status --log --log-failed --verbose",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh search code",
        P {
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json --extension --filename --language --match --owner --size",
                number: "-L --limit",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh search commits",
        P {
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json --author --author-date --author-email --author-name --committer --committer-date --committer-email --committer-name --hash --order --owner --parent --sort --tree --visibility",
                number: "-L --limit",
                none: "--merge",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh search issues",
        P {
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json --app --assignee --author --closed --commenter --comments --created --interactions --involves --label --language --match --mentions --milestone --order --owner --project --reactions --sort --state --team-mentions --updated --visibility",
                number: "-L --limit",
                none: "--include-prs --locked --no-assignee --no-label --no-milestone --no-project",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh search prs",
        P {
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json -B -H --app --assignee --author --base --checks --closed --commenter --comments --created --head --interactions --involves --label --language --match --mentions --merged-at --milestone --order --owner --project --reactions --review --review-requested --reviewed-by --sort --state --team-mentions --updated --visibility",
                number: "-L --limit",
                none: "--draft --locked --merged --no-assignee --no-label --no-milestone --no-project",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh search repos",
        P {
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json --created --followers --forks --good-first-issues --help-wanted-issues --include-forks --language --license --match --number-topics --order --owner --size --sort --stars --topic --updated --visibility",
                number: "-L --limit",
                none: "--archived",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh workflow list",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo --json",
                number: "-L --limit",
                none: "-a --all",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "gh workflow view",
        P {
            additional_command_is_dangerous_callback: Some(gh_command_is_dangerous),
            safe_flags: Some(&FlagSet {
                string: "-R --repo -r --ref",
                none: "-y --yaml",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
];
