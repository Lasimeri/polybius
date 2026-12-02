//! Port of `apps/zcode-cli/packages/core/src/agent/file-part-hydration.ts` (185 lines): the
//! model content block a stored file part becomes when a session is restored, and the
//! projection of a persisted tool media layout.
//!
//! Mapping: the async `filePartToContentBlock` is a blocking function; its artifact read takes
//! a cancel token that never fires (the original passes no signal), and a failed read is
//! swallowed as in the original's `catch`. The `unknown` layout value is `Option<&Value>`
//! (`None` is `undefined`). The data URL pattern goes through `zc_regex::JsRegex`.

use std::sync::OnceLock;

use serde_json::Value;
use zc_contracts::interfaces::session_store_port::{
    AttachmentStorageKind, FilePart, FilePartSource,
};
use zc_contracts::interfaces::tool_artifact_store_port::{
    ToolArtifactReadRequest, ToolArtifactStorePort,
};
use zc_contracts::model::index::{
    AttachmentKind, AttachmentRef, ModelFileContentBlock, ModelImageContentBlock,
    ModelMessageContentBlock, ModelTextContentBlock, ModelVideoContentBlock,
};
use zc_regex::JsRegex;
use zc_rt::CancelToken;

fn text_block(text: String) -> ModelMessageContentBlock {
    ModelMessageContentBlock::Text(ModelTextContentBlock { text })
}

/// `part.source.text.value`.
fn source_text_value(source: &FilePartSource) -> &str {
    match source {
        FilePartSource::File { text, .. }
        | FilePartSource::Symbol { text, .. }
        | FilePartSource::Resource { text, .. } => &text.value,
    }
}

/// `part.source.path` of a `file` or `symbol` source.
fn file_or_symbol_path(source: &FilePartSource) -> Option<&str> {
    match source {
        FilePartSource::File { path, .. } | FilePartSource::Symbol { path, .. } => Some(path),
        FilePartSource::Resource { .. } => None,
    }
}

/// `filePartToContentBlock(part, artifactStore)`.
pub fn file_part_to_content_block(
    part: &FilePart,
    artifact_store: Option<&dyn ToolArtifactStorePort>,
) -> ModelMessageContentBlock {
    let storage_kind = part
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.storage_kind);
    let path_reference_text = part
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.path_reference_text.as_ref());
    if storage_kind == Some(AttachmentStorageKind::LocalRef)
        && let Some(path_reference_text) = path_reference_text
    {
        // This is the note already sent to the model, not the file's content; it is restored
        // as written, without reading the file again or guessing why it was degraded.
        return text_block(path_reference_text.clone());
    }
    let source = attachment_ref_from_file_part(part);
    let data_url = file_part_data_url(part, artifact_store);
    if let Some(data_url) = data_url.as_ref().filter(|_| is_image_mime(&part.mime)) {
        return ModelMessageContentBlock::Image(ModelImageContentBlock {
            media_type: concrete_media_type(&part.mime, data_url),
            data_url: data_url.clone(),
            detail: None,
            source: Some(source),
        });
    }

    if let Some(data_url) = data_url
        .as_ref()
        .filter(|_| part.mime.starts_with("video/"))
    {
        return ModelMessageContentBlock::Video(ModelVideoContentBlock {
            media_type: part.mime.clone(),
            data_url: data_url.clone(),
            source: Some(source),
        });
    }

    // When video was added, the former PDF allowlist was generalized to every non-text
    // MIME type, which turned unsupported types such as audio into provider file inputs
    // after a cold restore.
    if let Some(data_url) = data_url.as_ref().filter(|_| is_pdf_mime(&part.mime)) {
        return ModelMessageContentBlock::File(ModelFileContentBlock {
            media_type: "application/pdf".to_string(),
            name: part.filename.clone(),
            uri: None,
            data_url: Some(data_url.clone()),
            text: None,
            source: Some(source),
        });
    }

    let preview_text = part
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.preview.as_ref())
        .and_then(|preview| preview.text.as_ref());
    if part.mime.starts_with("text/")
        && let Some(preview_text) = preview_text
    {
        return text_block(preview_text.clone());
    }

    let label = if storage_kind == Some(AttachmentStorageKind::LocalRef) {
        match part.source.as_ref() {
            Some(source) => source_text_value(source).to_string(),
            None => part
                .metadata
                .as_ref()
                .and_then(|metadata| metadata.original_url.clone())
                .unwrap_or_else(|| part.url.clone()),
        }
    } else {
        part.filename.clone().unwrap_or_else(|| part.url.clone())
    };
    text_block(format!("[Attached {}: {label}]", part.mime))
}

