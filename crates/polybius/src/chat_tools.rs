//! `chat_tools`: the tool set the chat screen offers the model and the path a tool call takes to
//! a ported handler of zc-core.
//!
//! A tool is a `zc_core::tool::types::ToolEntry` (its contract, metadata, handler, input checks
//! and model content formatter, as ZCodium's registry holds it). [`ChatTools`] keeps the entries
//! of the session, offers them in ZCodium's provider-visible order with the descriptor of the
//! current model (`resolveModelContract`), and executes a call the way the executor's call runner
//! does: registry lookup, cancellation check, input validation against the tool's schema, the
//! tool's own input check, the permission gate, the handler, the model content (an empty result
//! becomes `(<tool> completed with no output)`), and the error texts the model reads.
//!
//! The permission gate is a seam ([`ToolPermissionGate`]): slice A ships [`ReadOnlyGate`], which
//! allows read-only tools and refuses the rest; the permission service and the approval panel
//! replace it without touching the loop. Not carried yet: hooks, the result budget's artifact
//! persistence and truncation (the Read handler caps its own output), tool timeouts (the Read
//! handler is bounded by the file size), concurrent scheduling (calls run one after the other, in
//! the order the model sent them, which is the order of ZCodium's non-concurrent batches).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_aisdk::tools::{ToolSet, tool};
use zc_contracts::errors::index::CoreErrorType;
use zc_contracts::model::index::{ModelMessageContent, model_message_content_to_text};
use zc_core::tool::handlers::read::read_tool_entry;
use zc_core::tool::provider_visible_order::order_provider_visible_tool_contracts;
use zc_core::tool::types::{
    ExecutableToolCall, ToolEntry, ToolEventEmitter, ToolExecutionContext,
    ToolExecutionModelContext, ToolInputValidationContext, ToolInputValidationResult,
};
use zc_rt::CancelToken;
use zc_schema::issue::{Issue, IssueCode, PathSegment};
use zc_tui::app_model::{ToolPartStatus, ToolTranscriptPart};
use zc_tui::app_tool_transcript::{ToolPartPatch, build_tool_transcript_projection};

use crate::chat_parts::{ModelToolResult, ToolCall};
use crate::chat_session::ChatSession;

/// What the permission gate is asked about.
pub struct ToolPermissionRequest<'a> {
    /// The call.
    pub call: &'a ExecutableToolCall,
    /// The tool.
    pub entry: &'a ToolEntry,
    /// The working directory of the session.
    pub working_directory: &'a str,
}

/// The gate's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolPermissionAnswer {
    /// Run the handler.
    Allow,
    /// Do not run it; `message` is what the model reads.
    Deny {
        /// The reason given to the model.
        message: String,
    },
    /// The user decides: the executor asks the [`ApprovalPrompter`].
    Ask,
}

/// Decides whether a tool call may run (the executor's permission gate). It runs on the turn's
/// worker thread, before the handler.
pub trait ToolPermissionGate: Send + Sync {
    /// The decision for one call.
    fn decide(&self, request: &ToolPermissionRequest<'_>) -> ToolPermissionAnswer;
}

/// Asks the user about a call the gate could not decide. It runs on the turn's worker thread and
/// may block until the user answers (the screen stays live: it runs on its own thread); it must
/// return promptly once `cancel` fires (Escape).
pub trait ApprovalPrompter: Send + Sync {
    /// The user's answer: `Allow` or `Deny`.
    fn ask(
        &self,
        request: &ToolPermissionRequest<'_>,
        cancel: &CancelToken,
    ) -> ToolPermissionAnswer;
}

/// Slice A's gate: read-only, non-destructive tools that need no approval run; everything else
/// would need the user, and the screen cannot ask yet.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReadOnlyGate;

impl ToolPermissionGate for ReadOnlyGate {
    fn decide(&self, request: &ToolPermissionRequest<'_>) -> ToolPermissionAnswer {
        let metadata = &request.entry.metadata;
        if metadata.read_only && !metadata.destructive && !metadata.needs_approval {
            ToolPermissionAnswer::Allow
        } else {
            ToolPermissionAnswer::Ask
        }
    }
}

/// The outcome of one call: what the model reads and how the row changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutcome {
    /// The model-visible result.
    pub result: ModelToolResult,
    /// The change of the tool row.
    pub patch: ToolPartPatch,
}

/// The tools of a session.
#[derive(Clone)]
pub struct ChatTools {
    entries: Vec<ToolEntry>,
    session: ChatSession,
    model_context: ToolExecutionModelContext,
    gate: Arc<dyn ToolPermissionGate>,
    prompter: Option<Arc<dyn ApprovalPrompter>>,
}

