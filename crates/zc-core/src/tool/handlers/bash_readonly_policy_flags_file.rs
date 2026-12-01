//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-flags-file.ts`:
//! the safe flags of file and text tools. Generated from the original's values by
//! lanes/t2/readonly_tables_gen.ts (see `bash_readonly_policy_types`).

use super::bash_readonly_policy_types::FlagSet;

pub const BASE64_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-D -d -h --decode --help --ignore-garbage --version",
    number: "-b -w --break --wrap",
    string: "-i --input",
    ..FlagSet::EMPTY
};
pub const DATE_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-I -R -u --debug --help --rfc-email --universal --utc --version",
    string: "-d -r --date --iso-8601 --reference --rfc-3339",
    ..FlagSet::EMPTY
};
pub const FD_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-0 -1 -F -H -I -L -V -a -g -h -i -p -q -s --absolute-path --case-sensitive --fixed-strings --follow --full-path --glob --help --hidden --ignore-case --no-ignore --no-ignore-parent --no-ignore-vcs --no-require-git --one-file-system --print0 --prune --quiet --regex --show-errors --strip-cwd-prefix --version",
    string: "-E -S -c -e -o -t --and --base-directory --changed-before --changed-within --color --exclude --extension --format --hyperlink --ignore-file --max-buffer-time --owner --path-separator --search-path --size --type",
    number: "-d -j --batch-size --exact-depth --max-depth --max-results --min-depth --threads",
    ..FlagSet::EMPTY
};
pub const HOSTNAME_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-A -V -a -d -f -h -i -I -s -v --alias --all-fqdns --all-ip-addresses --domain --fqdn --help --ip-address --long --short --verbose --version",
    ..FlagSet::EMPTY
};
pub const SHA_SUM_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-b -c -t -w -z --binary --check --help --ignore-missing --quiet --status --strict --tag --text --version --warn --zero",
    ..FlagSet::EMPTY
};
pub const SORT_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-C -M -R -V -b -c -d -f -g -h -i -m -n -r -s -u -z --check --check-char-order --dictionary-order --general-numeric-sort --help --human-numeric-sort --ignore-case --ignore-leading-blanks --ignore-nonprinting --merge --month-sort --numeric-sort --random-sort --reverse --stable --unique --version --version-sort --zero-terminated",
    string: "-S -k -t --buffer-size --field-separator --key --sort",
    number: "--batch-size --parallel",
    ..FlagSet::EMPTY
};