/// `PersistedToolMediaLayoutEntry`.
enum PersistedToolMediaLayoutEntry {
    /// `{ type: "attachment", attachmentIndex }`
    Attachment { attachment_index: f64 },
    /// `{ type: "text", text }`
    Text { text: String },
}

/// `projectPersistedToolMediaContent(value, attachmentBlocks)`: the content the layout
/// describes, or `None` when the layout is invalid or names a missing attachment.
pub fn project_persisted_tool_media_content(
    value: Option<&Value>,
    attachment_blocks: &[ModelMessageContentBlock],
) -> Option<Vec<ModelMessageContentBlock>> {
    let layout = parse_persisted_tool_media_layout(value)?;
    let mut content = Vec::new();
    for entry in layout {
        match entry {
            PersistedToolMediaLayoutEntry::Text { text } => content.push(text_block(text)),
            PersistedToolMediaLayoutEntry::Attachment { attachment_index } => {
                // A non-negative integer; an index past the end is `undefined`.
                let block = attachment_blocks
                    .iter()
                    .enumerate()
                    .find(|(index, _)| *index as f64 == attachment_index)
                    .map(|(_, block)| block)?;
                content.push(block.clone());
            }
        }
    }
    Some(content)
}

fn parse_persisted_tool_media_layout(
    value: Option<&Value>,
) -> Option<Vec<PersistedToolMediaLayoutEntry>> {
    let entries = value?.as_array().filter(|entries| !entries.is_empty())?;
    let mut layout = Vec::new();
    for entry in entries {
        let entry = entry.as_object()?;
        if entry.get("type").and_then(Value::as_str) == Some("text")
            && let Some(text) = entry.get("text").and_then(Value::as_str)
        {
            layout.push(PersistedToolMediaLayoutEntry::Text {
                text: text.to_string(),
            });
            continue;
        }
        if entry.get("type").and_then(Value::as_str) == Some("attachment")
            && let Some(attachment_index) = entry
                .get("attachmentIndex")
                .and_then(Value::as_f64)
                .filter(|index| index.is_finite() && index.fract() == 0.0 && *index >= 0.0)
        {
            layout.push(PersistedToolMediaLayoutEntry::Attachment { attachment_index });
            continue;
        }
        return None;
    }
    Some(layout)
}

fn file_part_data_url(
    part: &FilePart,
    artifact_store: Option<&dyn ToolArtifactStorePort>,
) -> Option<String> {
    if is_usable_data_url(&part.url) {
        return Some(part.url.clone());
    }
    let artifact_uri = durable_artifact_uri_from_file_part(part);
    let (Some(artifact_store), Some(artifact_uri)) = (artifact_store, artifact_uri) else {
        return None;
    };
    let request = ToolArtifactReadRequest {
        uri: artifact_uri.to_string(),
        trace: None,
    };
    match artifact_store.read_tool_result_artifact(&request, &CancelToken::new()) {
        Ok(artifact) if is_usable_data_url(&artifact.content) => Some(artifact.content),
        Ok(_) | Err(_) => None,
    }
}

