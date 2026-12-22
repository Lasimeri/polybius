//! Port of `apps/zcode-cli/packages/tui/src/app-subagent-view.tsx`: the read-only view of one
//! subagent in place of the main transcript.
//!
//! The React component becomes [`SubagentView`]: its rows top to bottom with their colours and
//! what a click on each does, and its body. The transcript body is the input of the content pane
//! (`app-transcript-components.tsx`), which draws the messages.

use zc_i18n::types::{TuiCopy, TuiSidebarSubagentsCopy};
use zc_shared::zcode_protocol::index::{
    ZCodeSessionEndedSubagentStatus as Ended, ZCodeSessionRunningSubagentStatus as Running,
};

use crate::app_model::{Message, MessageRole};
use crate::app_subagents::{SubagentItem, Subagents};
use crate::app_terminal_width::truncate_display;
use crate::theme::PaletteColor;

/// What a click on a row of the view does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubagentViewClick {
    /// `controller.back()`.
    Back,
    /// `controller.open(selected)`.
    Retry,
}

/// One text row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentViewRow {
    /// The text.
    pub text: String,
    /// The colour.
    pub fg: PaletteColor,
    /// The click.
    pub click: Option<SubagentViewClick>,
}

/// What the view shows under its rows.
#[derive(Debug, Clone, PartialEq)]
pub enum SubagentViewBody {
    /// Text rows: the transcript loads, or it could not be read (the error and the retry row).
    Rows(Vec<SubagentViewRow>),
    /// `ContentPane`: focused, keyed by the child session.
    Transcript {
        /// The child session.
        key: String,
        /// The messages, the live text last.
        messages: Vec<Message>,
        /// The text when there are none.
        empty_text: &'static str,
        /// The pane's width.
        terminal_width: usize,
    },
}

/// The view.
#[derive(Debug, Clone, PartialEq)]
pub struct SubagentView {
    /// Back, the title with the status, the read-only note and, while the main conversation
    /// waits for the user, the notice.
    pub rows: Vec<SubagentViewRow>,
    /// What is under them.
    pub body: SubagentViewBody,
}

/// `labels.status[item.status]`.
pub fn subagent_status_label(
    item: &SubagentItem,
    labels: &TuiSidebarSubagentsCopy,
) -> &'static str {
    let status = &labels.status;
    match item {
        SubagentItem::Running(item) => match item.status {
            Running::Running => status.running,
            Running::Waiting => status.waiting,
            Running::Blocked => status.blocked,
        },
        SubagentItem::Ended(item) => match item.status {
            Ended::Success => status.success,
            Ended::Failed => status.failed,
            Ended::Cancelled => status.cancelled,
            Ended::Lost => status.lost,
        },
    }
}

