//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-simple-commands.ts`:
//! the read-only policies of single-word commands, git's global flags, and the commands that
//! are read-only with any arguments. The policy table is generated from the original's values
//! by lanes/t2/readonly_tables_gen.ts; it keeps the original's order (a `Map` there).

use super::bash_readonly_policy_callbacks::{
    date_command_is_dangerous, jq_command_is_dangerous, lsof_command_is_dangerous,
    man_command_is_dangerous, ps_command_is_dangerous, pyright_command_is_dangerous,
    sed_command_is_dangerous, ss_command_is_dangerous, test_command_is_dangerous,
    tput_command_is_dangerous, xargs_command_is_dangerous,
};
use super::bash_readonly_policy_flags::*;
use super::bash_readonly_policy_types::{FlagSet, P};

pub const GIT_GLOBAL_NO_VALUE_FLAGS: [&str; 2] = ["--no-pager", "--paginate"];
pub const GIT_GLOBAL_VALUE_FLAGS: [&str; 0] = [];
pub const GIT_GLOBAL_DANGEROUS_FLAGS: [&str; 11] = [
    "-c",
    "-C",
    "--attr-source",
    "--bare",
    "--config-env",
    "--exec-path",
    "--git-dir",
    "--namespace",
    "--shallow-file",
    "--super-prefix",
    "--work-tree",
];

pub const READONLY_COMMAND_POLICIES: &[(&str, P)] = &[
    (
        "alias",
        P {
            command_only: true,
            ..P::EMPTY
        },
    ),
    (
        "base64",
        P {
            respects_double_dash: Some(false),
            safe_flags: Some(&BASE64_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "cat",
        P {
            safe_flags: Some(&CAT_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "cd",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "cut",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "date",
        P {
            additional_command_is_dangerous_callback: Some(date_command_is_dangerous),
            safe_flags: Some(&DATE_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "diff",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "dirname",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "du",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "echo",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "egrep",
        P {
            safe_flags: Some(&GREP_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "false",
        P {
            command_only: true,
            ..P::EMPTY
        },
    ),
    (
        "fd",
        P {
            safe_flags: Some(&FD_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "file",
        P {
            safe_flags: Some(&FILE_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "find",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "fgrep",
        P {
            safe_flags: Some(&GREP_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "fdfind",
        P {
            safe_flags: Some(&FD_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "grep",
        P {
            safe_flags: Some(&GREP_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "head",
        P {
            safe_flags: Some(&HEAD_TAIL_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "help",
        P {
            safe_flags: Some(&FlagSet {
                none: "-d -m -s",
                ..FlagSet::EMPTY
            }),
            ..P::EMPTY
        },
    ),
    (
        "hexdump",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "hostname",
        P {
            regex: Some("^hostname(?:\\s+(?:-[a-zA-Z]|--[a-zA-Z-]+))*\\s*$"),
            safe_flags: Some(&HOSTNAME_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "id",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "jq",
        P {
            additional_command_is_dangerous_callback: Some(jq_command_is_dangerous),
            safe_flags: Some(&JQ_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "lsof",
        P {
            additional_command_is_dangerous_callback: Some(lsof_command_is_dangerous),
            safe_flags: Some(&LSOF_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "ls",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "man",
        P {
            additional_command_is_dangerous_callback: Some(man_command_is_dangerous),
            safe_flags: Some(&MAN_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "md5sum",
        P {
            safe_flags: Some(&SHA_SUM_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "netstat",
        P {
            safe_flags: Some(&NETSTAT_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "nl",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "pgrep",
        P {
            safe_flags: Some(&PGREP_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "ps",
        P {
            additional_command_is_dangerous_callback: Some(ps_command_is_dangerous),
            safe_flags: Some(&PS_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "pyright",
        P {
            respects_double_dash: Some(false),
            additional_command_is_dangerous_callback: Some(pyright_command_is_dangerous),
            safe_flags: Some(&PYRIGHT_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "printf",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "pwd",
        P {
            command_only: true,
            ..P::EMPTY
        },
    ),
    (
        "readlink",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "realpath",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "rev",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "rg",
        P {
            safe_flags: Some(&RG_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "sed",
        P {
            additional_command_is_dangerous_callback: Some(sed_command_is_dangerous),
            safe_flags: Some(&SED_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "sha1sum",
        P {
            safe_flags: Some(&SHA_SUM_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "sha256sum",
        P {
            safe_flags: Some(&SHA_SUM_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "sort",
        P {
            safe_flags: Some(&SORT_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "ss",
        P {
            additional_command_is_dangerous_callback: Some(ss_command_is_dangerous),
            safe_flags: Some(&SS_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "stat",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "strings",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "tail",
        P {
            safe_flags: Some(&HEAD_TAIL_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "test",
        P {
            respects_double_dash: Some(false),
            additional_command_is_dangerous_callback: Some(test_command_is_dangerous),
            safe_flags: Some(&TEST_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "tput",
        P {
            additional_command_is_dangerous_callback: Some(tput_command_is_dangerous),
            safe_flags: Some(&TPUT_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "tr",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "tree",
        P {
            safe_flags: Some(&TREE_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "true",
        P {
            command_only: true,
            ..P::EMPTY
        },
    ),
    (
        "uniq",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "uname",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "wc",
        P {
            safe_flags: Some(&WC_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "which",
        P {
            allow_any_args: true,
            ..P::EMPTY
        },
    ),
    (
        "whoami",
        P {
            command_only: true,
            ..P::EMPTY
        },
    ),
    (
        "xargs",
        P {
            additional_command_is_dangerous_callback: Some(xargs_command_is_dangerous),
            safe_flags: Some(&XARGS_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "[",
        P {
            respects_double_dash: Some(false),
            additional_command_is_dangerous_callback: Some(test_command_is_dangerous),
            safe_flags: Some(&TEST_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
    (
        "[[",
        P {
            respects_double_dash: Some(false),
            additional_command_is_dangerous_callback: Some(test_command_is_dangerous),
            safe_flags: Some(&TEST_SAFE_FLAGS),
            ..P::EMPTY
        },
    ),
];

pub const READONLY_ALLOW_ANY_ARG_COMMANDS: [&str; 46] = [
    "basename", "cal", "cat", "cmp", "column", "comm", "cut", "df", "diff", "dirname", "du",
    "expand", "expr", "false", "fmt", "fold", "free", "groups", "head", "hexdump", "id", "locale",
    "nl", "nproc", "numfmt", "od", "paste", "pr", "readlink", "realpath", "rev", "seq", "sleep",
    "stat", "strings", "tac", "tail", "tr", "true", "tsort", "type", "uname", "unexpand", "uptime",
    "wc", "which",
];

pub const READONLY_ALLOW_ANY_ARG_COMMAND_PREFIXES: [[&str; 2]; 2] =
    [["docker", "images"], ["docker", "ps"]];
