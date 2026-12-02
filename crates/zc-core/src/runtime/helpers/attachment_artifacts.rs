//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/attachment-artifacts.ts`: a media
//! data URL persisted as a session artifact (or kept inline without a store), the inline content
//! of an attachment read back from a data URL or an artifact, and the safe original reference of
//! an attachment.
//!
//! `abortSignal?` is `Option<&CancelToken>` (absent: a token that never fires). The original's
//! `recoverability: "provider_ready"` and `storageKind: "artifact" | "inline"` literal types are
//! the contracts' `AttachmentRecoverability` and `AttachmentStorageKind`.

use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::session_store_port::{
    AttachmentRecoverability, AttachmentStorageKind,
};
use zc_contracts::interfaces::tool_artifact_store_port::{
    ToolArtifactReadRequest, ToolArtifactRetention, ToolArtifactStorePort, ToolArtifactWriteRequest,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;

use crate::agent::turn_state::TurnAttachment;

/// `PersistedAttachmentResource["metadata"]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedAttachmentResourceMetadata {
    /// `artifactUri`.
    pub artifact_uri: Option<String>,
    /// `recoverability`: always `provider_ready`.
    pub recoverability: AttachmentRecoverability,
    /// `storageKind`: `artifact` or `inline`.
    pub storage_kind: AttachmentStorageKind,
}

/// `PersistedAttachmentResource`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedAttachmentResource {
    /// `metadata`.
    pub metadata: PersistedAttachmentResourceMetadata,
    /// `url`.
    pub url: String,
}

/// `InlineAttachmentContent`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineAttachmentContent {
    /// `artifactUri`.
    pub artifact_uri: Option<String>,
    /// `dataUrl`.
    pub data_url: String,
}

/// The `options` of [`persist_attachment_data_url`].
#[derive(Clone, Copy)]
pub struct PersistAttachmentDataUrlOptions<'a> {
    /// `abortSignal`.
    pub abort_signal: Option<&'a CancelToken>,
    /// `artifactStore`.
    pub artifact_store: Option<&'a dyn ToolArtifactStorePort>,
    /// `existingArtifactUri`.
    pub existing_artifact_uri: Option<&'a str>,
    /// `sessionId`.
    pub session_id: Option<&'a str>,
    /// `traceContext`.
    pub trace_context: &'a TraceContext,
    /// `turnId`.
    pub turn_id: Option<&'a str>,
}

/// `persistAttachmentDataUrl`: an existing artifact is reused; without a store or a session the
/// data URL stays inline; otherwise it is written as a session artifact and a write failure is
/// returned (never swallowed).
pub fn persist_attachment_data_url(
    data_url: &str,
    index: usize,
    media_type: &str,
    options: PersistAttachmentDataUrlOptions<'_>,
) -> Result<PersistedAttachmentResource, PortError> {
    if let Some(existing_artifact_uri) = options.existing_artifact_uri.filter(|uri| !uri.is_empty())
    {
        return Ok(PersistedAttachmentResource {
            metadata: PersistedAttachmentResourceMetadata {
                artifact_uri: Some(existing_artifact_uri.to_string()),
                recoverability: AttachmentRecoverability::ProviderReady,
                storage_kind: AttachmentStorageKind::Artifact,
            },
            url: existing_artifact_uri.to_string(),
        });
    }

    let (Some(artifact_store), Some(session_id)) = (
        options.artifact_store,
        options
            .session_id
            .filter(|session_id| !session_id.is_empty()),
    ) else {
        return Ok(PersistedAttachmentResource {
            metadata: PersistedAttachmentResourceMetadata {
                artifact_uri: None,
                recoverability: AttachmentRecoverability::ProviderReady,
                storage_kind: AttachmentStorageKind::Inline,
            },
            url: data_url.to_string(),
        });
    };

    // Swallowing a write failure while the in-memory media still serves the current request
    // would leave a successful history that a cold recovery cannot rebuild. Images and videos
    // share this persistence boundary; a write failure must end the current turn before the
    // provider call.
    let never = CancelToken::new();
    let artifact = artifact_store.write_tool_result_artifact(
        &ToolArtifactWriteRequest {
            session_id: session_id.to_string(),
            turn_id: options.turn_id.map(str::to_string),
            tool_call_id: format!("attachment-{}", index + 1),
            tool_name: format!("attachment:{media_type}"),
            content: data_url.to_string(),
            content_type: Some("text/plain".to_string()),
            retention: Some(ToolArtifactRetention::Session),
            trace: Some(options.trace_context.clone()),
        },
        options.abort_signal.unwrap_or(&never),
    )?;
    Ok(PersistedAttachmentResource {
        metadata: PersistedAttachmentResourceMetadata {
            artifact_uri: Some(artifact.uri.clone()),
            recoverability: AttachmentRecoverability::ProviderReady,
            storage_kind: AttachmentStorageKind::Artifact,
        },
        url: artifact.uri,
    })
}

