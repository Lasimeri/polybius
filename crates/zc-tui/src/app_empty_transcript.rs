//! Port of `apps/zcode-cli/packages/tui/src/app-empty-transcript.tsx`: the block letters in the
//! middle of an empty transcript, still or with a band of light running over them.
//!
//! Differences: the element tree is an [`EmptyTranscriptLogoView`]. `AnimatedEmptyTranscriptLogo`
//! only holds the shimmer's timer; here the host holds the [`AnimationFrame`] and passes it. The
//! letters are the original's name: which name the program shows is ruled when this is wired.

use zc_term::node::{Align, Justify, Node};
use zc_term::wrap::Span;

use crate::app_motion::{AnimationFrame, ShimmerColors, ShimmerTextSegment, shimmer_text};
use crate::theme::legacy_palette::{foreground, palette};

/// `ZCODE_LOGO_LINES`.
pub const ZCODE_LOGO_LINES: [&str; 6] = [
    "███████╗ ██████╗ ██████╗ ██████╗ ███████╗",
    "   ███╔╝██╔════╝██╔═══██╗██╔══██╗██╔════╝",
    "  ███╔╝ ██║     ██║   ██║██║  ██║█████╗  ",
    " ███╔╝  ██║     ██║   ██║██║  ██║██╔══╝  ",
    "███████╗╚██████╗╚██████╔╝██████╔╝███████╗",
    "╚══════╝ ╚═════╝ ╚═════╝ ╚═════╝ ╚══════╝",
];

/// `EMPTY_TRANSCRIPT_LOGO_MIN_HEIGHT`.
pub const EMPTY_TRANSCRIPT_LOGO_MIN_HEIGHT: usize = ZCODE_LOGO_LINES.len();

/// The logo's box: a column over the full width that takes the free height, its rows centred both
/// ways.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmptyTranscriptLogoView {
    /// `minHeight`.
    pub min_height: usize,
    /// The rows, each in pieces of one colour.
    pub rows: Vec<Vec<ShimmerTextSegment>>,
}

/// `EmptyTranscriptLogo`: animated when the host gives the frame of its shimmer.
pub fn empty_transcript_logo(animated: Option<&AnimationFrame>) -> EmptyTranscriptLogoView {
    render_logo_content(animated.map(AnimationFrame::frame_ms))
}

fn render_logo_content(frame_ms: Option<f64>) -> EmptyTranscriptLogoView {
    let palette = palette();
    let colors = ShimmerColors {
        base_color: Some(palette.accent),
        highlight_color: Some(palette.text),
    };
    EmptyTranscriptLogoView {
        min_height: EMPTY_TRANSCRIPT_LOGO_MIN_HEIGHT,
        rows: ZCODE_LOGO_LINES
            .iter()
            .map(|line| {
                shimmer_text(
                    line,
                    frame_ms.is_some(),
                    frame_ms.unwrap_or_default(),
                    colors,
                )
            })
            .collect(),
    }
}

/// The element tree of the logo: a column that takes the free height, its rows centred both ways.
pub fn empty_transcript_logo_node(view: &EmptyTranscriptLogoView) -> Node {
    let rows = view.rows.iter().map(|row| {
        let spans = row
            .iter()
            .map(|piece| Span::new(piece.text.as_str(), foreground(&piece.color)));
        Node::text(spans.collect())
    });
    Node::column(rows.collect())
        .align(Align::Center)
        .justify(Justify::Center)
        .flex(1)
        .min_height(u16::try_from(view.min_height).unwrap_or(u16::MAX))
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;

    /// The box of a logo that does not move, as the records write it.
    pub(crate) fn logo_tree(view: &EmptyTranscriptLogoView) -> Value {
        let rows: Vec<Value> = view
            .rows
            .iter()
            .map(|row| {
                assert_eq!(row.len(), 1);
                json!(["text", {"style": {"fg": row[0].color}}, [row[0].text]])
            })
            .collect();
        let style = json!({
            "alignItems": "center",
            "flexDirection": "column",
            "flexGrow": 1,
            "justifyContent": "center",
            "minHeight": view.min_height,
            "width": "100%"
        });
        json!(["box", {"style": style}, rows])
    }

    #[test]
    fn the_still_logo_is_the_originals() {
        assert_eq!(components_record("logoLines"), [json!(ZCODE_LOGO_LINES)]);
        let tree = logo_tree(&empty_transcript_logo(None));
        assert_eq!(components_record("logo"), [json!([tree])]);
    }

    #[test]
    fn the_moving_logo_has_the_recorded_colours() {
        let view = empty_transcript_logo(Some(&AnimationFrame::shimmer(900.0)));
        let colors: Vec<Vec<&str>> = view
            .rows
            .iter()
            .map(|row| row.iter().map(|one| one.color.as_str()).collect())
            .collect();
        assert_eq!(components_record("logoAnimated"), [json!(colors)]);
    }
}