/// `SubagentView`: `None` while no subagent is selected (the original is drawn only then).
pub fn subagent_view(
    controller: &Subagents,
    copy: &TuiCopy,
    content_width: usize,
    pending_main: bool,
) -> Option<SubagentView> {
    let labels = &copy.sidebar.subagents;
    let selected = controller.selected()?;
    let row = |text: String, fg: PaletteColor, click: Option<SubagentViewClick>| SubagentViewRow {
        text,
        fg,
        click,
    };
    let mut rows = vec![
        row(
            labels.back.to_string(),
            PaletteColor::Accent,
            Some(SubagentViewClick::Back),
        ),
        row(
            truncate_display(
                &format!(
                    "{} \u{b7} {}",
                    selected.title(),
                    subagent_status_label(&selected, labels)
                ),
                content_width,
            ),
            PaletteColor::Text,
            None,
        ),
        row(labels.readonly.to_string(), PaletteColor::Muted, None),
    ];
    if pending_main {
        rows.push(row(
            labels.pending_main.to_string(),
            PaletteColor::Warning,
            Some(SubagentViewClick::Back),
        ));
    }
    let body = if controller.loading() {
        SubagentViewBody::Rows(vec![row(
            labels.loading.to_string(),
            PaletteColor::Muted,
            None,
        )])
    } else if let Some(error) = controller.error().filter(|error| !error.is_empty()) {
        SubagentViewBody::Rows(vec![
            row(
                format!("{} {error}", labels.unavailable),
                PaletteColor::Danger,
                None,
            ),
            row(
                labels.retry.to_string(),
                PaletteColor::Accent,
                Some(SubagentViewClick::Retry),
            ),
        ])
    } else {
        let mut messages = Vec::new();
        if let Some(transcript) = controller.transcript() {
            messages.clone_from(&transcript.messages);
            if !transcript.live_model_text.is_empty() {
                messages.push(Message {
                    content: transcript.live_model_text.clone(),
                    id: None,
                    parts: None,
                    role: MessageRole::Agent,
                    stream_projected: None,
                    streaming: Some(true),
                    timeline: None,
                });
            }
        }
        SubagentViewBody::Transcript {
            key: selected.child_session_id().to_string(),
            messages,
            empty_text: labels.empty_output,
            terminal_width: content_width,
        }
    };
    Some(SubagentView { rows, body })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app_locale::default_tui_copy;
    use crate::app_subagents::{SubagentRead, SubagentsOptions};
    use crate::types::TuiSubagentTranscriptSnapshot;
    use serde_json::{Value, json};
    use std::sync::{Arc, Mutex};

    fn printed(view: &SubagentView) -> Value {
        let rows = |rows: &[SubagentViewRow]| -> Vec<Value> {
            rows.iter()
                .map(|row| json!([row.text, row.fg.hex(), row.click.is_some()]))
                .collect()
        };
        match &view.body {
            SubagentViewBody::Rows(more) => {
                json!({"rows": rows(&[view.rows.clone(), more.clone()].concat())})
            }
            SubagentViewBody::Transcript {
                key,
                messages,
                empty_text,
                terminal_width,
            } => json!({"rows": rows(&view.rows), "pane": {"key": key, "messages": messages,
                "emptyText": empty_text, "terminalWidth": terminal_width}}),
        }
    }

    /// The `view` lines of lanes/t18/subagent_view_probe.out: the selected item, how its
    /// transcript read ended, and the rows the original renders.
    #[test]
    fn the_view_is_the_originals() {
        let mut seen = 0;
        for line in include_str!("../../../lanes/t18/subagent_view_probe.out").lines() {
            let Some(line) = line.strip_prefix("view\t") else {
                continue;
            };
            seen += 1;
            let case: Value = serde_json::from_str(line).unwrap();
            let snapshot = case["snapshot"].clone();
            let error = case["error"].as_str().map(str::to_string);
            let reads: Arc<Mutex<Vec<SubagentRead>>> = Arc::default();
            let mut controller = Subagents::new(
                SubagentsOptions {
                    get_main_session_id: Arc::new(|| None),
                    read_subagents: None,
                    read_subagent_transcript: Some(Arc::new(move |_: &str| match error.clone() {
                        Some(error) => Err(error),
                        None => Ok(serde_json::from_value::<TuiSubagentTranscriptSnapshot>(
                            snapshot.clone(),
                        )
                        .unwrap()),
                    })),
                    workspace_directory: None,
                },
                {
                    let reads = reads.clone();
                    Arc::new(move |read| reads.lock().unwrap().push(read))
                },
            );
            assert!(subagent_view(&controller, default_tui_copy(), 40, false).is_none());
            let item = case["item"].clone();
            controller.open(match serde_json::from_value(item.clone()) {
                Ok(item) => SubagentItem::Running(item),
                Err(_) => SubagentItem::Ended(serde_json::from_value(item).unwrap()),
            });
            if case["loading"] != true {
                let read = reads.lock().unwrap().remove(0);
                let result = read();
                controller.settle(result);
            }
            for event in case["live"].as_array().into_iter().flatten() {
                controller.on_event(&serde_json::from_value(event.clone()).unwrap());
            }
            let view = subagent_view(
                &controller,
                default_tui_copy(),
                case["width"].as_u64().unwrap() as usize,
                case["pendingMain"] == true,
            )
            .unwrap();
            assert_eq!(printed(&view), case["output"], "{}", case["label"]);
        }
        assert_eq!(seen, 5, "the probe's cases");
    }
}
