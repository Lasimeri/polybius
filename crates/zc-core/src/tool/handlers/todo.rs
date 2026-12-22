//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/todo.ts`: the TodoRead and TodoWrite
//! tools (the session's task checklist).
//!
//! The list lives in the session store behind `context.session_store`
//! ([`crate::tool::types::ToolSessionStore`], the store's `readTodos` / `updateTodos`). Neither
//! tool formats its output: the model reads the output's JSON (the executor's default), and the
//! terminal UI reads the todo list back out of that JSON for its sidebar. An error of the store
//! reaches the model with the store's message, as the TypeScript rethrows it.

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::interfaces::session_port::{PortError, RiskLevel};
use zc_contracts::tools::contract::{
    TimedToolTimeoutPolicy, ToolCancellationCleanup, ToolCancellationPolicy,
    ToolContractDeclaration, ToolDenyPriority, ToolPermissionPatternSource, ToolPermissionSpec,
    ToolResultBudget, ToolResultBudgetPreview, ToolResultBudgetStrategy,
    ToolResultPreviewDirection, ToolSideEffectScope, ToolTimeoutPolicy, ToolTracePolicy,
    ToolTraceRecording, True,
};
use zc_contracts::tools::todo::{
    TodoItem, TodoReadOutput, TodoStatus, TodoSummary, TodoWriteInput, TodoWriteOutput,
    todo_read_input_json_schema, todo_read_input_schema, todo_read_output_json_schema,
    todo_read_output_schema, todo_write_input_json_schema, todo_write_input_schema,
    todo_write_output_json_schema, todo_write_output_schema,
};

use crate::tool::types::{
    ToolEntry, ToolError, ToolExecutionContext, ToolMetadata, ToolSessionStore,
};

const MAX_TODO_MODEL_BYTES: i64 = 100_000;

/// The TodoRead handler: the session's todo list.
pub fn todo_read_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    zc_schema::zod3::parse(&todo_read_input_schema(), input)
        .map_err(|error| invalid_input("TodoRead", &error.to_string()))?;
    let store = session_store(context, "TodoRead")?;
    let todos = store
        .read_todos(&context.session_id)
        .map_err(store_failure)?;
    to_value(&TodoReadOutput { todos })
}

/// The TodoWrite handler: replaces the session's todo list and returns the old list, the new
/// one and its counts.
pub fn todo_write_handler(
    input: &Value,
    context: &ToolExecutionContext,
) -> Result<Value, ToolError> {
    let parsed = zc_schema::zod3::parse(&todo_write_input_schema(), input)
        .map_err(|error| invalid_input("TodoWrite", &error.to_string()))?;
    let TodoWriteInput { todos } = serde_json::from_value(parsed)
        .map_err(|error| invalid_input("TodoWrite", &error.to_string()))?;
    let store = session_store(context, "TodoWrite")?;
    let old_todos = store
        .read_todos(&context.session_id)
        .map_err(store_failure)?;
    store
        .update_todos(&context.session_id, &todos)
        .map_err(store_failure)?;
    let summary = summarize_todos(&todos);
    to_value(&TodoWriteOutput {
        old_todos,
        todos,
        summary,
    })
}

