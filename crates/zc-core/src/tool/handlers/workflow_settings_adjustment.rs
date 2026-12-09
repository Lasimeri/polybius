//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/workflow-settings-adjustment.ts`
//! (200 lines): the settings a user adjusts in the CreateWorkflow / AmendWorkflow confirmation
//! window (subagent model, max concurrency): the back-fill block `resolveInput` writes, the
//! application of the window's answer to the normalised input, and the result sentences (see
//! docs/dynamic-workflow/launch.md "Adjusting the settings in the window").
//!
//! Differences: `WorkflowInputSchemaLike` is a `zc_schema::Schema` (`parse(..).is_ok()` for
//! `safeParse(..).success`). `port.defaultConcurrency?.()` is
//! `implements(DefaultConcurrency)` then `default_concurrency()`; a port error there reads as
//! absent (the original would throw out of `resolveInput`). `includeWhen` is an optional
//! closure (absent = always). `describeWorkflowRunSettings` takes its options as a struct of
//! closures.

use serde_json::{Map, Value};
use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunOptionalMethod;
use zc_contracts::tools::workflow_settings::{
    WorkflowAdjustableSettings, WorkflowSettingsAdjustment, parse_workflow_settings_adjustment,
};
use zc_json::maybe::Maybe;

use crate::tool::types::{
    ToolHandlerFailure, ToolInputResolutionContext, ToolInputResolutionResult,
};

/// `workflowAdjustableSettings(context)`: written only when the run port is present.
pub fn workflow_adjustable_settings(
    context: &ToolInputResolutionContext,
) -> Option<WorkflowAdjustableSettings> {
    let port = context.dynamic_workflow_run_port.as_ref()?;
    let default_concurrency =
        if port.implements(DynamicWorkflowRunOptionalMethod::DefaultConcurrency) {
            port.default_concurrency().ok()
        } else {
            None
        };
    Some(WorkflowAdjustableSettings {
        subagent_model: context.model_catalog_port.is_some(),
        concurrency_ceiling: default_concurrency,
    })
}

/// The `includeWhen` predicate of `withWorkflowAdjustableSettings`.
pub type WorkflowSettingsIncludeWhen<'a> = &'a dyn Fn(&Map<String, Value>) -> bool;

/// `withWorkflowAdjustableSettings(resolution, context, includeWhen)`: overwrites the model's
/// value unconditionally.
pub fn with_workflow_adjustable_settings(
    resolution: ToolInputResolutionResult,
    context: &ToolInputResolutionContext,
    include_when: Option<WorkflowSettingsIncludeWhen<'_>>,
) -> ToolInputResolutionResult {
    let ToolInputResolutionResult::Resolved { input } = &resolution else {
        return resolution;
    };
    let Some(object) = input.as_object() else {
        return resolution;
    };
    let mut rest = object.clone();
    rest.shift_remove("adjustable_settings");
    let block = if include_when.is_none_or(|include_when| include_when(&rest)) {
        workflow_adjustable_settings(context)
    } else {
        None
    };
    if let Some(block) = block
        && let Ok(block) = serde_json::to_value(block)
    {
        rest.insert("adjustable_settings".to_string(), block);
    }
    ToolInputResolutionResult::Resolved {
        input: Value::Object(rest),
    }
}

/// `adjustedModelFailure(errorCode, detail)`.
#[cfg_attr(not(any()), allow(dead_code))]
fn adjusted_model_failure(error_code: i64, detail: &str) -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code,
        message: format!(
            "workflow_subagent_model_unresolved: the subagent model the user chose in the confirmation window cannot be used now. {detail} Nothing was started; ask the user which model to use."
        ),
    }
}

/// `ADJUSTED_MODEL_WITHOUT_CATALOG`.
#[cfg_attr(not(any()), allow(dead_code))]
const ADJUSTED_MODEL_WITHOUT_CATALOG: &str = "This host cannot choose a subagent model.";

mod apply {
    use serde_json::{Map, Value};
    use zc_contracts::tools::workflow_settings::{
        WorkflowSettingsAdjustment, parse_workflow_settings_adjustment,
    };
    use zc_json::maybe::Maybe;
    use zc_schema::Schema;

