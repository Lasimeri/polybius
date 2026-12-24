//! Port of `apps/zcode-cli/packages/tui/src/app-motion.tsx`: the spinner and the shimmer, a band of
//! light that sweeps over a text.
//!
//! Differences: the `ShimmerText` component gives its rows as data ([`shimmer_text`]) for the host
//! to draw. The two hooks (`useShimmerFrame`, `useSpinnerFrame`), a state with an interval timer,
//! are [`AnimationFrame`]: the host owns the clock and calls [`AnimationFrame::advance`]. The
//! spinner's glyphs are written as escapes.

use std::f64::consts::PI;

use crate::theme::legacy_palette::palette;

const SHIMMER_FRAME_INTERVAL_MS: f64 = 80.0;
/// One sweep of the shimmer.
pub const SHIMMER_SWEEP_PERIOD_MS: f64 = 1_800.0;
/// How long the spinner shows one glyph.
pub const SPINNER_FRAME_INTERVAL_MS: f64 = 80.0;
/// Columns of the spinner.
pub const SPINNER_WIDTH: usize = 1;
const SPINNER_FRAMES: [&str; 10] = [
    "\u{280b}", "\u{2819}", "\u{2839}", "\u{2838}", "\u{283c}", "\u{2834}", "\u{2826}", "\u{2827}",
    "\u{2807}", "\u{280f}",
];
const SHIMMER_PADDING_COLUMNS: usize = 10;
const SHIMMER_BAND_HALF_WIDTH: f64 = 5.0;
const SHIMMER_HIGHLIGHT_STRENGTH: f64 = 0.9;
const SHIMMER_HIGHLIGHT_THRESHOLD: f64 = 0.35;
const RGB_MAX: f64 = 255.0;

/// `ShimmerTextSegment`: one character in its colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShimmerTextSegment {
    /// The colour (`#rrggbb`, or the base or highlight colour as given).
    pub color: String,
    /// The band of light is on it.
    pub highlighted: bool,
    /// The character.
    pub text: String,
}

/// The two colours of a shimmer; `None` is the palette's accent and text colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ShimmerColors<'a> {
    /// `baseColor`.
    pub base_color: Option<&'a str>,
    /// `highlightColor`.
    pub highlight_color: Option<&'a str>,
}

struct RgbColor {
    r: f64,
    g: f64,
    b: f64,
}

/// The `ShimmerText` component: one row of segments, a single one in the base colour while it
/// does not move. `frame_ms` is the frame the host's [`AnimationFrame`] holds (or a fixed one).
pub fn shimmer_text(
    text: &str,
    animated: bool,
    frame_ms: f64,
    colors: ShimmerColors<'_>,
) -> Vec<ShimmerTextSegment> {
    if animated {
        return shimmer_text_segments(text, frame_ms, colors);
    }
    vec![ShimmerTextSegment {
        color: colors.base_color.unwrap_or(palette().accent).to_string(),
        highlighted: false,
        text: text.to_string(),
    }]
}

/// `shimmerTextSegments`: every character of `text` with the colour of the frame `frame_ms`.
pub fn shimmer_text_segments(
    text: &str,
    frame_ms: f64,
    colors: ShimmerColors<'_>,
) -> Vec<ShimmerTextSegment> {
    let count = text.chars().count();
    if count == 0 {
        return Vec::new();
    }
    let base_color = colors.base_color.unwrap_or(palette().accent);
    let highlight_color = colors.highlight_color.unwrap_or(palette().text);
    let period = (count + SHIMMER_PADDING_COLUMNS * 2) as f64;
    let sweep_position =
        (positive_modulo(frame_ms, SHIMMER_SWEEP_PERIOD_MS) / SHIMMER_SWEEP_PERIOD_MS * period)
            .floor();
    text.chars()
        .enumerate()
        .map(|(index, character)| {
            let position = (index + SHIMMER_PADDING_COLUMNS) as f64;
            let intensity = shimmer_intensity((position - sweep_position).abs());
            ShimmerTextSegment {
                color: color_for_intensity(base_color, highlight_color, intensity),
                highlighted: intensity >= SHIMMER_HIGHLIGHT_THRESHOLD,
                text: character.to_string(),
            }
        })
        .collect()
}

