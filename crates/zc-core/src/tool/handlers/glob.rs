//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/glob.ts`: the Glob tool (file names
//! by glob pattern through the file-system port, newest first, at most 100).
//!
//! The adapter error of a failed search reaches the model as its message (the original
//! rethrows it); a cancelled search is the tool's cancellation. `outputSchema` has no
//! `ToolEntry` field; it is the declaration's output schema.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemOperationOptions, FileSystemPortError,
    FileSystemSearchFilesRequest,
};
use zc_contracts::interfaces::session_port::RiskLevel;
use zc_contracts::model::index::ModelMessageContent;
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultArtifactRetention, ToolResultBudget, ToolResultBudgetArtifact,
    ToolResultBudgetPreview, ToolResultBudgetStrategy, ToolResultPreviewDirection,
    ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy, ToolTraceRecording, True,
};
use zc_contracts::tools::glob::{
    GlobInput, GlobOutput, glob_input_json_schema, glob_input_schema, glob_output_json_schema,
    glob_output_schema,
};
use zc_contracts::tracing::tracer::TraceContext;

use crate::tool::path_normalization::{posix_is_absolute, posix_relative};
use crate::tool::path_policy::{
    ToolPathOperation, ToolWorkspacePathOptions, resolve_tool_working_directory,
    resolve_workspace_path,
};
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

const MAX_GLOB_RESULTS: i64 = 100;
const MAX_GLOB_MODEL_BYTES: i64 = 100_000;
/// The description of the Glob tool.
pub const GLOB_TOOL_DESCRIPTION: &str = "Fast file pattern matching. Supports glob patterns like \"**/*.js\" or \"src/**/*.ts\". Returns matching file paths sorted by modification time.";
const GLOB_CANCELLED_MESSAGE: &str = "Glob was cancelled before file matches were returned";

