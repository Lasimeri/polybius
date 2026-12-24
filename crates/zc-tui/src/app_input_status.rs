//! Port of `apps/zcode-cli/packages/tui/src/app-input-status.tsx`: the row below the input box
//! (the spinner with its hint while a turn runs, the context badge at the right edge) and the row
//! inside it (model, provider, effort).
//!
//! Differences: the element trees are [`InputActiveStatusView`] and [`InputComposerStatusParts`].
//! The spinner's timer is the host's `AnimationFrame`: a running turn without a frame shows the
//! frame at 0 ms. The badge's token counts are whole numbers in [`ContextUsage`]; the original
//! rounds others and drops negative ones ([`context_badge`] does so).

use zc_i18n::types::TuiCopy;
use zc_json::number::{is_js_whitespace, to_fixed};
use zc_term::node::{Align, Edges, Node};

use crate::app_components::unshrunk;
use crate::app_model::ContextUsage;
use crate::app_model_ref::model_display_parts;
use crate::app_motion::spinner_frame;
use crate::app_terminal_width::{display_width, truncate_display};
use crate::theme::PaletteColor;
use crate::theme::legacy_palette::foreground;

/// The height of both rows.
pub const INPUT_STATUS_HEIGHT: usize = 1;
/// `ACTIVE_STATUS_HORIZONTAL_PADDING_WIDTH`: the column before the active row's first text.
pub const ACTIVE_STATUS_HORIZONTAL_PADDING_WIDTH: usize = 1;
const ACTIVE_STATUS_CONTEXT_SPACER_WIDTH: usize = 1;
const COMPOSER_STATUS_HORIZONTAL_PADDING_WIDTH: usize = 0;
const COMPOSER_STATUS_MIN_METADATA_WIDTH: usize = 8;
const STATUS_MIN_CONTEXT_WIDTH: usize = 4;
const COMPOSER_STATUS_FALLBACK_WIDTH: usize = 80;
const COMPOSER_STATUS_MIN_CONTENT_WIDTH: f64 = 8.0;
const TOKEN_COUNT_KILO: f64 = 1_000.0;
const TOKEN_COUNT_MEGA: f64 = TOKEN_COUNT_KILO * TOKEN_COUNT_KILO;
const TOKEN_COUNT_DECIMAL_PLACES: usize = 1;
const MODEL_PROVIDER_GAP_WIDTH: usize = 1;
const THOUGHT_SEPARATOR: &str = " | ";

/// `InputComposerStatusParts`: drawn as the model (text), ` provider | ` (muted) and the effort
/// (warning).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputComposerStatusParts {
    /// The model.
    pub model: String,
    /// The provider.
    pub provider: String,
    /// The effort, `-` without one.
    pub thought: String,
}

impl InputComposerStatusParts {
    /// The text between the model and the effort.
    pub fn provider_text(&self) -> String {
        format!(" {}{THOUGHT_SEPARATOR}", self.provider)
    }
}

/// `inputActiveStatusRow`: the glyph (accent), a space and the hint (muted), then the free columns
/// (at least one) and the badge (muted).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputActiveStatusView {
    /// The spinner's glyph and the hint behind it, while a turn runs.
    pub active: Option<(&'static str, &'static str)>,
    /// The context badge.
    pub context_badge: Option<String>,
}

/// `InputActiveStatus` in a row `content_width` columns wide (none: 80).
pub fn input_active_status(
    active: bool,
    content_width: Option<f64>,
    context_usage: Option<ContextUsage>,
    copy: &TuiCopy,
    frame_ms: Option<f64>,
) -> InputActiveStatusView {
    let frame = active.then(|| spinner_frame(frame_ms.unwrap_or_default()));
    let hint = copy.input.active_status_hint;
    let budget = active_status_context_badge_width(content_width, hint, frame);
    InputActiveStatusView {
        active: frame.map(|frame| (frame, hint)),
        // A row without room for the badge gives no width, and then the badge is not cut at all.
        context_badge: input_context_usage_badge(context_usage).map(|badge| match budget {
            Some(width) => truncate_display(&badge, width),
            None => badge,
        }),
    }
}

/// The element tree of the row under the input box.
pub fn input_active_status_node(view: &InputActiveStatusView) -> Node {
    let mut children = Vec::new();
    if let Some((frame, hint)) = view.active {
        children.push(unshrunk(frame, PaletteColor::Accent));
        children.push(unshrunk(" ", PaletteColor::Muted));
        children.push(unshrunk(hint, PaletteColor::Muted));
    }
    if let Some(badge) = &view.context_badge {
        children.push(Node::column(Vec::new()).flex(1).min_width(1));
        children.push(unshrunk(badge, PaletteColor::Muted));
    }
    let mut left = Edges::NONE;
    left.left = 1;
    Node::row(children).padding(left).h(1)
}

