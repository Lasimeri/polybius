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
use zc_term::node::Node;
use zc_term::widgets::scroll::ScrollState;

use crate::app_components::text_node;
use crate::app_empty_transcript::EmptyTranscriptLogoView;
use crate::app_model::{Message, MessageRole};
use crate::app_subagents::{SubagentItem, Subagents};
use crate::app_terminal_width::truncate_display;
use crate::app_transcript_components::{
    ContentPaneProps, TranscriptElement, content_pane, content_pane_node,
};
use crate::theme::PaletteColor;

/// Back, the title and the note, each with `height: 1`.
const ROWS_OF_ONE_LINE: usize = 3;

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

/// The element tree of the view. The host keeps `scroll` for the transcript as long as the same
/// child session is shown and draws the parts of the messages, as [`content_pane_node`] says.
pub fn subagent_view_node<'a>(
    view: &'a SubagentView,
    copy: &'a TuiCopy,
    scroll: &ScrollState,
    logo: &EmptyTranscriptLogoView,
    part: &mut dyn FnMut(&TranscriptElement<'a>) -> Node,
) -> Node {
    let text = |row: &SubagentViewRow| text_node(&row.text, row.fg);
    let rows = view.rows.iter().enumerate();
    let mut children: Vec<Node> = rows
        .map(|(at, row)| match at < ROWS_OF_ONE_LINE {
            true => text(row).h(1),
            // The notice can wrap; it keeps its height (`flexShrink: 0`).
            false => text(row).flex(0),
        })
        .collect();
    match &view.body {
        SubagentViewBody::Rows(rows) => {
            children.push(Node::column(rows.iter().map(text).collect()));
        }
        SubagentViewBody::Transcript {
            key: _,
            messages,
            empty_text,
            terminal_width,
        } => {
            let pane = content_pane(&ContentPaneProps {
                animate_empty_logo: false,
                copy,
                expanded_workflow_run_ids: None,
                empty_text: Some(empty_text),
                id: None,
                focused: true,
                messages,
                terminal_width: *terminal_width,
                workflow_cards_by_tool_call_id: None,
            });
            children.push(content_pane_node(&pane, scroll, logo, part));
        }
    }
    Node::column(children).flex(1)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::app_empty_transcript::empty_transcript_logo;
    use crate::app_locale::default_tui_copy;
    use crate::app_markdown::{markdown_text, markdown_text_node};
    use crate::app_startup::tests::{screen_rows, unequal_but_thumb};
    use crate::app_subagents::{SubagentRead, SubagentsOptions};
    use crate::app_transcript_components::plain_text_node;
    use crate::app_workflow_card::tests::recorded_card;
    use crate::app_workflow_mirror::TuiWorkflowCard;
    use crate::types::TuiSubagentTranscriptSnapshot;
    use serde_json::{Value, json};
    use std::collections::{BTreeMap, BTreeSet};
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

    /// The controller of a line of lanes/t18/subagent_frames_probe.out: the read ended as the line
    /// says, the live text came as an event.
    pub(crate) fn recorded_controller(case: &Value) -> Subagents {
        let error = case["error"].as_str().map(str::to_string);
        let snapshot = json!({
            "sessionId": case["item"]["childSessionId"], "sequenceNumber": 0,
            "messages": case["transcript"]["messages"].as_array().cloned().unwrap_or_default(),
            "events": [], "replayMessageIds": []
        });
        let reads: Arc<Mutex<Vec<SubagentRead>>> = Arc::default();
        let mut controller = Subagents::new(
            SubagentsOptions {
                get_main_session_id: Arc::new(|| None),
                read_subagents: None,
                read_subagent_transcript: Some(Arc::new(move |_: &str| match error.clone() {
                    Some(error) => Err(error),
                    None => Ok(serde_json::from_value(snapshot.clone()).unwrap()),
                })),
                workspace_directory: None,
            },
            {
                let reads = reads.clone();
                Arc::new(move |read| reads.lock().unwrap().push(read))
            },
        );
        let item = case["item"].clone();
        controller.open(match serde_json::from_value(item.clone()) {
            Ok(item) => SubagentItem::Running(item),
            Err(_) => SubagentItem::Ended(serde_json::from_value(item).unwrap()),
        });
        if case["loading"] != true {
            let read = reads.lock().unwrap().remove(0);
            controller.settle(read());
        }
        let live = case["transcript"]["liveModelText"].as_str();
        if let Some(live) = live.filter(|live| !live.is_empty()) {
            let event = json!({
                "id": "evt_1", "sessionId": case["item"]["childSessionId"],
                "type": "model_streaming", "timestamp": "1970-01-01T00:00:00.001Z",
                "traceId": "trace", "sequenceNumber": 1,
                "payload": {"kind": "text_delta", "delta": live}
            });
            controller.on_event(&serde_json::from_value(event).unwrap());
        }
        controller
    }

    /// One of the two components that draw a transcript, alone on the screen, as a line of a probe
    /// over `hosts` of lanes/t18/transcript_frames.ts records it: `ContentPane` ("pane"), with the
    /// line's workflow cards by tool call id and its unfolded runs, or `SubagentView`, which is
    /// given none.
    pub(crate) fn transcript_host_node(
        host: &str,
        case: &Value,
        messages: &[Message],
        part: &mut dyn FnMut(&TranscriptElement<'_>) -> Node,
    ) -> Node {
        let (copy, logo) = (default_tui_copy(), empty_transcript_logo(None));
        let scroll = ScrollState::following();
        let width = case["width"].as_u64().unwrap() as usize;
        let cards: Option<BTreeMap<String, TuiWorkflowCard>> =
            case["cards"].as_object().map(|by| {
                by.iter()
                    .map(|(id, card)| (id.clone(), recorded_card(card)))
                    .collect()
            });
        let expanded: Option<BTreeSet<String>> = case["expanded"].as_array().map(|runs| {
            runs.iter()
                .map(|run| run.as_str().unwrap().to_string())
                .collect()
        });
        let node = if host == "pane" {
            let pane = content_pane(&ContentPaneProps {
                animate_empty_logo: false,
                copy,
                expanded_workflow_run_ids: expanded.as_ref(),
                empty_text: None,
                id: None,
                focused: true,
                messages,
                terminal_width: width,
                workflow_cards_by_tool_call_id: cards.as_ref(),
            });
            content_pane_node(&pane, &scroll, &logo, &mut |one| part(one))
        } else {
            // The probe gave the view these messages; what the controller reads has another form and
            // loses some (thinking, blank thoughts), so it gets an empty transcript here.
            let mut case = case.clone();
            case["transcript"]["messages"] = json!([]);
            let controller = recorded_controller(&case);
            let mut view = subagent_view(&controller, copy, width, false).unwrap();
            if let SubagentViewBody::Transcript {
                messages: shown, ..
            } = &mut view.body
            {
                shown.clear();
                shown.extend_from_slice(messages);
            }
            subagent_view_node(&view, copy, &scroll, &logo, &mut |one| part(one))
        };
        Node::column(vec![node])
    }

    /// The messages of a line of such a probe.
    pub(crate) fn transcript_messages(host: &str, case: &Value) -> Vec<Message> {
        let messages = match host {
            "pane" => &case["messages"],
            _ => &case["transcript"]["messages"],
        };
        serde_json::from_value(messages.clone()).unwrap()
    }

    /// Every row of the frames of lanes/t18/subagent_frames_probe.out: loading, the error with its
    /// retry row, no output, a transcript, a live text; three widths, two heights, with and without
    /// the notice of the main conversation. Nine rows differ in the thumb of the scroll bar alone,
    /// whose length the original takes from what the box showed before.
    #[test]
    fn every_state_of_the_view_is_drawn_as_recorded() {
        let (mut seen, mut thumbs, mut other) = (0, 0, Vec::new());
        for line in include_str!("../../../lanes/t18/subagent_frames_probe.out").lines() {
            let case: Value = serde_json::from_str(line.strip_prefix("view\t").unwrap()).unwrap();
            seen += 1;
            let size = |name: &str| u16::try_from(case[name].as_u64().unwrap()).unwrap();
            let controller = recorded_controller(&case);
            let copy = default_tui_copy();
            let width = usize::from(size("width"));
            let view = subagent_view(&controller, copy, width, case["pendingMain"] == true);
            let view = view.unwrap();
            let logo = empty_transcript_logo(None);
            let scroll = ScrollState::following();
            let node = subagent_view_node(&view, copy, &scroll, &logo, &mut |part| match part {
                TranscriptElement::Text { fg, text } => plain_text_node(fg, text),
                TranscriptElement::Markdown(props) => markdown_text_node(&markdown_text(props)),
                other => panic!("{other:?}"),
            });
            let node = Node::column(vec![node]);
            let found = screen_rows(&node, size("width"), size("height"));
            let (thumb, unequal) = unequal_but_thumb(&found, &case["rows"]);
            thumbs += thumb;
            for row in unequal {
                other.push(format!(
                    "{} {} {}x{}, {row}",
                    case["key"], case["pendingMain"], case["width"], case["height"]
                ));
            }
        }
        assert_eq!((seen, thumbs), (84, 9));
        let count = other.len();
        other.truncate(5);
        assert_eq!(count, 0, "{}", other.join("\n"));
    }
}