    use super::{ADJUSTED_MODEL_WITHOUT_CATALOG, adjusted_model_failure};
    use crate::tool::handlers::create_workflow_source::normalize_workflow_max_concurrency;
    use crate::tool::handlers::model_reference::{
        ModelReferenceResolution, resolve_model_reference,
    };
    use crate::tool::types::{
        ToolHandlerFailure, ToolInputAdjustmentResult, ToolInputResolutionContext,
    };

    /// `applyWorkflowSettingsAdjustments(input, adjustments, context, options)`.
    pub fn apply_workflow_settings_adjustments(
        input: &Value,
        adjustments: &Value,
        context: &ToolInputResolutionContext,
        error_code: i64,
        schema: &Schema,
    ) -> ToolInputAdjustmentResult {
        let adjustment = parse_workflow_settings_adjustment(adjustments);
        let (Some(adjustment), Some(object)) = (adjustment, input.as_object()) else {
            return ToolInputAdjustmentResult::Adjusted {
                input: input.clone(),
                applied: None,
            };
        };
        let mut next: Map<String, Value> = object.clone();
        let mut applied = WorkflowSettingsAdjustment::default();

        match &adjustment.subagent_model {
            Maybe::Null => {
                if next.contains_key("subagent_model") {
                    applied.subagent_model = Maybe::Null;
                }
                next.shift_remove("subagent_model");
            }
            Maybe::Value(model) => {
                let Some(catalog) = context.model_catalog_port.as_ref() else {
                    return ToolInputAdjustmentResult::Failed(adjusted_model_failure(
                        error_code,
                        ADJUSTED_MODEL_WITHOUT_CATALOG,
                    ));
                };
                let canonical = match resolve_model_reference(model, &catalog.list_models()) {
                    ModelReferenceResolution::Ok { canonical, .. } => canonical,
                    ModelReferenceResolution::Failed { message, .. } => {
                        return ToolInputAdjustmentResult::Failed(adjusted_model_failure(
                            error_code, &message,
                        ));
                    }
                };
                if next.get("subagent_model").and_then(Value::as_str) != Some(canonical.as_str()) {
                    applied.subagent_model = Maybe::Value(canonical.clone());
                }
                next.insert("subagent_model".to_string(), Value::String(canonical));
            }
            Maybe::Absent => {}
        }

        match adjustment.max_concurrency {
            Maybe::Null => {
                if next.contains_key("max_concurrency") {
                    applied.max_concurrency = Maybe::Null;
                }
                next.shift_remove("max_concurrency");
            }
            Maybe::Value(requested) => {
                let bound = normalize_workflow_max_concurrency(requested as f64) as i64;
                if next.get("max_concurrency").and_then(Value::as_f64) != Some(bound as f64) {
                    applied.max_concurrency = Maybe::Value(bound);
                }
                next.insert("max_concurrency".to_string(), Value::from(bound));
            }
            Maybe::Absent => {}
        }

        let next = Value::Object(next);
        if schema.parse(&next).is_err() {
            return ToolInputAdjustmentResult::Failed(ToolHandlerFailure {
                result: false,
                error_code,
                message: "workflow_settings_adjustment_invalid: the settings adjusted in the confirmation window did not produce a valid call. Nothing was started.".to_string(),
            });
        }
        let applied = match serde_json::to_value(&applied) {
            Ok(Value::Object(applied)) if !applied.is_empty() => Some(applied),
            _ => None,
        };
        ToolInputAdjustmentResult::Adjusted {
            input: next,
            applied,
        }
    }
}
pub use apply::apply_workflow_settings_adjustments;

/// `readAppliedWorkflowSettings(inputAdjustments)`.
pub fn read_applied_workflow_settings(
    input_adjustments: Option<&Value>,
) -> WorkflowSettingsAdjustment {
    input_adjustments
        .and_then(parse_workflow_settings_adjustment)
        .unwrap_or_default()
}