/// The TodoRead entry.
pub fn todo_read_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Read the current session todo list without modifying external state"
                .to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: todo_read_input_json_schema(),
            output_schema: todo_read_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "todo.read".to_string(),
                reason: "TodoRead only reads session-local task state".to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::None,
                needs_approval: false,
                pattern_sources: vec![ToolPermissionPatternSource::ToolName],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: todo_result_budget(),
            timeout: todo_timeout(),
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: "TodoRead was cancelled before todo state was returned"
                    .to_string(),
            },
            trace: todo_trace_policy(),
        },
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: Some(true),
            always_load: None,
            search_hint: None,
            name: "TodoRead".to_string(),
            description: Some("Read the current session todo list".to_string()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: true,
            requires_user_interaction: None,
            timeout_ms: Some(30_000),
            max_output_bytes: Some(MAX_TODO_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::None,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(todo_read_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: None,
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(todo_read_input_schema()),
        runtime_output_schema: Some(todo_read_output_schema()),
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

/// The provider description of TodoWrite.
const TODO_WRITE_DESCRIPTION: &str = "Create and update a task list for the current session. The list is rendered to the user as your working plan.

- Each todo has `content`, `status` (\"pending\" | \"in_progress\" | \"completed\"), and `priority` (\"high\" | \"medium\" | \"low\").
- Send the full list each call; it replaces the previous one.
- Keep one item `in_progress` at a time and mark it `completed` when done.";

/// The TodoWrite entry.
pub fn todo_write_tool_entry() -> ToolEntry {
    ToolEntry {
        declaration: ToolContractDeclaration {
            capability: "Replace the current session todo list to track multi-step task progress and resume state".to_string(),
            execution_mode: None,
            provider_native: None,
            input_schema: todo_write_input_json_schema(),
            output_schema: todo_write_output_json_schema(),
            strict: None,
            requires_user_interaction: None,
            permission: ToolPermissionSpec {
                permission: "todo.write".to_string(),
                reason: "TodoWrite only updates session-local task state for progress tracking"
                    .to_string(),
                risk_level: RiskLevel::Low,
                side_effect_scope: ToolSideEffectScope::Session,
                needs_approval: false,
                pattern_sources: vec![
                    ToolPermissionPatternSource::ToolName,
                    ToolPermissionPatternSource::Input,
                ],
                always_allow_pattern_sources: Some(vec![ToolPermissionPatternSource::ToolName]),
                deny_priority: ToolDenyPriority::BeforeAsk,
                always_ask: None,
                ask_options: None,
            },
            result_budget: todo_result_budget(),
            timeout: todo_timeout(),
            cancellation: ToolCancellationPolicy {
                supported: true,
                cleanup: ToolCancellationCleanup::None,
                user_visible_message: "TodoWrite was cancelled before todo state was updated"
                    .to_string(),
            },
            trace: todo_trace_policy(),
        },
        aliases: Vec::new(),
        max_model_chars: None,
        metadata: ToolMetadata {
            should_defer: Some(true),
            always_load: None,
            search_hint: Some("manage the session task checklist".to_string()),
            name: "TodoWrite".to_string(),
            description: Some(TODO_WRITE_DESCRIPTION.to_string()),
            model_instructions: None,
            allowed_in_plan_mode: None,
            read_only: true,
            destructive: false,
            concurrent_safe: false,
            requires_user_interaction: None,
            timeout_ms: Some(30_000),
            max_output_bytes: Some(MAX_TODO_MODEL_BYTES),
            side_effect_scope: ToolSideEffectScope::Session,
            risk_level: RiskLevel::Low,
            needs_approval: false,
            provider_visible: None,
            stop_turn_on_success: None,
            mcp_presentation: None,
        },
        handler: Arc::new(todo_write_handler),
        resolve_model_contract: None,
        validate_input: None,
        format_model_content: None,
        resolve_timeout_budget_ms: None,
        runtime_input_schema: Some(todo_write_input_schema()),
        runtime_output_schema: Some(todo_write_output_schema()),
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

/// The counts of a todo list by state.
fn summarize_todos(todos: &[TodoItem]) -> TodoSummary {
    let count = |status: TodoStatus| todos.iter().filter(|todo| todo.status == status).count();
    TodoSummary {
        total: todos.len() as i64,
        pending: count(TodoStatus::Pending) as i64,
        in_progress: count(TodoStatus::InProgress) as i64,
        completed: count(TodoStatus::Completed) as i64,
    }
}

fn todo_result_budget() -> ToolResultBudget {
    ToolResultBudget {
        max_inline_bytes: MAX_TODO_MODEL_BYTES,
        max_model_bytes: MAX_TODO_MODEL_BYTES,
        strategy: ToolResultBudgetStrategy::Truncate,
        preview: Some(ToolResultBudgetPreview {
            max_bytes: Some(MAX_TODO_MODEL_BYTES),
            max_lines: None,
            direction: Some(ToolResultPreviewDirection::Head),
        }),
        artifact: None,
    }
}

fn todo_timeout() -> ToolTimeoutPolicy {
    ToolTimeoutPolicy::Timed {
        explicit_kind: false,
        policy: TimedToolTimeoutPolicy {
            default_ms: 30_000,
            max_ms: Some(30_000),
            allow_call_override: false,
            cleanup_grace_ms: None,
        },
    }
}

fn todo_trace_policy() -> ToolTracePolicy {
    ToolTracePolicy {
        required: True,
        propagate_to_adapters: false,
        record_input: ToolTraceRecording::Summary,
        record_output: ToolTraceRecording::Summary,
    }
}

/// The store, or the TypeScript's configuration error when the host has none.
fn session_store<'a>(
    context: &'a ToolExecutionContext,
    tool_name: &str,
) -> Result<&'a Arc<dyn ToolSessionStore>, ToolError> {
    context.session_store.as_ref().ok_or_else(|| {
        let mut details = Map::new();
        details.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.as_str()),
        );
        details.insert("toolName".to_string(), Value::from(tool_name));
        Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            &format!("SessionStorePort is not configured for {tool_name}"),
            Some(CreateCoreErrorOptions {
                context: Some(details),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        ))
    })
}

/// A store failure as the error the handler throws: a cancelled store call is the tool's
/// cancellation, any other keeps the store's message.
fn store_failure(error: PortError) -> ToolError {
    let (type_, message) = match error {
        PortError::Cancelled(_) => (CoreErrorType::ToolCancelled, "cancelled".to_string()),
        PortError::Unsupported { method } => (
            CoreErrorType::ToolExecutionFailed,
            format!("{method} is not supported by the session store"),
        ),
        PortError::Failed { message, .. } => (CoreErrorType::ToolExecutionFailed, message),
    };
    Box::new(create_core_error(type_, &message, None))
}

/// A zod parse failure inside the handler (the executor's schema check normally rejects the
/// input first).
fn invalid_input(tool_name: &str, detail: &str) -> ToolError {
    Box::new(create_core_error(
        CoreErrorType::ToolExecutionFailed,
        &format!("{tool_name} input is invalid: {detail}"),
        Some(CreateCoreErrorOptions {
            recoverable: Some(true),
            ..CreateCoreErrorOptions::default()
        }),
    ))
}

fn to_value<T: serde::Serialize>(output: &T) -> Result<Value, ToolError> {
    serde_json::to_value(output).map_err(|error| {
        Box::new(create_core_error(
            CoreErrorType::ToolExecutionFailed,
            &error.to_string(),
            None,
        ))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::Mutex;
    use zc_rt::CancelToken;

    #[derive(Default)]
    struct Store(Mutex<HashMap<String, Vec<TodoItem>>>);

    impl ToolSessionStore for Store {
        fn read_todos(&self, session_id: &str) -> Result<Vec<TodoItem>, PortError> {
            Ok(self
                .0
                .lock()
                .unwrap()
                .get(session_id)
                .cloned()
                .unwrap_or_default())
        }

        fn update_todos(&self, session_id: &str, todos: &[TodoItem]) -> Result<(), PortError> {
            self.0
                .lock()
                .unwrap()
                .insert(session_id.to_string(), todos.to_vec());
            Ok(())
        }

        fn get_session(
            &self,
            _session_id: &str,
        ) -> Result<Option<zc_contracts::interfaces::session_store_port::SessionInfo>, PortError>
        {
            Ok(None)
        }

        fn messages(
            &self,
            _session_id: &str,
        ) -> Result<Vec<zc_contracts::interfaces::session_store_port::MessageWithParts>, PortError>
        {
            Ok(Vec::new())
        }
    }

    fn context(store: Option<Arc<dyn ToolSessionStore>>) -> ToolExecutionContext {
        let mut context =
            ToolExecutionContext::new("call_1", "sess_1", "/w", "/w", CancelToken::new());
        context.session_store = store;
        context
    }

    /// The outputs and model texts the original printed (lanes/t3/block_a_probe.ts, `todo`
    /// lines; the model reads the output's JSON).
    #[test]
    fn todo_write_and_read_answer_as_the_original() {
        let store: Arc<dyn ToolSessionStore> = Arc::new(Store::default());
        let context = context(Some(store));
        let read = todo_read_handler(&json!({}), &context).unwrap();
        assert_eq!(read, json!({"todos": []}));
        let todos = json!([
            {"content": "write tests", "status": "in_progress", "priority": "high"},
            {"content": "ship", "status": "pending", "priority": "medium"},
            {"content": "plan", "status": "completed", "priority": "low"}
        ]);
        let first = todo_write_handler(&json!({"todos": todos}), &context).unwrap();
        assert_eq!(
            zc_json::stringify::to_string(&first),
            r#"{"oldTodos":[],"todos":[{"content":"write tests","status":"in_progress","priority":"high"},{"content":"ship","status":"pending","priority":"medium"},{"content":"plan","status":"completed","priority":"low"}],"summary":{"total":3,"pending":1,"inProgress":1,"completed":1}}"#
        );
        let second = todo_write_handler(&json!({"todos": [todos[1].clone()]}), &context).unwrap();
        assert_eq!(
            zc_json::stringify::to_string(&second),
            r#"{"oldTodos":[{"content":"write tests","status":"in_progress","priority":"high"},{"content":"ship","status":"pending","priority":"medium"},{"content":"plan","status":"completed","priority":"low"}],"todos":[{"content":"ship","status":"pending","priority":"medium"}],"summary":{"total":1,"pending":1,"inProgress":0,"completed":0}}"#
        );
        let read = todo_read_handler(&json!({}), &context).unwrap();
        assert_eq!(
            zc_json::stringify::to_string(&read),
            r#"{"todos":[{"content":"ship","status":"pending","priority":"medium"}]}"#
        );
        let emptied = todo_write_handler(&json!({"todos": []}), &context).unwrap();
        assert_eq!(
            zc_json::stringify::to_string(&emptied),
            r#"{"oldTodos":[{"content":"ship","status":"pending","priority":"medium"}],"todos":[],"summary":{"total":0,"pending":0,"inProgress":0,"completed":0}}"#
        );
    }

    #[test]
    fn without_a_store_the_tools_fail_with_the_configuration_error() {
        let read = todo_read_handler(&json!({}), &context(None)).unwrap_err();
        assert_eq!(
            read.message,
            "SessionStorePort is not configured for TodoRead"
        );
        assert_eq!(read.type_, CoreErrorType::ConfigurationError);
        let write = todo_write_handler(&json!({"todos": []}), &context(None)).unwrap_err();
        assert_eq!(
            write.message,
            "SessionStorePort is not configured for TodoWrite"
        );
    }

    /// The metadata and permission specs the original declares (block_a_probe.ts `meta`).
    #[test]
    fn the_entries_declare_the_originals_capabilities() {
        let read = todo_read_tool_entry();
        assert!(read.metadata.read_only && read.metadata.concurrent_safe);
        assert_eq!(read.metadata.should_defer, Some(true));
        assert_eq!(read.declaration.permission.permission, "todo.read");
        let write = todo_write_tool_entry();
        assert!(write.metadata.read_only && !write.metadata.concurrent_safe);
        assert_eq!(
            write.metadata.side_effect_scope,
            ToolSideEffectScope::Session
        );
        assert_eq!(
            write.metadata.search_hint.as_deref(),
            Some("manage the session task checklist")
        );
        assert_eq!(
            write.declaration.cancellation.user_visible_message,
            "TodoWrite was cancelled before todo state was updated"
        );
    }
}
