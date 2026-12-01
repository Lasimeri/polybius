//! Port of `apps/zcode-cli/packages/tui/src/app-sidebar.tsx`, the todo section: the progress row
//! and the first six todos with their markers and colours ([`todo_lines`]), and the row helpers
//! it uses (`rowLine`, `padEndDisplay`).
//!
//! Not ported yet: the rest of the original sidebar (product line, session, run, MCP, modified
//! files, context, APIs, subagents sections, section collapse by mouse): the chat screen draws
//! its own sidebar (`polybius::chat_view`) and takes the todo section from here.

use zc_contracts::tools::todo::{TodoItem, TodoStatus};
use zc_i18n::types::TuiCopy;

use crate::app_sidebar_layout::SIDEBAR_CONTENT_WIDTH;
use crate::app_terminal_width::{display_width, truncate_display};

/// The label column of a sidebar row.
pub const SIDEBAR_LABEL_WIDTH: usize = 9;
/// The value column of a sidebar row.
pub const SIDEBAR_ROW_VALUE_WIDTH: usize = SIDEBAR_CONTENT_WIDTH - SIDEBAR_LABEL_WIDTH - 1;
/// The text of a todo after its marker.
pub const SIDEBAR_TODO_CONTENT_WIDTH: usize = SIDEBAR_CONTENT_WIDTH - 4;
/// Todos shown before the `+N more` row.
pub const SIDEBAR_TODO_LIMIT: usize = 6;

/// The palette colour of a sidebar row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarTone {
    /// `palette.text`.
    Text,
    /// `palette.muted`.
    Muted,
    /// `palette.accent`.
    Accent,
}

/// One text row of the sidebar (a `textLine`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SidebarLine {
    /// The text (one screen row; the screen cuts what does not fit).
    pub text: String,
    /// Its colour.
    pub tone: SidebarTone,
    /// The React key.
    pub key: String,
}

/// The rows of the todo section (`todoLines`): `Progress  done/all`, then `No todos yet.` or the
/// first six todos (`[x]` done and muted, `[>]` in progress and accented, `[ ]` pending), then
/// `+N more`.
pub fn todo_lines(todos: &[TodoItem], copy: &TuiCopy) -> Vec<SidebarLine> {
    let completed = todos
        .iter()
        .filter(|todo| todo.status == TodoStatus::Completed)
        .count();
    let mut lines = vec![row_line(
        copy.sidebar.todos.progress,
        &format!("{completed}/{}", todos.len()),
        "todo-progress",
    )];
    if todos.is_empty() {
        lines.push(text_line(
            copy.sidebar.todos.empty.to_string(),
            SidebarTone::Muted,
            "todo-empty".to_string(),
        ));
        return lines;
    }
    for (index, todo) in todos.iter().take(SIDEBAR_TODO_LIMIT).enumerate() {
        lines.push(text_line(
            format!(
                "{} {}",
                todo_marker(todo.status),
                truncate_display(&todo.content, SIDEBAR_TODO_CONTENT_WIDTH)
            ),
            todo_color(todo.status),
            format!("todo-{index}-{}", todo.content),
        ));
    }
    if todos.len() > SIDEBAR_TODO_LIMIT {
        lines.push(text_line(
            (copy.sidebar.todos.more)((todos.len() - SIDEBAR_TODO_LIMIT) as i64),
            SidebarTone::Muted,
            "todo-more".to_string(),
        ));
    }
    lines
}

/// A label and a value in two columns (`rowLine`).
pub fn row_line(label: &str, value: &str, key: &str) -> SidebarLine {
    text_line(
        format!(
            "{} {}",
            pad_end_display(label, SIDEBAR_LABEL_WIDTH),
            truncate_display(value, SIDEBAR_ROW_VALUE_WIDTH)
        ),
        SidebarTone::Text,
        key.to_string(),
    )
}

fn text_line(text: String, tone: SidebarTone, key: String) -> SidebarLine {
    SidebarLine { text, tone, key }
}

/// `value` cut to `target_cells` and padded with spaces to that width.
fn pad_end_display(value: &str, target_cells: usize) -> String {
    let visible = truncate_display(value, target_cells);
    let pad = target_cells.saturating_sub(display_width(&visible));
    format!("{visible}{}", " ".repeat(pad))
}

fn todo_marker(status: TodoStatus) -> &'static str {
    match status {
        TodoStatus::Completed => "[x]",
        TodoStatus::InProgress => "[>]",
        TodoStatus::Pending => "[ ]",
    }
}

fn todo_color(status: TodoStatus) -> SidebarTone {
    match status {
        TodoStatus::Completed => SidebarTone::Muted,
        TodoStatus::InProgress => SidebarTone::Accent,
        TodoStatus::Pending => SidebarTone::Text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_locale::default_tui_copy;
    use zc_contracts::tools::todo::TodoPriority;

    fn todo(content: &str, status: TodoStatus) -> TodoItem {
        TodoItem {
            content: content.to_string(),
            status,
            priority: TodoPriority::Medium,
        }
    }

    /// The copy and the cut the original applies (lanes/t3/block_a_probe.ts, `sidebar` lines).
    #[test]
    fn the_todo_rows_follow_the_original() {
        let copy = default_tui_copy();
        let texts = |todos: &[TodoItem]| -> Vec<(String, SidebarTone)> {
            todo_lines(todos, copy)
                .into_iter()
                .map(|line| (line.text, line.tone))
                .collect()
        };
        assert_eq!(
            texts(&[]),
            [
                ("Progress  0/0".to_string(), SidebarTone::Text),
                ("No todos yet.".to_string(), SidebarTone::Muted)
            ]
        );
        let mut todos = vec![
            todo(
                "Port the question panel and its keys to the Rust screen",
                TodoStatus::InProgress,
            ),
            todo("short", TodoStatus::Completed),
        ];
        for index in 0..5 {
            todos.push(todo(&format!("step {index}"), TodoStatus::Pending));
        }
        let rows = texts(&todos);
        assert_eq!(rows[0].0, "Progress  1/7");
        assert_eq!(
            rows[1],
            (
                "[>] Port the question panel and its k...".to_string(),
                SidebarTone::Accent
            )
        );
        assert_eq!(rows[2], ("[x] short".to_string(), SidebarTone::Muted));
        assert_eq!(rows[3], ("[ ] step 0".to_string(), SidebarTone::Text));
        assert_eq!(rows.len(), 8);
        assert_eq!(rows[7], ("+1 more".to_string(), SidebarTone::Muted));
    }
}
