//! Port of `apps/zcode-cli/packages/tui/src/app-thought-components.tsx`: the thought row of a
//! reasoning part (`+ Thought` folded, `- Thought` unfolded, `Thinking...` while it streams),
//! with the reasoning under it when unfolded.
//!
//! Differences: the element tree is a [`ThoughtTranscriptPartFrameView`]; its box spans the full
//! width as a column without a background, and a click anywhere in it is the toggle (`onMouseUp`).
//! The state of `ThoughtTranscriptPartView` is a [`ThoughtTranscriptPartView`];
//! [`ThoughtTranscriptPartViews`] keeps one for each drawn part, as React does by the keys
//! (message number and role, part number) of `ContentPane` and `MessageRow`. [`thought_row_text`] is
//! the row alone in the default copy, for the chat screen.

use std::collections::HashMap;

use zc_json::number::is_js_whitespace;
use zc_term::node::{Edges, Node};

use crate::app_components::{cells, text_node};
use crate::app_locale::{TuiCopy, default_tui_copy};
use crate::app_model::{
    Message, MessageRole, ThoughtStatus, ThoughtTranscriptPart, TranscriptPart,
};
use crate::theme::legacy_palette::PaletteColor;

const COLLAPSED_MARKER: &str = "+";
const EXPANDED_MARKER: &str = "-";

/// `ThoughtTranscriptPartView`: whether the reasoning of one part is unfolded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ThoughtTranscriptPartView {
    /// `expanded`.
    pub expanded: bool,
}

impl ThoughtTranscriptPartView {
    /// `onToggle`: a click on the frame.
    pub fn toggle(&mut self) {
        self.expanded = !self.expanded;
    }

    /// The frame in the present state; without `copy` the default one is used.
    pub fn frame(
        &self,
        part: &ThoughtTranscriptPart,
        copy: Option<&TuiCopy>,
    ) -> ThoughtTranscriptPartFrameView {
        thought_transcript_part_frame(part, self.expanded, copy)
    }
}

/// Where a thought is drawn in a transcript: the keys on the way to its component. The unfolding
/// belongs to this place, not to the text in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ThoughtPlace {
    /// The number of the message in the transcript.
    pub message: usize,
    /// The role of the message.
    pub role: MessageRole,
    /// The number of the part in the message.
    pub part: usize,
}

/// The [`ThoughtTranscriptPartView`] of every thought one `ContentPane` draws. Who draws a pane
/// keeps one of these as long as the pane is mounted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ThoughtTranscriptPartViews {
    views: HashMap<ThoughtPlace, ThoughtTranscriptPartView>,
}

impl ThoughtTranscriptPartViews {
    /// The pane draws these messages: a new thought is folded, and a place without a thought
    /// forgets its state.
    pub fn draw(&mut self, messages: &[Message]) {
        let mut before = std::mem::take(&mut self.views);
        for (index, message) in messages.iter().enumerate() {
            if message.role == MessageRole::Timeline {
                continue;
            }
            for (part, one) in message.parts.iter().flatten().enumerate() {
                if matches!(one, TranscriptPart::Thought(_)) {
                    let place = ThoughtPlace {
                        message: index,
                        role: message.role,
                        part,
                    };
                    let view = before.remove(&place).unwrap_or_default();
                    self.views.insert(place, view);
                }
            }
        }
    }

    /// The state of the thought at this place; folded where none is drawn.
    pub fn view(&self, place: ThoughtPlace) -> ThoughtTranscriptPartView {
        self.views.get(&place).copied().unwrap_or_default()
    }

    /// A click on the thought at this place.
    pub fn toggle(&mut self, place: ThoughtPlace) {
        if let Some(view) = self.views.get_mut(&place) {
            view.toggle();
        }
    }
}

/// What `ThoughtTranscriptPartFrame` draws.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThoughtTranscriptPartFrameView {
    /// `marginTop`.
    pub margin_top: usize,
    /// `marginBottom`.
    pub margin_bottom: usize,
    /// Marker and label. The row cannot be selected.
    pub row: String,
    /// The colour of the row.
    pub row_color: PaletteColor,
    /// The unfolded reasoning, wrapped at words over the full width; an empty one still has its
    /// element.
    pub content: Option<String>,
    /// The colour of the reasoning.
    pub content_color: PaletteColor,
}

/// `ThoughtTranscriptPartFrame`.
pub fn thought_transcript_part_frame(
    part: &ThoughtTranscriptPart,
    expanded: bool,
    copy: Option<&TuiCopy>,
) -> ThoughtTranscriptPartFrameView {
    let copy = copy.unwrap_or(default_tui_copy());
    ThoughtTranscriptPartFrameView {
        margin_top: 1,
        margin_bottom: 1,
        row: row_text(part, expanded, copy),
        row_color: match part.status {
            ThoughtStatus::Thinking => PaletteColor::Accent,
            ThoughtStatus::Thought => PaletteColor::Muted,
        },
        content: expanded.then(|| part.text.trim_matches(is_js_whitespace).to_string()),
        content_color: PaletteColor::Muted,
    }
}

