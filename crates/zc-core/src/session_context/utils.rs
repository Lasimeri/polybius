//! Port of `apps/zcode-cli/packages/core/src/session-context/utils.ts`: text cut and JSON text
//! for session context.

use serde_json::Value;

/// `text` cut to `max_chars` UTF-16 units: whole when it fits; a plain cut for a budget of 20 or
/// less; else the head with a `...[truncated]` line.
pub fn truncate_text(text: &str, max_chars: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= max_chars {
        return text.to_string();
    }
    if max_chars <= 20 {
        return String::from_utf16_lossy(&units[..max_chars]);
    }
    format!(
        "{}\n...[truncated]",
        String::from_utf16_lossy(&units[..max_chars - 18])
    )
}

/// `JSON.stringify(value)`; `None` for a value JSON cannot hold (`undefined`).
pub fn safe_json(value: Option<&Value>) -> Option<String> {
    value.map(zc_json::stringify::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// lanes/t3/read_session_context_probe.ts, `utils` line.
    #[test]
    fn cuts_and_json_are_the_originals() {
        assert_eq!(truncate_text("abcdef", 10), "abcdef");
        assert_eq!(truncate_text(&"abcdefghij".repeat(3), 10), "abcdefghij");
        assert_eq!(
            truncate_text(&"abcdefghij".repeat(3), 25),
            "abcdefg\n...[truncated]"
        );
        assert_eq!(
            safe_json(Some(&json!({"a": [1, "x"]}))).as_deref(),
            Some(r#"{"a":[1,"x"]}"#)
        );
        assert_eq!(safe_json(None), None);
    }
}
