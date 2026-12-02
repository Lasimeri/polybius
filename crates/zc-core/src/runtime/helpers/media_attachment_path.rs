//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/media-attachment-path.ts`: user
//! media backed by a durable artifact or a local file gets its file path, and a text block that
//! names the path follows the message.
//!
//! The messages are taken by value and returned unchanged when no path is added. The original's
//! `Promise.all` over messages and blocks runs the store calls one after the other here: the
//! calls are independent and the results keep the original's order; when several fail, the
//! first in message order is returned (the original rejects with the first in time). The map
//! from block object to path is keyed by the block's index. A thrown `Error` with a `cause` is a
//! [`RuntimeError`] whose cause is the store's failure.

use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::tool_artifact_store_port::{
    MediaAttachmentPathEnsureRequest, MediaAttachmentPathResult, ToolArtifactStoreOptionalMethod,
    ToolArtifactStorePort,
};
use zc_contracts::model::{
    AttachmentKind, AttachmentRef, ModelInputMessage, ModelMessageContent,
    ModelMessageContentBlock, ModelMessageRole, ModelTextContentBlock,
};
use zc_json::number::is_js_whitespace;

use crate::runtime::types::RuntimeError;

/// `projectMessagesWithMediaAttachmentPaths`: every user image, video or PDF with a durable
/// artifact URI or a local path gets `source.path`, and `[Image: source: <path>]` (or `Video`,
/// `PDF`) is appended to its message.
pub fn project_messages_with_media_attachment_paths(
    messages: Vec<ModelInputMessage>,
    artifact_store: Option<&dyn ToolArtifactStorePort>,
) -> Result<Vec<ModelInputMessage>, RuntimeError> {
    let mut projected = Vec::with_capacity(messages.len());
    for message in messages {
        let ModelMessageContent::Blocks(blocks) = &message.content else {
            projected.push(message);
            continue;
        };
        if message.role != ModelMessageRole::User {
            projected.push(message);
            continue;
        }

        let media_blocks: Vec<usize> = blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| is_path_projectable_user_media(block))
            .map(|(index, _)| index)
            .collect();
        if media_blocks.is_empty() {
            projected.push(message);
            continue;
        }
        let mut path_by_block: Vec<(usize, String)> = Vec::new();
        for &index in &media_blocks {
            if let Some(path) = resolve_media_attachment_path(&blocks[index], artifact_store)? {
                path_by_block.push((index, path));
            }
        }
        if path_by_block.is_empty() {
            projected.push(message);
            continue;
        }

        let path_of = |index: usize| {
            path_by_block
                .iter()
                .find(|(block_index, _)| *block_index == index)
                .map(|(_, path)| path.clone())
        };
        let mut content: Vec<ModelMessageContentBlock> = blocks
            .iter()
            .enumerate()
            .map(|(index, block)| match path_of(index) {
                Some(path) if is_path_projectable_user_media(block) => {
                    with_source_path(block, path)
                }
                _ => clone_content_block(block),
            })
            .collect();
        content.extend(path_by_block.iter().map(|(index, path)| {
            ModelMessageContentBlock::Text(ModelTextContentBlock {
                text: media_source_text(&blocks[*index], path),
            })
        }));
        projected.push(ModelInputMessage {
            content: ModelMessageContent::Blocks(content),
            ..message
        });
    }
    Ok(projected)
}

/// The block with `source.path` set (`{ ...block, source: { ...block.source, path } }`).
fn with_source_path(block: &ModelMessageContentBlock, path: String) -> ModelMessageContentBlock {
    let mut block = block.clone();
    let source = match &mut block {
        ModelMessageContentBlock::Image(image) => image.source.as_mut(),
        ModelMessageContentBlock::Video(video) => video.source.as_mut(),
        ModelMessageContentBlock::File(file) => file.source.as_mut(),
        _ => None,
    };
    if let Some(source) = source {
        source.path = Some(path);
    }
    block
}

/// The source of an image, video or file block.
fn block_source(block: &ModelMessageContentBlock) -> Option<&AttachmentRef> {
    match block {
        ModelMessageContentBlock::Image(image) => image.source.as_ref(),
        ModelMessageContentBlock::Video(video) => video.source.as_ref(),
        ModelMessageContentBlock::File(file) => file.source.as_ref(),
        _ => None,
    }
}

/// `isPathProjectableUserMedia`: inline only means provider-ready media and does not promise a
/// durable artifact that can be rebuilt. The path is an optional extra: only an artifact URI or
/// an existing local path takes part, so sending existing media is never blocked.
fn is_path_projectable_user_media(block: &ModelMessageContentBlock) -> bool {
    let is_media = matches!(
        block,
        ModelMessageContentBlock::Image(_) | ModelMessageContentBlock::Video(_)
    ) || is_pdf_block(block);
    let Some(source) = block_source(block) else {
        return false;
    };
    is_media
        && ((source.kind == AttachmentKind::Inline
            && source
                .uri
                .as_deref()
                .is_some_and(|uri| uri.starts_with("zcode-artifact://")))
            || (source.kind == AttachmentKind::LocalFile
                && source.path.as_deref().is_some_and(|path| !path.is_empty())))
}

