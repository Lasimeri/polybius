//! Port of `apps/zcode-cli/packages/cli/src/command-center/handlers/mode.ts` (40 lines): `/mode`.

use zc_tui::types::TuiSubmitPromptResult;

use crate::command_center::modes::{
    format_available_command_center_modes, switchable_command_center_mode,
};
use crate::command_center::types::{CommandCenterDeps, CommandCenterMode};

/// `handleModeCommand(args, deps)`.
pub fn handle_mode_command(
    args: &str,
    deps: &CommandCenterDeps,
) -> Result<TuiSubmitPromptResult, String> {
    let current = deps.mode().unwrap_or(CommandCenterMode::Build);
    let answer = |mode: CommandCenterMode, response: String| TuiSubmitPromptResult {
        mode: Some(mode),
        response,
        ..TuiSubmitPromptResult::default()
    };
    let modes = format_available_command_center_modes();
    if args.is_empty() {
        return Ok(answer(
            current,
            format!(
                "Current mode: {}. Available modes: {modes}.",
                current.as_str()
            ),
        ));
    }
    let Some(requested) = switchable_command_center_mode(&args.to_lowercase()) else {
        return Ok(answer(
            current,
            format!("Unsupported mode: {args}. Available modes: {modes}."),
        ));
    };
    let Some(set_mode) = &deps.set_mode else {
        return Ok(answer(
            current,
            "Mode switching is not available in this client.".to_string(),
        ));
    };
    let next = set_mode(requested)?;
    Ok(answer(next, format!("Mode switched to {}.", next.as_str())))
}
