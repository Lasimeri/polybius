//! Port of `apps/zcode-cli/packages/contracts/src/tools/todo.ts`: the session task checklist
//! tools (TodoRead / TodoWrite).
//!
//! Differences from the TypeScript: the `*JsonSchema` constants are functions; `startedAt`
//! (`Date`) is epoch milliseconds. The commented-out "at most one in_progress" refinement of the
//! TypeScript is not carried over (it is dead code there).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{Schema, array, enum_, number, object, string};

use super::json_schema::to_tool_json_schema;
use crate::interfaces::shared::{ToolCallId, TraceId};
use crate::model::index::JsonSchema;

/// The state of a todo (`TodoStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TodoStatus {
    /// Not started.
    #[serde(rename = "pending")]
    Pending,
    /// In progress.
    #[serde(rename = "in_progress")]
    InProgress,
    /// Done.
    #[serde(rename = "completed")]
    Completed,
}

impl TodoStatus {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            TodoStatus::Pending => "pending",
            TodoStatus::InProgress => "in_progress",
            TodoStatus::Completed => "completed",
        }
    }
}

/// The priority of a todo (`TodoPriority`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TodoPriority {
    /// High.
    #[serde(rename = "high")]
    High,
    /// Medium.
    #[serde(rename = "medium")]
    Medium,
    /// Low.
    #[serde(rename = "low")]
    Low,
}

impl TodoPriority {
    /// The wire string.
    pub fn as_str(self) -> &'static str {
        match self {
            TodoPriority::High => "high",
            TodoPriority::Medium => "medium",
            TodoPriority::Low => "low",
        }
    }
}

/// `TodoItemSchema`.
pub fn todo_item_schema() -> Schema {
    object([
        (
            "content",
            string().min(1).describe("Brief description of the task"),
        ),
        (
            "status",
            enum_(&["pending", "in_progress", "completed"]).describe("Current status of the task"),
        ),
        (
            "priority",
            enum_(&["high", "medium", "low"]).describe("Priority level of the task"),
        ),
    ])
}

/// One todo (`TodoItem`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    /// Brief description of the task.
    pub content: String,
    /// Current status of the task.
    pub status: TodoStatus,
    /// Priority level of the task.
    pub priority: TodoPriority,
}

/// `TodoReadInputSchema`: no input.
pub fn todo_read_input_schema() -> Schema {
    object(Vec::<(&str, Schema)>::new()).strict()
}

/// The (empty) TodoRead input (`TodoReadInput`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TodoReadInput {}

/// `TodoReadInputJsonSchema`.
pub fn todo_read_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&todo_read_input_schema())
}

/// The TodoRead output (`TodoReadOutput`, also `ParsedTodoReadOutput`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoReadOutput {
    /// The todos.
    pub todos: Vec<TodoItem>,
}

/// `ParsedTodoReadOutput`: the same shape as [`TodoReadOutput`].
pub type ParsedTodoReadOutput = TodoReadOutput;

/// `TodoReadOutputSchema`.
pub fn todo_read_output_schema() -> Schema {
    object([("todos", array(todo_item_schema()))]).strict()
}

/// `TodoReadOutputJsonSchema`.
pub fn todo_read_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&todo_read_output_schema())
}

/// `TodoWriteInputSchema`. Several items may be in progress at once (parallel subagents need
/// it); the TypeScript keeps the old "at most one" refinement commented out.
pub fn todo_write_input_schema() -> Schema {
    object([(
        "todos",
        array(todo_item_schema()).describe(
            "The complete updated todo list. At most one item may be in_progress at a time.",
        ),
    )])
    .strict()
}

/// The TodoWrite input (`TodoWriteInput`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoWriteInput {
    /// The complete updated todo list.
    pub todos: Vec<TodoItem>,
}

/// `TodoWriteInputJsonSchema`.
pub fn todo_write_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&todo_write_input_schema())
}

/// Counts per state (`TodoSummary`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoSummary {
    /// All todos.
    pub total: i64,
    /// Not started.
    pub pending: i64,
    /// In progress.
    pub in_progress: i64,
    /// Done.
    pub completed: i64,
}

/// The TodoWrite output (`TodoWriteOutput`, also `ParsedTodoWriteOutput`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TodoWriteOutput {
    /// The list before the write.
    pub old_todos: Vec<TodoItem>,
    /// The list after the write.
    pub todos: Vec<TodoItem>,
    /// Counts of the new list.
    pub summary: TodoSummary,
}

/// `ParsedTodoWriteOutput`: the same shape as [`TodoWriteOutput`].
pub type ParsedTodoWriteOutput = TodoWriteOutput;

