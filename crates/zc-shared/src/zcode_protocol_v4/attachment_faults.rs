//! Port of `packages/shared/src/zcode-protocol-v4/attachment-faults.ts`: the structured error
//! codes of attachment reads and probes (the classification basis of share preflight and
//! publishing).
//!
//! Share preflight once told "attachment missing / not authorized / other" apart with a regular
//! expression over `error.message`. As soon as the RPC layer wraps, localizes or replaces the
//! message (for example a schema validation failure throws a ZodError), the classification
//! breaks and turns a deterministic problem into a deferred one. The repository rule (AGENTS.md
//! "do not make flow decisions on error text") demands stable error codes, and this module is
//! the single source of that contract.
//!
//! Transport path: the `Error` the CLI throws carries a `code` field, `toProtocolError` passes a
//! string code through to the JSON-RPC `error.data.code`, and the client reads it back with
//! [`read_zcode_attachment_fault_code`].
//!
//! Differences from the TypeScript:
//! - `ZCodeAttachmentFaultCode` (the union of the string values) is an enum; the `as const`
//!   object `ZCODE_ATTACHMENT_FAULT_CODES` is a constant of the struct
//!   [`ZCodeAttachmentFaultCodes`] with snake_case fields holding those enum values.
//! - `readZCodeAttachmentFaultCode(error: unknown)` reads the JSON form of an error: an object
//!   with `code`, `data.code` and `message`. A JSON object has no `instanceof Error`, so an
//!   object with a string `message` takes the place of an `Error` instance for the last
//!   fallback; the in-process error class has the typed `code` field and needs no reading.
//! - The error class is the struct [`ZCodeAttachmentFaultError`] (`std::error::Error`).