fn attachment_ref_from_file_part(part: &FilePart) -> AttachmentRef {
    let artifact_uri = part
        .source
        .as_ref()
        .and_then(file_or_symbol_path)
        .filter(|_| {
            is_image_mime(&part.mime) || part.mime.starts_with("video/") || is_pdf_mime(&part.mime)
        })
        .and_then(|_| durable_artifact_uri_from_file_part(part));
    AttachmentRef {
        id: part.id.clone(),
        // A cold restore takes the body from the durable artifact; keeping the persisted
        // original path as the current request path would let the base64 and the source
        // path point at different content once the original file is deleted or changed.
        // With an artifact, image and video restore as inline, and the request projection
        // rebuilds the path from the same artifact.
        kind: if artifact_uri.is_some() {
            AttachmentKind::Inline
        } else {
            match part.source.as_ref() {
                Some(FilePartSource::Resource { .. }) => AttachmentKind::Resource,
                Some(_) => AttachmentKind::LocalFile,
                None => AttachmentKind::Inline,
            }
        },
        uri: Some(match (artifact_uri, part.source.as_ref()) {
            (Some(artifact_uri), _) => artifact_uri.to_string(),
            (None, Some(FilePartSource::Resource { uri, .. })) => uri.clone(),
            (None, _) => part.url.clone(),
        }),
        path: match artifact_uri {
            Some(_) => None,
            None => part
                .source
                .as_ref()
                .and_then(file_or_symbol_path)
                .map(str::to_string),
        },
        mime_type: Some(part.mime.clone()),
        size_bytes: part
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.size_bytes),
        sha256: part
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.sha256.clone()),
        placeholder: part
            .source
            .as_ref()
            .map(|source| source_text_value(source).to_string())
            .or_else(|| part.filename.clone()),
    }
}

fn durable_artifact_uri_from_file_part(part: &FilePart) -> Option<&str> {
    let artifact_uri = part
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.artifact_uri.as_deref())
        .unwrap_or(&part.url);
    artifact_uri
        .starts_with("zcode-artifact://")
        .then_some(artifact_uri)
}

fn is_image_mime(mime: &str) -> bool {
    mime == "image/*" || mime.starts_with("image/")
}

fn is_pdf_mime(mime: &str) -> bool {
    let first = mime.split(';').next().unwrap_or("");
    first
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_lowercase()
        == "application/pdf"
}

fn is_usable_data_url(value: &str) -> bool {
    value.starts_with("data:")
        && value
            .find(',')
            .is_some_and(|comma_index| comma_index + 1 < value.len())
}