/// `TodoSummarySchema`.
pub fn todo_summary_schema() -> Schema {
    object([
        ("total", number().int().nonnegative()),
        ("pending", number().int().nonnegative()),
        ("inProgress", number().int().nonnegative()),
        ("completed", number().int().nonnegative()),
    ])
    .strict()
}

/// `TodoWriteOutputSchema`.
pub fn todo_write_output_schema() -> Schema {
    object([
        ("oldTodos", array(todo_item_schema())),
        ("todos", array(todo_item_schema())),
        ("summary", todo_summary_schema()),
    ])
    .strict()
}

/// `TodoWriteOutputJsonSchema`.
pub fn todo_write_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&todo_write_output_schema())
}

/// A TodoRead call (`TodoReadToolCall`; `name` is always `"TodoRead"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoReadToolCall {
    /// The tool call.
    pub id: ToolCallId,
    /// The input.
    pub input: TodoReadInput,
    /// The trace.
    pub trace_id: TraceId,
    /// When it started (epoch ms).
    pub started_at: i64,
}

/// A TodoWrite call (`TodoWriteToolCall`; `name` is always `"TodoWrite"`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoWriteToolCall {
    /// The tool call.
    pub id: ToolCallId,
    /// The input.
    pub input: TodoWriteInput,
    /// The trace.
    pub trace_id: TraceId,
    /// When it started (epoch ms).
    pub started_at: i64,
}

/// Whether `value` names one of the two todo tools (`isTodoToolName`).
pub fn is_todo_tool_name(value: Option<&str>) -> bool {
    matches!(value, Some("TodoRead") | Some("TodoWrite"))
}

/// The todos in a TodoRead or TodoWrite result text, or `None` when the text is neither
/// (`todoItemsFromToolResultContent`).
pub fn todo_items_from_tool_result_content(content: &str) -> Option<Vec<TodoItem>> {
    let parsed: Value = serde_json::from_str(content).ok()?;

    if let Ok(data) = zc_schema::zod3::parse(&todo_read_output_schema(), &parsed)
        && let Ok(output) = serde_json::from_value::<TodoReadOutput>(data)
    {
        return Some(output.todos);
    }

    if let Ok(data) = zc_schema::zod3::parse(&todo_write_output_schema(), &parsed)
        && let Ok(output) = serde_json::from_value::<TodoWriteOutput>(data)
    {
        return Some(output.todos);
    }

    None
}

/// The todo list as the model sees it (`formatTodoStateForModel`); empty for an empty list.
pub fn format_todo_state_for_model(todos: &[TodoItem]) -> String {
    if todos.is_empty() {
        return String::new();
    }

    let mut lines = vec!["Current session todo state (authoritative):".to_string()];
    for (index, todo) in todos.iter().enumerate() {
        lines.push(format!(
            "{}. [{}][{}] {}",
            index + 1,
            todo.status.as_str(),
            todo.priority.as_str(),
            todo.content
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn item(content: &str, status: TodoStatus, priority: TodoPriority) -> TodoItem {
        TodoItem {
            content: content.to_string(),
            status,
            priority,
        }
    }

    #[test]
    fn tool_names() {
        assert!(is_todo_tool_name(Some("TodoRead")));
        assert!(is_todo_tool_name(Some("TodoWrite")));
        assert!(!is_todo_tool_name(Some("todoread")));
        assert!(!is_todo_tool_name(None));
    }

    #[test]
    fn todos_from_read_and_write_results() {
        let read = json!({"todos": [{"content": "a", "status": "pending", "priority": "high"}]});
        assert_eq!(
            todo_items_from_tool_result_content(&read.to_string()),
            Some(vec![item("a", TodoStatus::Pending, TodoPriority::High)])
        );
        let write = json!({
            "oldTodos": [],
            "todos": [{"content": "b", "status": "completed", "priority": "low"}],
            "summary": {"total": 1, "pending": 0, "inProgress": 0, "completed": 1}
        });
        assert_eq!(
            todo_items_from_tool_result_content(&write.to_string()),
            Some(vec![item("b", TodoStatus::Completed, TodoPriority::Low)])
        );
        assert_eq!(todo_items_from_tool_result_content("not json"), None);
        assert_eq!(
            todo_items_from_tool_result_content(r#"{"todos": [{"content": ""}]}"#),
            None
        );
    }

    #[test]
    fn todo_state_text() {
        assert_eq!(format_todo_state_for_model(&[]), "");
        let todos = [
            item("write tests", TodoStatus::InProgress, TodoPriority::High),
            item("ship", TodoStatus::Pending, TodoPriority::Medium),
        ];
        assert_eq!(
            format_todo_state_for_model(&todos),
            "Current session todo state (authoritative):\n\
             1. [in_progress][high] write tests\n\
             2. [pending][medium] ship"
        );
    }
}
