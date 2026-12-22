//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/agent.ts`: the Agent tool (launch a
//! subagent through `context.subagent_port`) and its Claude Code-compatible alias Task.
//!
//! The provider description's dashes are U+2014 and its workflow line quotes three Chinese
//! phrases; both are written as escapes. The dynamic workflow gate also governs the description:
//! with the workflow tools off (`dynamic_workflow_enabled: Some(false)`) the line that makes
//! CreateWorkflow mandatory is left out, so the model is never pointed at a tool that does not
//! exist; absent means on, as the original's default.
//!
//! Differences: the port's launch options carry no model and no model override (the context's
//! model is the tool model port, not the contracts' `Model`, and the context has no override);
//! the trace is built from the context's trace fields. A port error becomes a
//! `tool_execution_failed` error with the port's message (`tool_cancelled` for a cancellation).
//! The formatter cannot fail: an output the output schema rejects is given to the model as its
//! JSON text (or as it is, when it is a string), as the original's `safeParse` branch does.
//!
//! Every expected text in the tests is pinned by lanes/t3/agent_probe.ts and
//! lanes/t3/agent_texts_probe.ts, except one stated difference (ruling R-ROOT-4): the
//! description's definition line names `.polybius/agents/*.md` first and the original's
//! `.zcode/agents/*.md` second (the original names only the latter).

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::interfaces::subagent_port::{
    SubagentLaunchOptions, SubagentLaunchRequest, SubagentRunRequest,
};
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::agent::{
    AGENT_TYPE, AgentErrorCode, AgentInput, AgentOutput, agent_input_json_schema,
    agent_input_schema, agent_output_schema,
};
use zc_contracts::tools::contract::{
    NoToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy, ToolContractDeclaration,
    ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec, ToolResultArtifactRetention,
    ToolResultBudget, ToolResultBudgetArtifact, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tracing::tracer::TraceContext;

use crate::tool::compat::{AGENT_TOOL_NAME, TASK_TOOL_NAME};
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

/// `MAX_AGENT_MODEL_BYTES`.
pub const MAX_AGENT_MODEL_BYTES: i64 = 120_000;

/// The text the model reads when an Agent call is cancelled (`cancellation.userVisibleMessage`).
pub const AGENT_CANCELLED_MESSAGE: &str =
    "Agent was cancelled before the subagent returned findings or background launch completed";

/// The configuration error without a subagent port.
pub const SUBAGENT_PORT_NOT_CONFIGURED: &str = "SubagentPort is not configured for Agent tool";

/// `AGENT_TOOL_OUTPUT_SCHEMA`.
fn agent_tool_output_schema() -> Map<String, Value> {
    match json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "oneOf": [
            {
                "type": "object",
                "properties": {
                    "status": { "const": "completed", "type": "string" },
                    "agentId": { "type": "string" },
                    "agentType": { "type": "string" },
                    "prompt": { "type": "string" },
                    "content": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "type": { "const": "text", "type": "string" },
                                "text": { "type": "string" },
                            },
                            "required": ["type", "text"],
                            "additionalProperties": false,
                        },
                    },
                    "totalToolUseCount": { "type": "integer", "minimum": 0 },
                    "totalDurationMs": { "type": "integer", "minimum": 0 },
                    "totalTokens": { "type": "integer", "minimum": 0 },
                    "usage": { "type": "object", "additionalProperties": true },
                },
                "required": ["status", "agentId", "prompt", "content", "totalToolUseCount", "totalDurationMs"],
                "additionalProperties": false,
            },
            {
                "type": "object",
                "properties": {
                    "status": { "const": "async_launched", "type": "string" },
                    "agentId": { "type": "string", "description": "The ID of the async agent" },
                    "description": { "type": "string", "description": "The description of the task" },
                    "prompt": { "type": "string", "description": "The prompt for the agent" },
                    "outputFile": {
                        "type": "string",
                        "description": "Path to the output file for checking agent progress",
                    },
                    "canReadOutputFile": {
                        "type": "boolean",
                        "description": "Whether the calling agent has Read/Bash tools to check progress",
                    },
                },
                "required": ["status", "agentId", "description", "prompt", "outputFile"],
                "additionalProperties": false,
            },
        ],
    }) {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

/// `buildAgentProviderDescription`: only `Some(false)` drops the workflow line.
pub fn build_agent_provider_description(dynamic_workflow_enabled: Option<bool>) -> String {
    let mut lines = vec![
        "Launch a new agent to handle complex, multi-step tasks. Each agent type has specific capabilities and tools available to it.",
        "",
        "Available agent types are listed in <system-reminder> messages in the conversation.",
        "",
        "When using the Agent tool, specify a subagent_type parameter to select which agent type to use. If omitted, the general-purpose agent is used.",
        "",
        "## When to use",
        "",
        "Reach for this when the task matches an available agent type, when you have independent work to run in parallel, or when answering would mean reading across several files \u{2014} delegate it and you keep the conclusion, not the file dumps. For a single-fact lookup where you already know the file, symbol, or value, search directly. Once you've delegated a search, don't also run it yourself \u{2014} wait for the result.",
        "",
        "- The agent's final message is returned to you as the tool result; it is not shown to the user \u{2014} relay what matters.",
        "- Use SendMessage with the agent's ID to continue a previously spawned agent with its context intact; a new Agent call starts fresh.",
        // Ruling R-ROOT-4: a stated difference from the original's text (which names only
        // `.zcode/agents/*.md`): this program's directory first, the original's second, both
        // from the one definition (zc_shared::project_names). Both are read, polybius first.
        concat!(
            "- Each agent type's model, reasoning effort, and tools come from its definition (`",
            zc_shared::project_dir_name!(),
            "/agents/*.md` (or `",
            zc_shared::original_project_dir_name!(),
            "/agents/*.md`) frontmatter)."
        ),
        "- `run_in_background: true` runs the agent asynchronously; you'll be notified when it completes.",
    ];
    // Only the case where the user names a workflow: workflows are always started by the
    // user's explicit request, never chosen by the model for a multi-agent pipeline.
    if dynamic_workflow_enabled != Some(false) {
        lines.push(
            "- If the user explicitly asks for a workflow (\"use a workflow\", \"\u{4f7f}\u{7528} workflow\", \"\u{7528}\u{5de5}\u{4f5c}\u{6d41}\", or any phrasing naming workflow/\u{5de5}\u{4f5c}\u{6d41} as the means), the CreateWorkflow tool is mandatory: do not use this tool instead, however small the task.",
        );
    }
    lines.join("\n")
}

/// `formatAgentOutputForModel`: a completed agent's text, its id line and its usage; a launched
/// background agent's notice.
pub fn format_agent_output_for_model(output: &Value) -> ModelMessageContent {
    let parsed = zc_schema::zod3::parse(&agent_output_schema(), output)
        .ok()
        .and_then(|value| serde_json::from_value::<AgentOutput>(value).ok());
    let Some(data) = parsed else {
        let text = match output.as_str() {
            Some(text) => text.to_string(),
            None => zc_json::stringify::to_string(output),
        };
        return ModelMessageContent::Text(text);
    };
    let text = match data {
        AgentOutput::Completed {
            agent_id,
            content,
            total_tool_use_count,
            total_duration_ms,
            total_tokens,
            ..
        } => {
            let child_text = content
                .iter()
                .map(|block| block.text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let child_content = if child_text
                .trim_matches(zc_json::number::is_js_whitespace)
                .is_empty()
            {
                "(Subagent completed but returned no output.)".to_string()
            } else {
                child_text
            };
            let mut usage_lines = Vec::new();
            if let Some(tokens) = total_tokens {
                usage_lines.push(format!("subagent_tokens: {tokens}"));
            }
            usage_lines.push(format!("tool_uses: {total_tool_use_count}"));
            usage_lines.push(format!("duration_ms: {total_duration_ms}"));
            [
                child_content,
                format!(
                    "agentId: {agent_id} (use SendMessage with to: '{agent_id}' to continue this agent)"
                ),
                format!("<usage>{}</usage>", usage_lines.join("\n")),
            ]
            .join("\n")
        }
        AgentOutput::AsyncLaunched {
            agent_id,
            output_file,
            can_read_output_file,
            ..
        } => {
            let mut lines = vec![
                "Async agent launched successfully.".to_string(),
                format!(
                    "agentId: {agent_id} (internal ID - do not mention to user. Use SendMessage with to: '{agent_id}' to continue this agent.)"
                ),
                "The agent is working in the background. You will be notified automatically when it completes.".to_string(),
            ];
            if can_read_output_file {
                lines.push("Do not duplicate this agent's work - avoid working with the same files or topics it is using. Work on non-overlapping tasks, or briefly tell the user what you launched and end your response.".to_string());
                lines.push(format!("output_file: {output_file}"));
                lines.push("Do NOT Read or tail this file via the shell tool. If the user asks for progress, say the agent is still running; you'll get a completion notification.".to_string());
            } else {
                lines.push("Briefly tell the user what you launched and end your response. Do not generate any other text - agent results will arrive in a subsequent message.".to_string());
            }
            lines.join("\n")
        }
    };
    ModelMessageContent::Text(text)
}

fn failed(type_: CoreErrorType, message: &str) -> ToolError {
    Box::new(create_core_error(type_, message, None))
}

/// The Agent handler: the parsed input goes to the port's `launch` with the call's session,
/// turn, directories and trace; the port's output is the result.
pub fn agent_handler(input: &Value, context: &ToolExecutionContext) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&agent_input_schema(), input)
        .map_err(|error| failed(CoreErrorType::InvalidInput, &error.to_string()))?;
    let AgentInput {
        description,
        prompt,
        subagent_type,
        run_in_background,
    } = serde_json::from_value(parsed)
        .map_err(|error| failed(CoreErrorType::InvalidInput, &error.to_string()))?;
    let agent_type = subagent_type.unwrap_or_else(|| AGENT_TYPE.general_purpose.to_string());
    let Some(port) = context.subagent_port.as_ref() else {
        let mut details = Map::new();
        details.insert(
            "code".to_string(),
            Value::from(AgentErrorCode::SubagentUnavailable.as_str()),
        );
        details.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.as_str()),
        );
        details.insert("toolName".to_string(), Value::from(AGENT_TOOL_NAME));
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            SUBAGENT_PORT_NOT_CONFIGURED,
            Some(CreateCoreErrorOptions {
                context: Some(details),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    };
    let request = SubagentLaunchRequest {
        run: SubagentRunRequest {
            session_id: context.session_id.clone(),
            turn_id: context.turn_id.clone(),
            parent_tool_call_id: context.tool_call_id.clone(),
            agent_type,
            description,
            prompt,
            caller_can_read_output_file: Some(can_read_background_output_file(
                context.provider_visible_tool_names.as_deref(),
            )),
            working_directory: context.working_directory.clone(),
            workspace_root: context.workspace_root.clone(),
            trace: TraceContext {
                trace_id: context.trace_id.clone(),
                query_id: None,
                span_id: context.span_id.clone(),
                parent_span_id: context.parent_span_id.clone(),
                parent_id: None,
                session_id: Some(context.session_id.clone()),
                turn_id: context.turn_id.clone(),
                attributes: None,
            },
        },
        run_in_background: Some(run_in_background == Some(true)),
    };
    let output = port
        .launch(&request, &SubagentLaunchOptions::default(), &context.cancel)
        .map_err(|error| match error {
            PortError::Cancelled(_) => failed(CoreErrorType::ToolCancelled, &error.to_string()),
            PortError::Unsupported { method } => failed(
                CoreErrorType::ToolExecutionFailed,
                &format!("{method} is not supported"),
            ),
            // The port's own error reaches the model as its message (the original's port
            // throws the `CoreError` the handler passes on).
            PortError::Failed { message, .. } => {
                failed(CoreErrorType::ToolExecutionFailed, &message)
            }
        })?;
    serde_json::to_value(output)
        .map_err(|error| failed(CoreErrorType::ToolExecutionFailed, &error.to_string()))
}

