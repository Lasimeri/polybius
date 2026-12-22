//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/grep.ts`: the Grep tool (content
//! search with ripgrep-compatible regular expressions through the file-system port).
//!
//! Differences from the TypeScript: the numeric inputs (`-A`, `-B`, `-C`, `context`,
//! `head_limit`, `offset`) are JavaScript numbers in the schema and integers in the search
//! request, so a fractional value is truncated (the original hands `String(1.5)` to ripgrep,
//! which rejects it). `outputSchema` has no `ToolEntry` field; it is the declaration's.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemOperationOptions, FileSystemPortError,
    FileSystemSearchTextEntry, FileSystemSearchTextRequest, FileSystemTextSearchOutputMode,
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
use zc_contracts::tools::grep::{
    GrepInput, GrepOutput, GrepOutputMode, grep_input_json_schema, grep_input_schema,
    grep_output_json_schema, grep_output_schema,
};

use super::glob::{call_trace, search_path, to_display_path};
use crate::tool::types::{ToolEntry, ToolError, ToolExecutionContext, ToolMetadata};

const MAX_GREP_MODEL_BYTES: i64 = 20_000;
const DEFAULT_GREP_TIMEOUT_MS: i64 = 30_000;
const GREP_CANCELLED_MESSAGE: &str = "Grep was cancelled before search results were returned";

/// The description of the Grep tool.
pub fn grep_tool_description() -> String {
    [
        "Content search built on ripgrep. Prefer this over `grep`/`rg` via Bash \u{2014} results integrate with the permission UI and file links.",
        "",
        "- Full regex syntax (e.g. \"log.*Error\", \"function\\s+\\w+\"). Ripgrep, not grep \u{2014} escape literal braces (`interface\\{\\}`).",
        "- Filter with `glob` (e.g. \"**/*.tsx\") or `type` (e.g. \"js\", \"py\", \"rust\").",
        "- `output_mode`: \"content\" (matching lines), \"files_with_matches\" (paths only, default), or \"count\".",
        "- `multiline: true` for patterns that span lines.",
    ]
    .join("\n")
}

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

