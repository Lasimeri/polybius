//! Port of `apps/zcode-cli/packages/tui/src/app-transcript-components.tsx`: the transcript, its
//! messages and the row of a context compaction.
//!
//! Differences: the element trees are [`ContentPaneView`] and [`MessageRowView`]; what the scroll
//! box always has (sticky at the bottom, only the visible rows drawn, a border of none, one free
//! row below, at least eight rows, a padding of one, arrows on the bar) is written at the type. A
//! part another file draws is named with the arguments of its function, which the host calls:
//! [`TranscriptElement`]. React's keys have no counterpart.

use std::collections::{BTreeMap, BTreeSet};

use zc_i18n::types::{TuiCopy, TuiTranscriptCompactRetryingInput};
use zc_json::utf16;
use zc_term::node::Node;
use zc_term::widgets::scroll::ScrollState;

use crate::app_compact_timeline::CONTEXT_COMPACTION;
use crate::app_components::with_margin_below;
use crate::app_empty_transcript::{EmptyTranscriptLogoView, empty_transcript_logo_node};
use crate::app_markdown::MarkdownTextProps;
use crate::app_model::{
    Message, MessageRole, ThoughtTranscriptPart, TimelineStatus, ToolTranscriptPart,
    TranscriptPart, TuiTextFormat,
};
use crate::app_thought_components::ThoughtPlace;
use crate::app_workflow_mirror::TuiWorkflowCard;
use crate::theme::legacy_palette::{background, foreground, palette};

const USER_MESSAGE_VERTICAL_PADDING: usize = 1;

/// The props of `ContentPane`.
#[derive(Debug, Clone, Copy)]
pub struct ContentPaneProps<'a> {
    /// `animateEmptyLogo`: whether the logo of an empty transcript moves.
    pub animate_empty_logo: bool,
    /// `copy`.
    pub copy: &'a TuiCopy,
    /// `expandedWorkflowRunIds`: the runs whose card is unfolded.
    pub expanded_workflow_run_ids: Option<&'a BTreeSet<String>>,
    /// `emptyText`: what an empty transcript says instead of showing the logo.
    pub empty_text: Option<&'a str>,
    /// `id`.
    pub id: Option<&'a str>,
    /// `focused`.
    pub focused: bool,
    /// `messages`.
    pub messages: &'a [Message],
    /// `terminalWidth`.
    pub terminal_width: usize,
    /// `workflowCardsByToolCallId`.
    pub workflow_cards_by_tool_call_id: Option<&'a BTreeMap<String, TuiWorkflowCard>>,
}

/// The scroll box of the transcript: it takes the free height, but at least eight rows, sticks to
/// its bottom, draws only what is visible, has no border, one free row below, a column inside with
/// a padding of one, and arrows on its scroll bar.
#[derive(Debug, Clone, PartialEq)]
pub struct ContentPaneView<'a> {
    /// `id`.
    pub id: Option<&'a str>,
    /// `focused`.
    pub focused: bool,
    /// The background of the box and of each of its layers.
    pub background_color: &'static str,
    /// What is inside.
    pub content: ContentPaneContent<'a>,
}

/// What is inside the transcript's scroll box.
#[derive(Debug, Clone, PartialEq)]
pub enum ContentPaneContent<'a> {
    /// A line for an empty transcript.
    EmptyText {
        /// The text.
        text: &'a str,
        /// Its colour.
        fg: &'static str,
    },
    /// `EmptyTranscriptLogo` ([`crate::app_empty_transcript::empty_transcript_logo`]).
    EmptyLogo {
        /// Whether it moves.
        animated: bool,
    },
    /// The messages, top to bottom.
    Messages(Vec<MessageRowView<'a>>),
}

/// One message. A box is a column over the full width with a padding of one to the left and the
/// right and one free row below.
#[derive(Debug, Clone, PartialEq)]
pub enum MessageRowView<'a> {
    /// An empty box without a style: a timeline entry of a kind that is not drawn.
    Nothing,
    /// The row of a context compaction, at least one row high.
    Timeline {
        /// The background.
        background_color: &'static str,
        /// The colour of the text.
        fg: &'static str,
        /// The text between its two lines.
        text: String,
    },
    /// A message, at least two rows high.
    Message {
        /// The background.
        background_color: &'static str,
        /// The free rows above and below inside the box.
        vertical_padding: usize,
        /// Its parts, top to bottom.
        children: Vec<TranscriptElement<'a>>,
    },
}