/// The frame of an animated component (the state and the interval timer of `useShimmerFrame` and
/// `useSpinnerFrame`): the time the component appeared, then the time of each timer tick while it
/// is animated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimationFrame {
    frame_ms: f64,
    interval_ms: f64,
    next_tick_ms: Option<f64>,
}

impl AnimationFrame {
    /// The frame of a shimmer that appears at `now_ms`.
    pub fn shimmer(now_ms: f64) -> AnimationFrame {
        AnimationFrame::new(now_ms, SHIMMER_FRAME_INTERVAL_MS)
    }

    /// The frame of a spinner that appears at `now_ms`.
    pub fn spinner(now_ms: f64) -> AnimationFrame {
        AnimationFrame::new(now_ms, SPINNER_FRAME_INTERVAL_MS)
    }

    fn new(now_ms: f64, interval_ms: f64) -> AnimationFrame {
        AnimationFrame {
            frame_ms: now_ms,
            interval_ms,
            next_tick_ms: None,
        }
    }

    /// The time is `now_ms`. The timer starts when `animated` becomes true and stops when it
    /// becomes false (the frame then stands). Returns whether the frame changed.
    pub fn advance(&mut self, animated: bool, now_ms: f64) -> bool {
        if !animated {
            self.next_tick_ms = None;
            return false;
        }
        let next = *self.next_tick_ms.get_or_insert(now_ms + self.interval_ms);
        if now_ms < next {
            return false;
        }
        let passed = ((now_ms - next) / self.interval_ms).floor() + 1.0;
        self.next_tick_ms = Some(next + passed * self.interval_ms);
        self.frame_ms = now_ms;
        true
    }

    /// `frameMs`.
    pub fn frame_ms(&self) -> f64 {
        self.frame_ms
    }

    /// The spinner's glyph (the value of `useSpinnerFrame`).
    pub fn glyph(&self) -> &'static str {
        spinner_frame(self.frame_ms)
    }
}

/// `spinnerFrame`: the glyph at `frame_ms`.
pub fn spinner_frame(frame_ms: f64) -> &'static str {
    let period_ms = SPINNER_FRAME_INTERVAL_MS * SPINNER_FRAMES.len() as f64;
    let index = (positive_modulo(frame_ms, period_ms) / SPINNER_FRAME_INTERVAL_MS).floor();
    SPINNER_FRAMES
        .get(index as usize)
        .copied()
        .unwrap_or(SPINNER_FRAMES[0])
}

fn shimmer_intensity(distance: f64) -> f64 {
    if distance > SHIMMER_BAND_HALF_WIDTH {
        return 0.0;
    }
    let x = PI * (distance / SHIMMER_BAND_HALF_WIDTH);
    0.5 * (1.0 + x.cos())
}

fn color_for_intensity(base_color: &str, highlight_color: &str, intensity: f64) -> String {
    if intensity <= 0.0 {
        return base_color.to_string();
    }
    blend_hex_color(
        base_color,
        highlight_color,
        intensity * SHIMMER_HIGHLIGHT_STRENGTH,
    )
}

/// The mix of two `#rrggbb` colours; other colours cannot be mixed and switch at the threshold.
fn blend_hex_color(base_color: &str, highlight_color: &str, amount: f64) -> String {
    let (Some(base), Some(highlight)) = (
        parse_hex_color(base_color),
        parse_hex_color(highlight_color),
    ) else {
        return if amount >= SHIMMER_HIGHLIGHT_THRESHOLD {
            highlight_color.to_string()
        } else {
            base_color.to_string()
        };
    };
    rgb_to_hex(&RgbColor {
        r: blend_channel(base.r, highlight.r, amount),
        g: blend_channel(base.g, highlight.g, amount),
        b: blend_channel(base.b, highlight.b, amount),
    })
}

