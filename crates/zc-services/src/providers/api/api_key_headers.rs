//! Port of `packages/services/src/providers/api/apiKeyHeaders.ts` (22 lines).
//!
//! What a user pasted becomes the key that a request header can carry. The file has no type, and
//! nothing in it writes the key into a text; a failing test names the number of its row alone.
//!
//! Proven by the 30 `api-key` rows of lanes/t26/group_j_probe.out (node 26.15.0; 24.14.0, which
//! the original pins, is not measured).

use zc_json::number::is_js_whitespace;

/// The fewest characters on each side of the dot of a structured key.
const STRUCTURED_PART_LENGTH: usize = 8;

/// The key inside `value`: without white space around it, without a leading `Bearer`, and without
/// the notes a user copied along with it. Empty when nothing usable is there.
pub fn normalize_api_key_for_header(value: &str) -> String {
    let trimmed = without_bearer(value.trim_matches(is_js_whitespace));
    if let Some(key) = structured_key(trimmed) {
        return key.to_string();
    }
    // A user may paste notes in Chinese together with the key. A header value must be a byte
    // string, so the sending path cuts to the visible ASCII prefix instead of failing while it
    // builds the authorization header.
    let end = trimmed
        .find(|unit: char| !unit.is_ascii_graphic())
        .unwrap_or(trimmed.len());
    trimmed[..end].to_string()
}

/// `/^Bearer\s+/i`, and the white space behind it.
fn without_bearer(text: &str) -> &str {
    match text.split_at_checked("bearer".len()) {
        Some((word, rest))
            if word.eq_ignore_ascii_case("bearer") && rest.starts_with(is_js_whitespace) =>
        {
            rest.trim_matches(is_js_whitespace)
        }
        _ => text,
    }
}

/// The first match of `/[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}/`.
fn structured_key(text: &str) -> Option<&str> {
    let run = |from: usize| {
        text.as_bytes()[from..]
            .iter()
            .take_while(|unit| unit.is_ascii_alphanumeric() || matches!(unit, b'_' | b'-'))
            .count()
    };
    let mut start = 0;
    while start < text.len() {
        let first = run(start);
        let dot = start + first;
        if first >= STRUCTURED_PART_LENGTH && text.as_bytes().get(dot) == Some(&b'.') {
            let second = run(dot + 1);
            if second >= STRUCTURED_PART_LENGTH {
                return Some(&text[start..dot + 1 + second]);
            }
        }
        start = dot + 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::normalize_api_key_for_header;
    use serde_json::Value;

    const RECORD: &str = include_str!("../../../../../lanes/t26/group_j_probe.out");

    #[test]
    fn a_pasted_key_becomes_the_key_of_the_original() {
        let mut count = 0;
        for line in RECORD.lines() {
            let row: Value = serde_json::from_str(line).expect("a row is JSON");
            if row["kind"] != "api-key" {
                continue;
            }
            count += 1;
            let value = row["value"].as_str().expect("a value");
            let equal = row["answer"] == normalize_api_key_for_header(value).as_str();
            assert!(equal, "api-key row {count} differs");
        }
        assert_eq!(count, 30);
    }
}