/// A part of a message.
#[derive(Debug, Clone, PartialEq)]
pub enum TranscriptElement<'a> {
    /// `text`.
    Text {
        /// The colour.
        fg: &'static str,
        /// The text.
        text: &'a str,
    },
    /// `MarkdownText` ([`crate::app_markdown::markdown_text`]).
    Markdown(MarkdownTextProps<'a>),
    /// `ThoughtTranscriptPartView` (`app_thought_components`).
    Thought {
        /// The reasoning.
        part: &'a ThoughtTranscriptPart,
        /// Its place, by which the host finds whether it is unfolded.
        place: ThoughtPlace,
    },
    /// `ToolTranscriptPartView` (`app_tool_components`).
    Tool {
        /// The call.
        part: &'a ToolTranscriptPart,
        /// Its place, by which the host finds the view of its patch.
        place: ThoughtPlace,
        /// The width of the terminal.
        terminal_width: usize,
    },
    /// `WorkflowRunCardView` ([`crate::app_workflow_card::workflow_run_card_view`]).
    WorkflowCard {
        /// The card.
        card: &'a TuiWorkflowCard,
        /// Whether it is unfolded.
        expanded: bool,
        /// The width of the terminal.
        terminal_width: usize,
    },
}

/// `ContentPane`.
pub fn content_pane<'a>(props: &ContentPaneProps<'a>) -> ContentPaneView<'a> {
    let palette = palette();
    let content = if !props.messages.is_empty() {
        ContentPaneContent::Messages(
            props
                .messages
                .iter()
                .enumerate()
                .map(|(index, message)| {
                    message_row(&MessageRowProps {
                        copy: props.copy,
                        expanded_workflow_run_ids: props.expanded_workflow_run_ids,
                        index,
                        message,
                        terminal_width: props.terminal_width,
                        workflow_cards_by_tool_call_id: props.workflow_cards_by_tool_call_id,
                    })
                })
                .collect(),
        )
    } else if let Some(text) = props.empty_text.filter(|text| !text.is_empty()) {
        ContentPaneContent::EmptyText {
            text,
            fg: palette.muted,
        }
    } else {
        ContentPaneContent::EmptyLogo {
            animated: props.animate_empty_logo,
        }
    };
    ContentPaneView {
        id: props.id,
        focused: props.focused,
        background_color: palette.background,
        content,
    }
}

/// The colours of a scroll bar that is given none, `(track, thumb)`: the terminal library's own.
pub(crate) const SCROLL_BAR_COLORS: (&str, &str) = ("#252527", "#9a9ea3");
const CONTENT_PANE_MIN_HEIGHT: u16 = 8;

/// The element tree of the transcript. The host keeps `scroll` for the pane as long as it is
/// mounted, holds the `logo` of an empty transcript, and draws each part of a message with `part`:
/// a plain text is [`plain_text_node`], the others are drawn by their own files.
pub fn content_pane_node<'a>(
    view: &ContentPaneView<'a>,
    scroll: &ScrollState,
    logo: &EmptyTranscriptLogoView,
    part: &mut dyn FnMut(&TranscriptElement<'a>) -> Node,
) -> Node {
    let children = match &view.content {
        ContentPaneContent::EmptyText { text, fg } => vec![Node::label(*text, foreground(fg))],
        ContentPaneContent::EmptyLogo { .. } => vec![empty_transcript_logo_node(logo)],
        ContentPaneContent::Messages(rows) => {
            rows.iter().map(|row| message_row_node(row, part)).collect()
        }
    };
    let fill = background(view.background_color);
    let (track, thumb) = SCROLL_BAR_COLORS;
    let pane = Node::scroll(scroll, Node::column(children).pad(1).fill(fill))
        .id(crate::renderer_mouse::CONTENT_PANE_ID)
        .scrollbar(background(track), foreground(thumb))
        .flex(1)
        .min_height(CONTENT_PANE_MIN_HEIGHT)
        .fill(fill);
    with_margin_below(pane, 1, CONTENT_PANE_MIN_HEIGHT).flex(1)
}

/// The `text` element of a message: a plain text in one colour.
pub(crate) fn plain_text_node(fg: &str, text: &str) -> Node {
    Node::label(text, foreground(fg))
}

