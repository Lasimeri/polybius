//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/tool-artifact-store.port.ts`: the
//! storage boundary of large tool results.
//!
//! Optional methods follow lane o4's rule: a default body returning
//! `PortError::Unsupported { method }`, and [`ToolArtifactStorePort::implements`] tells a caller
//! beforehand which of them an implementation provides (the TypeScript `typeof` probe).
//! `createdAt: Date` is epoch milliseconds, an ISO string in JSON.

use serde::{Deserialize, Serialize};
use zc_rt::CancelToken;

use super::session_port::PortError;
use super::shared::{SessionId, ToolCallId, TurnId};
use crate::tracing::tracer::TraceContext;

/// `"session" | "project" | "temporary"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolArtifactRetention {
    /// `"session"`
    #[serde(rename = "session")]
    Session,
    /// `"project"`
    #[serde(rename = "project")]
    Project,
    /// `"temporary"`
    #[serde(rename = "temporary")]
    Temporary,
}

/// A text tool result to store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolArtifactWriteRequest {
    pub session_id: SessionId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    pub tool_call_id: ToolCallId,
    pub tool_name: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention: Option<ToolArtifactRetention>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// A binary tool result to store.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolBinaryArtifactWriteRequest {
    pub session_id: SessionId,
    pub turn_id: Option<TurnId>,
    pub tool_call_id: ToolCallId,
    pub tool_name: String,
    pub content: Vec<u8>,
    pub content_type: String,
    pub extension: Option<String>,
    pub retention: Option<ToolArtifactRetention>,
    pub trace: Option<TraceContext>,
}

/// Where a stored result went.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolArtifactWriteResult {
    pub id: String,
    pub uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub bytes: i64,
    pub content_type: String,
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub created_at: i64,
}

/// A stored result to read back.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolArtifactReadRequest {
    pub uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// A stored result read back as text.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolArtifactReadResult {
    pub uri: String,
    pub content: String,
    pub content_type: String,
    pub bytes: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Binary read-back: the **raw bytes**, without any text or base64 encoding.
///
/// [`ToolArtifactStorePort::read_tool_result_artifact`] treats "infer the contentType from the
/// file name once more: text as utf8, everything else as base64" as the inverse of the write
/// encoding, and the inference table only knows txt/md/png/jpg/gif/webp/pdf/bin: `.xlsx`,
/// `.docx` and `.pptx` fall to the default `application/json` and are decoded as utf8, so an
/// office file is corrupted on read-back, beyond repair. The consumers of bytes (v4 chunked
/// queries, viewers) need the bytes themselves; the encoding is for model-facing text; the two
/// are two methods. `content_type` is still inferred from the file name, only as a fallback for
/// callers without a better source (dwf uses the one its journal recorded).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolBinaryArtifactReadResult {
    pub uri: String,
    pub bytes: Vec<u8>,
    pub content_type: String,
    pub path: Option<String>,
}

/// A stored result to stat.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolArtifactStatRequest {
    pub uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// The size and type of a stored result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolArtifactStatResult {
    pub uri: String,
    pub bytes: i64,
    pub content_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub mtime_ms: Option<f64>,
}

/// An image attachment whose file path is to be primed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageAttachmentPathPrimeRequest {
    pub uri: String,
    pub bytes: Vec<u8>,
    pub media_type: String,
}

/// A media attachment whose file path is to be primed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaAttachmentPathPrimeRequest {
    pub uri: String,
    pub bytes: Vec<u8>,
    pub media_type: String,
}

/// A media attachment whose file path must exist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaAttachmentPathEnsureRequest {
    pub uri: String,
    pub media_type: String,
}

/// `{ status: "ready", path } | { status: "unsupported" }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status")]
pub enum MediaAttachmentPathResult {
    /// `{ status: "ready", path }`
    #[serde(rename = "ready")]
    Ready { path: String },
    /// `{ status: "unsupported" }`
    #[serde(rename = "unsupported")]
    Unsupported,
}

/// The optional methods of [`ToolArtifactStorePort`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToolArtifactStoreOptionalMethod {
    WriteToolResultBinaryArtifact,
    ReadToolResultBinaryArtifact,
    StatToolResultArtifact,
    PrimeImageAttachmentPath,
    PrimeMediaAttachmentPath,
    EnsureMediaAttachmentPath,
}

/// The storage boundary of large tool results.
pub trait ToolArtifactStorePort: Send + Sync {
    /// Whether the implementation provides `method` (default: none).
    fn implements(&self, method: ToolArtifactStoreOptionalMethod) -> bool {
        let _ = method;
        false
    }