impl ChatTools {
    /// The tools of slice A (Read) for `session`, behind [`ReadOnlyGate`].
    pub fn new(session: ChatSession) -> ChatTools {
        ChatTools {
            entries: vec![read_tool_entry()],
            session,
            model_context: ToolExecutionModelContext::default(),
            gate: Arc::new(ReadOnlyGate),
            prompter: None,
        }
    }

    /// Adds a tool (a later entry with the same name replaces the earlier one).
    pub fn register(&mut self, entry: ToolEntry) {
        self.entries
            .retain(|existing| existing.metadata.name != entry.metadata.name);
        self.entries.push(entry);
    }

    /// Replaces the permission gate.
    pub fn set_gate(&mut self, gate: Arc<dyn ToolPermissionGate>) {
        self.gate = gate;
    }

    /// Sets who asks the user when the gate answers `Ask`.
    pub fn set_prompter(&mut self, prompter: Arc<dyn ApprovalPrompter>) {
        self.prompter = Some(prompter);
    }

    /// The session the tools work in.
    pub fn session(&self) -> &ChatSession {
        &self.session
    }

    /// The names of the offered tools, in offer order.
    pub fn names(&self) -> Vec<String> {
        self.offered()
            .iter()
            .map(|entry| entry.metadata.name.clone())
            .collect()
    }

    fn offered(&self) -> Vec<&ToolEntry> {
        let visible: Vec<&ToolEntry> = self
            .entries
            .iter()
            .filter(|entry| entry.metadata.provider_visible != Some(false))
            .collect();
        order_provider_visible_tool_contracts(visible, |entry| entry.metadata.name.as_str())
    }

    /// The tool definitions of the request: name, description and parameter schema, as the
    /// current model's descriptor resolves them.
    pub fn tool_set(&self) -> ToolSet {
        self.offered()
            .into_iter()
            .map(|entry| {
                let contract = entry
                    .resolve_model_contract
                    .as_ref()
                    .map(|resolve| resolve(&self.model_context))
                    .unwrap_or_default();
                let description = contract
                    .description
                    .or_else(|| entry.metadata.description.clone());
                let schema = contract
                    .input_schema
                    .unwrap_or_else(|| entry.declaration.input_schema.clone());
                (
                    entry.metadata.name.clone(),
                    tool(description.as_deref(), Value::Object(schema)),
                )
            })
            .collect()
    }

    fn find(&self, name: &str) -> Option<&ToolEntry> {
        self.entries.iter().find(|entry| {
            entry.metadata.name == name || entry.aliases.iter().any(|alias| alias == name)
        })
    }

    /// The row of a new call (pending, with its title and summary).
    pub fn new_call(&self, call: &ExecutableToolCall) -> ToolCall {
        let projection = build_tool_transcript_projection(
            &call.name,
            &call.input,
            Some(&self.session.working_directory),
        );
        ToolCall {
            view: ToolTranscriptPart {
                detail_lines: projection.detail_lines,
                error: None,
                output: None,
                result_display: None,
                status: ToolPartStatus::Pending,
                title: projection.title,
                tool_call_id: call.id.clone(),
                tool_name: call.name.clone(),
            },
            input: call.input.clone(),
            result: None,
        }
    }

