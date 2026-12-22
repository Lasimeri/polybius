//! Port of `apps/zcode-cli/packages/cli/src/command-center/handlers/expert.ts` (134 lines):
//! `/expert`.

use zc_json::number::is_js_whitespace;
use zc_tui::types::TuiSubmitPromptResult;

use crate::command_center::types::{
    CommandCenterApp, CommandCenterDeps, CommandCenterExpertWorkflowResult, CommandCenterMode,
    CommandCenterRunOptions, TuiSubmitOptions,
};

const UNAVAILABLE: &str = "Expert workflow is not available in this client.";

/// `ParsedExpertCommand`.
enum ParsedExpertCommand {
    Resume(Option<String>),
    Status(Option<String>),
    Stop(Option<String>),
    Start(String),
}

/// `handleExpertCommand(args, deps, options)`.
pub fn handle_expert_command(
    args: &str,
    deps: &CommandCenterDeps,
    options: &TuiSubmitOptions,
) -> Result<TuiSubmitPromptResult, String> {
    let app = (deps.get_app)()?;
    // `status` and `stop` pass on no event sink.
    let quiet = |run_id: Option<String>| CommandCenterRunOptions {
        abort_signal: Some(options.abort_signal.clone()),
        on_event: None,
        run_id,
    };
    let result = match parse_expert_command_args(args) {
        ParsedExpertCommand::Status(run_id) => {
            let Some(status) = &app.expert_workflow_status else {
                return Ok(deps.respond(UNAVAILABLE));
            };
            status(quiet(run_id))?
        }
        ParsedExpertCommand::Stop(run_id) => {
            let Some(stop) = &app.stop_expert_workflow else {
                return Ok(deps.respond(UNAVAILABLE));
            };
            stop(quiet(run_id))?
        }
        ParsedExpertCommand::Resume(run_id) => {
            let Some(resume) = &app.resume_expert_workflow else {
                return Ok(deps.respond(UNAVAILABLE));
            };
            switch_to_yolo(deps, &app)?;
            resume(CommandCenterRunOptions {
                on_event: options.on_event.clone(),
                ..quiet(run_id)
            })?
        }
        ParsedExpertCommand::Start(task) => {
            let Some(run) = &app.run_expert_workflow else {
                return Ok(deps.respond(UNAVAILABLE));
            };
            switch_to_yolo(deps, &app)?;
            run((
                task,
                CommandCenterRunOptions {
                    on_event: options.on_event.clone(),
                    ..quiet(None)
                },
            ))?
        }
    };
    let CommandCenterExpertWorkflowResult {
        response, trace_id, ..
    } = result;
    Ok(TuiSubmitPromptResult {
        trace_id: Some(trace_id.unwrap_or_else(|| app.trace_id.clone())),
        ..deps.respond(response)
    })
}

/// A workflow that runs needs the yolo mode, unless the session is guarded.
fn switch_to_yolo(deps: &CommandCenterDeps, app: &CommandCenterApp) -> Result<(), String> {
    if let Some(set_mode) = &deps.set_mode {
        let mode = deps
            .mode()
            .or_else(|| app.get_mode.as_ref().map(|get| get()));
        if mode != Some(CommandCenterMode::Guarded) {
            set_mode(CommandCenterMode::Yolo)?;
        }
    }
    Ok(())
}

fn parse_expert_command_args(args: &str) -> ParsedExpertCommand {
    let trimmed = args.trim_matches(is_js_whitespace);
    if trimmed.is_empty() {
        return ParsedExpertCommand::Status(None);
    }
    let (first, rest) = trimmed
        .split_once(is_js_whitespace)
        .unwrap_or((trimmed, ""));
    let rest = rest.trim_matches(is_js_whitespace);
    let run_id = (!rest.is_empty()).then(|| rest.to_string());
    match first.to_lowercase().as_str() {
        "status" => ParsedExpertCommand::Status(run_id),
        "resume" => ParsedExpertCommand::Resume(run_id),
        "stop" | "cancel" => ParsedExpertCommand::Stop(run_id),
        _ => ParsedExpertCommand::Start(trimmed.to_string()),
    }
}
