//! Port of `apps/zcode-cli/packages/cli/src/command-center/history.ts` (24 lines): which slash
//! commands go into the input history.

use zc_json::number::is_js_whitespace;
use zc_tui::types::TuiPromptInput;

use crate::command_center::slash_command_types::{KnownSlashCommand, SlashCommand};
use crate::command_center::types::CommandCenterDeps;

/// The words of `API_KEY_LOGIN_PATTERN`: a `/login` with one of them holds a key.
const API_KEY_LOGIN_WORDS: [&str; 2] = ["bigmodel-coding-plan-api-key", "zai-coding-plan-api-key"];

/// `recordSlashCommandInHistory(deps, input, command)`: a failed write is not an error, the
/// command does not depend on its place in the history.
pub fn record_slash_command_in_history(
    deps: &CommandCenterDeps,
    input: &str,
    command: &SlashCommand,
) {
    if let Some(record) = &deps.record_input_history
        && should_record_slash_command(command)
    {
        let _ = record(TuiPromptInput::Text(input.to_string()));
    }
}

/// Every command but a `/login` with a key: the login itself is not in this program, but a key
/// typed there out of habit must not stay in the history either.
fn should_record_slash_command(command: &SlashCommand) -> bool {
    command.name != Some(KnownSlashCommand::Login)
        || !command
            .args
            .split(is_js_whitespace)
            .any(|word| API_KEY_LOGIN_WORDS.contains(&word))
}