/// The `options` of [`read_inline_attachment_content`].
#[derive(Clone, Copy)]
pub struct ReadInlineAttachmentContentOptions<'a> {
    /// `artifactStore`.
    pub artifact_store: Option<&'a dyn ToolArtifactStorePort>,
    /// `traceContext`.
    pub trace_context: &'a TraceContext,
}

/// `readInlineAttachmentContent`: a data URL as it is; an artifact URI read back from the store
/// when it holds a data URL; `None` otherwise and on a read failure.
pub fn read_inline_attachment_content(
    attachment: &TurnAttachment,
    options: ReadInlineAttachmentContentOptions<'_>,
) -> Option<InlineAttachmentContent> {
    let content = attachment
        .content
        .as_deref()
        .filter(|content| !content.is_empty())?;
    if content.starts_with("data:") {
        return Some(InlineAttachmentContent {
            artifact_uri: None,
            data_url: content.to_string(),
        });
    }
    let artifact_store = options
        .artifact_store
        .filter(|_| content.starts_with("zcode-artifact://"))?;
    let artifact = match artifact_store.read_tool_result_artifact(
        &ToolArtifactReadRequest {
            uri: content.to_string(),
            trace: Some(options.trace_context.clone()),
        },
        &CancelToken::new(),
    ) {
        Ok(artifact) => artifact,
        Err(_) => return None,
    };
    if artifact.content.starts_with("data:") {
        Some(InlineAttachmentContent {
            artifact_uri: Some(content.to_string()),
            data_url: artifact.content,
        })
    } else {
        None
    }
}

