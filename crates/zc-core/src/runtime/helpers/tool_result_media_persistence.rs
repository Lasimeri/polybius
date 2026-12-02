//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/tool-result-media-persistence.ts`:
//! the media of a finished tool result is written as artifacts and stored as file parts, with
//! the layout that restores the model content after a cold resume.
//!
//! A thrown plain `Error` is `PortError::failed` (the contracts' form of a JavaScript `Error`
//! with a message); artifact store failures pass through unchanged. The artifact write takes a
//! fresh token: the media of a finished tool belongs to the result, and the turn's stop signal
//! must not cut the save short.

use serde::{Deserialize, Serialize};
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::session_store_port::{
    AttachmentRecoverability, AttachmentStorageKind, AttachmentStorageMetadata, FilePart,
    FilePartType, SessionStorePort,
};
use zc_contracts::interfaces::shared::{MessageId, SessionId, TurnId, create_part_id};
use zc_contracts::interfaces::tool_artifact_store_port::{
    ToolArtifactRetention, ToolArtifactStorePort, ToolArtifactWriteRequest,
};
use zc_contracts::model::{AttachmentRef, ModelMessageContent, ModelMessageContentBlock};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;

/// `DataBackedToolMediaBlock`: an image or video block, or a file block with a data URL.
type DataBackedToolMediaBlock = ModelMessageContentBlock;

/// `PersistedToolMediaLayoutEntry`: where a text or an attachment stood in the model content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum PersistedToolMediaLayoutEntry {
    /// `{ type: "attachment", attachmentIndex }`.
    #[serde(rename = "attachment")]
    Attachment {
        /// The index into the attachments.
        #[serde(rename = "attachmentIndex")]
        attachment_index: i64,
    },
    /// `{ type: "text", text }`.
    #[serde(rename = "text")]
    Text {
        /// The text.
        text: String,
    },
}

/// The `input` of [`persist_tool_result_media_attachments`].
#[derive(Clone, Copy)]
pub struct PersistToolResultMediaAttachmentsInput<'a> {
    /// The artifact store.
    pub artifact_store: Option<&'a dyn ToolArtifactStorePort>,
    /// The assistant message the parts belong to.
    pub assistant_message_id: &'a MessageId,
    /// The tool result content.
    pub content: &'a ModelMessageContent,
    /// The session.
    pub session_id: &'a SessionId,
    /// The session store (only its presence is checked).
    pub session_store: Option<&'a dyn SessionStorePort>,
    /// The tool call.
    pub tool_call_id: &'a str,
    /// The tool.
    pub tool_name: &'a str,
    /// The trace.
    pub trace_context: &'a TraceContext,
    /// The turn.
    pub turn_id: &'a TurnId,
}

/// The result of [`persist_tool_result_media_attachments`] (`{ attachments, modelContentLayout }`).
#[derive(Debug, Clone, PartialEq)]
pub struct PersistedToolResultMedia {
    /// One file part per media block.
    pub attachments: Vec<FilePart>,
    /// The order of texts and attachments in the model content.
    pub model_content_layout: Vec<PersistedToolMediaLayoutEntry>,
}

