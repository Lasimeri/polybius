//! Port of `apps/zcode-cli/packages/tui/src/theme/terminal.ts`: whether the terminal is dark or
//! light, from what it reports and else from its background colour.
//!
//! The renderer (`CliRenderer` of the terminal UI package, replaced by `zc-term`) is the trait
//! [`TerminalThemeRenderer`] with the three members the original picks. Its promises block here,
//! and a rejected one is an `Err`, which this file ignores as the original does.

use std::time::Duration;

use super::state::tui_theme_mode;
use super::types::TuiThemeMode;

const THEME_MODE_WAIT_TIMEOUT: Duration = Duration::from_millis(250);
const PALETTE_DETECTION_TIMEOUT: Duration = Duration::from_millis(350);
const PALETTE_SIZE: usize = 16;
const BRIGHTNESS_THRESHOLD: f64 = 128.0;

/// `TerminalColors`, the two fields that are read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TerminalColors {
    /// The palette (`None` for a colour the terminal did not report).
    pub palette: Vec<Option<String>>,
    /// The background.
    pub default_background: Option<String>,
}

/// `Pick<CliRenderer, "getPalette" | "themeMode" | "waitForThemeMode">`.
pub trait TerminalThemeRenderer {
    /// `themeMode`: what the terminal has reported so far.
    fn theme_mode(&self) -> Option<String>;
    /// `waitForThemeMode(timeout)`.
    fn wait_for_theme_mode(&mut self, timeout: Duration) -> Result<Option<String>, String>;
    /// `getPalette({ size, timeout })`.
    fn get_palette(&mut self, size: usize, timeout: Duration) -> Result<TerminalColors, String>;
}

/// `resolveInitialTerminalThemeMode`: the reported mode, else the one reported within 250 ms,
/// else the one the background colour tells.
pub fn resolve_initial_terminal_theme_mode(
    renderer: &mut dyn TerminalThemeRenderer,
) -> Option<TuiThemeMode> {
    let mode = |value: Option<String>| value.as_deref().and_then(tui_theme_mode);
    if let Some(current) = mode(renderer.theme_mode()) {
        return Some(current);
    }
    let reported = renderer
        .wait_for_theme_mode(THEME_MODE_WAIT_TIMEOUT)
        .unwrap_or(None);
    if let Some(detected) = mode(reported) {
        return Some(detected);
    }
    detect_theme_mode_from_palette(renderer)
}

/// `inferThemeModeFromTerminalColors`: from the background, else the palette's first colour.
pub fn infer_theme_mode_from_terminal_colors(colors: &TerminalColors) -> Option<TuiThemeMode> {
    let background = colors
        .default_background
        .as_deref()
        .or_else(|| colors.palette.first()?.as_deref())?;
    infer_theme_mode_from_hex(background)
}

fn detect_theme_mode_from_palette(
    renderer: &mut dyn TerminalThemeRenderer,
) -> Option<TuiThemeMode> {
    let colors = renderer
        .get_palette(PALETTE_SIZE, PALETTE_DETECTION_TIMEOUT)
        .ok()?;
    infer_theme_mode_from_terminal_colors(&colors)
}

/// The mode of `#rrggbb` by its perceived brightness; `None` for any other text.
fn infer_theme_mode_from_hex(color: &str) -> Option<TuiThemeMode> {
    let digits = color.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let component = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).map_or(0.0, f64::from);
    let brightness = (component(0) * 299.0 + component(2) * 587.0 + component(4) * 114.0) / 1000.0;
    Some(if brightness > BRIGHTNESS_THRESHOLD {
        TuiThemeMode::Light
    } else {
        TuiThemeMode::Dark
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    struct Scripted<'a> {
        case: &'a Value,
        asked: Vec<String>,
    }

    impl TerminalThemeRenderer for Scripted<'_> {
        fn theme_mode(&self) -> Option<String> {
            self.case["themeMode"].as_str().map(str::to_string)
        }

        fn wait_for_theme_mode(&mut self, timeout: Duration) -> Result<Option<String>, String> {
            self.asked.push(format!("wait {}", timeout.as_millis()));
            match &self.case["waited"] {
                Value::String(text) if text == "throws" => Err("no".to_string()),
                value => Ok(value.as_str().map(str::to_string)),
            }
        }

        fn get_palette(
            &mut self,
            size: usize,
            timeout: Duration,
        ) -> Result<TerminalColors, String> {
            self.asked
                .push(format!("palette {size} {}", timeout.as_millis()));
            let colors = &self.case["colors"];
            if colors.is_null() {
                return Err("no".to_string());
            }
            Ok(TerminalColors {
                palette: colors["palette"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|color| color.as_str().map(str::to_string))
                    .collect(),
                default_background: colors["defaultBackground"].as_str().map(str::to_string),
            })
        }
    }

    /// The `terminal` lines of lanes/t18/theme_probe.out: a scripted renderer, the mode the
    /// original resolved and what it asked the renderer.
    #[test]
    fn the_terminals_mode_is_the_originals() {
        let mut seen = 0;
        for line in include_str!("../../../../lanes/t18/theme_probe.out").lines() {
            let Some(line) = line.strip_prefix("terminal\t") else {
                continue;
            };
            seen += 1;
            let case: Value = serde_json::from_str(line).unwrap();
            let mut renderer = Scripted {
                case: &case,
                asked: Vec::new(),
            };
            let mode = resolve_initial_terminal_theme_mode(&mut renderer);
            assert_eq!(serde_json::to_value(mode).unwrap(), case["mode"], "{line}");
            assert_eq!(serde_json::json!(renderer.asked), case["asked"], "{line}");
        }
        assert_eq!(seen, 11, "the probe's cases");
    }
}
