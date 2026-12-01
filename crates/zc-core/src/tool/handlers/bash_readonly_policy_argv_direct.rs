//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-argv-direct.ts`:
//! commands the policy decides from their argv directly (`find`, `printf`, `history`, exact
//! version queries, `docker images|ps`).

use super::bash_readonly_policy_callbacks::{has_dangerous_docker_option, js_test};
use super::bash_readonly_policy_commands::READONLY_ALLOW_ANY_ARG_COMMAND_PREFIXES;

const FIND_WRITE_OPTIONS: [&str; 10] = [
    "-delete",
    "-exec",
    "-execdir",
    "-files0-from",
    "-fls",
    "-fprint",
    "-fprint0",
    "-fprintf",
    "-ok",
    "-okdir",
];

/// A `find` action that writes or runs something.
pub fn is_find_write_option(word: &str) -> bool {
    FIND_WRITE_OPTIONS.contains(&word)
}

const FIND_VALUE_OPTIONS: [&str; 45] = [
    "-Bmin",
    "-Bnewer",
    "-Btime",
    "-D",
    "-amin",
    "-anewer",
    "-atime",
    "-cmin",
    "-cnewer",
    "-context",
    "-ctime",
    "-f",
    "-flags",
    "-fstype",
    "-gid",
    "-group",
    "-ilname",
    "-iname",
    "-inum",
    "-ipath",
    "-iregex",
    "-iwholename",
    "-lname",
    "-links",
    "-maxdepth",
    "-mindepth",
    "-mmin",
    "-mnewer",
    "-mtime",
    "-name",
    "-newer",
    "-path",
    "-perm",
    "-printf",
    "-regex",
    "-regextype",
    "-samefile",
    "-size",
    "-type",
    "-used",
    "-user",
    "-wholename",
    "-xattrname",
    "-xtype",
    "-uid",
];

const READONLY_EXACT_ARGV_COMMANDS: [&[&str]; 5] = [
    &["ip", "addr"],
    &["node", "-v"],
    &["node", "--version"],
    &["python", "--version"],
    &["python3", "--version"],
];

/// `evaluateDirectReadonlyArgv`: `Some(verdict)` for the commands decided here.
pub fn evaluate_direct_readonly_argv(argv: &[String]) -> Option<bool> {
    let first = argv.first().map(String::as_str);
    let second = argv.get(1).map_or("", String::as_str);
    if READONLY_EXACT_ARGV_COMMANDS
        .iter()
        .any(|expected| argv.len() == expected.len() && starts_with_words(argv, expected))
    {
        return Some(true);
    }
    if first == Some("docker")
        && READONLY_ALLOW_ANY_ARG_COMMAND_PREFIXES
            .iter()
            .any(|expected| argv.len() >= expected.len() && starts_with_words(argv, expected))
    {
        return Some(!has_dangerous_docker_option(argv));
    }
    match first {
        Some("printf") => Some(is_safe_printf_argv(argv)),
        Some("find") => Some(is_safe_find_argv(argv)),
        Some("history") => Some(argv.len() == 1 || (argv.len() == 2 && js_test(r"^\d+$", second))),
        Some("arch") => {
            Some(argv.len() == 1 || (argv.len() == 2 && (second == "-h" || second == "--help")))
        }
        Some("ifconfig") => {
            Some(argv.len() == 1 || (argv.len() == 2 && js_test("^[a-zA-Z]", second)))
        }
        _ => None,
    }
}

fn starts_with_words(argv: &[String], expected: &[&str]) -> bool {
    expected
        .iter()
        .enumerate()
        .all(|(index, word)| argv.get(index).is_some_and(|value| value == word))
}

fn is_safe_printf_argv(argv: &[String]) -> bool {
    if argv
        .get(1)
        .is_some_and(|word| word.starts_with('-') && word != "--")
    {
        return false;
    }
    let format_index = if argv.get(1).is_some_and(|word| word == "--") {
        2
    } else {
        1
    };
    let format = argv.get(format_index).map_or("", String::as_str);
    if format.contains('$') {
        return false;
    }
    let normalized = format.replace("%%", "");
    if js_test(r"%[^%a-zA-Z]*(?:hh|ll|[lLhqjzZt])?\\[0-7xX]", &normalized) {
        return false;
    }
    if js_test(r"\\[uU]", &normalized) {
        return false;
    }
    let numeric_format = js_test(
        r"%[-+ 0#']*[0-9.*]*(?:hh|ll|[lLhqjzZt])?[diouxXeEfFgGaAn]",
        &normalized,
    );
    if numeric_format || js_test(r"%[^%a-zA-Z]*\*", &normalized) {
        for value in argv.iter().skip(format_index + 1) {
            if value.contains('[') || value.contains('`') || value.contains("$(") {
                return false;
            }
            if !js_test(
                r"^[-+]?(0[xX][0-9a-fA-F]+|[0-9]+#[0-9a-zA-Z]+|[0-9]*\.?[0-9]+([eE][-+]?[0-9]+)?)$",
                value,
            ) {
                return false;
            }
        }
    }
    true
}

fn is_safe_find_argv(argv: &[String]) -> bool {
    let mut index = 1;
    while index < argv.len() {
        let word = argv[index].as_str();
        if is_find_write_option(word) {
            return false;
        }
        if FIND_VALUE_OPTIONS.contains(&word) || js_test("^-newer[aBcm][aBcmt]$", word) {
            index += 2;
            continue;
        }
        index += 1;
    }
    true
}