/// `persistToolResultMediaAttachments`: `None` without a session store or when the content is
/// not texts and data-backed media only; otherwise every media block becomes an artifact (an
/// existing `zcode-artifact://` source is reused) and a file part.
pub fn persist_tool_result_media_attachments(
    input: PersistToolResultMediaAttachmentsInput<'_>,
) -> Result<Option<PersistedToolResultMedia>, PortError> {
    if input.session_store.is_none() {
        return Ok(None);
    }
    let Some(projection) = persisted_tool_media_projection(input.content) else {
        return Ok(None);
    };
    let Some(artifact_store) = input.artifact_store else {
        return Err(PortError::failed(
            "Cannot persist tool result media without an artifact store",
        ));
    };

    let mut attachments = Vec::new();
    for (index, block) in projection.media_blocks.into_iter().enumerate() {
        let (media_type, data_url, source, name) = match block {
            ModelMessageContentBlock::Image(image) => (
                &image.media_type,
                image.data_url.as_str(),
                image.source.as_ref(),
                None,
            ),
            ModelMessageContentBlock::Video(video) => (
                &video.media_type,
                video.data_url.as_str(),
                video.source.as_ref(),
                None,
            ),
            ModelMessageContentBlock::File(file) => (
                &file.media_type,
                file.data_url.as_deref().unwrap_or_default(),
                file.source.as_ref(),
                Some(file.name.as_deref()),
            ),
            _ => continue,
        };
        let existing_artifact_uri = source
            .and_then(|source: &AttachmentRef| source.uri.as_deref())
            .filter(|uri| uri.starts_with("zcode-artifact://"));
        let artifact_uri = match existing_artifact_uri {
            Some(uri) => uri.to_string(),
            None => {
                artifact_store
                    .write_tool_result_artifact(
                        &ToolArtifactWriteRequest {
                            session_id: input.session_id.clone(),
                            turn_id: Some(input.turn_id.clone()),
                            tool_call_id: format!("{}-media-{}", input.tool_call_id, index + 1),
                            tool_name: input.tool_name.to_string(),
                            content: data_url.to_string(),
                            content_type: Some("text/plain".to_string()),
                            retention: Some(ToolArtifactRetention::Session),
                            trace: Some(input.trace_context.clone()),
                        },
                        &CancelToken::new(),
                    )?
                    .uri
            }
        };

        let file_name = name.flatten().filter(|name| !name.is_empty());
        let placeholder = source
            .and_then(|source| source.placeholder.as_deref())
            .filter(|placeholder| !placeholder.is_empty());
        attachments.push(FilePart {
            id: create_part_id(None),
            session_id: input.session_id.clone(),
            message_id: input.assistant_message_id.clone(),
            type_: FilePartType::Value,
            mime: media_type.clone(),
            filename: file_name.or(placeholder).map(str::to_string),
            url: artifact_uri.clone(),
            source: None,
            metadata: Some(AttachmentStorageMetadata {
                artifact_uri: Some(artifact_uri),
                recoverability: Some(AttachmentRecoverability::ProviderReady),
                storage_kind: Some(AttachmentStorageKind::Artifact),
                size_bytes: source.and_then(|source| source.size_bytes),
                sha256: source
                    .and_then(|source| source.sha256.clone())
                    .filter(|sha256| !sha256.is_empty()),
                ..AttachmentStorageMetadata::default()
            }),
            extra: serde_json::Map::new(),
        });
    }
    Ok(Some(PersistedToolResultMedia {
        attachments,
        model_content_layout: projection.model_content_layout,
    }))
}

/// The result of [`persisted_tool_media_projection`] (`{ mediaBlocks, modelContentLayout }`).
struct PersistedToolMediaProjection<'a> {
    media_blocks: Vec<&'a DataBackedToolMediaBlock>,
    model_content_layout: Vec<PersistedToolMediaLayoutEntry>,
}

