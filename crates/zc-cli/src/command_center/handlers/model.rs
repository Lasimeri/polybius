//! Port of `apps/zcode-cli/packages/cli/src/command-center/handlers/model.ts` (112 lines):
//! `/model`.

use zc_json::Maybe;
use zc_shared::model_selection::{ModelSelection, ModelSelectionOptions, parse_model_picker_value};
use zc_tui::types::TuiSubmitPromptResult;

use crate::command_center::effort_options::list_app_effort_options;
use crate::command_center::model_selection::remember_current_model_selection;
use crate::command_center::types::{
    CommandCenterDeps, CommandCenterModelOption, CommandCenterSetModelResult,
};

/// `handleModelCommand(args, deps, selectedRef)`.
pub fn handle_model_command(
    args: &str,
    deps: &CommandCenterDeps,
    selected_ref: Option<&ModelSelection>,
) -> Result<TuiSubmitPromptResult, String> {
    let app = (deps.get_app)()?;
    let current = app.model();
    let options = match &app.list_models {
        Some(list) => Some(list()?),
        None => None,
    };
    let (Some(_), Some(set_model), Some(options)) = (&app.get_model, &app.set_model, options)
    else {
        return Ok(deps.respond("Model selection is not available in this client."));
    };
    if selected_ref.is_none() && matches!(args, "" | "list") {
        return Ok(TuiSubmitPromptResult {
            effort_options: list_app_effort_options(&app)?,
            model: current.clone(),
            thought_level: Maybe::from_nullable(app.thought_level()),
            ..deps.respond(format_model_list(current.as_deref(), &options))
        }
        .with_models(options));
    }
    // The `try` block: an error of any of its steps is the answer.
    let switched = (|| {
        let selection = resolve_tui_model_selection(args, &options, selected_ref)?;
        let level = selection
            .options
            .as_ref()
            .and_then(|options| options.reasoning_level.clone())
            .unwrap_or_default();
        let CommandCenterSetModelResult {
            model,
            thought_level,
            ..
        } = set_model(selection)?;
        let warning = remember_current_model_selection(&app, deps);
        Ok::<_, String>(TuiSubmitPromptResult {
            effort_options: list_app_effort_options(&app)?,
            login_required: Some(false),
            thought_level: Maybe::from_nullable(thought_level.or_else(|| app.thought_level())),
            model: Some(model.clone()),
            ..deps.respond(format!("Model switched to {model} ({level}).{warning}"))
        })
    })();
    Ok(switched
        .unwrap_or_else(|message| TuiSubmitPromptResult {
            model: current,
            thought_level: Maybe::from_nullable(app.thought_level()),
            ..deps.respond(format!("Unable to switch model: {message}"))
        })
        .with_models(options))
}

/// `modelOptions: options`, which every answer after the check carries.
trait WithModels {
    fn with_models(self, options: Vec<CommandCenterModelOption>) -> Self;
}

impl WithModels for TuiSubmitPromptResult {
    fn with_models(self, options: Vec<CommandCenterModelOption>) -> Self {
        TuiSubmitPromptResult {
            model_options: Some(options),
            ..self
        }
    }
}

/// `resolveTuiModelSelection(args, options, selectedRef)`: a new selection the user made takes the
/// catalog's default level; a restored one never comes through here.
pub fn resolve_tui_model_selection(
    args: &str,
    options: &[CommandCenterModelOption],
    selected_ref: Option<&ModelSelection>,
) -> Result<ModelSelection, String> {
    // The exact match against the catalog keeps slashes and dollar signs of a model id literal.
    let exact = || {
        options
            .iter()
            .map(|option| &option.ref_)
            .find(|ref_| format!("{}/{}", ref_.provider_id, ref_.model_id) == args)
    };
    let requested = match selected_ref.or_else(exact) {
        Some(found) => found.clone(),
        None => parse_model_picker_value(args).map_err(|error| error.to_string())?,
    };
    let option = options
        .iter()
        .find(|option| {
            option.ref_.provider_id == requested.provider_id
                && option.ref_.model_id == requested.model_id
        })
        .ok_or_else(|| format!("Model is not available: {args}"))?;
    if let Some(reason) = option
        .disabled_reason
        .as_deref()
        .filter(|reason| !reason.is_empty())
    {
        return Err(reason.to_string());
    }
    let levels = option
        .reasoning
        .as_ref()
        .map_or(&[][..], |reasoning| &reasoning.levels[..]);
    let level = requested
        .options
        .and_then(|options| options.reasoning_level)
        .or_else(|| option.reasoning.as_ref()?.default_level.clone())
        .filter(|level| !level.is_empty() && levels.iter().any(|known| known.value == *level));
    let Some(level) = level else {
        let known: Vec<&str> = levels.iter().map(|level| level.value.as_str()).collect();
        let known = Some(known.join(", ")).filter(|known| !known.is_empty());
        return Err(format!(
            "Select a supported reasoning effort: {}",
            known.as_deref().unwrap_or("none available")
        ));
    };
    Ok(ModelSelection {
        provider_id: requested.provider_id,
        model_id: requested.model_id,
        options: Some(ModelSelectionOptions {
            reasoning_level: Some(level),
        }),
    })
}

fn format_model_list(current: Option<&str>, options: &[CommandCenterModelOption]) -> String {
    let current = current.filter(|model| !model.is_empty());
    let current_line = format!("Current model: {}.", current.unwrap_or("not selected"));
    if options.is_empty() {
        return format!("{current_line}\nNo selectable models are configured.");
    }
    let mut lines = vec![current_line, "Available models:".to_string()];
    lines.extend(options.iter().map(|option| {
        let provider = option
            .provider_label
            .as_deref()
            .unwrap_or(&option.ref_.provider_id);
        // U+2014 is the original's own separator, written as an escape.
        let disabled = match option.disabled_reason.as_deref() {
            Some(reason) if !reason.is_empty() => format!(" \u{2014} {reason}"),
            _ => String::new(),
        };
        format!(
            "- {}/{} ({}; {provider}){disabled}",
            option.ref_.provider_id, option.ref_.model_id, option.label
        )
    }));
    lines.push(
        "Use /model <provider/model> to select a model, then /effort <level> to change reasoning effort."
            .to_string(),
    );
    lines.join("\n")
}