/// `canReadBackgroundOutputFile`: the caller has Read or Bash.
fn can_read_background_output_file(tool_names: Option<&[String]>) -> bool {
    let names: HashSet<&str> = tool_names
        .unwrap_or_default()
        .iter()
        .map(String::as_str)
        .collect();
    names.contains("Read") || names.contains("Bash")
}

/// `createAgentToolEntry`: the Agent entry with the description for the workflow gate
/// (`agentToolEntry` is `create_agent_tool_entry(None)`).
pub fn create_agent_tool_entry(dynamic_workflow_enabled: Option<bool>) -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability:
                "Launch a profile-backed subagent; background execution is runtime-configured"
                    .to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: agent_input_json_schema(),
            output_schema: agent_tool_output_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "subagent".to_string(),
                reason: "Agent launches a child runtime; child tool calls are separately constrained and approved".to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::Session,
                needs_approval: false,
                pattern_sources: vec![ToolPermissionPatternSource::Input],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::Input]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: MAX_AGENT_MODEL_BYTES,
                max_model_bytes: MAX_AGENT_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Artifact,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_AGENT_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: Some(ToolResultBudgetArtifact {
                    enabled: true,
                    retention: Some(ToolResultArtifactRetention::Session),
                }),
            },
            timeout: ToolTimeoutPolicy::None(NoToolTimeoutPolicy {}),
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::BestEffort,
                user_visible_message: AGENT_CANCELLED_MESSAGE.to_string(),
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
            name: AGENT_TOOL_NAME.to_string(),
            description: Some(build_agent_provider_description(dynamic_workflow_enabled)),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: None,
            max_output_bytes: Some(MAX_AGENT_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::Session,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(agent_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(format_agent_output_for_model)),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(agent_input_schema()),
        runtime_output_schema: Some(agent_output_schema()),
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

/// `agentToolEntry`.
pub fn agent_tool_entry() -> ToolEntry {
    create_agent_tool_entry(None)
}

/// `createTaskToolEntryFromAgent`: the deferred, provider-hidden alias Task of `entry`.
fn create_task_tool_entry_from_agent(entry: ToolEntry) -> ToolEntry {
    let mut task = entry;
    task.declaration.capability =
        "Claude Code-compatible alias for launching a ZCode subagent".to_string();
    let description = [
        "Claude Code-compatible alias for the Agent tool. Use this when plugin instructions ask for the Task tool.",
        "",
        task.metadata.description.as_deref().unwrap_or_default(),
    ]
    .join("\n");
    task.metadata.should_defer = Some(true);
    task.metadata.name = TASK_TOOL_NAME.to_string();
    task.metadata.provider_visible = Some(false);
    task.metadata.description = Some(description);
    task
}

/// `taskToolEntry`.
pub fn task_tool_entry() -> ToolEntry {
    create_task_tool_entry_from_agent(agent_tool_entry())
}

/// `createTaskToolEntry`: the same workflow gate as the Agent entry it embeds.
pub fn create_task_tool_entry(dynamic_workflow_enabled: Option<bool>) -> ToolEntry {
    create_task_tool_entry_from_agent(create_agent_tool_entry(dynamic_workflow_enabled))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use zc_contracts::interfaces::subagent_port::{SubagentPort, SubagentRunOptions};
    use zc_contracts::tools::agent::AgentTextContentBlock;
    use zc_rt::CancelToken;

    use super::*;
    use crate::subagent::context_builder::agent_texts_fixture;

    fn text(content: ModelMessageContent) -> String {
        match content {
            ModelMessageContent::Text(text) => text,
            ModelMessageContent::Blocks(_) => "<blocks>".to_string(),
        }
    }

    #[test]
    fn the_texts_and_metadata_are_the_originals() {
        let texts = agent_texts_fixture();
        let completed = json!({
            "status": "completed", "agentId": "agent_1", "agentType": "general-purpose",
            "description": "Make a file", "prompt": "p",
            "content": [{"type": "text", "text": "First."}, {"type": "text", "text": "Second."}],
            "totalToolUseCount": 1, "totalDurationMs": 77, "totalTokens": 4,
        });
        let mut empty = completed.clone();
        empty["content"] = json!([{"type": "text", "text": " \n"}]);
        if let Some(object) = empty.as_object_mut() {
            object.remove("totalTokens");
        }
        let launched = json!({
            "status": "async_launched", "isAsync": true, "agentId": "agent_2",
            "agentType": "Explore", "description": "Look around", "prompt": "Look.",
            "childSessionId": "sess_subagent_agent_2", "backgroundTaskId": "agent_2",
            "outputFile": "/out/agent_2/output.txt", "canReadOutputFile": true,
        });
        let mut no_read = launched.clone();
        no_read["canReadOutputFile"] = json!(false);
        let cases = [
            ("resultCompleted", completed),
            ("resultEmpty", empty),
            ("resultLaunched", launched),
            ("resultLaunchedNoRead", no_read),
            ("resultUnparsed", json!({"status": "completed"})),
            ("resultString", json!("plain")),
        ];
        for (key, output) in cases {
            assert_eq!(
                Some(text(format_agent_output_for_model(&output)).as_str()),
                texts[key].as_str(),
                "{key}"
            );
        }
        let agent = agent_tool_entry();
        // The probe's text with the one stated difference (R-ROOT-4) applied.
        let ported = |key: &str| {
            texts[key].as_str().map(|text| {
                text.replace(
                    concat!(
                        "(`",
                        zc_shared::original_project_dir_name!(),
                        "/agents/*.md` frontmatter)"
                    ),
                    concat!(
                        "(`",
                        zc_shared::project_dir_name!(),
                        "/agents/*.md` (or `",
                        zc_shared::original_project_dir_name!(),
                        "/agents/*.md`) frontmatter)"
                    ),
                )
            })
        };
        assert_eq!(
            agent.metadata.description,
            ported("descriptionWithWorkflow")
        );
        assert_eq!(
            create_agent_tool_entry(Some(false)).metadata.description,
            ported("descriptionNoWorkflow")
        );
        let mut metadata = serde_json::to_value(&agent.metadata).expect("metadata");
        if let Some(object) = metadata.as_object_mut() {
            object.remove("description");
        }
        let mut pinned = texts["agentMetadata"].clone();
        if let Some(object) = pinned.as_object_mut() {
            object.remove("description");
        }
        assert_eq!(metadata, pinned);
        assert_eq!(
            serde_json::to_value(&agent.declaration.permission).expect("permission"),
            texts["agentPermission"]
        );
        assert_eq!(
            Some(agent.declaration.cancellation.user_visible_message.as_str()),
            texts["cancellation"].as_str()
        );
        let task = task_tool_entry();
        assert_eq!(task.metadata.description, ported("taskDescription"));
        assert_eq!(
            json!({
                "name": task.metadata.name,
                "shouldDefer": task.metadata.should_defer,
                "providerVisible": task.metadata.provider_visible,
                "capability": task.declaration.capability,
            }),
            texts["taskMetadata"]
        );
    }

    /// A port that records the launch and answers with a completed child (test double).
    #[derive(Default)]
    struct Recording(Mutex<Vec<Value>>);

    impl SubagentPort for Recording {
        fn launch(
            &self,
            request: &SubagentLaunchRequest,
            _options: &SubagentLaunchOptions,
            _cancel: &CancelToken,
        ) -> Result<AgentOutput, PortError> {
            self.0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(serde_json::to_value(request).expect("a request"));
            Ok(AgentOutput::Completed {
                agent_id: "agent_1".to_string(),
                agent_type: request.run.agent_type.clone(),
                description: request.run.description.clone(),
                prompt: request.run.prompt.clone(),
                content: vec![AgentTextContentBlock {
                    type_: Default::default(),
                    text: "Done.".to_string(),
                }],
                total_tool_use_count: 0,
                total_duration_ms: 5,
                total_tokens: None,
                usage: None,
            })
        }

        fn run(
            &self,
            _request: &SubagentRunRequest,
            _options: &SubagentRunOptions,
            _cancel: &CancelToken,
        ) -> Result<AgentOutput, PortError> {
            Err(PortError::failed("not used"))
        }
    }

    #[test]
    fn the_handler_refuses_without_a_port_and_launches_through_one() {
        let mut context =
            ToolExecutionContext::new("call_1", "ses_1", "/w/sub", "/w", CancelToken::new());
        context.turn_id = Some("turn_1".to_string());
        context.trace_id = "trace_1".to_string();
        let input = json!({"description": "Look", "prompt": "Find x."});
        let error = agent_handler(&input, &context).unwrap_err();
        assert_eq!(
            (error.type_, error.message.as_str(), error.recoverable),
            (
                CoreErrorType::ConfigurationError,
                SUBAGENT_PORT_NOT_CONFIGURED,
                false
            )
        );
        let port = Arc::new(Recording::default());
        context.subagent_port = Some(port.clone());
        context.provider_visible_tool_names = Some(vec!["Grep".to_string(), "Bash".to_string()]);
        let output = agent_handler(&input, &context).expect("launched");
        assert_eq!(output["status"], "completed");
        let request = port
            .0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())[0]
            .clone();
        assert_eq!(
            request,
            json!({
                "sessionId": "ses_1", "turnId": "turn_1", "parentToolCallId": "call_1",
                "agentType": "general-purpose", "description": "Look", "prompt": "Find x.",
                "callerCanReadOutputFile": true, "workingDirectory": "/w/sub",
                "workspaceRoot": "/w",
                "trace": {"traceId": "trace_1", "sessionId": "ses_1", "turnId": "turn_1"},
                "runInBackground": false,
            })
        );
    }
}
