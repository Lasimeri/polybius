//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-flags-text.ts`:
//! the safe flags of text search and processing commands, and the shape of an option word.
//! Generated from the original's values (spreads resolved) by lanes/t2/readonly_tables_gen.ts.

use super::bash_readonly_policy_types::FlagSet;

/// `OPTION_PATTERN` (source of `/^-[a-zA-Z0-9_-]/`).
pub const OPTION_PATTERN: &str = "^-[a-zA-Z0-9_-]";

pub const CAT_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-A -E -T -b -e -n -s -t -u -v --number --number-nonblank --show-all --show-ends --show-nonprinting --show-tabs --squeeze-blank",
    ..FlagSet::EMPTY
};
pub const FILE_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-0 -L -b -c -h -i -k -l -n -p -r -s -v --apple --brief --check-encoding --dereference --help --keep-going --list --mime --mime-encoding --mime-type --no-buffer --no-dereference --preserve-date --print0 --raw --special-files --version",
    string: "-F -f -m --exclude --exclude-quiet --magic-file --separator",
    ..FlagSet::EMPTY
};
pub const GREP_SAFE_FLAGS: FlagSet = FlagSet {
    number: "-A -B -C -m --after-context --before-context --context --max-count",
    none: "-E -F -G -H -I -L -P -R -a -b -c -h -i -l -n -o -q -r -s -T -u -U -v -V -w -x -Z -z --basic-regexp --binary --byte-offset --count --dereference-recursive --extended-regexp --files-with-matches --files-without-match --fixed-strings --help --ignore-case --initial-tab --invert-match --line-buffered --line-number --line-regexp --no-group-separator --no-filename --no-ignore-case --no-messages --null --null-data --only-matching --perl-regexp --quiet --recursive --silent --text --unix-byte-offsets --version --with-filename --word-regexp",
    string: "-D -d -e -f --binary-files --color --colour --directories --devices --exclude --exclude-dir --exclude-from --file --group-separator --include --label --regexp",
    ..FlagSet::EMPTY
};
pub const HEAD_TAIL_SAFE_FLAGS: FlagSet = FlagSet {
    number: "-c -n --bytes --lines",
    none: "-q -v --quiet --silent --verbose",
    ..FlagSet::EMPTY
};
pub const JQ_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-C -M -S -c -e -n -r -s --color-output --compact-output --exit-status --monochrome-output --null-input --raw-output --slurp --sort-keys --tab",
    number: "--indent",
    ..FlagSet::EMPTY
};
pub const RG_SAFE_FLAGS: FlagSet = FlagSet {
    number: "-A -B -C -m --after-context --before-context --context --max-count --max-depth",
    none: "-F -H -L -N -S -c -h -i -l -n -s -u -v -w -x --case-sensitive --count --count-matches --files --files-with-matches --fixed-strings --follow --hidden --ignore-case --invert-match --json --line-number --line-regexp --no-filename --no-ignore --no-ignore-parent --no-ignore-vcs --no-line-number --pcre2 --smart-case --unrestricted --with-filename --word-regexp",
    string: "-T -e -g -t --glob --ignore-file --iglob --max-filesize --regexp --sort --sortr --type --type-not",
    ..FlagSet::EMPTY
};
pub const SED_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-E -n -r -s -u -z --debug --help --posix --quiet --regexp-extended --separate --silent --unbuffered --version --zero-terminated",
    string: "-e --expression",
    number: "-l --line-length",
    ..FlagSet::EMPTY
};
pub const TREE_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-A -C -D -F -J -N -Q -S -U -X -a -c -d -f -g -h -i -l -n -p -q -r -s -t -u -v -x --device --dirsfirst --du --fflinks --filesfirst --fromfile --fromtabfile --gitignore --help --hyperlink --ignore-case --inodes --info --matchdirs --metafirst --nolinks --noreport --prune --si --version",
    string: "-H -I -P -T --authority --charset --gitfile --hintro --houtro --infofile --scheme --sort --timefmt",
    number: "-L --filelimit",
    ..FlagSet::EMPTY
};
pub const WC_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-L -c -l -m -w --bytes --chars --lines --max-line-length --words",
    ..FlagSet::EMPTY
};
pub const XARGS_SAFE_FLAGS: FlagSet = FlagSet {
    none: "-0 -r -t -x",
    eof: "-E",
    braces: "-I",
    number: "-L -P -n -s",
    char_: "-d",
    ..FlagSet::EMPTY
};
