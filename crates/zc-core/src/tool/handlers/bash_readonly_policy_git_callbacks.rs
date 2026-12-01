//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-git-callbacks.ts`:
//! the checks of read-only git subcommands whose arguments can still write, sign or reach the
//! network.

use super::bash_readonly_policy_callbacks::js_test;

fn arg(args: &[String], index: usize) -> &str {
    args.get(index).map_or("", String::as_str)
}

/// `--format`/`--pretty` with signature placeholders (they run gpg).
pub fn git_revision_format_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    for (index, current) in args.iter().enumerate() {
        let value = match current.find('=') {
            Some(equals) => Some(&current[equals + 1..]),
            None => args.get(index + 1).map(String::as_str),
        };
        let is_format = current == "--format"
            || current == "--pretty"
            || current.starts_with("--format=")
            || current.starts_with("--pretty=");
        if is_format
            && let Some(value) = value
            && !value.is_empty()
            && js_test(r"%[-+ ]?G|%\(\*?signature", value)
        {
            return true;
        }
    }
    false
}

/// `git reflog` subcommands other than `show` and `list`.
pub fn git_reflog_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    let allowed = ["show", "list"];
    let dangerous = ["expire", "delete", "exists", "drop", "write"];
    if let Some(first) = args
        .iter()
        .find(|arg| !arg.is_empty() && !arg.starts_with('-'))
        && !allowed.contains(&first.as_str())
    {
        return true;
    }
    args.iter().any(|arg| dangerous.contains(&arg.as_str()))
}

/// `git ls-remote` with a repository argument (network).
pub fn git_ls_remote_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    let mut after_double_dash = false;
    let mut index = 0;
    while index < args.len() {
        let current = arg(args, index);
        if !after_double_dash && current == "--" {
            after_double_dash = true;
            index += 1;
            continue;
        }
        if !after_double_dash && (current.starts_with('-') || current.is_empty()) {
            if current == "--sort" {
                index += 1;
            }
            index += 1;
            continue;
        }
        return true;
    }
    false
}

/// `git remote show` without `-n` (network) or with anything but one plain remote name.
pub fn git_remote_show_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    let double_dash = args.iter().position(|arg| arg == "--");
    let option_args: &[String] = match double_dash {
        Some(index) => &args[..index],
        None => args,
    };
    let mut positional: Vec<&String> = match double_dash {
        Some(index) => args[index + 1..].iter().collect(),
        None => Vec::new(),
    };
    positional.extend(option_args.iter().filter(|arg| *arg != "-n"));
    if !option_args.iter().any(|arg| arg == "-n") {
        return true;
    }
    if positional.len() != 1 {
        return true;
    }
    !js_test("^[a-zA-Z0-9_][a-zA-Z0-9_-]*$", positional[0])
}

/// `git tag` that would create a tag (no list mode and a positional name).
pub fn git_tag_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    git_list_like_command_is_dangerous(
        args,
        &[
            "--contains",
            "--no-contains",
            "--merged",
            "--no-merged",
            "--points-at",
            "--sort",
            "--format",
            "-n",
        ],
    )
}

/// `git branch` that would create a branch.
pub fn git_branch_command_is_dangerous(_command_text: &str, args: &[String]) -> bool {
    git_list_like_command_is_dangerous(
        args,
        &["--contains", "--no-contains", "--points-at", "--sort"],
    )
}

fn git_list_like_command_is_dangerous(args: &[String], value_flags: &[&str]) -> bool {
    let mut has_list = false;
    let mut after_double_dash = false;
    let mut previous_flag = String::new();
    let mut index = 0;
    while index < args.len() {
        let current = arg(args, index);
        if current.is_empty() {
            index += 1;
            continue;
        }
        if current == "--" && !after_double_dash {
            after_double_dash = true;
            previous_flag.clear();
            index += 1;
            continue;
        }
        if !after_double_dash && current.starts_with('-') {
            let second_is_dash = current.as_bytes().get(1) == Some(&b'-');
            if current == "--list"
                || current == "-l"
                || (!second_is_dash && current[1..].contains('l'))
            {
                has_list = true;
            }
            previous_flag = match current.find('=') {
                Some(equals) => current[..equals].to_string(),
                None => current.to_string(),
            };
            if !current.contains('=') && value_flags.contains(&previous_flag.as_str()) {
                index += 1;
            }
            index += 1;
            continue;
        }
        if !has_list && previous_flag != "--merged" && previous_flag != "--no-merged" {
            return true;
        }
        index += 1;
    }
    false
}
