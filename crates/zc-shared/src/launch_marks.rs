//! Port of `packages/shared/src/launchMarks.ts`: the startup instants the main process passes to
//! the renderer.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::zcode_task_types_core::js_number;

/// The four startup instants (epoch milliseconds) the main process collects; the renderer
/// computes the per-phase durations from them.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchMarks {
    /// `process.getCreationTime()`: the process was created (anchor T0).
    #[serde(with = "js_number")]
    pub created_at: f64,
    /// `Date.now()` at the top of the main module (T1).
    #[serde(with = "js_number")]
    pub main_start: f64,
    /// `Date.now()` on entry to the `app.whenReady` callback (T2).
    #[serde(with = "js_number")]
    pub app_ready: f64,
    /// `Date.now()` before `loadURL` inside the main window's `loadWindow` (T3).
    #[serde(with = "js_number")]
    pub load_url: f64,
}

/// The query parameter of the main window's `loadURL` that carries the launch marks.
pub const LAUNCH_MARKS_QUERY_KEY: &str = "zcodeLaunchMarks";

/// `JSON.stringify(marks)`.
pub fn serialize_launch_marks(marks: &LaunchMarks) -> String {
    zc_json::stringify::stringify(marks)
        .expect("LaunchMarks holds only numbers and always serializes")
}

/// Reads launch marks back; `None` for absent, empty, malformed or incomplete input.
pub fn parse_launch_marks(raw: Option<&str>) -> Option<LaunchMarks> {
    let raw = raw.filter(|raw| !raw.is_empty())?;
    let parsed: Value = serde_json::from_str(raw).ok()?;
    if !parsed.is_object() && !parsed.is_array() {
        return None;
    }
    let field = |key: &str| {
        parsed
            .get(key)
            .and_then(Value::as_f64)
            .filter(|value| value.is_finite())
    };
    Some(LaunchMarks {
        created_at: field("createdAt")?,
        main_start: field("mainStart")?,
        app_ready: field("appReady")?,
        load_url: field("loadUrl")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks() -> LaunchMarks {
        LaunchMarks {
            created_at: 1000.0,
            main_start: 1100.0,
            app_ready: 1300.0,
            load_url: 1500.0,
        }
    }

    // From test/launchMarks.test.ts.
    #[test]
    fn round_trips() {
        let text = serialize_launch_marks(&marks());
        assert_eq!(
            text,
            r#"{"createdAt":1000,"mainStart":1100,"appReady":1300,"loadUrl":1500}"#
        );
        assert_eq!(parse_launch_marks(Some(&text)), Some(marks()));
    }

    #[test]
    fn invalid_input_is_none() {
        assert_eq!(parse_launch_marks(None), None);
        assert_eq!(parse_launch_marks(Some("")), None);
        assert_eq!(parse_launch_marks(Some("not-json")), None);
        assert_eq!(parse_launch_marks(Some(r#"{"createdAt":1}"#)), None);
        assert_eq!(
            parse_launch_marks(Some(
                r#"{"createdAt":"x","mainStart":1,"appReady":1,"loadUrl":1}"#
            )),
            None
        );
    }

    #[test]
    fn keeps_fractional_creation_time() {
        let text = r#"{"createdAt":1000.5,"mainStart":1,"appReady":2,"loadUrl":3}"#;
        let parsed = parse_launch_marks(Some(text)).expect("parsed");
        assert_eq!(parsed.created_at, 1000.5);
        assert_eq!(serialize_launch_marks(&parsed), text);
    }
}
