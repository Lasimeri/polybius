//! Port of `apps/zcode-cli/packages/tui/src/app-copy.ts`: copying the selected text
//! ([`create_selection_copy_handler`]) and the status line it ends with
//! ([`selection_copy_status`]).
//!
//! Difference: the handler is a plain closure that blocks for the write (the original's is
//! async); a failed write carries its message as the port's [`TuiWriteClipboardText`] gives it.

use zc_i18n::types::TuiCopyCopy;
use zc_json::number::is_js_whitespace;

use crate::types::TuiWriteClipboardText;

/// `SelectionCopyResult`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionCopyResult {
    /// The text is in the clipboard.
    Copied {
        /// Its length in UTF-16 units (`text.length`).
        character_count: usize,
    },
    /// Nothing but blanks was selected.
    Empty,
    /// There is no clipboard to write to.
    Unavailable,
    /// The write failed.
    Failed {
        /// Why.
        message: String,
    },
}

/// `SelectionCopyHandlerOptions`.
pub struct SelectionCopyHandlerOptions {
    /// Ends the selection.
    pub clear_selection: Box<dyn Fn() + Send + Sync>,
    /// The selected text, if there is a selection.
    pub get_selection_text: Box<dyn Fn() -> Option<String> + Send + Sync>,
    /// Writes the clipboard.
    pub write_clipboard_text: Option<TuiWriteClipboardText>,
}

/// `createSelectionCopyHandler`: copies the selected text; the selection ends in every case, after
/// the write.
pub fn create_selection_copy_handler(
    options: SelectionCopyHandlerOptions,
) -> impl Fn() -> SelectionCopyResult + Send + Sync {
    move || {
        let text = (options.get_selection_text)();
        let result = match (text, &options.write_clipboard_text) {
            (text, _) if !has_copyable_selection_text(text.as_deref()) => {
                SelectionCopyResult::Empty
            }
            (Some(text), Some(write)) => match write(&text) {
                Ok(()) => SelectionCopyResult::Copied {
                    character_count: text.encode_utf16().count(),
                },
                Err(message) => SelectionCopyResult::Failed { message },
            },
            _ => SelectionCopyResult::Unavailable,
        };
        (options.clear_selection)();
        result
    }
}

/// `hasCopyableSelectionText`: there is a text with more than blanks in it.
pub fn has_copyable_selection_text(text: Option<&str>) -> bool {
    text.is_some_and(|text| !text.chars().all(is_js_whitespace))
}

/// What [`selection_copy_status`] changes on the status line; an absent field stays as it is.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectionCopyStatus {
    /// The detail lines.
    pub details: Option<Vec<String>>,
    /// The status.
    pub status: Option<String>,
}

/// `selectionCopyStatus`: the status of a copy; an empty selection changes nothing.
pub fn selection_copy_status(
    result: &SelectionCopyResult,
    copy: &TuiCopyCopy,
) -> SelectionCopyStatus {
    let (details, status) = match result {
        SelectionCopyResult::Copied { .. } => (Vec::new(), copy.copied),
        SelectionCopyResult::Unavailable => (Vec::new(), copy.unavailable),
        SelectionCopyResult::Failed { message } => (vec![message.clone()], copy.failed),
        SelectionCopyResult::Empty => return SelectionCopyStatus::default(),
    };
    SelectionCopyStatus {
        details: Some(details),
        status: Some(status.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use serde_json::{Map, Value, json};

    use super::*;
    use crate::app_locale::default_tui_copy;
    use crate::app_sidebar::tests::record;

    fn result_json(result: &SelectionCopyResult) -> Value {
        match result {
            SelectionCopyResult::Copied { character_count } => {
                json!({"characterCount": character_count, "kind": "copied"})
            }
            SelectionCopyResult::Empty => json!({"kind": "empty"}),
            SelectionCopyResult::Unavailable => json!({"kind": "unavailable"}),
            SelectionCopyResult::Failed { message } => {
                json!({"kind": "failed", "message": message})
            }
        }
    }

    /// Five texts with four writers: the calls in their order, the result, the status. The
    /// writer that throws a text and the one that throws an error both fail with a message.
    #[test]
    fn copying_follows_the_record() {
        let rows = record("copy");
        assert_eq!(rows.len(), 20);
        for row in rows {
            let trace: Arc<Mutex<Vec<Value>>> = Arc::default();
            let writer = row["writer"].as_str().unwrap().to_string();
            let failure = row["result"]["message"].as_str().map(str::to_string);
            let (wrote, cleared) = (trace.clone(), trace.clone());
            let write: TuiWriteClipboardText = Arc::new(move |text: &str| {
                wrote.lock().unwrap().push(json!(["write", text]));
                failure.clone().map_or(Ok(()), Err)
            });
            let text = row["text"].as_str().map(str::to_string);
            let handler = create_selection_copy_handler(SelectionCopyHandlerOptions {
                clear_selection: Box::new(move || cleared.lock().unwrap().push(json!("clear"))),
                get_selection_text: Box::new(move || text.clone()),
                write_clipboard_text: (writer != "none").then_some(write),
            });
            let result = handler();
            assert_eq!(json!(*trace.lock().unwrap()), row["trace"], "{row}");
            assert_eq!(result_json(&result), row["result"], "{row}");
            let status = selection_copy_status(&result, &default_tui_copy().copy);
            let mut shown = Map::new();
            if let Some(details) = status.details {
                shown.insert("details".to_string(), json!(details));
            }
            if let Some(status) = status.status {
                shown.insert("status".to_string(), json!(status));
            }
            assert_eq!(Value::Object(shown), row["status"], "{row}");
        }
    }
}