/// The element tree of the row in the input box: the model in `text`, the effort in `warning`.
pub fn input_composer_status_node(parts: &InputComposerStatusParts) -> Node {
    let text = |text: &str, color: PaletteColor| Node::label(text, foreground(color.hex()));
    let row = Node::row(vec![
        text(&parts.model, PaletteColor::Text),
        text(&parts.provider_text(), PaletteColor::Muted),
        unshrunk(&parts.thought, PaletteColor::Warning),
    ]);
    Node::row(vec![row.min_width(1)]).align(Align::Center).h(1)
}

/// `InputComposerStatus` in a row `content_width` columns wide (none: 80).
pub fn input_composer_status(
    content_width: Option<f64>,
    model: &str,
    thought_level: &str,
) -> InputComposerStatusParts {
    let row_width = normalize_composer_status_content_width(content_width);
    let width = row_width
        .saturating_sub(COMPOSER_STATUS_HORIZONTAL_PADDING_WIDTH)
        .max(COMPOSER_STATUS_MIN_METADATA_WIDTH);
    input_composer_status_parts(model, thought_level, Some(width as f64))
}

/// `inputComposerStatusParts`: the three texts in `max_width` columns (none: uncut).
pub fn input_composer_status_parts(
    model_selection: &str,
    thought_level: &str,
    max_width: Option<f64>,
) -> InputComposerStatusParts {
    let model_parts = model_display_parts(model_selection);
    let thought = thought_level.trim_matches(is_js_whitespace);
    let parts = InputComposerStatusParts {
        model: model_parts.model,
        provider: model_parts.provider,
        thought: if thought.is_empty() { "-" } else { thought }.to_string(),
    };
    match max_width.filter(|width| width.is_finite()) {
        Some(width) => fit_composer_status_parts(parts, width.floor().max(1.0) as usize),
        None => parts,
    }
}

/// `inputContextUsageBadge`: `12.3K (5%)`, or the count alone without a window.
pub fn input_context_usage_badge(context_usage: Option<ContextUsage>) -> Option<String> {
    let usage = context_usage?;
    context_badge(
        usage.context_used.map(|used| used as f64),
        usage.context_window.map(|window| window as f64),
    )
}

fn context_badge(used: Option<f64>, window: Option<f64>) -> Option<String> {
    let valid = |count: &f64| count.is_finite() && *count >= 0.0;
    let used = used.filter(valid)?;
    let label = format_compact_token_count(used);
    Some(match window.filter(valid).filter(|window| *window > 0.0) {
        Some(window) => format!("{label} ({}%)", js_round(used / window * 100.0)),
        None => label,
    })
}

fn active_status_context_badge_width(
    content_width: Option<f64>,
    hint: &str,
    frame: Option<&str>,
) -> Option<usize> {
    let active_width = frame.map_or(0, |frame| {
        display_width(frame) + 1 + display_width(hint) + ACTIVE_STATUS_CONTEXT_SPACER_WIDTH
    });
    let available = normalize_composer_status_content_width(content_width)
        .saturating_sub(ACTIVE_STATUS_HORIZONTAL_PADDING_WIDTH + active_width);
    (available >= STATUS_MIN_CONTEXT_WIDTH).then_some(available)
}

/// `fitComposerStatusParts`: the effort is kept whole as long as anything else fits beside it; the
/// provider takes at most 40 % of the rest.
fn fit_composer_status_parts(
    parts: InputComposerStatusParts,
    width: usize,
) -> InputComposerStatusParts {
    let fixed_width = display_width(THOUGHT_SEPARATOR) + display_width(&parts.thought);
    let provider_width = display_width(&parts.provider);
    let model_provider_width =
        display_width(&parts.model) + MODEL_PROVIDER_GAP_WIDTH + provider_width;
    if model_provider_width + fixed_width <= width {
        return parts;
    }
    let budget = width.saturating_sub(fixed_width);
    if budget == 0 {
        return InputComposerStatusParts {
            model: String::new(),
            provider: String::new(),
            thought: truncate_display(&parts.thought, width),
        };
    }
    if budget <= MODEL_PROVIDER_GAP_WIDTH {
        return InputComposerStatusParts {
            model: truncate_display(&parts.model, budget),
            provider: String::new(),
            ..parts
        };
    }
    let share = ((budget as f64 * 0.4).floor() as usize).max(1);
    let provider_budget = provider_width.min(share);
    let model_budget = budget
        .saturating_sub(provider_budget + MODEL_PROVIDER_GAP_WIDTH)
        .max(1);
    InputComposerStatusParts {
        model: truncate_display(&parts.model, model_budget),
        provider: truncate_display(&parts.provider, provider_budget),
        ..parts
    }
}

fn normalize_composer_status_content_width(content_width: Option<f64>) -> usize {
    match content_width {
        Some(width) if width.is_finite() => {
            width.floor().max(COMPOSER_STATUS_MIN_CONTENT_WIDTH) as usize
        }
        _ => COMPOSER_STATUS_FALLBACK_WIDTH,
    }
}