fn tool_failed(message: String) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        &message,
        Some(CreateCoreErrorOptions {
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

fn configuration_error(context: &ToolExecutionContext, message: &str, tool: &str) -> ToolError {
    let mut error_context = Map::new();
    error_context.insert(
        "toolCallId".to_string(),
        Value::from(context.tool_call_id.clone()),
    );
    error_context.insert("toolName".to_string(), Value::from(tool));
    Box::new(create_core_error(
        CoreErrorType::ConfigurationError,
        message,
        Some(CreateCoreErrorOptions {
            context: Some(error_context),
            recoverable: Some(false),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

fn file_system_failure(error: FileSystemPortError) -> ToolError {
    if error.code == FileSystemErrorCode::Cancelled {
        return Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            GLOB_CANCELLED_MESSAGE,
            None,
        ));
    }
    let message = error.message.clone();
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        &message,
        Some(CreateCoreErrorOptions {
            cause: Some(Arc::new(error)),
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

/// The trace of a call as the search request carries it.
pub(crate) fn call_trace(context: &ToolExecutionContext) -> TraceContext {
    let mut trace = TraceContext::new(context.trace_id.clone());
    trace.span_id = context.span_id.clone();
    trace.parent_span_id = context.parent_span_id.clone();
    trace.session_id = Some(context.session_id.clone());
    trace.turn_id = context.turn_id.clone();
    trace
}

/// The directory a search runs in: the given path resolved like a read path, else the working
/// directory.
pub(crate) fn search_path(
    path: Option<&str>,
    context: &ToolExecutionContext,
) -> Result<String, ToolError> {
    match path.filter(|path| !path.is_empty()) {
        Some(path) => resolve_workspace_path(ToolWorkspacePathOptions {
            input_path: path,
            operation: ToolPathOperation::Read,
            working_directory: &context.working_directory,
            workspace_root: &context.workspace_root,
        }),
        None => resolve_tool_working_directory(
            None,
            &context.working_directory,
            &context.workspace_root,
            ToolPathOperation::Read,
        ),
    }
}

/// A path as the model reads it: relative to the working directory when it lies below it,
/// else as it is.
pub(crate) fn to_display_path(file_path: &str, working_directory: &str) -> String {
    let relative = posix_relative(working_directory, file_path);
    if !relative.is_empty() && !relative.starts_with("..") && !posix_is_absolute(&relative) {
        relative
    } else {
        file_path.to_string()
    }
}

/// The Glob handler.
pub fn glob_handler(input: &Value, context: &ToolExecutionContext) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&glob_input_schema(), input)
        .map_err(|error| tool_failed(error.to_string()))?;
    let GlobInput { pattern, path } = serde_json::from_value(parsed)
        .map_err(|error| tool_failed(format!("Glob input is invalid: {error}")))?;
    let Some(file_system_port) = context.file_system_port.clone() else {
        return Err(configuration_error(
            context,
            "FileSystemPort is not configured for Glob tool",
            "Glob",
        ));
    };
    let search_path = search_path(path.as_deref(), context)?;
    let result = file_system_port
        .search_files(
            &FileSystemSearchFilesRequest {
                path: search_path,
                pattern,
                max_results: Some(MAX_GLOB_RESULTS),
                offset: None,
                trace: Some(call_trace(context)),
            },
            &FileSystemOperationOptions::default(),
            &context.cancel,
        )
        .map_err(file_system_failure)?;
    let filenames: Vec<String> = result
        .files
        .iter()
        .map(|file| to_display_path(file, &context.working_directory))
        .collect();
    let output = GlobOutput {
        duration_ms: result.duration_ms,
        num_files: filenames.len() as i64,
        filenames,
        truncated: result.truncated,
    };
    serde_json::to_value(output).map_err(|error| tool_failed(error.to_string()))
}

/// What the model reads for a Glob output.
pub fn format_glob_model_content(output: &Value) -> ModelMessageContent {
    let filenames: Vec<String> = output
        .get("filenames")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.as_str()
                        .map_or_else(|| item.to_string(), str::to_string)
                })
                .collect()
        })
        .unwrap_or_default();
    if filenames.is_empty() {
        return ModelMessageContent::Text("No files found".to_string());
    }
    let mut lines = filenames;
    if output.get("truncated").and_then(Value::as_bool) == Some(true) {
        lines.push(
            "(Results are truncated. Consider using a more specific path or pattern.)".to_string(),
        );
    }
    ModelMessageContent::Text(lines.join("\n"))
}

/// The registry entry of Glob.
pub fn glob_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Find files by glob pattern through the file-system adapter without reading file contents".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: glob_input_json_schema(),
            output_schema: glob_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "read".to_string(),
                reason: "Glob only lists file paths and has no external side effects".to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::None,
                needs_approval: false,
                pattern_sources: vec![
                    ToolPermissionPatternSource::Path,
                    ToolPermissionPatternSource::Input,
                ],
                always_allow_pattern_sources: Some(vec![
                    ToolPermissionPatternSource::Path,
                    ToolPermissionPatternSource::Input,
                ]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: ToolResultBudget {
                max_inline_bytes: MAX_GLOB_MODEL_BYTES,
                max_model_bytes: MAX_GLOB_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Artifact,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_GLOB_MODEL_BYTES),
                    max_lines: None,
                    direction: Some(ToolResultPreviewDirection::Head),
                }),
                artifact: Some(ToolResultBudgetArtifact {
                    enabled: true,
                    retention: Some(ToolResultArtifactRetention::Session),
                }),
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
                user_visible_message: GLOB_CANCELLED_MESSAGE.to_string(),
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
            name: "Glob".to_string(),
            description: Some(GLOB_TOOL_DESCRIPTION.to_string()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(30_000),
            max_output_bytes: Some(MAX_GLOB_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::None,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(glob_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(format_glob_model_content)),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(glob_input_schema()),
        runtime_output_schema: Some(glob_output_schema()),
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