    fn write_tool_result_artifact(
        &self,
        request: &ToolArtifactWriteRequest,
        cancel: &CancelToken,
    ) -> Result<ToolArtifactWriteResult, PortError>;

    /// Optional.
    fn write_tool_result_binary_artifact(
        &self,
        request: &ToolBinaryArtifactWriteRequest,
        cancel: &CancelToken,
    ) -> Result<ToolArtifactWriteResult, PortError> {
        let _ = (request, cancel);
        Err(PortError::Unsupported {
            method: "writeToolResultBinaryArtifact",
        })
    }

    fn read_tool_result_artifact(
        &self,
        request: &ToolArtifactReadRequest,
        cancel: &CancelToken,
    ) -> Result<ToolArtifactReadResult, PortError>;

    /// Raw byte read-back (see [`ToolBinaryArtifactReadResult`]). Optional, by the same rule as
    /// `write_tool_result_binary_artifact`: a store without binary capability does not have to
    /// play along; consumers probe for it, and its absence means "this store cannot provide
    /// bytes": they must not fall back to a text read and decode it.
    fn read_tool_result_binary_artifact(
        &self,
        request: &ToolArtifactReadRequest,
        cancel: &CancelToken,
    ) -> Result<ToolBinaryArtifactReadResult, PortError> {
        let _ = (request, cancel);
        Err(PortError::Unsupported {
            method: "readToolResultBinaryArtifact",
        })
    }

    /// Optional.
    fn stat_tool_result_artifact(
        &self,
        request: &ToolArtifactStatRequest,
        cancel: &CancelToken,
    ) -> Result<ToolArtifactStatResult, PortError> {
        let _ = (request, cancel);
        Err(PortError::Unsupported {
            method: "statToolResultArtifact",
        })
    }

    /// Optional.
    fn prime_image_attachment_path(
        &self,
        request: &ImageAttachmentPathPrimeRequest,
    ) -> Result<MediaAttachmentPathResult, PortError> {
        let _ = request;
        Err(PortError::Unsupported {
            method: "primeImageAttachmentPath",
        })
    }

    /// Optional.
    fn prime_media_attachment_path(
        &self,
        request: &MediaAttachmentPathPrimeRequest,
    ) -> Result<MediaAttachmentPathResult, PortError> {
        let _ = request;
        Err(PortError::Unsupported {
            method: "primeMediaAttachmentPath",
        })
    }

    /// Optional.
    fn ensure_media_attachment_path(
        &self,
        request: &MediaAttachmentPathEnsureRequest,
    ) -> Result<MediaAttachmentPathResult, PortError> {
        let _ = request;
        Err(PortError::Unsupported {
            method: "ensureMediaAttachmentPath",
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    struct TextOnly;

    impl ToolArtifactStorePort for TextOnly {
        fn write_tool_result_artifact(
            &self,
            _request: &ToolArtifactWriteRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactWriteResult, PortError> {
            Err(PortError::failed("read-only"))
        }

        fn read_tool_result_artifact(
            &self,
            request: &ToolArtifactReadRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactReadResult, PortError> {
            Ok(ToolArtifactReadResult {
                uri: request.uri.clone(),
                content: "x".to_string(),
                content_type: "text/plain".to_string(),
                bytes: 1,
                path: None,
            })
        }
    }

    #[test]
    fn optional_methods_default_to_unsupported() {
        let store = TextOnly;
        assert!(!store.implements(ToolArtifactStoreOptionalMethod::ReadToolResultBinaryArtifact));
        let request = ToolArtifactReadRequest {
            uri: "artifact://a".to_string(),
            trace: None,
        };
        let error = store
            .read_tool_result_binary_artifact(&request, &CancelToken::new())
            .expect_err("unsupported");
        assert!(matches!(
            error,
            PortError::Unsupported {
                method: "readToolResultBinaryArtifact"
            }
        ));
        assert_eq!(
            store
                .read_tool_result_artifact(&request, &CancelToken::new())
                .expect("text read")
                .content,
            "x"
        );
    }

    #[test]
    fn media_path_results_are_tagged_by_status() {
        for value in [
            json!({ "status": "ready", "path": "/p" }),
            json!({ "status": "unsupported" }),
        ] {
            let result: MediaAttachmentPathResult =
                serde_json::from_value(value.clone()).expect("reads");
            assert_eq!(serde_json::to_value(&result).expect("writes"), value);
        }
    }
}