use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A stable attachment fault code (`ZCodeAttachmentFaultCode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ZCodeAttachmentFaultCode {
    /// The host does not implement the stat capability.
    #[serde(rename = "fault.attachment.statUnsupported")]
    StatUnsupported,
    /// The host does not implement the read capability.
    #[serde(rename = "fault.attachment.readUnsupported")]
    ReadUnsupported,
    /// The path the ref points to exists but is not a regular file.
    #[serde(rename = "fault.attachment.statNotFile")]
    StatNotFile,
    /// The target row/ref of a share stat is not in the projection of the current session, so
    /// authorization is refused.
    #[serde(rename = "fault.attachment.shareStatNotAuthorized")]
    ShareStatNotAuthorized,
    /// The target row/ref of a share read is not in the projection of the current session, so
    /// authorization is refused.
    #[serde(rename = "fault.attachment.shareReadNotAuthorized")]
    ShareReadNotAuthorized,
    /// The connection of the share stat is not trusted.
    #[serde(rename = "fault.attachment.shareStatConnectionUntrusted")]
    ShareStatConnectionUntrusted,
    /// The connection of the share read is not trusted.
    #[serde(rename = "fault.attachment.shareReadConnectionUntrusted")]
    ShareReadConnectionUntrusted,
    /// The attachment has disappeared from disk (ENOENT and other deterministic absence).
    #[serde(rename = "fault.attachment.shareStatNotFound")]
    ShareStatNotFound,
    /// The real size of the attachment exceeds what the stat protocol can express.
    #[serde(rename = "fault.attachment.shareStatTooLarge")]
    ShareStatTooLarge,
    /// The byte count of the attachment exceeds the preview/read channel limit and cannot be
    /// carried.
    #[serde(rename = "fault.attachment.previewTooLarge")]
    PreviewTooLarge,
    /// The read result is not a previewable media type.
    #[serde(rename = "fault.attachment.previewNotMedia")]
    PreviewNotMedia,
}

impl ZCodeAttachmentFaultCode {
    /// Every code, in declaration order (`Object.values(ZCODE_ATTACHMENT_FAULT_CODES)`).
    pub const ALL: [ZCodeAttachmentFaultCode; 11] = [
        ZCodeAttachmentFaultCode::StatUnsupported,
        ZCodeAttachmentFaultCode::ReadUnsupported,
        ZCodeAttachmentFaultCode::StatNotFile,
        ZCodeAttachmentFaultCode::ShareStatNotAuthorized,
        ZCodeAttachmentFaultCode::ShareReadNotAuthorized,
        ZCodeAttachmentFaultCode::ShareStatConnectionUntrusted,
        ZCodeAttachmentFaultCode::ShareReadConnectionUntrusted,
        ZCodeAttachmentFaultCode::ShareStatNotFound,
        ZCodeAttachmentFaultCode::ShareStatTooLarge,
        ZCodeAttachmentFaultCode::PreviewTooLarge,
        ZCodeAttachmentFaultCode::PreviewNotMedia,
    ];

    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            ZCodeAttachmentFaultCode::StatUnsupported => "fault.attachment.statUnsupported",
            ZCodeAttachmentFaultCode::ReadUnsupported => "fault.attachment.readUnsupported",
            ZCodeAttachmentFaultCode::StatNotFile => "fault.attachment.statNotFile",
            ZCodeAttachmentFaultCode::ShareStatNotAuthorized => {
                "fault.attachment.shareStatNotAuthorized"
            }
            ZCodeAttachmentFaultCode::ShareReadNotAuthorized => {
                "fault.attachment.shareReadNotAuthorized"
            }
            ZCodeAttachmentFaultCode::ShareStatConnectionUntrusted => {
                "fault.attachment.shareStatConnectionUntrusted"
            }
            ZCodeAttachmentFaultCode::ShareReadConnectionUntrusted => {
                "fault.attachment.shareReadConnectionUntrusted"
            }
            ZCodeAttachmentFaultCode::ShareStatNotFound => "fault.attachment.shareStatNotFound",
            ZCodeAttachmentFaultCode::ShareStatTooLarge => "fault.attachment.shareStatTooLarge",
            ZCodeAttachmentFaultCode::PreviewTooLarge => "fault.attachment.previewTooLarge",
            ZCodeAttachmentFaultCode::PreviewNotMedia => "fault.attachment.previewNotMedia",
        }
    }

    /// The code whose wire value is `value`.
    pub fn from_wire(value: &str) -> Option<ZCodeAttachmentFaultCode> {
        ZCodeAttachmentFaultCode::ALL
            .into_iter()
            .find(|code| code.as_str() == value)
    }
}

/// The `as const` object of the fault codes (`ZCODE_ATTACHMENT_FAULT_CODES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZCodeAttachmentFaultCodes {
    /// The host does not implement the stat capability.
    pub stat_unsupported: ZCodeAttachmentFaultCode,
    /// The host does not implement the read capability.
    pub read_unsupported: ZCodeAttachmentFaultCode,
    /// The path the ref points to exists but is not a regular file.
    pub stat_not_file: ZCodeAttachmentFaultCode,
    /// The target of a share stat is not in the current session projection.
    pub share_stat_not_authorized: ZCodeAttachmentFaultCode,
    /// The target of a share read is not in the current session projection.
    pub share_read_not_authorized: ZCodeAttachmentFaultCode,
    /// The connection of the share stat is not trusted.
    pub share_stat_connection_untrusted: ZCodeAttachmentFaultCode,
    /// The connection of the share read is not trusted.
    pub share_read_connection_untrusted: ZCodeAttachmentFaultCode,
    /// The attachment has disappeared from disk.
    pub share_stat_not_found: ZCodeAttachmentFaultCode,
    /// The real size exceeds what the stat protocol can express.
    pub share_stat_too_large: ZCodeAttachmentFaultCode,
    /// The byte count exceeds the preview/read channel limit.
    pub preview_too_large: ZCodeAttachmentFaultCode,
    /// The read result is not a previewable media type.
    pub preview_not_media: ZCodeAttachmentFaultCode,
}

/// The fault codes by name.
pub const ZCODE_ATTACHMENT_FAULT_CODES: ZCodeAttachmentFaultCodes = ZCodeAttachmentFaultCodes {
    stat_unsupported: ZCodeAttachmentFaultCode::StatUnsupported,
    read_unsupported: ZCodeAttachmentFaultCode::ReadUnsupported,
    stat_not_file: ZCodeAttachmentFaultCode::StatNotFile,
    share_stat_not_authorized: ZCodeAttachmentFaultCode::ShareStatNotAuthorized,
    share_read_not_authorized: ZCodeAttachmentFaultCode::ShareReadNotAuthorized,
    share_stat_connection_untrusted: ZCodeAttachmentFaultCode::ShareStatConnectionUntrusted,
    share_read_connection_untrusted: ZCodeAttachmentFaultCode::ShareReadConnectionUntrusted,
    share_stat_not_found: ZCodeAttachmentFaultCode::ShareStatNotFound,
    share_stat_too_large: ZCodeAttachmentFaultCode::ShareStatTooLarge,
    preview_too_large: ZCodeAttachmentFaultCode::PreviewTooLarge,
    preview_not_media: ZCodeAttachmentFaultCode::PreviewNotMedia,
};

/// Whether `value` is a string naming a known fault code.
pub fn is_zcode_attachment_fault_code(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|text| ZCodeAttachmentFaultCode::from_wire(text).is_some())
}