    /// Executes one call. Blocking; `cancel` stops it (the handler sees it as
    /// `ToolExecutionContext::cancel`). `emit_event` receives the session events the handler
    /// publishes while it runs (`ToolExecutionContext::emit_event`).
    pub fn execute(
        &self,
        call: &ExecutableToolCall,
        cancel: &CancelToken,
        emit_event: Option<ToolEventEmitter>,
    ) -> ToolOutcome {
        let Some(entry) = self.find(&call.name) else {
            if call.name.trim().is_empty() {
                return failure(
                    format!(
                        "<tool_use_error>Error: No such tool available: {}</tool_use_error>",
                        call.name
                    ),
                    "Model returned an invalid tool call: tool name is empty.".to_string(),
                );
            }
            let message = format!("Tool not found: {}", call.name);
            return failure(message.clone(), message);
        };
        let tool_name = entry.metadata.name.clone();
        if cancel.is_cancelled() {
            let message = "Tool execution cancelled".to_string();
            return failure(message.clone(), message);
        }
        if let Some(schema) = &entry.runtime_input_schema
            && let Err(error) = schema.parse(&call.input)
        {
            // Semantic issues (`custom`) are the handler's to report; the schema check reports
            // what a JSON Schema validator would: missing, unexpected and mistyped parameters.
            let structural: Vec<&Issue> = error
                .issues
                .iter()
                .filter(|issue| issue.code != IssueCode::Custom)
                .collect();
            if !structural.is_empty() {
                let content = format!(
                    "<tool_use_error>InputValidationError: {}</tool_use_error>",
                    format_tool_input_validation_error(&tool_name, &structural)
                );
                return failure(
                    content,
                    "Tool input failed inputSchema validation".to_string(),
                );
            }
        }
        if let Some(validate) = &entry.validate_input
            && let ToolInputValidationResult::Invalid(handler_failure) =
                validate(&call.input, &ToolInputValidationContext::default())
        {
            return failure(
                format!(
                    "<tool_use_error>{}</tool_use_error>",
                    handler_failure.message
                ),
                handler_failure.message,
            );
        }
        let request = ToolPermissionRequest {
            call,
            entry,
            working_directory: &self.session.working_directory,
        };
        let mut answer = self.gate.decide(&request);
        if answer == ToolPermissionAnswer::Ask {
            answer = match &self.prompter {
                Some(prompter) => prompter.ask(&request, cancel),
                None => ToolPermissionAnswer::Deny {
                    message: format!("Permission denied for {tool_name}"),
                },
            };
        }
        if let ToolPermissionAnswer::Deny { message } = answer {
            return failure(message.clone(), message);
        }
        if cancel.is_cancelled() {
            let message = "Tool execution cancelled".to_string();
            return failure(message.clone(), message);
        }
        let mut context = ToolExecutionContext::new(
            call.id.clone(),
            self.session.session_id.clone(),
            self.session.working_directory.clone(),
            self.session.workspace_root.clone(),
            cancel.clone(),
        );
        context.file_system_port = Some(self.session.file_system.clone());
        context.read_file_state = Some(self.session.read_file_state.clone());
        context.emit_event = emit_event;
        match (entry.handler)(&call.input, &context) {
            Ok(output) => {
                let content = match &entry.format_model_content {
                    Some(format) => format(&output),
                    None => ModelMessageContent::Text(match &output {
                        Value::String(text) => text.clone(),
                        other => zc_json::stringify::to_string(other),
                    }),
                };
                let mut text = model_message_content_to_text(&content);
                if text.is_empty() {
                    // An empty result still answers the call, so that a silent success is not
                    // read as a missing tool result.
                    text = format!("({tool_name} completed with no output)");
                }
                ToolOutcome {
                    result: ModelToolResult {
                        content: text,
                        is_error: is_error_output(&tool_name, &output),
                    },
                    patch: ToolPartPatch {
                        status: Some(ToolPartStatus::Completed),
                        ..ToolPartPatch::default()
                    },
                }
            }
            Err(error) => {
                let message =
                    if error.type_ == CoreErrorType::ToolCancelled || cancel.is_cancelled() {
                        entry.declaration.cancellation.user_visible_message.clone()
                    } else {
                        error.message.clone()
                    };
                failure(message.clone(), message)
            }
        }
    }
}

fn failure(content: String, row_error: String) -> ToolOutcome {
    ToolOutcome {
        result: ModelToolResult {
            content,
            is_error: true,
        },
        patch: ToolPartPatch {
            status: Some(ToolPartStatus::Failed),
            error: Some(row_error),
            ..ToolPartPatch::default()
        },
    }
}

