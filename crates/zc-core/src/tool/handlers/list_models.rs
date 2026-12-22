//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/list-models.ts` (190 lines):
//! `listModelsToolEntry`, the host's configured models, listed so the main agent can choose a
//! workflow run's subagent model (`subagent_model`). The tool never changes the session's own
//! model. It reads the same live catalog as the resolver in `model_reference.rs`.
//!
//! Difference: a failed input `parse` is a `tool_execution_failed` `CoreError` with the schema
//! error's message.

use std::sync::Arc;

use serde_json::Value;
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::list_models::{
    LIST_MODELS_TOOL_NAME, ListModelsEntry, ListModelsOutput, list_models_input_json_schema,
    list_models_input_schema, list_models_output_json_schema, list_models_output_schema,
};

use super::model_reference::format_model_catalog_id;
use crate::tool::types::{
    ToolEntry, ToolError, ToolExecutionContext, ToolHandlerFailure, ToolMetadata,
};

const LIST_MODELS_TIMEOUT_MS: i64 = 10_000;
/// As ListSavedWorkflows: the catalog is light (one in-memory read); 24k holds dozens of rows.
const LIST_MODELS_MODEL_BYTES: i64 = 24_000;

/// The business failure codes (`LIST_MODELS_ERROR_CODE`); numbered from 31 so they do not
/// collide visually with the other workflow tools' codes.
const LIST_MODELS_ERROR_CODE_CATALOG_UNAVAILABLE: i64 = 31;

/// `LIST_MODELS_DESCRIPTION`.
pub const LIST_MODELS_DESCRIPTION: &str = "Lists the models this host has configured, so a dynamic workflow's subagents can be pointed at one.\n\
\n\
- Each row's `id` (`providerId/modelId`) pastes verbatim into the `subagent_model` field of CreateWorkflow or AmendWorkflow. Append `$<level>` to pick a reasoning level from that row's `reasoningLevels`.\n\
- This tool does NOT change the model you are running on. The session model is the user's choice and only the user changes it; `subagent_model` only moves the workflow's subagents.\n\
- The model the session is on right now is marked `[current]` \u{2014} setting the subagents to that one is the same as omitting the field.\n\
- A row marked `disabled` cannot be used (no API key, disabled by policy). Resolve that with the user rather than picking around it silently.";

/// `modelCatalogUnavailableFailure()`: never a silent empty list.
fn model_catalog_unavailable_failure() -> ToolHandlerFailure {
    ToolHandlerFailure {
        result: false,
        error_code: LIST_MODELS_ERROR_CODE_CATALOG_UNAVAILABLE,
        message: "model_catalog_unavailable: this session cannot list models \u{2014} the host did not provide a model catalog. This is a capability gap, not an empty configuration. Omit `subagent_model` on CreateWorkflow and AmendWorkflow; the workflow's subagents will run on the session model.".to_string(),
    }
}

fn failed(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        None::<CreateCoreErrorOptions>,
    ))
}

/// The handler (`listModelsHandler`).
fn list_models_handler(input: &Value, context: &ToolExecutionContext) -> Result<Value, ToolError> {
    zc_schema::zod3::parse(&list_models_input_schema(), input)
        .map_err(|error| failed(&error.to_string()))?;

    let Some(port) = context.model_catalog_port.as_ref() else {
        return serde_json::to_value(model_catalog_unavailable_failure())
            .map_err(|error| failed(&error.to_string()));
    };

    let entries = port.list_models();
    let current = entries.iter().find(|entry| entry.current);

    let output = ListModelsOutput {
        // Absent when no entry is marked current (the session's choice may point at a removed
        // provider); an empty string would read as "the current model is named empty".
        current: current.map(format_model_catalog_id),
        models: entries
            .iter()
            .map(|entry| ListModelsEntry {
                id: format_model_catalog_id(entry),
                provider_id: entry.provider_id.clone(),
                model_id: entry.model_id.clone(),
                provider_label: entry.provider_label.clone(),
                // A model without levels gets an empty array, not an absence.
                reasoning_levels: entry.reasoning_levels.clone(),
                default_reasoning_level: entry.default_reasoning_level.clone(),
                context_window: entry.context_window.map(|window| window as f64),
                disabled_reason: entry.disabled_reason.clone(),
            })
            .collect(),
    };
    serde_json::to_value(output).map_err(|error| failed(&error.to_string()))
}

