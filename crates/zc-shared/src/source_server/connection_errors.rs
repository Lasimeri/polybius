//! Port of `packages/shared/src/source-server/connectionErrors.ts`: the normalization of remote
//! connection errors to public error codes.
//!
//! An `unknown` error is its JSON form (`message`, `code`, `name`, `retryable`, `errors`,
//! `cause`, `error`). JSON cannot be cyclic, so the `seen` set of the TypeScript becomes a depth
//! limit (an unreasonably deep chain reads as unknown).

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::number::is_js_whitespace;
use zc_regex::JsRegex;

use super::connection_log::sanitize_remote_connection_log;
use super::error_codes::{PublicZCodeErrorCode, is_public_zcode_error_code};

/// A normalized remote connection failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteConnectionFailure {
    /// The public error code.
    pub code: PublicZCodeErrorCode,
    /// The sanitized message.
    pub message: String,
    /// Whether retrying may help.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retryable: Option<bool>,
}

fn system_code(code: &str) -> Option<PublicZCodeErrorCode> {
    use PublicZCodeErrorCode as C;
    Some(match code {
        "ECONNREFUSED" | "EHOSTUNREACH" | "ENETUNREACH" => C::RemoteHostUnreachable,
        // Bug cause: automatic recovery after an online disconnect threw ECONNRESET through the
        // lazy connection probe; without it in the table the probe's phase fallback rewrote it
        // to remote-preflight-failed, and the UI wrongly reported "the device environment does
        // not meet the install requirements".
        "ECONNRESET" => C::RemoteHostUnreachable,
        "ETIMEDOUT" => C::RemoteConnectionTimeout,
        "ENOTFOUND" | "EAI_AGAIN" => C::RemoteHostNotFound,
        "ENOSPC" => C::RemoteSpaceInsufficient,
        "EACCES" | "EPERM" => C::RemotePermissionDenied,
        "ABORT_ERR" => C::RemoteConnectionCanceled,
        "ERR_SSH_HOST_KEY_MISMATCH" => C::RemoteHostKeyChanged,
        _ => return None,
    })
}

fn phase_code(phase: &str) -> Option<PublicZCodeErrorCode> {
    use PublicZCodeErrorCode as C;
    Some(match phase {
        "download" => C::RemoteDownloadFailed,
        "upload" => C::RemoteUploadFailed,
        "preflight" => C::RemotePreflightFailed,
        "extract" | "verify-archive" | "verify" | "restart" | "install" => C::RemoteInstallFailed,
        _ => return None,
    })
}

fn is_phase_code(code: PublicZCodeErrorCode) -> bool {
    matches!(
        code,
        PublicZCodeErrorCode::RemoteDownloadFailed
            | PublicZCodeErrorCode::RemoteUploadFailed
            | PublicZCodeErrorCode::RemotePreflightFailed
            | PublicZCodeErrorCode::RemoteInstallFailed
    )
}

fn regex(pattern: &str, flags: &str) -> JsRegex {
    JsRegex::new(pattern, flags).expect("the connection error patterns are valid")
}

static AUTHENTICATION: LazyLock<JsRegex> = LazyLock::new(|| {
    regex(
        r"all configured authentication methods failed|authentication failed|SSH\s*认证失败",
        "iu",
    )
});
static UNREACHABLE: LazyLock<JsRegex> = LazyLock::new(|| {
    regex(
        r"\b(?:ECONNREFUSED|EHOSTUNREACH|ENETUNREACH|ECONNRESET)\b|connection refused|no route to host",
        "i",
    )
});
static TIMEOUT: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r"\bETIMEDOUT\b|timed? out|timeout", "i"));
static NOT_FOUND: LazyLock<JsRegex> = LazyLock::new(|| {
    regex(
        r"\b(?:ENOTFOUND|EAI_AGAIN)\b|could not resolve hostname",
        "i",
    )
});
static NO_SPACE: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r"no space left on device|\bENOSPC\b", "i"));
static PERMISSION: LazyLock<JsRegex> =
    LazyLock::new(|| regex("permission denied|read-only file system", "i"));