/// `resolveMediaAttachmentPath`: the local path, or the path the store derives from the
/// durable artifact; `None` when the store does not support the media type.
fn resolve_media_attachment_path(
    block: &ModelMessageContentBlock,
    artifact_store: Option<&dyn ToolArtifactStorePort>,
) -> Result<Option<String>, RuntimeError> {
    let Some(source) = block_source(block) else {
        return Ok(None);
    };
    let (block_type, block_media_type) = match block {
        ModelMessageContentBlock::Image(image) => ("image", image.media_type.as_str()),
        ModelMessageContentBlock::Video(video) => ("video", video.media_type.as_str()),
        ModelMessageContentBlock::File(file) => ("file", file.media_type.as_str()),
        _ => return Ok(None),
    };
    let media_type = if is_pdf_block(block) {
        "pdf"
    } else {
        block_type
    };
    if source.kind == AttachmentKind::LocalFile
        && let Some(path) = source.path.as_deref().filter(|path| !path.is_empty())
    {
        return Ok(Some(path.to_string()));
    }

    let uri = source.uri.as_deref();
    let store = artifact_store.filter(|store| {
        store.implements(ToolArtifactStoreOptionalMethod::EnsureMediaAttachmentPath)
    });
    let (Some(uri), Some(store)) = (
        uri.filter(|uri| uri.starts_with("zcode-artifact://")),
        store,
    ) else {
        let label = source
            .placeholder
            .as_deref()
            .or(uri)
            .unwrap_or(source.id.as_str());
        return Err(media_attachment_materialization_error(
            media_type, label, None,
        ));
    };
    // A path derived from an inline block is no session fact: even if an old path is left in
    // the input, it is checked again through the durable artifact URI, and the store rebuilds
    // it when it is missing.
    let label = source.placeholder.as_deref().unwrap_or(uri);
    let result = store.ensure_media_attachment_path(&MediaAttachmentPathEnsureRequest {
        media_type: source
            .mime_type
            .clone()
            .unwrap_or_else(|| block_media_type.to_string()),
        uri: uri.to_string(),
    });
    match result {
        Ok(MediaAttachmentPathResult::Unsupported) => Ok(None),
        Ok(MediaAttachmentPathResult::Ready { path }) => {
            if path.trim_matches(is_js_whitespace).is_empty() {
                return Err(media_attachment_materialization_error(
                    media_type,
                    label,
                    Some(RuntimeError::new("empty derived path")),
                ));
            }
            Ok(Some(path))
        }
        Err(error) => Err(media_attachment_materialization_error(
            media_type,
            label,
            Some(port_error_cause(error)),
        )),
    }
}

/// A store failure as the `cause` of the thrown error.
fn port_error_cause(error: PortError) -> RuntimeError {
    match error {
        PortError::Cancelled(reason) => RuntimeError::Cancelled(reason),
        PortError::Failed { name, message } => RuntimeError::named(name, message),
        other => RuntimeError::new(other.to_string()),
    }
}

/// `mediaAttachmentMaterializationError`.
fn media_attachment_materialization_error(
    type_: &str,
    label: &str,
    cause: Option<RuntimeError>,
) -> RuntimeError {
    let mut error = RuntimeError::new(format!(
        "Unable to materialize {type_} attachment path: {label}"
    ));
    if let RuntimeError::Thrown(thrown) = &mut error {
        thrown.cause = cause.map(Box::new);
    }
    error
}

/// `mediaSourceText`.
fn media_source_text(block: &ModelMessageContentBlock, path: &str) -> String {
    let label = match block {
        ModelMessageContentBlock::Image(_) => "Image",
        ModelMessageContentBlock::Video(_) => "Video",
        _ => "PDF",
    };
    format!("[{label}: source: {path}]")
}

/// `isPdfBlock`: a file block whose media type (before any `;`) is `application/pdf`.
fn is_pdf_block(block: &ModelMessageContentBlock) -> bool {
    let ModelMessageContentBlock::File(file) = block else {
        return false;
    };
    file.media_type
        .split(';')
        .next()
        .unwrap_or_default()
        .trim_matches(is_js_whitespace)
        .to_lowercase()
        == "application/pdf"
}