fn concrete_media_type(mime: &str, data_url: &str) -> String {
    if mime != "image/*" {
        return mime.to_string();
    }
    static DATA_URL_MEDIA_TYPE: OnceLock<JsRegex> = OnceLock::new();
    let pattern = DATA_URL_MEDIA_TYPE.get_or_init(|| {
        JsRegex::new(r"^data:([^;,]+)(?:;base64)?,", "i")
            .expect("the pattern is a valid expression")
    });
    pattern
        .captures(data_url)
        .and_then(|captures| captures.get(1))
        .map_or_else(
            || "image/png".to_string(),
            |media_type| media_type.as_str().to_lowercase(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use zc_contracts::interfaces::session_port::PortError;
    use zc_contracts::interfaces::tool_artifact_store_port::{
        ToolArtifactReadResult, ToolArtifactWriteRequest, ToolArtifactWriteResult,
    };

    /// The probe's store: `broken` throws, `empty` holds an empty data URL, every other
    /// URI holds a small PNG data URL.
    struct ProbeStore;

    impl ToolArtifactStorePort for ProbeStore {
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
            let content = match request.uri.as_str() {
                "zcode-artifact://broken" => return Err(PortError::failed("gone")),
                "zcode-artifact://empty" => "data:image/png;base64,",
                _ => "data:image/png;base64,QUJD",
            };
            Ok(ToolArtifactReadResult {
                uri: request.uri.clone(),
                content: content.to_string(),
                content_type: "text/plain".to_string(),
                bytes: content.len() as i64,
                path: None,
            })
        }
    }

    fn part(extra: Value) -> FilePart {
        let mut value = json!({
            "id": "prt_1", "sessionID": "sess_1", "messageID": "msg_1", "type": "file"
        });
        for (key, field) in extra.as_object().unwrap() {
            value[key] = field.clone();
        }
        serde_json::from_value(value).unwrap()
    }

    fn text(value: &str) -> Value {
        json!({"value": value, "start": 0, "end": value.len()})
    }

    // Pinned by lanes/t5/file_part_probe.ts (the "block.*" lines).
    #[test]
    fn file_parts_become_the_original_blocks() {
        let cases = [
            (
                json!({"mime": "text/plain", "url": "file:///a.txt",
                           "metadata": {"storageKind": "local_ref", "pathReferenceText": "see a.txt"}}),
                false,
                r#"{"type":"text","text":"see a.txt"}"#,
            ),
            (
                json!({"mime": "image/png", "filename": "shot.png",
                           "url": "data:image/png;base64,QUJD",
                           "metadata": {"sizeBytes": 3, "sha256": "abc"}}),
                false,
                r#"{"type":"image","mediaType":"image/png","dataUrl":"data:image/png;base64,QUJD","source":{"id":"prt_1","kind":"inline","uri":"data:image/png;base64,QUJD","mimeType":"image/png","sizeBytes":3,"sha256":"abc","placeholder":"shot.png"}}"#,
            ),
            (
                json!({"mime": "image/*", "url": "data:IMAGE/JPEG;base64,QUJD"}),
                false,
                r#"{"type":"image","mediaType":"image/jpeg","dataUrl":"data:IMAGE/JPEG;base64,QUJD","source":{"id":"prt_1","kind":"inline","uri":"data:IMAGE/JPEG;base64,QUJD","mimeType":"image/*"}}"#,
            ),
            (
                json!({"mime": "image/*", "url": "data:;base64,QUJD"}),
                false,
                r#"{"type":"image","mediaType":"image/png","dataUrl":"data:;base64,QUJD","source":{"id":"prt_1","kind":"inline","uri":"data:;base64,QUJD","mimeType":"image/*"}}"#,
            ),
            (
                json!({"mime": "video/mp4", "url": "data:video/mp4;base64,QUJD",
                           "source": {"type": "file", "path": "/w/v.mp4", "text": text("@v.mp4")}}),
                false,
                r#"{"type":"video","mediaType":"video/mp4","dataUrl":"data:video/mp4;base64,QUJD","source":{"id":"prt_1","kind":"local_file","uri":"data:video/mp4;base64,QUJD","path":"/w/v.mp4","mimeType":"video/mp4","placeholder":"@v.mp4"}}"#,
            ),
            (
                json!({"mime": "Application/PDF; charset=x", "filename": "doc.pdf",
                           "url": "data:application/pdf;base64,QUJD"}),
                false,
                r#"{"type":"file","mediaType":"application/pdf","name":"doc.pdf","dataUrl":"data:application/pdf;base64,QUJD","source":{"id":"prt_1","kind":"inline","uri":"data:application/pdf;base64,QUJD","mimeType":"Application/PDF; charset=x","placeholder":"doc.pdf"}}"#,
            ),
            (
                json!({"mime": "text/markdown", "url": "file:///r.md",
                           "metadata": {"preview": {"text": "# hi"}}}),
                false,
                r##"{"type":"text","text":"# hi"}"##,
            ),
            (
                json!({"mime": "text/plain", "url": "file:///a.txt",
                           "source": {"type": "file", "path": "/w/a.txt", "text": text("@a.txt")},
                           "metadata": {"storageKind": "local_ref"}}),
                false,
                r#"{"type":"text","text":"[Attached text/plain: @a.txt]"}"#,
            ),
            (
                json!({"mime": "audio/wav", "url": "file:///s.wav",
                           "metadata": {"storageKind": "local_ref", "originalUrl": "https://x/s.wav"}}),
                false,
                r#"{"type":"text","text":"[Attached audio/wav: https://x/s.wav]"}"#,
            ),
            (
                json!({"mime": "image/png", "url": "zcode-artifact://img",
                           "source": {"type": "file", "path": "/w/i.png", "text": text("@i.png")}}),
                true,
                r#"{"type":"image","mediaType":"image/png","dataUrl":"data:image/png;base64,QUJD","source":{"id":"prt_1","kind":"inline","uri":"zcode-artifact://img","mimeType":"image/png","placeholder":"@i.png"}}"#,
            ),
            (
                json!({"mime": "image/png", "filename": "i.png", "url": "zcode-artifact://img",
                           "source": {"type": "file", "path": "/w/i.png", "text": text("@i.png")}}),
                false,
                r#"{"type":"text","text":"[Attached image/png: i.png]"}"#,
            ),
            (
                json!({"mime": "image/png", "filename": "i.png", "url": "zcode-artifact://broken"}),
                true,
                r#"{"type":"text","text":"[Attached image/png: i.png]"}"#,
            ),
            (
                json!({"mime": "image/png", "url": "zcode-artifact://empty"}),
                true,
                r#"{"type":"text","text":"[Attached image/png: zcode-artifact://empty]"}"#,
            ),
            (
                json!({"mime": "application/pdf", "url": "file:///d.pdf",
                           "source": {"type": "symbol", "path": "/w/d.pdf", "range": {}, "name": "d",
                                      "kind": 1, "text": text("@d.pdf")},
                           "metadata": {"artifactUri": "zcode-artifact://pdf"}}),
                true,
                r#"{"type":"file","mediaType":"application/pdf","dataUrl":"data:image/png;base64,QUJD","source":{"id":"prt_1","kind":"inline","uri":"zcode-artifact://pdf","mimeType":"application/pdf","placeholder":"@d.pdf"}}"#,
            ),
            (
                json!({"mime": "application/octet-stream",
                           "url": "data:application/octet-stream;base64,QUJD",
                           "source": {"type": "resource", "clientName": "srv", "uri": "mcp://srv/r",
                                      "text": text("@r")}}),
                false,
                r#"{"type":"text","text":"[Attached application/octet-stream: data:application/octet-stream;base64,QUJD]"}"#,
            ),
            (
                json!({"mime": "application/zip", "filename": "z.zip", "url": "file:///z.zip"}),
                false,
                r#"{"type":"text","text":"[Attached application/zip: z.zip]"}"#,
            ),
            (
                json!({"mime": "application/zip", "url": "file:///z.zip"}),
                false,
                r#"{"type":"text","text":"[Attached application/zip: file:///z.zip]"}"#,
            ),
        ];
        let store = ProbeStore;
        for (extra, with_store, expected) in cases {
            let store: Option<&dyn ToolArtifactStorePort> =
                if with_store { Some(&store) } else { None };
            let block = file_part_to_content_block(&part(extra.clone()), store);
            assert_eq!(serde_json::to_string(&block).unwrap(), expected, "{extra}");
        }
    }

    // Pinned by lanes/t5/file_part_probe.ts (the "layout.*" lines).
    #[test]
    fn persisted_layouts_project_as_in_the_original() {
        let blocks: Vec<ModelMessageContentBlock> = serde_json::from_value(json!([
            {"type": "text", "text": "A"},
            {"type": "image", "mediaType": "image/png", "dataUrl": "data:image/png;base64,QUJD"}
        ]))
        .unwrap();
        let image =
            r#"{"type":"image","mediaType":"image/png","dataUrl":"data:image/png;base64,QUJD"}"#;
        let cases = [
            (None, "null".to_string()),
            (Some(json!([])), "null".to_string()),
            (
                Some(json!({"type": "text", "text": "x"})),
                "null".to_string(),
            ),
            (
                Some(json!([
                    {"type": "text", "text": "before"},
                    {"type": "attachment", "attachmentIndex": 1},
                    {"type": "attachment", "attachmentIndex": 0}
                ])),
                format!(
                    r#"[{{"type":"text","text":"before"}},{image},{{"type":"text","text":"A"}}]"#
                ),
            ),
            (
                Some(json!([{"type": "attachment", "attachmentIndex": 2}])),
                "null".to_string(),
            ),
            (
                Some(json!([{"type": "attachment", "attachmentIndex": 0.5}])),
                "null".to_string(),
            ),
            (
                Some(json!([{"type": "attachment", "attachmentIndex": -1}])),
                "null".to_string(),
            ),
            (
                Some(json!([{"type": "attachment", "attachmentIndex": 1.0}])),
                format!("[{image}]"),
            ),
            (
                Some(json!([{"type": "text", "text": 3}])),
                "null".to_string(),
            ),
            (Some(json!([null])), "null".to_string()),
            (Some(json!([[]])), "null".to_string()),
        ];
        for (layout, expected) in cases {
            let projected = project_persisted_tool_media_content(layout.as_ref(), &blocks);
            assert_eq!(
                serde_json::to_string(&projected).unwrap(),
                expected,
                "{layout:?}"
            );
        }
    }
}