/// The element tree of one message.
fn message_row_node<'a>(
    view: &MessageRowView<'a>,
    part: &mut dyn FnMut(&TranscriptElement<'a>) -> Node,
) -> Node {
    let (background_color, vertical_padding, min_height, children) = match view {
        MessageRowView::Nothing => return Node::column(Vec::new()),
        MessageRowView::Timeline {
            background_color,
            fg,
            text,
        } => {
            let line = Node::label(text.as_str(), foreground(fg));
            (background_color, 0, 1, vec![line])
        }
        MessageRowView::Message {
            background_color,
            vertical_padding,
            children,
        } => {
            let children = children.iter().map(part).collect();
            (background_color, *vertical_padding, 2, children)
        }
    };
    let row = Node::column(children)
        .pad_xy(1, u16::try_from(vertical_padding).unwrap_or(u16::MAX))
        .min_height(min_height)
        .fill(background(background_color));
    with_margin_below(row, 1, min_height)
}

/// The props of `MessageRow`.
#[derive(Debug, Clone, Copy)]
pub struct MessageRowProps<'a> {
    /// `copy`.
    pub copy: &'a TuiCopy,
    /// `expandedWorkflowRunIds`.
    pub expanded_workflow_run_ids: Option<&'a BTreeSet<String>>,
    /// `index`, the number of the message. The original's row never reads it; it stands in the key
    /// of the row, to which the state of a thought belongs: [`ThoughtPlace`].
    pub index: usize,
    /// `message`.
    pub message: &'a Message,
    /// `terminalWidth`.
    pub terminal_width: usize,
    /// `workflowCardsByToolCallId`.
    pub workflow_cards_by_tool_call_id: Option<&'a BTreeMap<String, TuiWorkflowCard>>,
}

/// `MessageRow`.
pub fn message_row<'a>(props: &MessageRowProps<'a>) -> MessageRowView<'a> {
    let message = props.message;
    let parts = message.parts.as_deref().unwrap_or_default();
    if message.role == MessageRole::Timeline {
        return compact_timeline_row(props.copy, message, props.terminal_width);
    }
    // speaker labels were visually noisy; only user prompts carry row chrome.
    let palette = palette();
    let is_user_message = message.role == MessageRole::User;
    let row_background = if is_user_message {
        palette.user_message_background
    } else {
        palette.background
    };
    let assistant_text = message.role == MessageRole::Agent;
    let plain_text_color = if message.role == MessageRole::System {
        palette.warning
    } else {
        palette.text
    };
    let text_element = |text: &'a str, markdown: bool| {
        if markdown {
            TranscriptElement::Markdown(MarkdownTextProps {
                background_color: Some(row_background),
                content: text,
                foreground_color: None,
                mode: None,
                streaming: message.streaming.unwrap_or(false),
            })
        } else {
            TranscriptElement::Text {
                fg: plain_text_color,
                text,
            }
        }
    };
    let children = if parts.is_empty() {
        vec![text_element(&message.content, assistant_text)]
    } else {
        parts
            .iter()
            .enumerate()
            .map(|(number, part)| {
                let place = ThoughtPlace {
                    message: props.index,
                    role: message.role,
                    part: number,
                };
                match part {
                    TranscriptPart::Tool(part) => tool_element(props, part, place),
                    TranscriptPart::Thought(part) => TranscriptElement::Thought { part, place },
                    TranscriptPart::Text(part) => text_element(
                        &part.text,
                        assistant_text && part.format != Some(TuiTextFormat::Plain),
                    ),
                }
            })
            .collect()
    };
    MessageRowView::Message {
        background_color: row_background,
        vertical_padding: if is_user_message {
            USER_MESSAGE_VERTICAL_PADDING
        } else {
            0
        },
        children,
    }
}

/// A tool call: the live card of the workflow run it launched, else its own rows.
///
/// The card is found by the tool call's id (the rule of the GUI's `buildWorkflowRunByToolCallId`).
/// The status must come from the mirror and not from `part.status`: `CreateWorkflow` returns as
/// soon as the run is launched, so its own row is `completed` while the run still goes. Without a
/// card (compiled but not run, or the mirror not seeded yet) the call's text stands.
fn tool_element<'a>(
    props: &MessageRowProps<'a>,
    part: &'a ToolTranscriptPart,
    place: ThoughtPlace,
) -> TranscriptElement<'a> {
    let card = props
        .workflow_cards_by_tool_call_id
        .and_then(|cards| cards.get(&part.tool_call_id));
    match card {
        Some(card) => TranscriptElement::WorkflowCard {
            card,
            expanded: props
                .expanded_workflow_run_ids
                .is_some_and(|ids| ids.contains(&card.run_id)),
            terminal_width: props.terminal_width,
        },
        None => TranscriptElement::Tool {
            part,
            place,
            terminal_width: props.terminal_width,
        },
    }
}