/// `formatListModelsModelContent(output)`: one line per model.
pub fn format_list_models_model_content(output: &Value) -> String {
    let parsed = zc_schema::zod3::parse(&list_models_output_schema(), output)
        .ok()
        .and_then(|parsed| serde_json::from_value::<ListModelsOutput>(parsed).ok());
    let Some(ListModelsOutput { current, models }) = parsed else {
        return "ListModels returned an invalid result.".to_string();
    };

    if models.is_empty() {
        // "None configured" is said in one sentence: an empty container reads as no answer.
        return [
            "<models count=\"0\">",
            "No models are configured on this host. Omit `subagent_model`: the workflow's subagents run on the session model.",
            "</models>",
        ]
        .join("\n");
    }

    let lines = models.iter().map(|model| {
        let mut parts: Vec<String> = vec![model.id.clone()];
        if let Some(label) = &model.provider_label {
            parts.push(format!(" \u{2014} {label}"));
        }
        if !model.reasoning_levels.is_empty() {
            let levels = model.reasoning_levels.join(",");
            let fallback = match &model.default_reasoning_level {
                None => String::new(),
                Some(default) => format!(" (default {default})"),
            };
            parts.push(format!("; levels: {levels}{fallback}"));
        }
        // current and disabled stand at the end of the line, each in brackets.
        if Some(&model.id) == current.as_ref() {
            parts.push(" [current]".to_string());
        }
        if let Some(reason) = &model.disabled_reason {
            parts.push(format!(" [disabled: {reason}]"));
        }
        parts.join("")
    });

    let mut all = vec![format!("<models count=\"{}\">", models.len())];
    all.extend(lines);
    all.push("</models>".to_string());
    all.join("\n")
}

