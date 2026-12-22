//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/skill.ts`: the Skill tool. A call loads
//! one skill through `context.skill_port` (`loadSkill` by name or qualified name, in the call's
//! working directory, cut at 100,000 bytes, 200,000 for `dynamic-workflows`) and hands the model
//! its body in `<skill_content>` with `${ZCODE_SKILL_DIR}` and `${CLAUDE_SKILL_DIR}` replaced by
//! the skill's directory. `args` is accepted and not used, as in the TypeScript.
//!
//! Not carried: `recordSkillTelemetryMetadata` (the port has no telemetry).

use std::sync::{Arc, LazyLock};

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::skills::index::{SkillLoadRequest, SkillOperationOptions};
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::create_workflow::DYNAMIC_WORKFLOW_SKILL_NAME;
use zc_contracts::tools::skill::{
    SkillRuntimeInput, skill_input_json_schema, skill_input_schema, skill_output_json_schema,
    skill_output_schema,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_regex::JsRegex;

use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

/// The default byte limit of a skill body (the adapter cuts the rest).
pub const MAX_SKILL_BYTES: i64 = 100_000;
/// The byte limit of the `dynamic-workflows` skill.
pub const WORKFLOW_SKILL_MAX_BYTES: i64 = 200_000;
/// Room for the result's wrapper (`<skill_content>`, title, base directory lines).
pub const SKILL_RESULT_WRAPPER_BYTES: i64 = 4_096;
/// The tool's result budget: the largest body plus the wrapper.
const MAX_SKILL_RESULT_BYTES: i64 = WORKFLOW_SKILL_MAX_BYTES + SKILL_RESULT_WRAPPER_BYTES;

const SKILL_DESCRIPTION: &str = "Execute a skill within the main conversation

When users ask you to perform tasks, check if any of the available skills match. Skills provide specialized capabilities and domain knowledge.

When users reference a \"slash command\" or \"/<something>\", they are referring to a skill. Use this tool to invoke it.

How to invoke:
- Set `skill` to the exact name of an available skill (no leading slash). For plugin-namespaced skills use the fully qualified `plugin:skill` form.
- Set `args` to pass optional arguments.

Important:
- Available skills are listed in system-reminder messages in the conversation
- Only invoke a skill that appears in that list, or one the user explicitly typed as `/<name>` in their message. Never guess or invent a skill name from training data; otherwise do not call this tool
- When a skill matches the user's request, this is a BLOCKING REQUIREMENT: invoke the relevant Skill tool BEFORE generating any other response about the task
- NEVER mention a skill without actually calling this tool
- Do not invoke a skill that is already running
- Do not use this tool for built-in CLI commands (like /help, /clear, etc.)
- If you see a <command-name> tag in the current conversation turn, the skill has ALREADY been loaded - follow the instructions directly instead of calling this tool again
";

fn skill_max_bytes(skill: &str) -> i64 {
    if skill == DYNAMIC_WORKFLOW_SKILL_NAME {
        WORKFLOW_SKILL_MAX_BYTES
    } else {
        MAX_SKILL_BYTES
    }
}

/// The handler.
pub fn skill_handler(input: &Value, context: &ToolExecutionContext) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&skill_input_schema(), input)
        .map_err(|error| failed(&format!("Skill input is invalid: {error}")))?;
    let SkillRuntimeInput { skill, .. } = serde_json::from_value(parsed)
        .map_err(|error| failed(&format!("Skill input is invalid: {error}")))?;
    let Some(port) = &context.skill_port else {
        let mut details = Map::new();
        details.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.as_str()),
        );
        details.insert("toolName".to_string(), Value::from("Skill"));
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "SkillPort is not configured for Skill tool",
            Some(CreateCoreErrorOptions {
                context: Some(details),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    };
    let loaded = port
        .load_skill(
            &SkillLoadRequest {
                name: skill.clone(),
                working_directory: context.working_directory.clone(),
                roots: None,
                max_bytes: Some(skill_max_bytes(&skill)),
                trace: Some(TraceContext {
                    trace_id: context.trace_id.clone(),
                    query_id: None,
                    span_id: context.span_id.clone(),
                    parent_span_id: context.parent_span_id.clone(),
                    parent_id: None,
                    session_id: Some(context.session_id.clone()),
                    turn_id: context.turn_id.clone(),
                    attributes: None,
                }),
            },
            &SkillOperationOptions::default(),
            &context.cancel,
        )
        .map_err(port_failure)?;
    let lines = [
        format!("<skill_content name=\"{}\">", loaded.metadata.name),
        format!("# Skill: {}", loaded.metadata.name),
        String::new(),
        expand_skill_context_variables(&loaded.content, &loaded.base_directory),
        String::new(),
        format!("Base directory for this skill: {}", loaded.base_directory),
        "Relative paths in this skill are relative to this base directory.".to_string(),
        if loaded.truncated {
            "[Skill content truncated]".to_string()
        } else {
            String::new()
        },
        "</skill_content>".to_string(),
    ];
    Ok(Value::String(
        lines
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
    ))
}

static SKILL_DIR_VARIABLE: LazyLock<JsRegex> = LazyLock::new(|| {
    JsRegex::new(r"\$\{(CLAUDE_SKILL_DIR|ZCODE_SKILL_DIR)\}", "gu")
        .expect("the skill variable expression is valid")
});

/// `${CLAUDE_SKILL_DIR}` and `${ZCODE_SKILL_DIR}` replaced by the skill's directory (only the
/// Skill tool knows it, so the replacement happens here).
fn expand_skill_context_variables(content: &str, base_directory: &str) -> String {
    SKILL_DIR_VARIABLE.replace_with(content, |_| base_directory.to_string())
}

