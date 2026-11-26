//! Port of `apps/zcode-cli/packages/tui/src/app-thought-components.tsx`: the thought row of a
//! reasoning part (`+ Thought` folded, `- Thought` unfolded, `Thinking...` while it streams).
//!
//! The React component becomes its row text; the screen paints it in the accent colour while
//! thinking and muted otherwise, with the trimmed reasoning under it when unfolded, and toggles a
//! row on a click as the component's `onMouseUp` does. The labels are the English copy of
//! `DEFAULT_TUI_COPY` (`transcript.thought.thinking` / `.complete`).

use crate::app_model::{ThoughtStatus, ThoughtTranscriptPart};

const COLLAPSED_MARKER: &str = "+";
const EXPANDED_MARKER: &str = "-";
/// `copy.transcript.thought.thinking`.
pub const THOUGHT_THINKING_LABEL: &str = "Thinking...";
/// `copy.transcript.thought.complete`.
pub const THOUGHT_COMPLETE_LABEL: &str = "Thought";

/// The row text of a thought: marker and label.
pub fn thought_row_text(part: &ThoughtTranscriptPart, expanded: bool) -> String {
    let marker = if expanded {
        EXPANDED_MARKER
    } else {
        COLLAPSED_MARKER
    };
    format!("{marker} {}", thought_placeholder_label(part))
}

/// `Thinking...` while the thought streams, `Thought` after.
pub fn thought_placeholder_label(part: &ThoughtTranscriptPart) -> &'static str {
    match part.status {
        ThoughtStatus::Thinking => THOUGHT_THINKING_LABEL,
        ThoughtStatus::Thought => THOUGHT_COMPLETE_LABEL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_row_shows_marker_and_state() {
        let mut part = ThoughtTranscriptPart {
            content_char_count: 3,
            status: ThoughtStatus::Thinking,
            stream_projected: None,
            text: "hmm".to_string(),
        };
        assert_eq!(thought_row_text(&part, false), "+ Thinking...");
        part.status = ThoughtStatus::Thought;
        assert_eq!(thought_row_text(&part, true), "- Thought");
    }
}