fn format_compact_token_count(value: f64) -> String {
    if value < TOKEN_COUNT_KILO {
        js_round(value).to_string()
    } else if value < TOKEN_COUNT_MEGA {
        format!("{}K", format_compact_decimal(value / TOKEN_COUNT_KILO))
    } else {
        format!("{}M", format_compact_decimal(value / TOKEN_COUNT_MEGA))
    }
}

fn format_compact_decimal(value: f64) -> String {
    let text = to_fixed(value, TOKEN_COUNT_DECIMAL_PLACES);
    text.strip_suffix(".0").map(str::to_string).unwrap_or(text)
}

/// `Math.round` of a number that is not negative.
fn js_round(value: f64) -> u64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor as u64 + 1
    } else {
        floor as u64
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;
    use crate::app_locale::default_tui_copy;
    use crate::app_model_suggestion_panel::tests::recorded_width;
    use crate::theme::PaletteColor;

    /// The composer row as the records write it.
    pub(crate) fn composer_status_tree(parts: &InputComposerStatusParts) -> Value {
        let texts = json!([
            ["text", {"style": {"fg": PaletteColor::Text.hex(), "flexShrink": 1}}, [parts.model]],
            ["text", {"style": {"fg": PaletteColor::Muted.hex()}}, [parts.provider_text()]],
            ["text", {"style": {"fg": PaletteColor::Warning.hex(), "flexShrink": 0}}, [parts.thought]]
        ]);
        let inner = json!({"flexDirection": "row", "flexShrink": 1, "minWidth": 1});
        let style = json!({
            "alignItems": "center", "flexDirection": "row", "flexShrink": 0,
            "height": INPUT_STATUS_HEIGHT, "width": "100%"
        });
        json!(["box", {"style": style}, [["box", {"style": inner}, texts]]])
    }

    fn active_status_tree(view: &InputActiveStatusView) -> Value {
        let muted = PaletteColor::Muted.hex();
        let mut children = Vec::new();
        if let Some((frame, hint)) = view.active {
            let glyph = json!({
                "fg": PaletteColor::Accent.hex(), "flexShrink": 0, "width": display_width(frame)
            });
            children.push(
                json!(["box", {"style": {"flexDirection": "row", "flexShrink": 0}}, [
                    ["text", {"style": glyph}, [frame]],
                    ["text", {"style": {"fg": muted}}, [" "]],
                    ["text", {"style": {"fg": muted}}, [hint]]
                ]]),
            );
        }
        if let Some(badge) = &view.context_badge {
            children.push(json!(["box", {"style": {"flexGrow": 1, "minWidth": 1}}, []]));
            children.push(json!(["text", {"style": {"fg": muted, "flexShrink": 0}}, [badge]]));
        }
        let style = json!({
            "flexDirection": "row", "height": INPUT_STATUS_HEIGHT,
            "paddingLeft": ACTIVE_STATUS_HORIZONTAL_PADDING_WIDTH, "width": "100%"
        });
        json!([["box", {"style": style}, children]])
    }

    #[test]
    fn the_context_badge_is_the_recorded_one() {
        let rows = components_record("contextBadge");
        assert_eq!(rows.len(), 13);
        for row in rows {
            let usage = &row["usage"];
            let badge = context_badge(
                usage["contextUsed"].as_f64(),
                usage["contextWindow"].as_f64(),
            );
            assert_eq!(json!(badge), row["badge"], "{row}");
        }
    }

    #[test]
    fn the_active_row_is_the_recorded_one() {
        let rows = components_record("activeStatus");
        assert_eq!(rows.len(), 56);
        for row in rows {
            let view = input_active_status(
                row["active"].as_bool().unwrap(),
                recorded_width(&row["contentWidth"]),
                serde_json::from_value(row["usage"].clone()).ok(),
                default_tui_copy(),
                row["frameMs"].as_f64(),
            );
            assert_eq!(active_status_tree(&view), row["tree"], "{row}");
        }
    }

    #[test]
    fn the_composer_row_is_the_recorded_one() {
        let rows = components_record("composerStatus");
        assert_eq!(rows.len(), 40);
        for row in rows {
            let parts = input_composer_status(
                recorded_width(&row["contentWidth"]),
                row["selection"].as_str().unwrap(),
                row["thoughtLevel"].as_str().unwrap(),
            );
            assert_eq!(json!([composer_status_tree(&parts)]), row["tree"], "{row}");
        }
        let rows = components_record("composerParts");
        assert_eq!(rows.len(), 12);
        for row in rows {
            let width = recorded_width(&row["maxWidth"]);
            let parts = input_composer_status_parts("prov/some-model", "high", width);
            let found = json!({
                "model": parts.model, "provider": parts.provider, "thought": parts.thought
            });
            assert_eq!(found, row["parts"], "{row}");
        }
    }
}