/// `persistedToolMediaProjection`: the media blocks and the layout of content made of texts and
/// data-backed media only, with at least one media block.
fn persisted_tool_media_projection(
    content: &ModelMessageContent,
) -> Option<PersistedToolMediaProjection<'_>> {
    let ModelMessageContent::Blocks(blocks) = content else {
        return None;
    };
    if blocks.is_empty() {
        return None;
    }
    let mut media_blocks = Vec::new();
    let mut model_content_layout = Vec::new();
    for block in blocks {
        let media_index = i64::try_from(media_blocks.len()).unwrap_or(i64::MAX);
        match block {
            ModelMessageContentBlock::Text(text) => {
                model_content_layout.push(PersistedToolMediaLayoutEntry::Text {
                    text: text.text.clone(),
                });
            }
            ModelMessageContentBlock::Image(image) if image.data_url.starts_with("data:") => {
                model_content_layout.push(PersistedToolMediaLayoutEntry::Attachment {
                    attachment_index: media_index,
                });
                media_blocks.push(block);
            }
            ModelMessageContentBlock::Video(video) if video.data_url.starts_with("data:") => {
                model_content_layout.push(PersistedToolMediaLayoutEntry::Attachment {
                    attachment_index: media_index,
                });
                media_blocks.push(block);
            }
            ModelMessageContentBlock::File(file)
                if file
                    .data_url
                    .as_deref()
                    .is_some_and(|data_url| data_url.starts_with("data:")) =>
            {
                model_content_layout.push(PersistedToolMediaLayoutEntry::Attachment {
                    attachment_index: media_index,
                });
                media_blocks.push(block);
            }
            _ => return None,
        }
    }
    if media_blocks.is_empty() {
        None
    } else {
        Some(PersistedToolMediaProjection {
            media_blocks,
            model_content_layout,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};
    use zc_contracts::interfaces::permission_port::PermissionRuleset;
    use zc_contracts::interfaces::session_store_port::{
        AccountTargetUsageInput, CopyFrom, CreateSessionInput, CreateTargetInput,
        ListSessionsInput, MessageInfo, MessagePart, MessageWithParts, RevertSummary, SessionInfo,
        SessionRevert, SetTargetInput, UpdateSessionInput,
    };
    use zc_contracts::interfaces::shared::{PartId, ProjectId};
    use zc_contracts::interfaces::tool_artifact_store_port::{
        ToolArtifactReadRequest, ToolArtifactReadResult, ToolArtifactWriteResult,
    };
    use zc_contracts::tools::target::{GoalStatus, SessionGoal};
    use zc_contracts::tools::todo::TodoItem;

    use super::*;

    /// A session store that is only present (the function checks nothing else).
    struct PresentStore;

    fn unused<T>() -> Result<T, PortError> {
        Err(PortError::failed("unused"))
    }

    impl SessionStorePort for PresentStore {
        fn create_session(&self, _: &CreateSessionInput) -> Result<SessionInfo, PortError> {
            unused()
        }
        fn update_session(&self, _: &UpdateSessionInput) -> Result<SessionInfo, PortError> {
            unused()
        }
        fn get_session(&self, _: &SessionId) -> Result<Option<SessionInfo>, PortError> {
            unused()
        }
        fn list_sessions(&self, _: &ListSessionsInput) -> Result<Vec<SessionInfo>, PortError> {
            unused()
        }
        fn save_message(&self, _: &MessageInfo, _: Option<&CopyFrom>) -> Result<(), PortError> {
            unused()
        }
        fn remove_message(&self, _: &SessionId, _: &MessageId) -> Result<(), PortError> {
            unused()
        }
        fn save_part(&self, _: &MessagePart, _: Option<&CopyFrom>) -> Result<(), PortError> {
            unused()
        }
        fn remove_part(&self, _: &SessionId, _: &MessageId, _: &PartId) -> Result<(), PortError> {
            unused()
        }
        fn message_with_parts(
            &self,
            _: &SessionId,
            _: &MessageId,
        ) -> Result<Option<MessageWithParts>, PortError> {
            unused()
        }
        fn messages(&self, _: &SessionId) -> Result<Vec<MessageWithParts>, PortError> {
            unused()
        }
        fn read_todos(&self, _: &SessionId) -> Result<Vec<TodoItem>, PortError> {
            unused()
        }
        fn update_todos(&self, _: &SessionId, _: &[TodoItem]) -> Result<(), PortError> {
            unused()
        }
        fn read_target(&self, _: &SessionId) -> Result<Option<SessionGoal>, PortError> {
            unused()
        }
        fn set_target(&self, _: &SetTargetInput) -> Result<SessionGoal, PortError> {
            unused()
        }
        fn create_target(&self, _: &CreateTargetInput) -> Result<Option<SessionGoal>, PortError> {
            unused()
        }
        fn update_target_status(
            &self,
            _: &SessionId,
            _: GoalStatus,
        ) -> Result<Option<SessionGoal>, PortError> {
            unused()
        }
        fn account_target_usage(
            &self,
            _: &AccountTargetUsageInput,
        ) -> Result<Option<SessionGoal>, PortError> {
            unused()
        }
        fn update_target_summary_title(
            &self,
            _: &SessionId,
            _: &str,
            _: &str,
        ) -> Result<Option<SessionGoal>, PortError> {
            unused()
        }
        fn clear_target(&self, _: &SessionId) -> Result<bool, PortError> {
            unused()
        }
        fn get_project_permission(
            &self,
            _: &ProjectId,
        ) -> Result<Option<PermissionRuleset>, PortError> {
            unused()
        }
        fn save_project_permission(
            &self,
            _: &ProjectId,
            _: &PermissionRuleset,
        ) -> Result<PermissionRuleset, PortError> {
            unused()
        }
        fn set_revert(
            &self,
            _: &SessionId,
            _: &SessionRevert,
            _: Option<&RevertSummary>,
        ) -> Result<(), PortError> {
            unused()
        }
        fn clear_revert(&self, _: &SessionId) -> Result<(), PortError> {
            unused()
        }
    }

    /// An artifact store that records its writes; `fail` makes every write fail.
    struct Artifacts {
        fail: bool,
        writes: Mutex<Vec<ToolArtifactWriteRequest>>,
    }

    impl ToolArtifactStorePort for Artifacts {
        fn write_tool_result_artifact(
            &self,
            request: &ToolArtifactWriteRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactWriteResult, PortError> {
            if self.fail {
                return Err(PortError::failed("artifact write failed"));
            }
            let mut writes = self
                .writes
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            writes.push(request.clone());
            Ok(ToolArtifactWriteResult {
                id: format!("w-{}", writes.len()),
                uri: format!("zcode-artifact://w-{}", writes.len()),
                path: None,
                bytes: 1,
                content_type: "text/plain".to_string(),
                created_at: 0,
            })
        }

        fn read_tool_result_artifact(
            &self,
            _request: &ToolArtifactReadRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactReadResult, PortError> {
            unused()
        }
    }

    fn blocks(value: Value) -> ModelMessageContent {
        serde_json::from_value(value).expect("model content")
    }

    fn persist(
        artifacts: Option<&Artifacts>,
        content: &ModelMessageContent,
    ) -> Result<Option<PersistedToolResultMedia>, PortError> {
        let trace = TraceContext::new("t");
        persist_tool_result_media_attachments(PersistToolResultMediaAttachmentsInput {
            artifact_store: artifacts.map(|store| store as &dyn ToolArtifactStorePort),
            assistant_message_id: &"msg_a".to_string(),
            content,
            session_id: &"ses_a".to_string(),
            session_store: Some(&PresentStore),
            tool_call_id: "call",
            tool_name: "Read",
            trace_context: &trace,
            turn_id: &"turn_a".to_string(),
        })
    }

    fn store(fail: bool) -> Artifacts {
        Artifacts {
            fail,
            writes: Mutex::new(Vec::new()),
        }
    }

    // Ported from tests/tool-result-media-persistence.test.ts.

    #[test]
    fn fails_when_media_cannot_be_written_durably() {
        let artifacts = store(true);
        let content = blocks(json!([
            {"type": "video", "mediaType": "video/mp4", "dataUrl": "data:video/mp4;base64,dmlkZW8="},
        ]));
        let error = persist(Some(&artifacts), &content).expect_err("the write fails");
        assert!(error.to_string().contains("artifact write failed"));
    }

    #[test]
    fn text_only_content_needs_no_artifact_store() {
        let content = ModelMessageContent::Text("plain text".to_string());
        assert_eq!(persist(None, &content), Ok(None));
    }

    #[test]
    fn page_images_keep_their_order() {
        let artifacts = store(false);
        let summary = "PDF pages extracted: 2 page(s) from /tmp/report.pdf (2KB)";
        let content = blocks(json!([
            {"type": "text", "text": summary},
            {"type": "image", "mediaType": "image/jpeg", "dataUrl": "data:image/jpeg;base64,cGFnZS0x"},
            {"type": "image", "mediaType": "image/jpeg", "dataUrl": "data:image/jpeg;base64,cGFnZS0y"},
        ]));
        let persisted = persist(Some(&artifacts), &content)
            .unwrap()
            .expect("media persisted");
        assert_eq!(
            persisted.model_content_layout,
            [
                PersistedToolMediaLayoutEntry::Text {
                    text: summary.to_string()
                },
                PersistedToolMediaLayoutEntry::Attachment {
                    attachment_index: 0
                },
                PersistedToolMediaLayoutEntry::Attachment {
                    attachment_index: 1
                },
            ]
        );
        let writes = artifacts
            .writes
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        let contents: Vec<&str> = writes.iter().map(|write| write.content.as_str()).collect();
        assert_eq!(
            contents,
            [
                "data:image/jpeg;base64,cGFnZS0x",
                "data:image/jpeg;base64,cGFnZS0y"
            ]
        );
    }

    // Printed by the original: lanes/t6/batch1_probe.ts ("persist ...").

    #[test]
    fn attachments_and_writes_match_the_original() {
        let artifacts = store(false);
        let content = blocks(json!([
            {"type": "text", "text": "summary"},
            {"type": "image", "mediaType": "image/jpeg", "dataUrl": "data:image/jpeg;base64,cGFnZS0x",
             "source": {"id": "s1", "kind": "inline", "placeholder": "[img]", "sizeBytes": 6, "sha256": "abc"}},
            {"type": "file", "mediaType": "application/pdf", "name": "r.pdf", "dataUrl": "data:application/pdf;base64,JVBERi0="},
            {"type": "video", "mediaType": "video/mp4", "dataUrl": "data:video/mp4;base64,dmlkZW8=",
             "source": {"id": "s2", "kind": "inline", "uri": "zcode-artifact://kept"}},
        ]));
        let persisted = persist(Some(&artifacts), &content)
            .unwrap()
            .expect("media persisted");
        let writes: Vec<Value> = artifacts
            .writes
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .iter()
            .map(|write| {
                json!({
                    "toolCallId": write.tool_call_id,
                    "contentType": write.content_type,
                    "retention": write.retention,
                    "content": write.content,
                })
            })
            .collect();
        assert_eq!(
            Value::Array(writes),
            json!([
                {"toolCallId": "call-media-1", "contentType": "text/plain", "retention": "session", "content": "data:image/jpeg;base64,cGFnZS0x"},
                {"toolCallId": "call-media-2", "contentType": "text/plain", "retention": "session", "content": "data:application/pdf;base64,JVBERi0="},
            ])
        );
        assert_eq!(
            persisted.model_content_layout,
            [
                PersistedToolMediaLayoutEntry::Text {
                    text: "summary".to_string()
                },
                PersistedToolMediaLayoutEntry::Attachment {
                    attachment_index: 0
                },
                PersistedToolMediaLayoutEntry::Attachment {
                    attachment_index: 1
                },
                PersistedToolMediaLayoutEntry::Attachment {
                    attachment_index: 2
                },
            ]
        );
        let attachments: Vec<Value> = persisted
            .attachments
            .iter()
            .map(|part| {
                let mut value = serde_json::to_value(part).expect("a file part serializes");
                value.as_object_mut().map(|record| record.remove("id"));
                value
            })
            .collect();
        assert_eq!(
            Value::Array(attachments),
            json!([
                {"messageID": "msg_a", "sessionID": "ses_a", "type": "file", "mime": "image/jpeg", "filename": "[img]", "url": "zcode-artifact://w-1",
                 "metadata": {"artifactUri": "zcode-artifact://w-1", "recoverability": "provider_ready", "storageKind": "artifact", "sizeBytes": 6, "sha256": "abc"}},
                {"messageID": "msg_a", "sessionID": "ses_a", "type": "file", "mime": "application/pdf", "filename": "r.pdf", "url": "zcode-artifact://w-2",
                 "metadata": {"artifactUri": "zcode-artifact://w-2", "recoverability": "provider_ready", "storageKind": "artifact"}},
                {"messageID": "msg_a", "sessionID": "ses_a", "type": "file", "mime": "video/mp4", "url": "zcode-artifact://kept",
                 "metadata": {"artifactUri": "zcode-artifact://kept", "recoverability": "provider_ready", "storageKind": "artifact"}},
            ])
        );
        let not_data = blocks(
            json!([{"type": "image", "mediaType": "image/png", "dataUrl": "zcode-artifact://x"}]),
        );
        assert_eq!(persist(Some(&artifacts), &not_data), Ok(None));
    }
}
