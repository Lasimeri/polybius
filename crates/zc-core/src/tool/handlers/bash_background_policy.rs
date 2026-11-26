//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/bash-background-policy.ts`.

use zc_contracts::tools::bash::BashInput;
use zc_json::number::is_js_whitespace;

/// A command that overruns its time may be moved to the background, unless it was started
/// there, is blank, or is a plain `sleep`.
pub fn is_bash_auto_background_eligible(input: &BashInput) -> bool {
    if input.run_in_background == Some(true) {
        return false;
    }
    let command = input.command.trim_matches(is_js_whitespace);
    if command.is_empty() {
        return false;
    }
    command.split(is_js_whitespace).next() != Some("sleep")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(command: &str, run_in_background: Option<bool>) -> BashInput {
        BashInput {
            command: command.to_string(),
            timeout: None,
            description: None,
            run_in_background,
            dangerously_disable_sandbox: None,
        }
    }

    /// The original's answers (lanes/coord/bash_core_probe.ts).
    #[test]
    fn eligibility_follows_the_first_token() {
        let rows = [
            ("ls", None, true),
            ("sleep 5", None, false),
            ("  sleep 5", None, false),
            ("sleeper", None, true),
            ("", None, false),
            ("  ", None, false),
            ("ls", Some(true), false),
            ("ls", Some(false), true),
            ("sleep\t5", None, false),
        ];
        for (command, background, expected) in rows {
            assert_eq!(
                is_bash_auto_background_eligible(&input(command, background)),
                expected,
                "{command:?} {background:?}"
            );
        }
    }
}