/// `cloneContentBlock`.
fn clone_content_block(block: &ModelMessageContentBlock) -> ModelMessageContentBlock {
    block.clone()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};
    use zc_contracts::interfaces::tool_artifact_store_port::{
        ToolArtifactReadRequest, ToolArtifactReadResult, ToolArtifactWriteRequest,
        ToolArtifactWriteResult,
    };
    use zc_rt::CancelToken;

    use super::*;

    /// A store that answers `ensureMediaAttachmentPath` from `paths` (by URI suffix).
    struct Paths {
        paths: Vec<(&'static str, &'static str)>,
        calls: Mutex<Vec<String>>,
    }

    impl ToolArtifactStorePort for Paths {
        fn implements(&self, method: ToolArtifactStoreOptionalMethod) -> bool {
            method == ToolArtifactStoreOptionalMethod::EnsureMediaAttachmentPath
        }
        fn write_tool_result_artifact(
            &self,
            _request: &ToolArtifactWriteRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactWriteResult, PortError> {
            Err(PortError::failed("unused"))
        }
        fn read_tool_result_artifact(
            &self,
            _request: &ToolArtifactReadRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactReadResult, PortError> {
            Err(PortError::failed("unused"))
        }
        fn ensure_media_attachment_path(
            &self,
            request: &MediaAttachmentPathEnsureRequest,
        ) -> Result<MediaAttachmentPathResult, PortError> {
            self.calls
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(request.uri.clone());
            let path = self
                .paths
                .iter()
                .find(|(suffix, _)| request.uri.ends_with(suffix))
                .map(|(_, path)| path.to_string())
                .unwrap_or_default();
            Ok(MediaAttachmentPathResult::Ready { path })
        }
    }

    fn user(content: Value) -> Vec<ModelInputMessage> {
        vec![
            serde_json::from_value(json!({"role": "user", "content": content})).expect("a message"),
        ]
    }

    fn content_json(messages: &[ModelInputMessage]) -> Value {
        serde_json::to_value(&messages[0].content).expect("content serializes")
    }

    // Ported from tests/media-capability.test.ts.

    #[test]
    fn appends_ordered_image_source_paths() {
        let store = Paths {
            paths: vec![
                ("image-1", "/tmp/image-1.png"),
                ("image-2", "/tmp/image-2.jpg"),
            ],
            calls: Mutex::new(Vec::new()),
        };
        let messages = user(json!([
            {"type": "text", "text": "compare these"},
            {"type": "image", "mediaType": "image/png", "dataUrl": "data:image/png;base64,b25l",
             "source": {"id": "image-1", "kind": "inline", "uri": "zcode-artifact://s/image-1"}},
            {"type": "image", "mediaType": "image/jpeg", "dataUrl": "data:image/jpeg;base64,dHdv",
             "source": {"id": "image-2", "kind": "inline", "uri": "zcode-artifact://s/image-2"}},
        ]));
        let with_paths =
            project_messages_with_media_attachment_paths(messages, Some(&store)).unwrap();
        assert_eq!(store.calls.lock().unwrap().len(), 2);
        let content = content_json(&with_paths);
        assert_eq!(content[0], json!({"type": "text", "text": "compare these"}));
        assert_eq!(content[1]["type"], json!("image"));
        assert_eq!(content[1]["source"]["path"], json!("/tmp/image-1.png"));
        assert_eq!(content[2]["type"], json!("image"));
        assert_eq!(content[2]["source"]["path"], json!("/tmp/image-2.jpg"));
        assert_eq!(
            content[3],
            json!({"type": "text", "text": "[Image: source: /tmp/image-1.png]"})
        );
        assert_eq!(
            content[4],
            json!({"type": "text", "text": "[Image: source: /tmp/image-2.jpg]"})
        );
        assert_eq!(content.as_array().map(Vec::len), Some(5));
    }

    #[test]
    fn reuses_a_local_video_path_without_a_store() {
        let messages = user(json!([
            {"type": "video", "mediaType": "video/mp4", "dataUrl": "data:video/mp4;base64,dmlkZW8=",
             "source": {"id": "video-1", "kind": "local_file", "path": "/workspace/video-1.mp4"}},
        ]));
        let projected = project_messages_with_media_attachment_paths(messages, None).unwrap();
        let content = content_json(&projected);
        assert_eq!(content[0]["type"], json!("video"));
        assert_eq!(
            content[0]["source"]["path"],
            json!("/workspace/video-1.mp4")
        );
        assert_eq!(
            content[1],
            json!({"type": "text", "text": "[Video: source: /workspace/video-1.mp4]"})
        );
        assert_eq!(content.as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn fails_when_a_durable_inline_video_cannot_be_materialized() {
        let messages = user(json!([
            {"type": "video", "mediaType": "video/mp4", "dataUrl": "data:video/mp4;base64,dmlkZW8=",
             "source": {"id": "video-1", "kind": "inline", "uri": "zcode-artifact://s/video-1"}},
        ]));
        let error = project_messages_with_media_attachment_paths(messages, None)
            .expect_err("no store can materialize it");
        assert!(
            error
                .message()
                .contains("Unable to materialize video attachment path")
        );
    }

    #[test]
    fn keeps_generic_inline_video_unchanged() {
        let store = Paths {
            paths: vec![("", "/tmp/should-not-be-used.mp4")],
            calls: Mutex::new(Vec::new()),
        };
        let messages = user(json!([
            {"type": "video", "mediaType": "video/mp4", "dataUrl": "data:video/mp4;base64,dmlkZW8=",
             "source": {"id": "generic-video", "kind": "inline"}},
        ]));
        let projected =
            project_messages_with_media_attachment_paths(messages.clone(), Some(&store)).unwrap();
        assert_eq!(projected, messages);
        assert!(store.calls.lock().unwrap().is_empty());
    }
}
