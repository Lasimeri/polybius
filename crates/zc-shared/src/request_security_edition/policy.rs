//! Port of `packages/shared/src/request-security-edition/policy.ts`: the request security policy
//! of this edition. It has no request security: no header is sensitive and no response body is a
//! security failure.
//!
//! Differences from the TypeScript:
//! - `requestSecuritySensitiveHeaders` is a `readonly string[]` constant; here it is a function
//!   returning a static slice (the name is lower case because `index.rs` re-exports it that way).

use serde_json::Value;

/// The headers that carry request security material. Empty in this edition.
pub fn request_security_sensitive_headers() -> &'static [&'static str] {
    &[]
}

/// Whether a response body and its error codes describe a request security failure. Never in
/// this edition.
pub fn is_request_security_failure(_body: &Value, _codes: &[Option<&str>]) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn this_edition_has_no_request_security() {
        assert!(request_security_sensitive_headers().is_empty());
        let codes = [Some("auth"), None];
        assert!(!is_request_security_failure(
            &json!({"code": "auth"}),
            &codes
        ));
        assert!(!is_request_security_failure(&Value::Null, &[]));
    }
}
