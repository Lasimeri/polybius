//! Port of `packages/shared/src/wslUserValidation.ts`: validation of a WSL user name.

use zc_json::number::is_js_whitespace;
use zc_schema::{Schema, string};

/// The longest WSL user name, in UTF-16 code units.
pub const WSL_USER_MAX_LENGTH: usize = 64;

/// True when `value`, trimmed, is a usable WSL user name: not empty, at most
/// [`WSL_USER_MAX_LENGTH`] UTF-16 units, no control character, no `:`, `/` or `\`.
pub fn is_valid_wsl_user(value: &str) -> bool {
    let user = value.trim_matches(is_js_whitespace);
    let length = zc_json::utf16::len(user);
    length > 0
        && length <= WSL_USER_MAX_LENGTH
        && !contains_control_character(user)
        && !user.contains(':')
        && !user.contains('/')
        && !user.contains('\\')
}

fn contains_control_character(value: &str) -> bool {
    value.chars().any(|char| {
        let code_point = u32::from(char);
        code_point < 32 || code_point == 127
    })
}

/// A WSL user setting: empty (no user) or a valid user name, trimmed.
pub fn wsl_user_schema() -> Schema {
    string().trim().max(WSL_USER_MAX_LENGTH).refine(
        |value| {
            let value = value.as_str().unwrap_or_default();
            value.is_empty() || is_valid_wsl_user(value)
        },
        "Invalid WSL user",
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn validates_user_names() {
        let cases = [
            ("ubuntu", true),
            ("  dev  ", true),
            ("", false),
            ("   ", false),
            ("a:b", false),
            ("a/b", false),
            ("a\\b", false),
            ("a\u{7f}b", false),
            ("a\tb", false),
            ("\u{feff}user\u{feff}", true),
        ];
        for (value, valid) in cases {
            assert_eq!(is_valid_wsl_user(value), valid, "{value:?}");
        }
        assert!(is_valid_wsl_user(&"u".repeat(64)));
        assert!(!is_valid_wsl_user(&"u".repeat(65)));
    }

    #[test]
    fn schema_trims_allows_empty_and_reports_the_message() {
        let schema = wsl_user_schema();
        assert_eq!(schema.parse(&json!(" dev ")).expect("valid"), json!("dev"));
        assert_eq!(schema.parse(&json!("  ")).expect("empty"), json!(""));
        let error = schema.parse(&json!("a:b")).expect_err("colon");
        assert_eq!(error.issues[0].message, "Invalid WSL user");
        assert!(schema.parse(&json!("u".repeat(65))).is_err());
    }
}
