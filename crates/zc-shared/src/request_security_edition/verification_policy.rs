//! Port of `packages/shared/src/request-security-edition/verification-policy.ts`: the request
//! verification policy of this edition. It has no request verification: no configuration, no
//! proof headers, no verification message.
//!
//! Differences from the TypeScript:
//! - `RequestVerificationProof` and `RequestVerificationClientConfig` are `Record<never, never>`
//!   (an object with no known key); here they are the key-order-preserving JSON object
//!   `serde_json::Map<String, Value>`, as is `RequestVerificationConfig`.
//! - Header records (`Record<string, string>`) are `Map<String, Value>` as well (lane o5 rule
//!   for records of strings); `withoutRequestVerificationHeaders` copies them like `{ ...headers }`.
//! - The camelCase constants are upper case: `requestVerificationReasons` is
//!   [`REQUEST_VERIFICATION_REASONS`], `requestVerificationTimeoutMessage` is
//!   [`REQUEST_VERIFICATION_TIMEOUT_MESSAGE`] and `requestVerificationInteractionAvailable` is
//!   [`REQUEST_VERIFICATION_INTERACTION_AVAILABLE`].

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The verification configuration. Always absent in this edition.
pub type RequestVerificationConfig = Map<String, Value>;

/// The verification proof (`Record<never, never>`).
pub type RequestVerificationProof = Map<String, Value>;

/// The client configuration the verification configuration is read from (`Record<never, never>`).
pub type RequestVerificationClientConfig = Map<String, Value>;

/// Why a request needs verification (`RequestVerificationReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RequestVerificationReason {
    /// `"model-request"`
    #[serde(rename = "model-request")]
    ModelRequest,
}

impl RequestVerificationReason {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            RequestVerificationReason::ModelRequest => "model-request",
        }
    }
}

/// Every verification reason (`requestVerificationReasons`).
pub const REQUEST_VERIFICATION_REASONS: [RequestVerificationReason; 1] =
    [RequestVerificationReason::ModelRequest];

/// The message shown when the provider runtime headers request times out.
pub const REQUEST_VERIFICATION_TIMEOUT_MESSAGE: &str =
    "Provider runtime headers request timed out. Please send your message again.";

/// The error code of a request that needs a verification this edition cannot provide.
pub const REQUEST_VERIFICATION_REQUIRED: &str = "request_verification_unavailable";

/// Reads the verification configuration from the client configuration. Always `None` in this
/// edition.
pub fn read_request_verification_config(
    _configs: Option<&RequestVerificationClientConfig>,
) -> Option<RequestVerificationConfig> {
    None
}

/// The headers that claim a verification proof. None in this edition.
pub fn request_verification_claim_headers(_proof: &RequestVerificationProof) -> Map<String, Value> {
    Map::new()
}

/// A copy of `headers` without the verification headers (this edition has none to remove).
pub fn without_request_verification_headers(
    headers: Option<&Map<String, Value>>,
) -> Map<String, Value> {
    headers.cloned().unwrap_or_default()
}

/// The verification headers `headers` may keep. None in this edition.
pub fn allow_request_verification_headers(_headers: &Map<String, Value>) -> Map<String, Value> {
    Map::new()
}

/// Whether an access with this `mode` needs verification. Never in this edition.
pub fn requires_request_verification(_mode: Option<&str>) -> bool {
    false
}

/// Whether `message` is a verification message. Never in this edition.
pub fn is_request_verification_message(_message: &str) -> bool {
    false
}

/// A summary of the verification headers for logs. Empty in this edition.
pub fn summarize_request_verification_headers(_headers: &Map<String, Value>) -> Map<String, Value> {
    Map::new()
}

/// The diagnostics of a verification attempt. Empty in this edition.
pub fn request_verification_diagnostics(_input: &Map<String, Value>) -> Map<String, Value> {
    Map::new()
}

/// Whether the verification can be completed interactively. Never in this edition.
pub const REQUEST_VERIFICATION_INTERACTION_AVAILABLE: bool = false;

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reasons_round_trip_as_their_wire_value() {
        for reason in REQUEST_VERIFICATION_REASONS {
            let value = serde_json::to_value(reason).expect("serializes");
            assert_eq!(value, json!(reason.as_str()));
            let back: RequestVerificationReason = serde_json::from_value(value).expect("reads");
            assert_eq!(back, reason);
        }
        assert_eq!(
            REQUEST_VERIFICATION_REASONS.map(RequestVerificationReason::as_str),
            ["model-request"]
        );
    }

    #[test]
    fn this_edition_verifies_nothing() {
        let headers = json!({"x-a": "1", "x-b": "2"});
        let headers = headers.as_object().expect("object").clone();
        assert_eq!(read_request_verification_config(Some(&Map::new())), None);
        assert_eq!(read_request_verification_config(None), None);
        assert!(request_verification_claim_headers(&Map::new()).is_empty());
        assert_eq!(
            without_request_verification_headers(Some(&headers)),
            headers
        );
        assert!(without_request_verification_headers(None).is_empty());
        assert!(allow_request_verification_headers(&headers).is_empty());
        assert!(!requires_request_verification(Some("account")));
        assert!(!requires_request_verification(None));
        assert!(!is_request_verification_message(
            REQUEST_VERIFICATION_TIMEOUT_MESSAGE
        ));
        assert!(summarize_request_verification_headers(&headers).is_empty());
        assert!(request_verification_diagnostics(&headers).is_empty());
        const _: () = assert!(!REQUEST_VERIFICATION_INTERACTION_AVAILABLE);
        assert_eq!(
            REQUEST_VERIFICATION_REQUIRED,
            "request_verification_unavailable"
        );
    }
}