fn parse_hex_color(value: &str) -> Option<RgbColor> {
    let hex = value.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok().map(f64::from);
    Some(RgbColor {
        r: channel(0)?,
        g: channel(2)?,
        b: channel(4)?,
    })
}

fn rgb_to_hex(color: &RgbColor) -> String {
    format!(
        "#{}{}{}",
        hex_channel(color.r),
        hex_channel(color.g),
        hex_channel(color.b)
    )
}

/// `Math.round` rounds halves up; the value is not negative here.
fn hex_channel(value: f64) -> String {
    format!("{:02x}", (value.clamp(0.0, RGB_MAX) + 0.5).floor() as u8)
}

fn blend_channel(base: f64, highlight: f64, amount: f64) -> f64 {
    base + (highlight - base) * amount.clamp(0.0, 1.0)
}

fn positive_modulo(value: f64, modulo: f64) -> f64 {
    ((value % modulo) + modulo) % modulo
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_sidebar::tests::record;

    fn colors(row: &Value) -> ShimmerColors<'_> {
        ShimmerColors {
            base_color: row["baseColor"].as_str(),
            highlight_color: row["highlightColor"].as_str(),
        }
    }

    #[test]
    fn the_spinner_and_the_shimmer_follow_the_record() {
        for row in record("spinner") {
            let frame = spinner_frame(row["frameMs"].as_f64().unwrap());
            assert_eq!(json!(frame), row["frame"], "{row}");
        }
        let rows = record("shimmer");
        assert_eq!(rows.len(), 35);
        for row in rows {
            let segments: Vec<Value> = shimmer_text_segments(
                row["text"].as_str().unwrap(),
                row["frameMs"].as_f64().unwrap(),
                colors(&row["options"]),
            )
            .into_iter()
            .map(
                |one| json!({"color": one.color, "highlighted": one.highlighted, "text": one.text}),
            )
            .collect();
            assert_eq!(json!(segments), row["segments"], "{row}");
        }
    }

    /// The component's element tree: one text, or a row of texts.
    #[test]
    fn the_shimmer_text_shows_the_recorded_texts() {
        for row in record("shimmerText") {
            let props = &row["props"];
            let animated = props["animated"].as_bool().unwrap();
            let shown: Vec<Value> = shimmer_text(
                props["text"].as_str().unwrap(),
                animated,
                props["frameMs"].as_f64().unwrap_or(0.0),
                colors(props),
            )
            .into_iter()
            .map(|one| json!([one.text, one.color]))
            .collect();
            let root = &row["tree"][0];
            let texts = if root["type"] == "box" {
                root["children"].as_array().unwrap().clone()
            } else {
                vec![root.clone()]
            };
            assert_eq!(animated, root["type"] == "box");
            let expected: Vec<Value> = texts
                .iter()
                .map(|text| json!([text["children"][0], text["props"]["style"]["fg"]]))
                .collect();
            assert_eq!(shown, expected, "{row}");
        }
    }

    /// The timer's rule, read from the hooks (no recorded rows): it starts with the animation,
    /// ticks every 80 ms and stands still without it.
    #[test]
    fn the_animation_frame_ticks_every_interval_while_animated() {
        let mut frame = AnimationFrame::spinner(1_000.0);
        assert!(!frame.advance(false, 5_000.0));
        assert!(!frame.advance(true, 5_000.0));
        assert!(!frame.advance(true, 5_079.0));
        assert!(frame.advance(true, 5_081.0));
        assert_eq!(frame.frame_ms(), 5_081.0);
        assert!(!frame.advance(true, 5_159.0));
        assert!(frame.advance(true, 5_400.0));
        assert!(!frame.advance(true, 5_479.0));
        assert!(!frame.advance(false, 9_000.0));
        assert_eq!(frame.frame_ms(), 5_400.0);
        assert_eq!(frame.glyph(), spinner_frame(5_400.0));
    }
}