/// The Skill entry.
pub fn skill_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Load local skill instructions into the current session context"
                .to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: skill_input_json_schema(),
            output_schema: skill_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "skill".to_string(),
                reason: "Skill loads local instructions into session context".to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::Session,
                needs_approval: false,
                pattern_sources: vec![ToolPermissionPatternSource::ToolName],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: MAX_SKILL_RESULT_BYTES,
                max_model_bytes: MAX_SKILL_RESULT_BYTES,
                strategy: ToolResultBudgetStrategy::Truncate,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_SKILL_RESULT_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: None,
            },
            timeout: ToolTimeoutPolicy::Timed {
                explicit_kind: false,
                policy: TimedToolTimeoutPolicy {
                    default_ms: 30_000,
                    max_ms: Some(30_000),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: "Skill loading was cancelled before content was returned"
                    .to_string(),
            },
            trace: ToolTracePolicy {
                required: True,
                propagate_to_adapters: true,
                record_input: ToolTraceRecording::Summary,
                record_output: ToolTraceRecording::Summary,
            },
        },
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: None,
            always_load: None,
            search_hint: None,
            name: "Skill".to_string(),
            description: Some(SKILL_DESCRIPTION.to_string()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(30_000),
            max_output_bytes: Some(MAX_SKILL_RESULT_BYTES),
            side_effect_scope: ToolSideEffectScope::Session,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(skill_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: None,
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(skill_input_schema()),
        runtime_output_schema: Some(skill_output_schema()),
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

fn failed(message: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        message,
        Some(CreateCoreErrorOptions {
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

/// A load failure: its message reaches the model (`Skill not found: x`).
fn port_failure(error: PortError) -> ToolError {
    match error {
        PortError::Cancelled(_) => Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            "Skill loading was cancelled before content was returned",
            None,
        )),
        PortError::Unsupported { method } => failed(&format!("{method} is not supported")),
        PortError::Failed { message, .. } => failed(&message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zc_contracts::skills::index::{
        SkillContent, SkillDiscoverRequest, SkillLoadOutcome, SkillMetadata, SkillPort, SkillScope,
        SkillSource,
    };
    use zc_rt::CancelToken;

    /// A port that serves one skill, its body as the fixture's alpha.
    struct Port;

    impl SkillPort for Port {
        fn discover_skills(
            &self,
            _request: &SkillDiscoverRequest,
            _options: &SkillOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<SkillLoadOutcome, PortError> {
            Ok(SkillLoadOutcome {
                skills: Vec::new(),
                diagnostics: Vec::new(),
                total_discovered: 0,
            })
        }
        fn load_skill(
            &self,
            request: &SkillLoadRequest,
            _options: &SkillOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<SkillContent, PortError> {
            if request.name != "alpha" {
                return Err(PortError::Failed {
                    name: "Error".to_string(),
                    message: format!("Skill not found: {}", request.name),
                });
            }
            Ok(SkillContent {
                metadata: SkillMetadata {
                    name: "alpha".to_string(),
                    description: "d".to_string(),
                    when_to_use: None,
                    plugin_name: None,
                    plugin_id: None,
                    qualified_name: None,
                    path: "/s/alpha/SKILL.md".to_string(),
                    directory: "/s/alpha".to_string(),
                    root_path: "/s".to_string(),
                    scope: SkillScope::User,
                    source: SkillSource::Zcode,
                    safe_to_auto_load: true,
                    frontmatter_keys: Vec::new(),
                    policy: None,
                },
                content: "# Alpha\n\nRun the script in ${ZCODE_SKILL_DIR}/run.sh, then read ${CLAUDE_SKILL_DIR}/notes.md.\nKeep ${OTHER_DIR} as it is.".to_string(),
                base_directory: "/s/alpha".to_string(),
                bytes_read: 1,
                size_bytes: 1,
                truncated: request.max_bytes == Some(WORKFLOW_SKILL_MAX_BYTES),
            })
        }
    }

    fn run(input: Value, port: bool) -> Result<Value, ToolError> {
        let mut context = ToolExecutionContext::new("call_1", "s", "/w", "/w", CancelToken::new());
        if port {
            context.skill_port = Some(Arc::new(Port));
        }
        skill_handler(&input, &context)
    }

    /// The handler's text and refusals as the original printed them (lanes/t3/skill_probe.ts,
    /// `handler` lines, with the fixture's directory as `/s`).
    #[test]
    fn the_handler_answers_as_the_original() {
        assert_eq!(
            run(json!({"skill": "alpha"}), true).unwrap(),
            json!(
                "<skill_content name=\"alpha\">\n# Skill: alpha\n# Alpha\n\nRun the script in /s/alpha/run.sh, then read /s/alpha/notes.md.\nKeep ${OTHER_DIR} as it is.\nBase directory for this skill: /s/alpha\nRelative paths in this skill are relative to this base directory.\n</skill_content>"
            )
        );
        assert_eq!(
            run(json!({"skill": "missing"}), true).unwrap_err().message,
            "Skill not found: missing"
        );
        assert_eq!(
            run(json!({"skill": "alpha"}), false).unwrap_err().message,
            "SkillPort is not configured for Skill tool"
        );
        assert_eq!(skill_max_bytes(DYNAMIC_WORKFLOW_SKILL_NAME), 200_000);
        assert_eq!(skill_max_bytes("alpha"), 100_000);
        assert_eq!(skill_tool_entry().metadata.max_output_bytes, Some(204_096));
    }
}