fn search_failure(
    error: FileSystemPortError,
    path: &str,
    context: &ToolExecutionContext,
) -> ToolError {
    if error.code == FileSystemErrorCode::Cancelled {
        let mut error_context = Map::new();
        error_context.insert("path".to_string(), Value::from(path));
        error_context.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.clone()),
        );
        error_context.insert("toolName".to_string(), Value::from("Grep"));
        return Box::new(create_core_error(
            CoreErrorType::ToolCancelled,
            "Grep was cancelled",
            Some(CreateCoreErrorOptions {
                cause: Some(Arc::new(error)),
                context: Some(error_context),
                recoverable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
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

fn integer(value: Option<f64>) -> Option<i64> {
    value.map(|number| number as i64)
}

fn search_mode(mode: GrepOutputMode) -> FileSystemTextSearchOutputMode {
    match mode {
        GrepOutputMode::Content => FileSystemTextSearchOutputMode::Content,
        GrepOutputMode::FilesWithMatches => FileSystemTextSearchOutputMode::FilesWithMatches,
        GrepOutputMode::Count => FileSystemTextSearchOutputMode::Count,
    }
}

fn output_mode(mode: FileSystemTextSearchOutputMode) -> GrepOutputMode {
    match mode {
        FileSystemTextSearchOutputMode::Content => GrepOutputMode::Content,
        FileSystemTextSearchOutputMode::FilesWithMatches => GrepOutputMode::FilesWithMatches,
        FileSystemTextSearchOutputMode::Count => GrepOutputMode::Count,
    }
}

/// The Grep handler.
pub fn grep_handler(input: &Value, context: &ToolExecutionContext) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&grep_input_schema(), input)
        .map_err(|error| tool_failed(error.to_string()))?;
    let parsed: GrepInput = serde_json::from_value(parsed)
        .map_err(|error| tool_failed(format!("Grep input is invalid: {error}")))?;
    let Some(file_system_port) = context.file_system_port.clone() else {
        let mut error_context = Map::new();
        error_context.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.clone()),
        );
        error_context.insert("toolName".to_string(), Value::from("Grep"));
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "FileSystemPort is not configured for Grep tool",
            Some(CreateCoreErrorOptions {
                context: Some(error_context),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    };
    let search_path = search_path(parsed.path.as_deref(), context)?;
    let context_lines = integer(parsed.context.or(parsed.context_alias));
    let result = file_system_port
        .search_text(
            &FileSystemSearchTextRequest {
                path: search_path.clone(),
                pattern: parsed.pattern.clone(),
                glob: parsed.glob.clone(),
                output_mode: parsed.output_mode.map(search_mode),
                before_context: integer(parsed.before).or(context_lines),
                after_context: integer(parsed.after).or(context_lines),
                context: context_lines,
                show_line_numbers: parsed.line_numbers,
                only_matching: parsed.only_matching,
                ignore_case: parsed.case_insensitive,
                type_: parsed.type_.clone(),
                head_limit: integer(parsed.head_limit),
                offset: integer(parsed.offset),
                multiline: parsed.multiline,
                trace: Some(call_trace(context)),
            },
            &FileSystemOperationOptions::default(),
            &context.cancel,
        )
        .map_err(|error| search_failure(error, &search_path, context))?;

    let filenames: Vec<String> = result
        .files
        .iter()
        .map(|file| to_display_path(file, &context.working_directory))
        .collect();
    let show_line_numbers = parsed.line_numbers.unwrap_or(true);
    let mode = output_mode(result.mode);
    let mut output = GrepOutput {
        mode,
        duration_ms: result.duration_ms,
        num_files: filenames.len() as i64,
        filenames: if mode == GrepOutputMode::FilesWithMatches {
            filenames
        } else {
            Vec::new()
        },
        content: None,
        num_lines: None,
        num_matches: Some(result.num_matches),
        truncated: result.truncated,
        applied_limit: result.applied_limit,
        applied_offset: result.applied_offset,
    };
    match mode {
        GrepOutputMode::Content => {
            output.content = Some(
                result
                    .entries
                    .iter()
                    .map(|entry| {
                        format_content_entry(entry, &context.working_directory, show_line_numbers)
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            output.num_lines = Some(result.entries.len() as i64);
        }
        GrepOutputMode::Count => {
            output.content = Some(
                result
                    .entries
                    .iter()
                    .map(|entry| {
                        format!(
                            "{}:{}",
                            to_display_path(&entry.path, &context.working_directory),
                            entry.count.unwrap_or(0)
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
        }
        GrepOutputMode::FilesWithMatches => {}
    }
    serde_json::to_value(output).map_err(|error| tool_failed(error.to_string()))
}

/// What the model reads for a Grep output.
pub fn format_grep_model_content(output: &Value) -> ModelMessageContent {
    let mode = output
        .get("mode")
        .and_then(Value::as_str)
        .unwrap_or("files_with_matches");
    let number = |key: &str| output.get(key).and_then(Value::as_i64);
    let limit_info = format_limit_info(number("appliedLimit"), number("appliedOffset"));
    let content = output
        .get("content")
        .and_then(Value::as_str)
        .filter(|content| !content.is_empty())
        .unwrap_or("No matches found");
    let text = match mode {
        "content" => {
            if limit_info.is_empty() {
                content.to_string()
            } else {
                format!("{content}\n\n[Showing results with pagination = {limit_info}]")
            }
        }
        "count" => {
            let matches = number("numMatches").unwrap_or(0);
            let files = number("numFiles").unwrap_or(0);
            let pagination = if limit_info.is_empty() {
                String::new()
            } else {
                format!(" with pagination = {limit_info}")
            };
            format!(
                "{content}\n\nFound {matches} total {} across {files} {}.{pagination}",
                plural(matches, "occurrence"),
                plural(files, "file")
            )
        }
        _ => {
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
            let file_count = number("numFiles").unwrap_or(filenames.len() as i64);
            if file_count == 0 {
                "No files found".to_string()
            } else {
                let limit = if limit_info.is_empty() {
                    String::new()
                } else {
                    format!(" {limit_info}")
                };
                format!(
                    "Found {file_count} {}{limit}\n{}",
                    plural(file_count, "file"),
                    filenames.join("\n")
                )
            }
        }
    };
    ModelMessageContent::Text(text)
}

fn format_limit_info(applied_limit: Option<i64>, applied_offset: Option<i64>) -> String {
    let mut parts = Vec::new();
    if let Some(limit) = applied_limit {
        parts.push(format!("limit: {limit}"));
    }
    if let Some(offset) = applied_offset {
        parts.push(format!("offset: {offset}"));
    }
    parts.join(", ")
}

fn plural(count: i64, noun: &str) -> String {
    if count == 1 {
        noun.to_string()
    } else {
        format!("{noun}s")
    }
}

fn format_content_entry(
    entry: &FileSystemSearchTextEntry,
    working_directory: &str,
    show_line_numbers: bool,
) -> String {
    let path = to_display_path(&entry.path, working_directory);
    let text = entry.text.as_deref().unwrap_or("");
    match entry.line_number {
        Some(line) if show_line_numbers => format!("{path}:{line}:{text}"),
        _ => format!("{path}:{text}"),
    }
}

/// The registry entry of Grep.
pub fn grep_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Search file contents with ripgrep-compatible regular expressions"
                .to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: grep_input_json_schema(),
            output_schema: grep_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "read".to_string(),
                reason: "Grep only searches file contents and has no external side effects"
                    .to_string(),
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
                max_inline_bytes: MAX_GREP_MODEL_BYTES,
                max_model_bytes: MAX_GREP_MODEL_BYTES,
                strategy: ToolResultBudgetStrategy::Artifact,
                preview: Some(ToolResultBudgetPreview {
                    max_bytes: Some(MAX_GREP_MODEL_BYTES),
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
                    default_ms: DEFAULT_GREP_TIMEOUT_MS,
                    max_ms: Some(DEFAULT_GREP_TIMEOUT_MS),
                    allow_call_override: false,
                    cleanup_grace_ms: None,
                },
            },
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: GREP_CANCELLED_MESSAGE.to_string(),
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
            name: "Grep".to_string(),
            description: Some(grep_tool_description()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(DEFAULT_GREP_TIMEOUT_MS),
            max_output_bytes: Some(MAX_GREP_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::None,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(grep_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: Some(Arc::new(format_grep_model_content)),
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(grep_input_schema()),
        runtime_output_schema: Some(grep_output_schema()),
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