/// `listModelsToolEntry`.
pub fn list_models_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability:
                "List the models this host has configured, for choosing a workflow's subagent model"
                    .to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: list_models_input_json_schema(),
            output_schema: list_models_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "listModels".to_string(),
                reason: "ListModels reads the host's configured model catalog".to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::None,
                needs_approval: false,
                // The input is an empty object: patterns match the tool name only.
                pattern_sources: vec![ToolPermissionPatternSource::ToolName],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                // Deliberately not CreateWorkflow's alwaysAsk.
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: LIST_MODELS_MODEL_BYTES,
                max_model_bytes: LIST_MODELS_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(LIST_MODELS_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: true,
                policy: TimedToolTimeoutPolicy {
                    default_ms: LIST_MODELS_TIMEOUT_MS,
                    max_ms: Some(LIST_MODELS_TIMEOUT_MS),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: false,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message:
                    "ListModels reads the in-memory model catalog and cannot be cancelled"
                        .to_string(),
            },
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: false,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: Some(true),
            always_load: None,
            search_hint: None,
            name: LIST_MODELS_TOOL_NAME.to_string(),
            description: Some(LIST_MODELS_DESCRIPTION.to_string()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(LIST_MODELS_TIMEOUT_MS),
            max_output_bytes: Some(LIST_MODELS_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::None,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(list_models_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(|output: &Value| {
            ModelMessageContent::Text(format_list_models_model_content(output))
        })),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(list_models_input_schema()),
        runtime_output_schema: Some(list_models_output_schema()),
        retain_execution: None,
        model_content_protection: None,
        result_artifact_content_type: None,
        permission_capability_group: None,
        resolve_input: None,
        apply_input_adjustments: None,
        format_persisted_model_content: None,
        resolve_permission_capability: None,
        resolve_permission_rule_policy: None,
        prepare_approval: None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_contracts::interfaces::model_catalog_port::{ModelCatalogEntry, ModelCatalogPort};
    use zc_rt::CancelToken;

    use super::*;
    use crate::tool::handlers::model_reference::{
        ModelReferenceResolution, describe_workflow_subagent_model, parse_workflow_subagent_model,
        resolve_model_reference,
    };

    fn entries() -> Vec<ModelCatalogEntry> {
        serde_json::from_value(json!([
            { "providerId": "team", "modelId": "GLM-5", "providerLabel": "Team", "reasoningLevels": ["low", "high"], "defaultReasoningLevel": "high", "contextWindow": 200000, "current": true },
            { "providerId": "personal", "modelId": "glm-5", "reasoningLevels": [], "current": false },
            { "providerId": "personal", "modelId": "Flash", "reasoningLevels": [], "current": false },
            { "providerId": "off", "modelId": "Gone", "reasoningLevels": [], "current": false, "disabledReason": "no API key" }
        ]))
        .unwrap()
    }

    struct Catalog;

    impl ModelCatalogPort for Catalog {
        fn list_models(&self) -> Vec<ModelCatalogEntry> {
            entries()
        }
    }

    /// lanes/t7/list_models_probe.ts, lines `noPort`, `out`, `fmt`, `fmt0`, `fmtBad`.
    #[test]
    fn the_handler_and_the_model_content_match_the_original() {
        let entry = list_models_tool_entry();
        let mut context = ToolExecutionContext::new("c", "s", "/w", "/w", CancelToken::new());
        assert_eq!(
            (entry.handler)(&json!({}), &context).unwrap(),
            json!({"result":false,"errorCode":31,"message":"model_catalog_unavailable: this session cannot list models \u{2014} the host did not provide a model catalog. This is a capability gap, not an empty configuration. Omit `subagent_model` on CreateWorkflow and AmendWorkflow; the workflow's subagents will run on the session model."})
        );
        context.model_catalog_port = Some(Arc::new(Catalog));
        let out = (entry.handler)(&json!({}), &context).unwrap();
        assert_eq!(
            out,
            json!({"current":"team/GLM-5","models":[{"id":"team/GLM-5","providerId":"team","modelId":"GLM-5","providerLabel":"Team","reasoningLevels":["low","high"],"defaultReasoningLevel":"high","contextWindow":200000},{"id":"personal/glm-5","providerId":"personal","modelId":"glm-5","reasoningLevels":[]},{"id":"personal/Flash","providerId":"personal","modelId":"Flash","reasoningLevels":[]},{"id":"off/Gone","providerId":"off","modelId":"Gone","reasoningLevels":[],"disabledReason":"no API key"}]})
        );
        assert_eq!(
            format_list_models_model_content(&out),
            "<models count=\"4\">\nteam/GLM-5 \u{2014} Team; levels: low,high (default high) [current]\npersonal/glm-5\npersonal/Flash\noff/Gone [disabled: no API key]\n</models>"
        );
        assert_eq!(
            format_list_models_model_content(&json!({ "models": [] })),
            "<models count=\"0\">\nNo models are configured on this host. Omit `subagent_model`: the workflow's subagents run on the session model.\n</models>"
        );
        assert_eq!(
            format_list_models_model_content(&json!({ "nope": 1 })),
            "ListModels returned an invalid result."
        );
    }

    fn resolved(text: &str, entries: &[ModelCatalogEntry]) -> Value {
        match resolve_model_reference(text, entries) {
            ModelReferenceResolution::Ok {
                selection,
                canonical,
                ..
            } => json!({ "canonical": canonical, "selection": selection }),
            ModelReferenceResolution::Failed {
                reason,
                message,
                candidates,
            } => json!({ "reason": reason.as_str(), "message": message, "n": candidates.len() }),
        }
    }

    /// lanes/t7/list_models_probe.ts, lines `r:*`, `desc`, `parseBad`, `parseOk`.
    #[test]
    fn model_references_resolve_as_the_original() {
        let entries = entries();
        let not_found = |text: &str| json!({"reason":"not_found","message":format!("No configured model matches `{text}`. Available models:\nteam/GLM-5 [current]\npersonal/glm-5\npersonal/Flash\n\nPass one of these ids, or call ListModels."),"n":3});
        let cases = [
            (
                "glm-5",
                json!({"canonical":"team/GLM-5$high","selection":{"providerId":"team","modelId":"GLM-5","options":{"reasoningLevel":"high"}}}),
            ),
            (
                "GLM-5$LOW",
                json!({"canonical":"team/GLM-5$low","selection":{"providerId":"team","modelId":"GLM-5","options":{"reasoningLevel":"low"}}}),
            ),
            (
                "team/glm-5$max",
                json!({"reason":"reasoning_level_unknown","message":"`max` is not a reasoning level of team/GLM-5. Its levels are: low, high. Omit the suffix to use high.","n":1}),
            ),
            (
                "flash",
                json!({"reason":"other_provider","message":"`flash` is not configured under the session's provider (Team), only under:\npersonal/Flash\n\nA bare model name never moves the subagents to another provider. Do not pick one on your own: if you think it would help, ask the user first; once they asked for that model, pass its full `providerId/modelId`.","n":1}),
            ),
            (
                "personal/flash",
                json!({"canonical":"personal/Flash","selection":{"providerId":"personal","modelId":"Flash"}}),
            ),
            (
                "gone",
                json!({"reason":"disabled","message":"`gone` matches a model that cannot be used on this host:\noff/Gone \u{2014} no API key\n\nResolve that with the user, or call ListModels and pick another id.","n":1}),
            ),
            ("nothing", not_found("nothing")),
            ("$high", not_found("$high")),
            ("glm-5$", not_found("glm-5$")),
        ];
        for (text, expected) in cases {
            assert_eq!(resolved(text, &entries), expected, "{text}");
        }
        let no_current: Vec<ModelCatalogEntry> = entries
            .iter()
            .cloned()
            .map(|mut entry| {
                entry.current = false;
                entry
            })
            .collect();
        assert_eq!(
            resolved("glm-5", &no_current),
            json!({"reason":"ambiguous","message":"`glm-5` is configured under more than one provider:\nteam/GLM-5\npersonal/glm-5\n\nPass the full `providerId/modelId` of the one you want.","n":2})
        );
        assert_eq!(
            describe_workflow_subagent_model(Some("a/b")),
            " Subagents run on a/b (the main agent stays on the session model)."
        );
        assert_eq!(
            parse_workflow_subagent_model(Some("nope"))
                .unwrap_err()
                .message,
            "workflow subagent_model reached the handler un-canonicalised: nope"
        );
        assert_eq!(
            serde_json::to_value(parse_workflow_subagent_model(Some("a/b$high")).unwrap()).unwrap(),
            json!({"providerId":"a","modelId":"b","options":{"reasoningLevel":"high"}})
        );
    }
}