/// `safeAttachmentOriginalRef`: the path, else the content with a data URL replaced by
/// `inline:data-url`.
pub fn safe_attachment_original_ref(attachment: &TurnAttachment) -> Option<String> {
    if let Some(path) = attachment.path.as_deref().filter(|path| !path.is_empty()) {
        return Some(path.to_string());
    }
    let content = attachment
        .content
        .as_deref()
        .filter(|content| !content.is_empty())?;
    Some(if content.starts_with("data:") {
        "inline:data-url".to_string()
    } else {
        content.to_string()
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use zc_contracts::interfaces::tool_artifact_store_port::{
        ToolArtifactReadResult, ToolArtifactWriteResult,
    };

    use super::*;
    use crate::agent::turn_state::TurnAttachmentType;

    /// The store of `lanes/t6/batch3_probe.ts`.
    #[derive(Default)]
    struct ProbeStore {
        writes: Mutex<Vec<ToolArtifactWriteRequest>>,
    }

    impl ToolArtifactStorePort for ProbeStore {
        fn write_tool_result_artifact(
            &self,
            request: &ToolArtifactWriteRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactWriteResult, PortError> {
            self.writes
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(request.clone());
            Ok(ToolArtifactWriteResult {
                id: "art_1".to_string(),
                uri: "zcode-artifact://ses_1/art_1".to_string(),
                path: None,
                bytes: 2,
                content_type: "text/plain".to_string(),
                created_at: 0,
            })
        }

        fn read_tool_result_artifact(
            &self,
            request: &ToolArtifactReadRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactReadResult, PortError> {
            if request.uri.ends_with("/bad") {
                return Err(PortError::failed("missing"));
            }
            let content = if request.uri.ends_with("/text") {
                "plain"
            } else {
                "data:image/png;base64,BB"
            };
            Ok(ToolArtifactReadResult {
                uri: request.uri.clone(),
                content: content.to_string(),
                content_type: "text/plain".to_string(),
                bytes: 0,
                path: None,
            })
        }
    }

    fn attachment(path: Option<&str>, content: Option<&str>) -> TurnAttachment {
        TurnAttachment {
            type_: TurnAttachmentType::Image,
            path: path.map(str::to_string),
            content: content.map(str::to_string),
            source_kind: None,
            message_count: None,
            filename: None,
            mime_type: None,
            size_bytes: None,
        }
    }

    #[test]
    fn persists_reuses_or_keeps_inline_as_the_original() {
        let trace = TraceContext::new("trace_1");
        let store = ProbeStore::default();
        let base = PersistAttachmentDataUrlOptions {
            abort_signal: None,
            artifact_store: None,
            existing_artifact_uri: None,
            session_id: None,
            trace_context: &trace,
            turn_id: None,
        };

        let existing = persist_attachment_data_url(
            "data:image/png;base64,AA",
            0,
            "image/png",
            PersistAttachmentDataUrlOptions {
                existing_artifact_uri: Some("zcode-artifact://a/1"),
                ..base
            },
        )
        .expect("an existing artifact needs no store");
        assert_eq!(existing.url, "zcode-artifact://a/1");
        assert_eq!(
            existing.metadata.artifact_uri.as_deref(),
            Some("zcode-artifact://a/1")
        );
        assert_eq!(
            existing.metadata.storage_kind,
            AttachmentStorageKind::Artifact
        );

        let inline = persist_attachment_data_url(
            "data:image/png;base64,AA",
            0,
            "image/png",
            PersistAttachmentDataUrlOptions {
                session_id: Some("ses_1"),
                ..base
            },
        )
        .expect("no store keeps the data URL inline");
        assert_eq!(inline.url, "data:image/png;base64,AA");
        assert_eq!(inline.metadata.artifact_uri, None);
        assert_eq!(inline.metadata.storage_kind, AttachmentStorageKind::Inline);
        assert_eq!(
            inline.metadata.recoverability,
            AttachmentRecoverability::ProviderReady
        );

        let stored = persist_attachment_data_url(
            "data:video/mp4;base64,AA",
            2,
            "video/mp4",
            PersistAttachmentDataUrlOptions {
                artifact_store: Some(&store),
                session_id: Some("ses_1"),
                turn_id: Some("turn_1"),
                ..base
            },
        )
        .expect("the probe store accepts the write");
        assert_eq!(stored.url, "zcode-artifact://ses_1/art_1");
        assert_eq!(
            stored.metadata.storage_kind,
            AttachmentStorageKind::Artifact
        );
        let writes = store.writes.lock().unwrap_or_else(|p| p.into_inner());
        assert_eq!(writes.len(), 1);
        assert_eq!(
            serde_json::to_value(&writes[0]).expect("a write request serializes"),
            serde_json::json!({
                "content": "data:video/mp4;base64,AA",
                "contentType": "text/plain",
                "retention": "session",
                "sessionId": "ses_1",
                "toolCallId": "attachment-3",
                "toolName": "attachment:video/mp4",
                "trace": {"traceId": "trace_1"},
                "turnId": "turn_1"
            })
        );
    }

    #[test]
    fn reads_inline_content_as_the_original() {
        let trace = TraceContext::new("trace_1");
        let store = ProbeStore::default();
        let options = ReadInlineAttachmentContentOptions {
            artifact_store: Some(&store),
            trace_context: &trace,
        };
        let inline = |artifact_uri: Option<&str>, data_url: &str| {
            Some(InlineAttachmentContent {
                artifact_uri: artifact_uri.map(str::to_string),
                data_url: data_url.to_string(),
            })
        };
        let cases = [
            (None, None),
            (
                Some("data:image/png;base64,AA"),
                inline(None, "data:image/png;base64,AA"),
            ),
            (
                Some("zcode-artifact://ses_1/ok"),
                inline(
                    Some("zcode-artifact://ses_1/ok"),
                    "data:image/png;base64,BB",
                ),
            ),
            (Some("zcode-artifact://ses_1/text"), None),
            (Some("zcode-artifact://ses_1/bad"), None),
            (Some("/abs/a.png"), None),
        ];
        for (content, expected) in cases {
            assert_eq!(
                read_inline_attachment_content(&attachment(None, content), options),
                expected,
                "{content:?}"
            );
        }
        let no_store = ReadInlineAttachmentContentOptions {
            artifact_store: None,
            trace_context: &trace,
        };
        assert_eq!(
            read_inline_attachment_content(
                &attachment(None, Some("zcode-artifact://ses_1/ok")),
                no_store
            ),
            None
        );
    }

    #[test]
    fn safe_original_ref_matches_the_original() {
        let cases = [
            (Some("/p/a.png"), Some("data:x"), Some("/p/a.png")),
            (None, None, None),
            (
                None,
                Some("data:image/png;base64,AA"),
                Some("inline:data-url"),
            ),
            (None, Some("zcode-artifact://x"), Some("zcode-artifact://x")),
            (Some(""), Some("c"), Some("c")),
        ];
        for (path, content, expected) in cases {
            assert_eq!(
                safe_attachment_original_ref(&attachment(path, content)).as_deref(),
                expected
            );
        }
    }
}