/// The options of [`ZCodeAttachmentFaultError::new`].
#[derive(Debug, Clone, Default)]
pub struct ZCodeAttachmentFaultErrorOptions {
    /// The error this one wraps.
    pub cause: Option<Arc<dyn std::error::Error + Send + Sync>>,
    /// The message; the fault code itself when absent.
    pub message: Option<String>,
}

/// An attachment error with a stable error code. `code` is a string, and `toProtocolError`
/// puts it into the JSON-RPC `error.data.code`, so both the same process and other processes
/// can classify by it.
#[derive(Debug, Clone)]
pub struct ZCodeAttachmentFaultError {
    /// The stable fault code.
    pub code: ZCodeAttachmentFaultCode,
    /// The wrapped error.
    pub cause: Option<Arc<dyn std::error::Error + Send + Sync>>,
    message: String,
}

impl ZCodeAttachmentFaultError {
    /// The class name (`this.name`).
    pub const NAME: &'static str = "ZCodeAttachmentFaultError";

    /// A fault error. The message defaults to the fault code itself, so a text match of an old
    /// client still hits.
    pub fn new(code: ZCodeAttachmentFaultCode, options: ZCodeAttachmentFaultErrorOptions) -> Self {
        ZCodeAttachmentFaultError {
            code,
            cause: options.cause,
            message: options.message.unwrap_or_else(|| code.as_str().to_owned()),
        }
    }

    /// The message of the error.
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for ZCodeAttachmentFaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ZCodeAttachmentFaultError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.cause {
            Some(cause) => Some(cause.as_ref()),
            None => None,
        }
    }
}

