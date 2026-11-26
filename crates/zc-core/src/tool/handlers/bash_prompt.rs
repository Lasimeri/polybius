//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-prompt.ts`: the description of
//! the Bash tool as the model sees it.

/// What the description depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BashProviderDescriptionInput {
    /// The default time limit, in milliseconds.
    pub default_timeout_ms: f64,
    /// The embedded search tools are offered, so `find` and `grep` are not discouraged.
    pub embedded_search_enabled: bool,
    /// The largest time limit, in milliseconds.
    pub max_timeout_ms: f64,
}

/// The description of the Bash tool.
pub fn create_bash_provider_description(input: BashProviderDescriptionInput) -> String {
    let avoid_commands = if input.embedded_search_enabled {
        "`cat`, `head`, `tail`, `sed`, `awk`, or `echo`"
    } else {
        "`find`, `grep`, `cat`, `head`, `tail`, `sed`, `awk`, or `echo`"
    };

    [
        "Executes a bash command and returns its output.".to_string(),
        String::new(),
        "- Working directory persists between calls, but prefer absolute paths \u{2014} `cd` in a compound command can trigger a permission prompt. Shell state (env vars, functions) does not persist; the shell is initialized from the user's profile.".to_string(),
        format!("- IMPORTANT: Avoid using this tool to run {avoid_commands} commands, unless explicitly instructed or after you have verified that a dedicated tool cannot accomplish your task. Instead, use the appropriate dedicated tool as this will provide a much better experience for the user."),
        format!(
            "- `timeout` is in milliseconds: default {}, max {}.",
            zc_json::number::to_js_string(input.default_timeout_ms),
            zc_json::number::to_js_string(input.max_timeout_ms)
        ),
        "- `run_in_background` runs the command detached: it keeps running across turns and re-invokes you when it exits. No `&` needed.".to_string(),
        String::new(),
        "# Git".to_string(),
        "- Interactive flags (`-i`, e.g. `git rebase -i`, `git add -i`) are not supported in this environment.".to_string(),
        "- Use the `gh` CLI for GitHub operations (PRs, issues, API).".to_string(),
        "- Commit or push only when the user asks. If on the default branch, branch first.".to_string(),
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Bash description in the request captured from the original program
    /// (ref/golden/req-001.json), which ran with the default limits and with embedded search on.
    const CAPTURED: &str = "Executes a bash command and returns its output.\n\n- Working directory persists between calls, but prefer absolute paths \u{2014} `cd` in a compound command can trigger a permission prompt. Shell state (env vars, functions) does not persist; the shell is initialized from the user's profile.\n- IMPORTANT: Avoid using this tool to run `cat`, `head`, `tail`, `sed`, `awk`, or `echo` commands, unless explicitly instructed or after you have verified that a dedicated tool cannot accomplish your task. Instead, use the appropriate dedicated tool as this will provide a much better experience for the user.\n- `timeout` is in milliseconds: default 120000, max 600000.\n- `run_in_background` runs the command detached: it keeps running across turns and re-invokes you when it exits. No `&` needed.\n\n# Git\n- Interactive flags (`-i`, e.g. `git rebase -i`, `git add -i`) are not supported in this environment.\n- Use the `gh` CLI for GitHub operations (PRs, issues, API).\n- Commit or push only when the user asks. If on the default branch, branch first.";

    #[test]
    fn the_description_equals_the_one_the_original_sent() {
        let description = create_bash_provider_description(BashProviderDescriptionInput {
            default_timeout_ms: 120_000.0,
            embedded_search_enabled: true,
            max_timeout_ms: 600_000.0,
        });
        assert_eq!(description, CAPTURED);
    }

    #[test]
    fn without_embedded_search_find_and_grep_are_listed_and_limits_print_as_numbers() {
        let description = create_bash_provider_description(BashProviderDescriptionInput {
            default_timeout_ms: 30_000.0,
            embedded_search_enabled: false,
            max_timeout_ms: 900_000.5,
        });
        assert!(description.contains(
            "to run `find`, `grep`, `cat`, `head`, `tail`, `sed`, `awk`, or `echo` commands"
        ));
        assert!(description.contains("default 30000, max 900000.5."));
    }

    /// The Bash description with embedded search off and the default limits, printed by the
    /// original (`createBashToolEntry({ embeddedSearchEnabled: false })`,
    /// lanes/t2/search_probe.ts `bash description`).
    const EMBEDDED_SEARCH_OFF: &str = "Executes a bash command and returns its output.\n\n- Working directory persists between calls, but prefer absolute paths \u{2014} `cd` in a compound command can trigger a permission prompt. Shell state (env vars, functions) does not persist; the shell is initialized from the user's profile.\n- IMPORTANT: Avoid using this tool to run `find`, `grep`, `cat`, `head`, `tail`, `sed`, `awk`, or `echo` commands, unless explicitly instructed or after you have verified that a dedicated tool cannot accomplish your task. Instead, use the appropriate dedicated tool as this will provide a much better experience for the user.\n- `timeout` is in milliseconds: default 120000, max 600000.\n- `run_in_background` runs the command detached: it keeps running across turns and re-invokes you when it exits. No `&` needed.\n\n# Git\n- Interactive flags (`-i`, e.g. `git rebase -i`, `git add -i`) are not supported in this environment.\n- Use the `gh` CLI for GitHub operations (PRs, issues, API).\n- Commit or push only when the user asks. If on the default branch, branch first.";

    #[test]
    fn the_embedded_search_off_description_equals_the_original() {
        let description = create_bash_provider_description(BashProviderDescriptionInput {
            default_timeout_ms: 120_000.0,
            embedded_search_enabled: false,
            max_timeout_ms: 600_000.0,
        });
        assert_eq!(description, EMBEDDED_SEARCH_OFF);
    }
}