/// The element tree of the frame. Its box has no background, so its margins are free rows of the
/// same column.
pub fn thought_transcript_part_node(view: &ThoughtTranscriptPartFrameView) -> Node {
    let mut children = vec![text_node(&view.row, view.row_color)];
    let content = view.content.as_deref();
    children.extend(content.map(|text| text_node(text, view.content_color)));
    let mut margins = Edges::NONE;
    margins.top = cells(view.margin_top);
    margins.bottom = cells(view.margin_bottom);
    Node::column(children).padding(margins)
}

fn row_text(part: &ThoughtTranscriptPart, expanded: bool, copy: &TuiCopy) -> String {
    let marker = if expanded {
        EXPANDED_MARKER
    } else {
        COLLAPSED_MARKER
    };
    format!("{marker} {}", thought_placeholder_label(part, copy))
}

/// The row text of a thought in the default copy: marker and label.
pub fn thought_row_text(part: &ThoughtTranscriptPart, expanded: bool) -> String {
    row_text(part, expanded, default_tui_copy())
}

/// `thoughtPlaceholderLabel`: one label while the thought streams, one after.
pub fn thought_placeholder_label(part: &ThoughtTranscriptPart, copy: &TuiCopy) -> &'static str {
    match part.status {
        ThoughtStatus::Thinking => copy.transcript.thought.thinking,
        ThoughtStatus::Thought => copy.transcript.thought.complete,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use zc_i18n::index::get_zcode_copy;

    use super::*;
    use crate::app_startup::tests::ComparedScreens;
    use crate::app_subagent_view::tests::{transcript_host_node, transcript_messages};
    use crate::app_tool_components::ToolDiffViews;
    use crate::app_view::transcript_part_node;
    use crate::theme::legacy_palette::theme_to_legacy_palette;
    use crate::theme::{TuiThemeMode, active_tui_theme, tui_theme_mode};

    fn record(label: &str) -> Vec<Value> {
        let head = format!("{label}\t");
        include_str!("../../../lanes/t18/thought_events_probe.out")
            .lines()
            .filter_map(|line| line.strip_prefix(&head))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    /// The thoughts of the probe's messages with their places, in drawn order. A message is
    /// `[role, ...parts]`, a part "thought:NAME" or "text:NAME".
    fn thoughts(messages: &Value) -> (Vec<Message>, Vec<(String, ThoughtPlace)>) {
        let mut places = Vec::new();
        let rows: Vec<Vec<String>> = serde_json::from_value(messages.clone()).unwrap();
        let all = rows.iter().enumerate().map(|(index, row)| {
            let role: MessageRole = serde_json::from_value(json!(row[0])).unwrap();
            let parts = row[1..].iter().enumerate().map(|(number, one)| {
                let (kind, name) = one.split_once(':').unwrap();
                if kind == "thought" {
                    let place = ThoughtPlace {
                        message: index,
                        role,
                        part: number,
                    };
                    places.push((name.to_string(), place));
                    return TranscriptPart::Thought(part("thought", &format!("Reason {name}.")));
                }
                serde_json::from_value(json!({"type": kind, "text": format!("Text {name}.")}))
                    .unwrap()
            });
            Message {
                content: String::new(),
                id: None,
                parts: Some(parts.collect()),
                role,
                stream_projected: None,
                streaming: None,
                timeline: None,
            }
        });
        let all = all.collect();
        (all, places)
    }

    /// Rows of lanes/t18/thought_state_probe.out: clicks and other messages under the original's
    /// renderer.
    #[test]
    fn an_unfolded_thought_belongs_to_its_place() {
        let mut count = 0;
        for line in include_str!("../../../lanes/t18/thought_state_probe.out").lines() {
            let script: Value = serde_json::from_str(line.split_once('\t').unwrap().1).unwrap();
            let mut views = ThoughtTranscriptPartViews::default();
            for row in script["rows"].as_array().unwrap() {
                let (messages, places) = thoughts(&row["messages"]);
                views.draw(&messages);
                if let Some(click) = row["click"].as_str() {
                    let clicked = places.iter().find(|(name, _)| name == click).unwrap();
                    views.toggle(clicked.1);
                }
                let shown: Vec<&String> = (places.iter())
                    .filter(|(_, place)| views.view(*place).expanded)
                    .map(|(name, _)| name)
                    .collect();
                assert_eq!(json!(shown), row["shown"], "{}: {row}", script["label"]);
                count += 1;
            }
        }
        assert_eq!(count, 24);
    }

    /// The places of the thoughts of `messages`, the last one first.
    fn places_from_the_end(messages: &[Message]) -> Vec<ThoughtPlace> {
        let mut places = Vec::new();
        for (index, message) in messages.iter().enumerate() {
            for (number, part) in message.parts.iter().flatten().enumerate() {
                if matches!(part, TranscriptPart::Thought(_)) {
                    places.push(ThoughtPlace {
                        message: index,
                        role: message.role,
                        part: number,
                    });
                }
            }
        }
        places.reverse();
        places
    }

    /// Every row of the screens of lanes/t18/thought_frames_probe.out, and every colour where it
    /// has them: `ContentPane` alone and `SubagentView` with thoughts, folded and after each click.
    /// The rows of the pinned count differ in the thumb of the scroll bar alone, and only by what the
    /// box showed before.
    #[test]
    fn thoughts_are_drawn_as_recorded() {
        let (mut compared, diffs) = (ComparedScreens::default(), ToolDiffViews::default());
        for line in include_str!("../../../lanes/t18/thought_frames_probe.out").lines() {
            let (host, case) = line.split_once('\t').unwrap();
            let case: Value = serde_json::from_str(case).unwrap();
            let size = |name: &str| u16::try_from(case[name].as_u64().unwrap()).unwrap();
            let size = (size("width"), size("height"));
            let messages = transcript_messages(host, &case);
            let places = places_from_the_end(&messages);
            let mut thoughts = ThoughtTranscriptPartViews::default();
            thoughts.draw(&messages);
            for stage in case["stages"].as_array().unwrap() {
                if let Some(open) = stage["open"].as_u64() {
                    thoughts.toggle(places[open as usize]);
                }
                let node = transcript_host_node(host, &case, &messages, &mut |part| {
                    transcript_part_node(part, default_tui_copy(), &thoughts, &diffs)
                });
                let at = format!("{host} {} {size:?} {}", case["key"], stage["open"]);
                compared.compare(&at, &node, size, stage);
            }
        }
        let (count, first) = compared.unequal();
        assert_eq!((compared.counts, count), ((391, 58, 4448), 0), "{first}");
        // Without the past of the box the thumb is the recorded one too.
        assert_eq!((compared.thumbs, compared.bars), (155, 0));
    }

    fn part(status: &str, text: &str) -> ThoughtTranscriptPart {
        ThoughtTranscriptPart {
            content_char_count: text.encode_utf16().count(),
            status: match status {
                "thinking" => ThoughtStatus::Thinking,
                "thought" => ThoughtStatus::Thought,
                other => panic!("{other}"),
            },
            stream_projected: None,
            text: text.to_string(),
        }
    }

    /// The frame as the records write it, in the colours of `mode`.
    fn tree(view: &ThoughtTranscriptPartFrameView, mode: TuiThemeMode) -> Value {
        let palette = theme_to_legacy_palette(active_tui_theme(Some(mode)));
        let row_style = json!({"fg": view.row_color.of(&palette)});
        let mut rows = vec![json!([
            "text",
            {"selectable": false, "style": row_style},
            [view.row]
        ])];
        if let Some(content) = &view.content {
            let style = json!({
                "fg": view.content_color.of(&palette),
                "width": "100%",
                "wrapMode": "word"
            });
            rows.push(json!(["text", {"style": style}, [content]]));
        }
        let style = json!({
            "backgroundColor": "transparent",
            "flexDirection": "column",
            "marginBottom": view.margin_bottom,
            "marginTop": view.margin_top,
            "width": "100%"
        });
        json!([["box", {"onMouseUp": true, "style": style}, rows]])
    }

    #[test]
    fn the_frame_follows_the_recorded_rows() {
        let rows = record("thoughtFrame");
        assert_eq!(rows.len(), 96);
        for row in rows {
            let mode = tui_theme_mode(row["mode"].as_str().unwrap()).unwrap();
            let copy = row["locale"]
                .as_str()
                .map(|locale| &get_zcode_copy(Some(locale), None).tui);
            let part = part(
                row["status"].as_str().unwrap(),
                row["text"].as_str().unwrap(),
            );
            let expanded = row["expanded"].as_bool().unwrap();
            let view = thought_transcript_part_frame(&part, expanded, copy);
            assert_eq!(tree(&view, mode), row["tree"], "{row}");
            if copy.is_none() {
                assert_eq!(thought_row_text(&part, expanded), view.row);
            }
        }
    }

    #[test]
    fn a_click_toggles_and_a_changed_part_keeps_the_state() {
        let rows = record("thoughtView");
        assert_eq!(rows.len(), 3);
        for row in rows {
            let mut state = ThoughtTranscriptPartView::default();
            let mut shown = part("thinking", "first");
            let mut states = vec![tree(&state.frame(&shown, None), TuiThemeMode::Dark)];
            for step in row["steps"].as_array().unwrap() {
                match step.as_str().unwrap() {
                    "click" => state.toggle(),
                    "other" => shown = part("thought", "second"),
                    status => shown = part(status, &shown.text),
                }
                states.push(tree(&state.frame(&shown, None), TuiThemeMode::Dark));
            }
            assert_eq!(json!(states), row["states"]);
        }
    }
}