/// `isErrorForToolResult` for a successful call: an explicit `isError` / `is_error` flag of the
/// output.
fn is_error_output(_tool_name: &str, output: &Value) -> bool {
    let Some(record) = output.as_object() else {
        return false;
    };
    record
        .get("isError")
        .or_else(|| record.get("is_error"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// `formatToolInputValidationError` (core/src/tool/input-validation-model-content.ts) over zod
/// issues: missing, unexpected and mistyped parameters as sentences, anything else as the JSON
/// of the issues.
pub fn format_tool_input_validation_error(tool_name: &str, issues: &[&Issue]) -> String {
    let is_missing = |issue: &Issue| {
        issue.code == IssueCode::InvalidType && issue.message.contains("received undefined")
    };
    let missing = issues
        .iter()
        .filter(|issue| is_missing(issue))
        .map(|issue| format_validation_path(&issue.path));
    let unexpected = issues
        .iter()
        .filter(|issue| issue.code == IssueCode::UnrecognizedKeys)
        .flat_map(|issue| {
            issue
                .extra
                .get("keys")
                .and_then(Value::as_array)
                .map(|keys| {
                    keys.iter()
                        .filter_map(|key| key.as_str().map(str::to_string))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        });
    let wrong_types = issues
        .iter()
        .filter(|issue| issue.code == IssueCode::InvalidType && !is_missing(issue))
        .map(|issue| {
            let expected = issue
                .extra
                .get("expected")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            let received = issue
                .message
                .split("received ")
                .nth(1)
                .map(|rest| {
                    rest.chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect::<String>()
                })
                .filter(|word| !word.is_empty())
                .unwrap_or_else(|| "unknown".to_string());
            (format_validation_path(&issue.path), expected, received)
        });
    let mut lines: Vec<String> = missing
        .map(|parameter| format!("The required parameter `{parameter}` is missing"))
        .collect();
    lines.extend(
        unexpected.map(|parameter| format!("An unexpected parameter `{parameter}` was provided")),
    );
    lines.extend(wrong_types.map(|(parameter, expected, received)| {
        format!("The parameter `{parameter}` type is expected as `{expected}` but provided as `{received}`")
    }));
    if !lines.is_empty() {
        let noun = if lines.len() > 1 { "issues" } else { "issue" };
        return format!(
            "{tool_name} failed due to the following {noun}:\n{}",
            lines.join("\n")
        );
    }
    let json: Vec<Value> = issues.iter().map(|issue| issue.to_json()).collect();
    zc_json::stringify::to_string_pretty(&Value::Array(json), 2)
}

fn format_validation_path(path: &[PathSegment]) -> String {
    path.iter()
        .map(|segment| match segment {
            PathSegment::Key(key) => key.clone(),
            PathSegment::Index(index) => index.to_string(),
        })
        .collect::<Vec<_>>()
        .join(".")
}

/// The input of a call as an object (a tool input that is not an object is passed on as it is).
pub fn record_input(input: &Value) -> Value {
    match input {
        Value::Object(_) => input.clone(),
        Value::Null => Value::Object(Map::new()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tools() -> ChatTools {
        ChatTools::new(ChatSession::new("/nonexistent-polybius-test-dir"))
    }

    #[test]
    fn the_read_definition_is_the_golden_one() {
        let set = tools().tool_set();
        assert_eq!(set.len(), 1);
        let (name, definition) = &set[0];
        assert_eq!(name, "Read");
        let golden_path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../../ref/golden/req-001.json"
        );
        let golden: Value =
            serde_json::from_str(&std::fs::read_to_string(golden_path).unwrap()).unwrap();
        let read = golden["body"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["function"]["name"] == "Read")
            .unwrap();
        assert_eq!(
            definition.description.as_deref(),
            read["function"]["description"].as_str()
        );
        assert_eq!(
            zc_json::stringify::to_string(&definition.input_schema),
            zc_json::stringify::to_string(&read["function"]["parameters"])
        );
    }

    #[test]
    fn unknown_tools_bad_input_and_denials_give_the_reference_texts() {
        let tools = tools();
        let cancel = CancelToken::new();
        let call = |name: &str, input: Value| ExecutableToolCall {
            id: "c".to_string(),
            name: name.to_string(),
            input,
        };
        let missing = tools.execute(&call("Nope", json!({})), &cancel, None);
        assert_eq!(missing.result.content, "Tool not found: Nope");
        assert!(missing.result.is_error);
        let invalid = tools.execute(&call("Read", json!({"offset": "x"})), &cancel, None);
        assert_eq!(
            invalid.result.content,
            "<tool_use_error>InputValidationError: Read failed due to the following issues:\nThe required parameter `file_path` is missing\nThe parameter `offset` type is expected as `number` but provided as `string`</tool_use_error>"
        );
        let mut denying = tools.clone();
        denying.set_gate(Arc::new(DenyAll));
        let denied = denying.execute(&call("Read", json!({"file_path": "/x"})), &cancel, None);
        assert_eq!(denied.result.content, "no reading today");
        assert_eq!(denied.patch.status, Some(ToolPartStatus::Failed));
        cancel.cancel(zc_rt::CancelReason::User);
        let cancelled = tools.execute(&call("Read", json!({"file_path": "/x"})), &cancel, None);
        assert_eq!(cancelled.result.content, "Tool execution cancelled");
    }

    struct DenyAll;

    impl ToolPermissionGate for DenyAll {
        fn decide(&self, _request: &ToolPermissionRequest<'_>) -> ToolPermissionAnswer {
            ToolPermissionAnswer::Deny {
                message: "no reading today".to_string(),
            }
        }
    }
}
