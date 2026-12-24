//! Port of `apps/zcode-cli/packages/cli/src/command-center/handlers/effort.ts` (91 lines):
//! `/effort`.

use zc_json::Maybe;
use zc_json::number::is_js_whitespace;
use zc_tui::types::TuiSubmitPromptResult;

use crate::command_center::effort_options::thought_levels_to_effort_options;
use crate::command_center::model_selection::remember_current_model_selection;
use crate::command_center::types::CommandCenterDeps;

const EFFORT_COMMAND_USAGE: &str = "Use /effort <level>, /variant <level>, or /effort list.";

/// `handleEffortCommand(args, deps)`.
pub fn handle_effort_command(
    args: &str,
    deps: &CommandCenterDeps,
) -> Result<TuiSubmitPromptResult, String> {
    let app = (deps.get_app)()?;
    let current = app.thought_level();
    let levels = match &app.list_thought_levels {
        Some(list) => Some(list()?),
        None => None,
    };
    let (Some(_), Some(set_level), Some(levels)) =
        (&app.get_thought_level, &app.set_thought_level, levels)
    else {
        return Ok(deps.respond("Reasoning effort selection is not available in this client."));
    };
    let effort_options = thought_levels_to_effort_options(&levels, app.locale());
    let answer = |response: String, level: Option<String>| TuiSubmitPromptResult {
        effort_options: Some(effort_options.clone()),
        thought_level: Maybe::from_nullable(level),
        ..deps.respond(response)
    };
    if levels.is_empty() {
        return Ok(answer(
            "Reasoning effort selection is not available for the current model.".to_string(),
            current,
        ));
    }
    let requested = args.trim_matches(is_js_whitespace);
    if requested.is_empty() || requested.to_lowercase() == "list" {
        return Ok(answer(
            format_effort_list(current.as_deref(), &levels),
            current,
        ));
    }
    let level = resolve_requested_level(requested, &levels).unwrap_or(requested);
    Ok(match set_level(level.to_string()) {
        Ok(result) => {
            let warning = remember_current_model_selection(&app, deps);
            answer(
                format!(
                    "Reasoning effort switched to {}.{warning}",
                    result.thought_level
                ),
                Some(result.thought_level),
            )
        }
        Err(message) => answer(
            format!(
                "Unable to switch reasoning effort: {message}. Available efforts: {}.",
                levels.join(", ")
            ),
            current,
        ),
    })
}

fn format_effort_list(current: Option<&str>, levels: &[String]) -> String {
    let mut lines = vec![
        format!(
            "Current reasoning effort: {}.",
            current.unwrap_or("not selected")
        ),
        "Available reasoning efforts:".to_string(),
    ];
    lines.extend(levels.iter().map(|level| {
        let mark = if Some(level.as_str()) == current {
            " (current)"
        } else {
            ""
        };
        format!("- {level}{mark}")
    }));
    lines.push(EFFORT_COMMAND_USAGE.to_string());
    lines.join("\n")
}

/// `resolveRequestedLevel(args, levels)`: the first level equal to the word, or equal without
/// regard to case.
fn resolve_requested_level<'a>(requested: &str, levels: &'a [String]) -> Option<&'a str> {
    levels
        .iter()
        .find(|level| *level == requested || level.to_lowercase() == requested.to_lowercase())
        .map(String::as_str)
}
