//! Port of `apps/zcode-cli/packages/core/src/output.ts` (21 lines): JSON output and terminal
//! colors of the command line.
//!
//! `supportsColor(stream, noColor)` takes any `std::io::IsTerminal` in place of a Node write
//! stream (`stream.isTTY`); the `color` object is the module [`color`].

use std::io::IsTerminal;

pub use zc_shared_types::index::JsonValue;

/// `formatJson`: `JSON.stringify(value, null, 2)` and a newline.
pub fn format_json(value: &JsonValue) -> String {
    format!("{}\n", zc_json::stringify::to_string_pretty(value, 2))
}

/// `supportsColor`.
pub fn supports_color(stream: &impl IsTerminal, no_color: bool) -> bool {
    if no_color {
        return false;
    }
    stream.is_terminal()
}

/// `color`: each function wraps the text in the SGR codes when `enabled`.
pub mod color {
    fn wrap(text: &str, enabled: bool, on: &str, off: &str) -> String {
        if enabled {
            format!("\x1b[{on}m{text}\x1b[{off}m")
        } else {
            text.to_string()
        }
    }

    /// `color.bold`.
    pub fn bold(text: &str, enabled: bool) -> String {
        wrap(text, enabled, "1", "22")
    }

    /// `color.cyan`.
    pub fn cyan(text: &str, enabled: bool) -> String {
        wrap(text, enabled, "36", "39")
    }

    /// `color.dim`.
    pub fn dim(text: &str, enabled: bool) -> String {
        wrap(text, enabled, "2", "22")
    }

    /// `color.green`.
    pub fn green(text: &str, enabled: bool) -> String {
        wrap(text, enabled, "32", "39")
    }

    /// `color.red`.
    pub fn red(text: &str, enabled: bool) -> String {
        wrap(text, enabled, "31", "39")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Expected values printed by lanes/t8/step19_probe.ts.
    #[test]
    fn output_matches_the_original() {
        assert_eq!(
            format_json(&json!({"a": [1, {"b": null}], "c": "x\u{e9}"})),
            "{\n  \"a\": [\n    1,\n    {\n      \"b\": null\n    }\n  ],\n  \"c\": \"x\u{e9}\"\n}\n"
        );
        assert_eq!(format_json(&json!([])), "[]\n");
        assert_eq!(color::bold("t", true), "\x1b[1mt\x1b[22m");
        assert_eq!(color::cyan("t", true), "\x1b[36mt\x1b[39m");
        assert_eq!(color::dim("t", true), "\x1b[2mt\x1b[22m");
        assert_eq!(color::green("t", true), "\x1b[32mt\x1b[39m");
        assert_eq!(color::red("t", true), "\x1b[31mt\x1b[39m");
        assert_eq!(color::red("t", false), "t");
        assert!(!supports_color(&std::io::stdout(), true));
    }
}