static HOST_KEY: LazyLock<JsRegex> = LazyLock::new(|| {
    regex(
        "REMOTE HOST IDENTIFICATION HAS CHANGED|host key verification failed",
        "i",
    )
});

/// The deepest cause chain that is followed.
const MAX_DEPTH: usize = 64;

fn parse_code(text: &str) -> Option<PublicZCodeErrorCode> {
    serde_json::from_value(Value::String(text.to_owned())).ok()
}

fn sanitize(message: &str) -> String {
    sanitize_remote_connection_log(message, &[])
}

fn unknown_failure() -> RemoteConnectionFailure {
    RemoteConnectionFailure {
        code: PublicZCodeErrorCode::RemoteConnectionUnknown,
        message: "Remote connection failed".to_owned(),
        retryable: None,
    }
}

fn visit(
    value: &Value,
    apply_phase_fallback: bool,
    phase: Option<&str>,
    depth: usize,
) -> RemoteConnectionFailure {
    if depth > MAX_DEPTH {
        return unknown_failure();
    }
    let record = value.as_object();
    let message = match (record.and_then(|record| record.get("message")), value) {
        (Some(Value::String(message)), _) => message.trim_matches(is_js_whitespace).to_owned(),
        (_, Value::String(text)) if record.is_none() => {
            text.trim_matches(is_js_whitespace).to_owned()
        }
        _ => String::new(),
    };
    let raw_code = record
        .and_then(|record| record.get("code"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let explicit_code = if is_public_zcode_error_code(&Value::String(raw_code.to_owned())) {
        parse_code(raw_code)
    } else {
        None
    };
    let retryable = record
        .and_then(|record| record.get("retryable"))
        .and_then(Value::as_bool);
    let sanitized = sanitize(&message);
    let message_or_default = || {
        if sanitized.is_empty() {
            "Remote connection failed".to_owned()
        } else {
            sanitized.clone()
        }
    };
    // A domain reason the adapter already confirmed wins over text guesses from the cause; a
    // phase wrapper still looks for a more specific inner reason.
    if let Some(code) = explicit_code
        && code != PublicZCodeErrorCode::RemoteConnectionUnknown
        && !is_phase_code(code)
    {
        return RemoteConnectionFailure {
            code,
            message: message_or_default(),
            retryable,
        };
    }
    let mut children: Vec<&Value> = Vec::new();
    if let Some(errors) = record
        .and_then(|record| record.get("errors"))
        .and_then(Value::as_array)
    {
        children.extend(errors);
    }
    for key in ["cause", "error"] {
        if let Some(child) = record.and_then(|record| record.get(key)) {
            children.push(child);
        }
    }
    for child in children {
        let nested = visit(child, false, phase, depth + 1);
        if nested.code != PublicZCodeErrorCode::RemoteConnectionUnknown {
            return RemoteConnectionFailure {
                message: if sanitized.is_empty() {
                    nested.message.clone()
                } else {
                    sanitized.clone()
                },
                ..nested
            };
        }
    }
    let mut code = explicit_code.or_else(|| system_code(raw_code));
    if code.is_none()
        && record
            .and_then(|record| record.get("name"))
            .and_then(Value::as_str)
            == Some("AbortError")
    {
        code = Some(PublicZCodeErrorCode::RemoteConnectionCanceled);
    }
    let guesses: [(&LazyLock<JsRegex>, PublicZCodeErrorCode); 7] = [
        (
            &AUTHENTICATION,
            PublicZCodeErrorCode::RemoteAuthenticationFailed,
        ),
        (&UNREACHABLE, PublicZCodeErrorCode::RemoteHostUnreachable),
        (&TIMEOUT, PublicZCodeErrorCode::RemoteConnectionTimeout),
        (&NOT_FOUND, PublicZCodeErrorCode::RemoteHostNotFound),
        (&NO_SPACE, PublicZCodeErrorCode::RemoteSpaceInsufficient),
        (&PERMISSION, PublicZCodeErrorCode::RemotePermissionDenied),
        // Only SSH's explicit key verification failure counts; an ordinary handshake /
        // authentication failure is never taken for an identity change.
        (&HOST_KEY, PublicZCodeErrorCode::RemoteHostKeyChanged),
    ];
    for (pattern, guess) in guesses {
        if code.is_none() && pattern.is_match(&message) {
            code = Some(guess);
        }
    }
    let fallback = if !message.is_empty() && apply_phase_fallback {
        phase.and_then(phase_code)
    } else {
        None
    };
    RemoteConnectionFailure {
        code: code
            .or(fallback)
            .unwrap_or(PublicZCodeErrorCode::RemoteConnectionUnknown),
        message: message_or_default(),
        retryable,
    }
}

/// An empty AggregateError once produced an empty response that the main schema dropped, and
/// the UI waited forever; every error now normalizes to a code and a message.
pub fn normalize_remote_connection_error(
    error: &Value,
    phase: Option<&str>,
) -> RemoteConnectionFailure {
    // An unrecognized inner cause is no phase failure fact and must not override a domain code
    // the outer error already confirmed (such as authentication).
    visit(error, true, phase, 0)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn code(error: Value, phase: Option<&str>) -> PublicZCodeErrorCode {
        normalize_remote_connection_error(&error, phase).code
    }

    #[test]
    fn classifies_codes_messages_and_causes() {
        use PublicZCodeErrorCode as C;
        let cases = [
            (
                json!({"code": "ECONNRESET", "message": "socket hang up"}),
                None,
                C::RemoteHostUnreachable,
            ),
            (
                json!({"message": "All configured authentication methods failed"}),
                Some("upload"),
                C::RemoteAuthenticationFailed,
            ),
            (
                json!({"message": "wrapper", "cause": {"code": "ENOTFOUND"}}),
                Some("download"),
                C::RemoteHostNotFound,
            ),
            (
                json!({"message": "boom"}),
                Some("download"),
                C::RemoteDownloadFailed,
            ),
            (
                json!({"message": "boom"}),
                Some("unknown-phase"),
                C::RemoteConnectionUnknown,
            ),
            (
                json!({"errors": []}),
                Some("download"),
                C::RemoteConnectionUnknown,
            ),
            (
                json!({"name": "AbortError"}),
                None,
                C::RemoteConnectionCanceled,
            ),
            (
                json!({"code": "remote-install-failed", "message": "x",
                "cause": {"message": "Permission denied"}}),
                None,
                C::RemotePermissionDenied,
            ),
            (
                json!({"code": "remote-host-key-changed", "message": "x"}),
                None,
                C::RemoteHostKeyChanged,
            ),
            (
                json!("Host key verification failed."),
                None,
                C::RemoteHostKeyChanged,
            ),
            (
                json!({"message": "connect ETIMEDOUT 10.0.0.1:22"}),
                None,
                C::RemoteConnectionTimeout,
            ),
        ];
        for (error, phase, expected) in cases {
            assert_eq!(code(error.clone(), phase), expected, "{error}");
        }
    }

    #[test]
    fn keeps_the_outer_message_and_retryable_flag() {
        let failure = normalize_remote_connection_error(
            &json!({"message": "outer", "retryable": true, "cause": {"code": "ENOSPC",
                "message": "inner"}}),
            None,
        );
        assert_eq!(failure.code, PublicZCodeErrorCode::RemoteSpaceInsufficient);
        assert_eq!(failure.message, "outer");
        assert_eq!(failure.retryable, None);
        let empty = normalize_remote_connection_error(&json!({}), Some("install"));
        assert_eq!(empty.message, "Remote connection failed");
        assert_eq!(empty.code, PublicZCodeErrorCode::RemoteConnectionUnknown);
        let explicit = normalize_remote_connection_error(
            &json!({"code": "remote-permission-denied", "retryable": false}),
            None,
        );
        assert_eq!(explicit.retryable, Some(false));
    }
}
