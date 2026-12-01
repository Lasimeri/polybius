//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-flags-git.ts`:
//! the safe flags of read-only git subcommands. Generated from the original's values (spreads
//! resolved) by lanes/t2/readonly_tables_gen.ts.

use super::bash_readonly_policy_types::FlagSet;

pub const COMMON_GIT_COLOR_FLAGS: FlagSet = FlagSet {
    none: "--color --no-color",
    ..FlagSet::EMPTY
};
pub const COMMON_GIT_COUNT_FLAGS: FlagSet = FlagSet {
    number: "-n --max-count",
    ..FlagSet::EMPTY
};
pub const COMMON_GIT_DATE_FLAGS: FlagSet = FlagSet {
    string: "--after --before --since --until",
    ..FlagSet::EMPTY
};
pub const COMMON_GIT_LOG_STYLE_FLAGS: FlagSet = FlagSet {
    string: "--date",
    none: "--decorate --graph --no-decorate --oneline --relative-date",
    ..FlagSet::EMPTY
};
pub const COMMON_GIT_PATCH_FLAGS: FlagSet = FlagSet {
    none: "-p -s --no-ext-diff --no-patch --patch",
    ..FlagSet::EMPTY
};
pub const COMMON_GIT_REF_FLAGS: FlagSet = FlagSet {
    none: "--all --branches --remotes --tags",
    ..FlagSet::EMPTY
};
pub const COMMON_GIT_STAT_FLAGS: FlagSet = FlagSet {
    none: "--name-only --name-status --numstat --shortstat --stat",
    ..FlagSet::EMPTY
};
pub const GIT_DIFF_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-B -C -D -M -R -l -p -s -u --cached --check --color --color-words --dirstat --exit-code --find-copies --find-copies-harder --find-renames --full-index --function-context --histogram --ignore-all-space --ignore-blank-lines --ignore-space-at-eol --ignore-space-change --irreversible-delete --minimal --name-only --name-status --no-ext-diff --no-index --no-renames --no-color --numstat --patch-with-stat --patience --pickaxe-all --pickaxe-regex --quiet --shortstat --staged --stat --summary --word-diff",
    string: "-G -O -S --diff-algorithm --diff-filter --relative --word-diff-regex --ws-error-highlight",
    number: "--inter-hunk-context",
    ..FlagSet::EMPTY
};
pub const GIT_GREP_SAFE_FLAGS: FlagSet = FlagSet {
    number: "-A -B -C --after-context --context --max-depth --threads",
    none: "-E -F -G -H -L -P -c -h -i -l -n -o -q -v -w --and --basic-regexp --break --cached --color --count --extended-regexp --files-with-matches --files-without-match --fixed-strings --full-name --heading --ignore-case --invert-match --line-number --no-color --no-index --not --only-matching --or --perl-regexp --quiet --recurse-submodules --untracked --word-regexp",
    string: "-e",
    ..FlagSet::EMPTY
};
pub const GIT_LOG_SAFE_FLAGS: FlagSet = FlagSet {
    string: "--date --after --before --since --until -G -S --author --committer --diff-filter --format --grep --pretty",
    none: "--decorate --graph --no-decorate --oneline --relative-date --all --branches --remotes --tags --name-only --name-status --numstat --shortstat --stat --color --no-color -p -s --no-ext-diff --no-patch --patch --abbrev-commit --ancestry-path --author-date-order --boundary --cherry-mark --cherry-pick --date-order --dense --first-parent --full-history --left-right --merges --no-max-parents --no-merges --no-min-parents --no-walk --pickaxe-all --pickaxe-regex --reverse --simplify-merges --source --sparse --topo-order --walk-reflogs",
    number: "-n --max-count --max-age --min-age --skip",
    ..FlagSet::EMPTY
};
pub const GIT_SHOW_SAFE_FLAGS: FlagSet = FlagSet {
    string: "--date --diff-filter --format --pretty --word-diff-regex",
    none: "--decorate --graph --no-decorate --oneline --relative-date --name-only --name-status --numstat --shortstat --stat --color --no-color -p -s --no-ext-diff --no-patch --patch -m --abbrev-commit --color-words --first-parent --quiet --raw --word-diff",
    ..FlagSet::EMPTY
};
pub const GIT_STATUS_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-b -s --ahead-behind --branch --column --ignored --long --no-ahead-behind --no-column --no-renames --porcelain --renames --short --verbose -v",
    string: "-M -u --find-renames --ignore-submodules --untracked-files",
    ..FlagSet::EMPTY
};
