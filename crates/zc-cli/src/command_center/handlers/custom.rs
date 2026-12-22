//! Port of `apps/zcode-cli/packages/cli/src/command-center/handlers/custom.ts` (17 lines).

use zc_tui::types::{TuiPromptInput, TuiSubmitPromptResult};

use crate::command_center::metadata::attach_current_session_metadata;
use crate::command_center::types::{CommandCenterDeps, TuiSubmitOptions};
use crate::command_center_custom::build_custom_command_prompt;

/// `handleCustomCommand(name, args, deps, options)`: `None` when there is no such command (or its
/// text is empty).
pub fn handle_custom_command(
    name: &str,
    args: &str,
    deps: &CommandCenterDeps,
    options: &TuiSubmitOptions,
) -> Result<Option<TuiSubmitPromptResult>, String> {
    let load = deps.load_custom_command.as_deref();
    let prompt = build_custom_command_prompt(name, args, load.map(|load| load as _))?;
    let Some(prompt) = prompt.filter(|prompt| !prompt.is_empty()) else {
        return Ok(None);
    };
    let app = (deps.get_app)()?;
    let result = (app.submit_prompt)(&TuiPromptInput::Text(prompt), options)?;
    Ok(Some(attach_current_session_metadata(result, deps, &app)))
}