/// Reads the attachment fault code out of any error (its JSON form):
/// - an error object that carries `code` (the error thrown in the same process);
/// - the `data.code` carried back over JSON-RPC (`error.data.code`);
/// - the compatibility fallback for an old CLI that has only the message text: it hits only
///   when the message is **exactly equal** to a fault code, with no fuzzy match, so wrapped
///   arbitrary text is never mistaken for a deterministic classification.
///
/// The desktop may be connected to an old zcode-cli that has no structured code yet.
pub fn read_zcode_attachment_fault_code(error: &Value) -> Option<ZCodeAttachmentFaultCode> {
    let candidate = error.as_object()?;
    if let Some(code) = candidate
        .get("code")
        .and_then(Value::as_str)
        .and_then(ZCodeAttachmentFaultCode::from_wire)
    {
        return Some(code);
    }
    if let Some(data) = candidate.get("data").and_then(Value::as_object)
        && let Some(code) = data
            .get("code")
            .and_then(Value::as_str)
            .and_then(ZCodeAttachmentFaultCode::from_wire)
    {
        return Some(code);
    }
    candidate
        .get("message")
        .and_then(Value::as_str)
        .and_then(ZCodeAttachmentFaultCode::from_wire)
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use serde_json::json;

    use super::*;

    #[test]
    fn the_constant_object_and_the_enum_list_the_same_codes() {
        let c = ZCODE_ATTACHMENT_FAULT_CODES;
        let listed = [
            c.stat_unsupported,
            c.read_unsupported,
            c.stat_not_file,
            c.share_stat_not_authorized,
            c.share_read_not_authorized,
            c.share_stat_connection_untrusted,
            c.share_read_connection_untrusted,
            c.share_stat_not_found,
            c.share_stat_too_large,
            c.preview_too_large,
            c.preview_not_media,
        ];
        assert_eq!(listed, ZCodeAttachmentFaultCode::ALL);
        for code in ZCodeAttachmentFaultCode::ALL {
            let wire = json!(code.as_str());
            assert!(code.as_str().starts_with("fault.attachment."));
            assert!(is_zcode_attachment_fault_code(&wire));
            assert_eq!(serde_json::to_value(code).expect("serializes"), wire);
            let back: ZCodeAttachmentFaultCode = serde_json::from_value(wire).expect("reads");
            assert_eq!(back, code);
        }
        assert!(!is_zcode_attachment_fault_code(&json!(
            "fault.attachment.unknown"
        )));
        assert!(!is_zcode_attachment_fault_code(&json!(3)));
        assert!(!is_zcode_attachment_fault_code(&Value::Null));
    }

    #[test]
    fn reads_the_code_from_the_error_object_the_rpc_data_or_the_exact_message() {
        let code = "fault.attachment.statNotFile";
        let expected = Some(ZCodeAttachmentFaultCode::StatNotFile);
        assert_eq!(
            read_zcode_attachment_fault_code(&json!({"code": code})),
            expected
        );
        assert_eq!(
            read_zcode_attachment_fault_code(&json!({"code": "EIO", "data": {"code": code}})),
            expected
        );
        assert_eq!(
            read_zcode_attachment_fault_code(&json!({"message": code})),
            expected
        );
        // The message must be exactly a code, never a wrapped text.
        assert_eq!(
            read_zcode_attachment_fault_code(&json!({"message": format!("failed: {code}")})),
            None
        );
        assert_eq!(
            read_zcode_attachment_fault_code(&json!({"data": {"code": 5}})),
            None
        );
        for value in [
            Value::Null,
            json!(0),
            json!(""),
            json!("fault.attachment.statNotFile"),
        ] {
            assert_eq!(read_zcode_attachment_fault_code(&value), None, "{value}");
        }
    }

    #[test]
    fn the_error_message_defaults_to_the_code_and_keeps_its_cause() {
        let plain = ZCodeAttachmentFaultError::new(
            ZCodeAttachmentFaultCode::PreviewTooLarge,
            ZCodeAttachmentFaultErrorOptions::default(),
        );
        assert_eq!(plain.to_string(), "fault.attachment.previewTooLarge");
        assert_eq!(plain.message(), "fault.attachment.previewTooLarge");
        assert!(plain.source().is_none());
        assert_eq!(ZCodeAttachmentFaultError::NAME, "ZCodeAttachmentFaultError");

        let cause: Arc<dyn Error + Send + Sync> = Arc::new(ZCodeAttachmentFaultError::new(
            ZCodeAttachmentFaultCode::StatUnsupported,
            ZCodeAttachmentFaultErrorOptions::default(),
        ));
        let wrapped = ZCodeAttachmentFaultError::new(
            ZCodeAttachmentFaultCode::ShareStatNotFound,
            ZCodeAttachmentFaultErrorOptions {
                cause: Some(cause),
                message: Some("gone".to_owned()),
            },
        );
        assert_eq!(wrapped.to_string(), "gone");
        assert_eq!(wrapped.code, ZCodeAttachmentFaultCode::ShareStatNotFound);
        assert_eq!(
            wrapped.source().map(ToString::to_string).as_deref(),
            Some("fault.attachment.statUnsupported")
        );
    }
}
