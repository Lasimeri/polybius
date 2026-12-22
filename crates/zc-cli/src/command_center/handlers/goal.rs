//! Port of `apps/zcode-cli/packages/cli/src/command-center/handlers/goal.ts` (142 lines): `/goal`.

use zc_json::Maybe;
use zc_json::number::is_js_whitespace;
use zc_tui::types::TuiSubmitPromptResult;

use crate::command_center::metadata::attach_current_session_metadata;
use crate::command_center::selections::build_target_replace_selection;
use crate::command_center::types::{
    CommandCenterApp, CommandCenterDeps, CommandCenterMode, CommandCenterRunOptions,
    CommandCenterSetTarget, CommandCenterTarget, CommandCenterTargetStatus, TuiSubmitOptions,
};
use crate::command_center::utils::split_args;

const PLAN_MODE_GOAL_CONTINUATION_SKIPPED_MESSAGE: &str =
    "Plan mode 下已记录 goal，但不会自动继续。";

/// `handleTargetCommand(args, deps, options)`.
pub fn handle_target_command(
    args: &str,
    deps: &CommandCenterDeps,
    options: &TuiSubmitOptions,
) -> Result<TuiSubmitPromptResult, String> {
    let app = (deps.get_app)()?;
    let trimmed = args.trim_matches(is_js_whitespace);
    let (Some(read), Some(set), Some(update_status), Some(clear)) = (
        &app.read_target,
        &app.set_target,
        &app.update_target_status,
        &app.clear_target,
    ) else {
        return Ok(deps.respond("Goal management is not available in this client."));
    };

    if trimmed.is_empty() {
        let target = read()?;
        return Ok(deps.respond(format_target_summary(target.as_ref())));
    }

    let action = split_args(trimmed).into_iter().next().unwrap_or_default();
    match action.as_str() {
        "pause" => {
            let target = update_status(CommandCenterTargetStatus::Paused)?;
            return Ok(deps.respond(target.map_or_else(
                || "No goal to pause.".to_string(),
                |target| format_target_changed("Goal paused", &target),
            )));
        }
        "resume" => {
            return match update_status(CommandCenterTargetStatus::Active)? {
                None => Ok(deps.respond("No goal to resume.")),
                Some(target) => {
                    continue_target_after_change("Goal resumed", &target, &app, deps, options)
                }
            };
        }
        "clear" => {
            return Ok(deps.respond(if clear()? {
                "Goal cleared."
            } else {
                "No goal to clear."
            }));
        }
        _ => {}
    }

    let force_replace = action == "replace";
    // `trimmed.replace(/^replace\s*/i, "").trim()`: the action is the first word, so what the
    // pattern takes away is its seven letters and the white space after them.
    let objective = if force_replace {
        trimmed["replace".len()..].trim_matches(is_js_whitespace)
    } else {
        trimmed
    };
    if force_replace && objective.is_empty() {
        return Ok(deps.respond("Usage: /goal replace <objective>"));
    }
    if !force_replace && let Some(existing) = read()? {
        return Ok(TuiSubmitPromptResult {
            selection: Some(build_target_replace_selection(&existing, objective)),
            ..deps.respond("A goal already exists. Confirm replacement to overwrite it.")
        });
    }
    let target = set(CommandCenterSetTarget {
        objective: objective.to_string(),
        status: Some(CommandCenterTargetStatus::Active),
        token_budget: Maybe::Absent,
    })?;
    continue_target_after_change("Goal active", &target, &app, deps, options)
}

fn continue_target_after_change(
    title: &str,
    target: &CommandCenterTarget,
    app: &CommandCenterApp,
    deps: &CommandCenterDeps,
    options: &TuiSubmitOptions,
) -> Result<TuiSubmitPromptResult, String> {
    let Some(continue_active) = &app.continue_active_target else {
        return Ok(deps.respond(format_target_changed(title, target)));
    };
    let continuation = continue_active(CommandCenterRunOptions {
        abort_signal: Some(options.abort_signal.clone()),
        on_event: options.on_event.clone(),
        run_id: None,
    })?;
    Ok(match continuation {
        Some(result) => attach_current_session_metadata(result, deps, app),
        None => {
            let mut response = format_target_changed(title, target);
            if deps.mode() == Some(CommandCenterMode::Plan) {
                response.push_str("\n\n");
                response.push_str(PLAN_MODE_GOAL_CONTINUATION_SKIPPED_MESSAGE);
            }
            deps.respond(response)
        }
    })
}

fn format_target_summary(target: Option<&CommandCenterTarget>) -> String {
    match target {
        None => "No goal is set. Use /goal <objective> to set one.".to_string(),
        Some(target) => format_target_changed(&format!("Goal {}", target.status.as_str()), target),
    }
}

fn format_target_changed(title: &str, target: &CommandCenterTarget) -> String {
    let mut lines = vec![
        title.to_string(),
        format!("Objective: {}", target.objective),
    ];
    if target.tokens_used.is_some() || !matches!(target.token_budget, Maybe::Absent) {
        let budget = match &target.token_budget {
            Maybe::Value(budget) => budget.to_string(),
            _ => "none".to_string(),
        };
        lines.push(format!(
            "Usage: {} tokens / {budget}",
            target.tokens_used.unwrap_or(0)
        ));
    }
    if let Some(seconds) = target.time_used_seconds {
        lines.push(format!("Time: {seconds} seconds"));
    }
    lines.join("\n")
}