/// `describeWorkflowSettingsAdjustment(applied, defaultConcurrency)`: only the adjusted half;
/// led by a space.
pub fn describe_workflow_settings_adjustment(
    applied: &WorkflowSettingsAdjustment,
    default_concurrency: Option<i64>,
) -> String {
    let mut halves: Vec<String> = Vec::new();
    match &applied.subagent_model {
        Maybe::Null => halves.push("subagents are back on the session model".to_string()),
        Maybe::Value(model) => halves.push(format!(
            "subagents run on {model} (the main agent stays on the session model)"
        )),
        Maybe::Absent => {}
    }
    match &applied.max_concurrency {
        Maybe::Null => {
            halves.push("the limit on subagents at once is back to the default".to_string())
        }
        Maybe::Value(max_concurrency) => {
            let subject = if *max_concurrency == 1 {
                "1 subagent runs".to_string()
            } else {
                format!("{max_concurrency} subagents run")
            };
            let default = match default_concurrency {
                None => String::new(),
                Some(default_concurrency) => format!(" (the default is {default_concurrency})"),
            };
            halves.push(format!("at most {subject} at once{default}"));
        }
        Maybe::Absent => {}
    }
    if halves.is_empty() {
        return String::new();
    }
    format!(
        " Before approving, the user adjusted the settings in the confirmation window: {}.",
        halves.join("; ")
    )
}

/// The options of `describeWorkflowRunSettings`.
pub struct WorkflowRunSettingsDescription<'a> {
    pub applied: &'a WorkflowSettingsAdjustment,
    pub default_concurrency: Option<i64>,
    pub describe_limit: &'a dyn Fn() -> String,
    pub describe_model: &'a dyn Fn() -> String,
    /// The sentence of the models the script names (always shown).
    pub describe_script_models: Option<&'a dyn Fn() -> String>,
}

/// `describeWorkflowRunSettings(options)`.
pub fn describe_workflow_run_settings(options: WorkflowRunSettingsDescription<'_>) -> String {
    let applied = options.applied;
    [
        describe_workflow_settings_adjustment(applied, options.default_concurrency),
        if applied.max_concurrency.is_absent() {
            (options.describe_limit)()
        } else {
            String::new()
        },
        if applied.subagent_model.is_absent() {
            (options.describe_model)()
        } else {
            String::new()
        },
        options
            .describe_script_models
            .map(|describe| describe())
            .unwrap_or_default(),
    ]
    .join("")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_sentences_read_as_the_original() {
        let applied = read_applied_workflow_settings(Some(
            &json!({ "subagent_model": "p/m", "max_concurrency": 3 }),
        ));
        assert_eq!(
            describe_workflow_settings_adjustment(&applied, Some(8)),
            " Before approving, the user adjusted the settings in the confirmation window: subagents run on p/m (the main agent stays on the session model); at most 3 subagents run at once (the default is 8)."
        );
        let nulls = read_applied_workflow_settings(Some(
            &json!({ "subagent_model": null, "max_concurrency": null }),
        ));
        assert_eq!(
            describe_workflow_settings_adjustment(&nulls, None),
            " Before approving, the user adjusted the settings in the confirmation window: subagents are back on the session model; the limit on subagents at once is back to the default."
        );
        let none = read_applied_workflow_settings(None);
        assert_eq!(describe_workflow_settings_adjustment(&none, None), "");
        let limit = || " L.".to_string();
        let model = || " M.".to_string();
        assert_eq!(
            describe_workflow_run_settings(WorkflowRunSettingsDescription {
                applied: &none,
                default_concurrency: None,
                describe_limit: &limit,
                describe_model: &model,
                describe_script_models: None,
            }),
            " L. M."
        );
        let resolved = with_workflow_adjustable_settings(
            ToolInputResolutionResult::Resolved {
                input: json!({ "script": "s", "adjustable_settings": { "x": 1 } }),
            },
            &ToolInputResolutionContext::default(),
            None,
        );
        assert_eq!(
            resolved,
            ToolInputResolutionResult::Resolved {
                input: json!({ "script": "s" })
            }
        );
    }
}
