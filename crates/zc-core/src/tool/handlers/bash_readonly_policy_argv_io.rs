//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-readonly-policy-argv-io.ts`:
//! environment assignments, redirections and command wrappers a read-only command may have.

use super::bash_command_parser::BashCommandInvocation;
use super::bash_readonly_policy_callbacks::js_test;

const SAFE_ENV_ASSIGNMENTS: [&str; 39] = [
    "ANTHROPIC_API_KEY",
    "BLOCK_SIZE",
    "BLOCKSIZE",
    "CGO_ENABLED",
    "CHARSET",
    "CI",
    "CLICOLOR",
    "CLICOLOR_FORCE",
    "COLORTERM",
    "COLUMNS",
    "DEBIAN_FRONTEND",
    "FORCE_COLOR",
    "GCC_COLORS",
    "GIT_TERMINAL_PROMPT",
    "GO111MODULE",
    "GOARCH",
    "GOEXPERIMENT",
    "GOOS",
    "GREP_COLOR",
    "GREP_COLORS",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_TIME",
    "LINES",
    "LSCOLORS",
    "LS_COLORS",
    "NO_COLOR",
    "NODE_ENV",
    "PYTEST_DEBUG",
    "PYTEST_DISABLE_PLUGIN_AUTOLOAD",
    "PYTHONDONTWRITEBYTECODE",
    "PYTHONUNBUFFERED",
    "RUST_BACKTRACE",
    "RUST_LOG",
    "TERM",
    "TIME_STYLE",
    "TZ",
];

/// Every assignment in front of the command sets a harmless variable.
pub fn are_env_assignments_allowed(command_part: &BashCommandInvocation) -> bool {
    command_part.env_assignments.iter().all(|assignment| {
        assignment
            .name
            .as_deref()
            .is_some_and(|name| SAFE_ENV_ASSIGNMENTS.contains(&name))
    })
}

const SAFE_INPUT_REDIRECTS: [&str; 4] = ["<", "<<", "<&", "<<<"];

/// Every redirection only reads, duplicates a descriptor, or goes to `/dev/null`.
pub fn are_redirects_allowed(command_part: &BashCommandInvocation) -> bool {
    for redirect in &command_part.redirects {
        if is_unsafe_device_redirect_target(&redirect.target) {
            return false;
        }
        if redirect.operator == ">&" && js_test(r"^\d+$", &redirect.target) {
            continue;
        }
        if redirect.target == "/dev/null" {
            continue;
        }
        if SAFE_INPUT_REDIRECTS.contains(&redirect.operator.as_str()) {
            if is_unsafe_windows_unc_path(&redirect.target) {
                return false;
            }
            continue;
        }
        return false;
    }
    true
}

fn is_unsafe_device_redirect_target(target: &str) -> bool {
    js_test(r"^\/dev\/(?:tcp|udp)\/", target)
}

/// `//host...` or `\\host...` (a network path on Windows).
pub fn is_unsafe_windows_unc_path(value: &str) -> bool {
    js_test(r"^(?:\/\/|\\\\)[^/\\]", value)
}

/// argv with leading `command [-p] [--]`, `builtin [--]` and `noglob` removed.
pub fn strip_safe_command_wrappers(argv: &[String]) -> Vec<String> {
    let mut stripped: Vec<String> = argv.to_vec();
    loop {
        match stripped.first().map(String::as_str) {
            Some("command") => {
                let mut index = 1;
                while stripped
                    .get(index)
                    .is_some_and(|word| js_test("^-p+$", word))
                {
                    index += 1;
                }
                if stripped.get(index).is_some_and(|word| word == "--") {
                    index += 1;
                }
                if index >= stripped.len() || stripped[index].starts_with('-') {
                    return stripped;
                }
                stripped.drain(..index);
            }
            Some("builtin") => {
                let index = if stripped.get(1).is_some_and(|word| word == "--") {
                    2
                } else {
                    1
                };
                if index >= stripped.len() {
                    return stripped;
                }
                stripped.drain(..index);
            }
            Some("noglob") => {
                if stripped.len() <= 1 {
                    return stripped;
                }
                stripped.remove(0);
            }
            _ => return stripped,
        }
    }
}
