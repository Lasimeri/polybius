//! Port of `apps/zcode-cli/packages/tui/src/app-events.ts`, the part that feeds the sidebar's
//! todo list: a completed TodoWrite result is read back into todos (`applyToolResultEvent`'s
//! TodoWrite branch and `parseTodoItem`), see [`todos_from_tool_result`].
//!
//! Not ported yet: the rest of the session event handler (status texts, transcript, modified
//! files, subagents, usage): the chat screen applies its own events (`polybius::chat_state`).

use serde_json::Value;
use zc_contracts::tools::todo::{TodoItem, TodoPriority, TodoStatus};

/// The new todo list in the result `content` of a `tool_name` call: only TodoWrite results
/// count, the content must be JSON with a `todos` array, and every item must be a todo (a list
/// with one malformed item changes nothing). Other content is normal for other tools: `None`.
pub fn todos_from_tool_result(tool_name: &str, content: &str) -> Option<Vec<TodoItem>> {
    if tool_name != "TodoWrite" || content.is_empty() {
        return None;
    }
    let parsed: Value = serde_json::from_str(content).ok()?;
    let items = parsed.get("todos")?.as_array()?;
    let todos: Vec<TodoItem> = items.iter().filter_map(parse_todo_item).collect();
    (todos.len() == items.len()).then_some(todos)
}

/// One todo: a non-empty `content`, a known `status` and `priority`.
fn parse_todo_item(value: &Value) -> Option<TodoItem> {
    let content = value
        .get("content")
        .and_then(Value::as_str)
        .filter(|content| !content.is_empty())?;
    let status = match value.get("status").and_then(Value::as_str)? {
        "pending" => TodoStatus::Pending,
        "in_progress" => TodoStatus::InProgress,
        "completed" => TodoStatus::Completed,
        _ => return None,
    };
    let priority = match value.get("priority").and_then(Value::as_str)? {
        "high" => TodoPriority::High,
        "medium" => TodoPriority::Medium,
        "low" => TodoPriority::Low,
        _ => return None,
    };
    Some(TodoItem {
        content: content.to_string(),
        status,
        priority,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_todo_write_lists_change_the_sidebar() {
        let content = r#"{"oldTodos":[],"todos":[{"content":"ship","status":"pending","priority":"medium"}],"summary":{"total":1,"pending":1,"inProgress":0,"completed":0}}"#;
        assert_eq!(
            todos_from_tool_result("TodoWrite", content),
            Some(vec![TodoItem {
                content: "ship".to_string(),
                status: TodoStatus::Pending,
                priority: TodoPriority::Medium,
            }])
        );
        assert_eq!(todos_from_tool_result("TodoRead", content), None);
        assert_eq!(todos_from_tool_result("TodoWrite", "not json"), None);
        assert_eq!(
            todos_from_tool_result(
                "TodoWrite",
                r#"{"todos":[{"content":"a","status":"pending","priority":"medium"},{"content":"b","status":"later","priority":"low"}]}"#
            ),
            None
        );
        assert_eq!(
            todos_from_tool_result("TodoWrite", r#"{"todos":[]}"#),
            Some(Vec::new())
        );
    }
}