/// `CompactTimelineRow`.
fn compact_timeline_row<'a>(
    copy: &TuiCopy,
    message: &Message,
    terminal_width: usize,
) -> MessageRowView<'a> {
    let Some(timeline) = message
        .timeline
        .as_ref()
        .filter(|timeline| timeline.type_ == CONTEXT_COMPACTION)
    else {
        return MessageRowView::Nothing;
    };
    let compact_copy = &copy.transcript.compact;
    let label = match timeline.status {
        TimelineStatus::Started => compact_copy.started.to_string(),
        TimelineStatus::Retrying => (compact_copy.retrying)(&TuiTranscriptCompactRetryingInput {
            attempt: i64::from(timeline.attempt.unwrap_or(0)),
            max_attempts: i64::from(timeline.max_attempts.unwrap_or(0)),
        }),
        TimelineStatus::Skipped => compact_copy.skipped.to_string(),
        TimelineStatus::Failed => compact_copy.failed.to_string(),
        TimelineStatus::Interrupted => compact_copy.interrupted.to_string(),
        TimelineStatus::Completed => compact_copy.completed.to_string(),
    };
    let center = match timeline.status {
        TimelineStatus::Failed | TimelineStatus::Interrupted => {
            let command = timeline.command.as_deref().unwrap_or("/compact");
            format!(" {label} | {} ", (compact_copy.retry)(command))
        }
        _ => format!(" {label} "),
    };
    // The original measures the text in UTF-16 units, not in columns.
    let side_width = (terminal_width.saturating_sub(utf16::len(&center) + 6) / 2).max(4);
    let line = "-".repeat(side_width);
    let palette = palette();
    MessageRowView::Timeline {
        background_color: palette.background,
        fg: match timeline.status {
            TimelineStatus::Failed => palette.warning,
            TimelineStatus::Started | TimelineStatus::Retrying => palette.accent,
            _ => palette.muted,
        },
        text: format!("{line}{center}{line}"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;
    use crate::app_locale::default_tui_copy;
    use crate::app_workflow_card::DEFAULT_TERMINAL_WIDTH;
    use crate::app_workflow_card::tests::recorded_card;

    /// A part as the records write it: the components of other files by name.
    fn element_tree(element: &TranscriptElement<'_>) -> Value {
        match element {
            TranscriptElement::Text { fg, text } => {
                json!(["text", {"style": {"fg": fg}}, [text]])
            }
            TranscriptElement::Markdown(props) => {
                assert_eq!((props.foreground_color, props.mode), (None, None));
                let mut shown = json!({
                    "backgroundColor": props.background_color,
                    "content": props.content
                });
                if props.streaming {
                    shown["streaming"] = json!(true);
                }
                json!(["MarkdownText", shown, []])
            }
            TranscriptElement::Thought { part, .. } => {
                json!(["ThoughtTranscriptPartView", {"part": part.text}, []])
            }
            TranscriptElement::Tool {
                part,
                terminal_width,
                ..
            } => json!([
                "ToolTranscriptPartView",
                {"terminalWidth": terminal_width, "part": part.tool_call_id},
                []
            ]),
            TranscriptElement::WorkflowCard {
                card,
                expanded,
                terminal_width,
            } => json!([
                "WorkflowRunCardView",
                {"expanded": expanded, "terminalWidth": terminal_width, "card": card.run_id},
                []
            ]),
        }
    }

    /// A message as the records write it.
    pub(crate) fn row_tree(row: &MessageRowView<'_>) -> Value {
        match row {
            MessageRowView::Nothing => json!(["box", {}, []]),
            MessageRowView::Timeline {
                background_color,
                fg,
                text,
            } => json!([
                "box",
                {"style": {
                    "backgroundColor": background_color,
                    "flexDirection": "column",
                    "marginBottom": 1,
                    "minHeight": 1,
                    "paddingLeft": 1,
                    "paddingRight": 1,
                    "width": "100%"
                }},
                [["text", {"style": {"fg": fg}}, [text]]]
            ]),
            MessageRowView::Message {
                background_color,
                vertical_padding,
                children,
            } => json!([
                "box",
                {"style": {
                    "backgroundColor": background_color,
                    "flexDirection": "column",
                    "marginBottom": 1,
                    "minHeight": 2,
                    "paddingLeft": 1,
                    "paddingRight": 1,
                    "paddingBottom": vertical_padding,
                    "paddingTop": vertical_padding,
                    "width": "100%"
                }},
                children.iter().map(element_tree).collect::<Vec<_>>()
            ]),
        }
    }

    /// The transcript as the records write it.
    pub(crate) fn pane_tree(view: &ContentPaneView<'_>) -> Value {
        let background = json!({"backgroundColor": view.background_color});
        let children: Vec<Value> = match &view.content {
            ContentPaneContent::EmptyText { text, fg } => {
                vec![json!(["text", {"style": {"fg": fg}}, [text]])]
            }
            ContentPaneContent::EmptyLogo { animated } => {
                vec![json!(["EmptyTranscriptLogo", {"animated": animated}, []])]
            }
            ContentPaneContent::Messages(rows) => rows.iter().map(row_tree).collect(),
        };
        let mut props = json!({
            "focused": view.focused,
            "stickyScroll": true,
            "stickyStart": "bottom",
            "viewportCulling": true,
            "style": {
                "backgroundColor": view.background_color,
                "border": false,
                "flexGrow": 1,
                "marginBottom": 1,
                "minHeight": 8,
                "contentOptions": {
                    "backgroundColor": view.background_color,
                    "flexDirection": "column",
                    "padding": 1
                },
                "rootOptions": background,
                "scrollbarOptions": {"showArrows": true},
                "viewportOptions": background,
                "wrapperOptions": background
            }
        });
        if let Some(id) = view.id {
            props["id"] = json!(id);
        }
        json!(["scrollbox", props, children])
    }

    fn width(row: &Value) -> usize {
        row["terminalWidth"]
            .as_u64()
            .map_or(DEFAULT_TERMINAL_WIDTH, |width| width as usize)
    }

    #[test]
    fn each_message_is_drawn_as_recorded() {
        let bare = recorded_card(&components_record("workflowCard")[0]["card"]);
        let cards = BTreeMap::from([("c1".to_string(), bare)]);
        let expanded = BTreeSet::from(["run-1".to_string()]);
        let rows = components_record("messageRow");
        assert_eq!(rows.len(), 30);
        for row in rows {
            let message: Message = serde_json::from_value(row["message"].clone()).unwrap();
            let view = message_row(&MessageRowProps {
                copy: default_tui_copy(),
                expanded_workflow_run_ids: (row["expanded"] == true).then_some(&expanded),
                index: 0,
                message: &message,
                terminal_width: width(&row),
                workflow_cards_by_tool_call_id: (row["cards"] == true).then_some(&cards),
            });
            assert_eq!(json!([row_tree(&view)]), row["tree"], "{}", row["message"]);
        }
    }

    #[test]
    fn each_compaction_is_drawn_as_recorded() {
        let rows = components_record("timelineRow");
        assert_eq!(rows.len(), 38);
        for row in rows {
            let message: Message = serde_json::from_value(row["message"].clone()).unwrap();
            let view = message_row(&MessageRowProps {
                copy: default_tui_copy(),
                expanded_workflow_run_ids: None,
                index: 0,
                message: &message,
                terminal_width: width(&row),
                workflow_cards_by_tool_call_id: None,
            });
            assert_eq!(json!([row_tree(&view)]), row["tree"], "{}", row["message"]);
        }
    }

    #[test]
    fn the_transcript_is_drawn_as_recorded() {
        let rows = components_record("contentPane");
        assert_eq!(rows.len(), 5);
        for row in rows {
            let props = &row["props"];
            let messages: Vec<Message> = serde_json::from_value(props["messages"].clone()).unwrap();
            let view = content_pane(&ContentPaneProps {
                animate_empty_logo: props["animateEmptyLogo"] == true,
                copy: default_tui_copy(),
                expanded_workflow_run_ids: None,
                empty_text: props["emptyText"].as_str(),
                id: props["id"].as_str(),
                focused: props["focused"] == true,
                messages: &messages,
                terminal_width: width(props),
                workflow_cards_by_tool_call_id: None,
            });
            assert_eq!(json!([pane_tree(&view)]), row["tree"], "{props}");
        }
    }
}
