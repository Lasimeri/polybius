//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/attachments.ts`: the light display
//! facts of a turn's attachments for the TurnStarted event, and every attachment of a turn
//! resolved into the content block the model receives (URL, materialized pasted text, inline
//! text, inline media, local media, local text file, or a placeholder).
//!
//! `TurnState["attachments"]` is `Option<&[TurnAttachment]>`. A thrown `Error` of the text
//! materialization is `PortError::failed` with the original's message; a store write failure is
//! returned as it is. `options.artifactStore?.writeToolResultBinaryArtifact` is the store's
//! `implements(WriteToolResultBinaryArtifact)`. `attachment.path!` is the path or an empty
//! string. The original's inline options object of `resolvedInlineAttachment` is
//! `InlineMediaResolverOptions`. The barrel re-exports at the end are `pub use` lines.

use std::sync::OnceLock;

use zc_contracts::events::session_events::TurnAttachmentMeta;
use zc_contracts::interfaces::file_system_port::{
    FileSystemNodeKind, FileSystemOperationOptions, FileSystemPort, FileSystemStatRequest,
};
use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::session_store_port::{
    AttachmentPreview, AttachmentRecoverability, AttachmentStorageKind, AttachmentStorageMetadata,
    FilePartSource, FilePartSourceText,
};
use zc_contracts::interfaces::tool_artifact_store_port::{
    ToolArtifactRetention, ToolArtifactStoreOptionalMethod, ToolArtifactStorePort,
    ToolBinaryArtifactWriteRequest,
};
use zc_contracts::model::index::{
    ModelMessageContentBlock, ModelResourceLinkContentBlock, ModelTextContentBlock,
};
use zc_contracts::tools::read::{READ_DEFAULT_MAX_LINES, READ_MAX_FILE_SIZE_BYTES};
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::utf16;
use zc_libs::codec::base64_decode_lenient;
use zc_regex::JsRegex;
use zc_rt::CancelToken;

use super::attachment_artifacts::{
    ReadInlineAttachmentContentOptions, read_inline_attachment_content,
};
use super::attachment_media_resolver::{
    InlineMediaResolverOptions, LocalMediaResolverOptions, resolve_inline_media_attachment,
    resolve_local_media_attachment,
};
use super::attachment_path_reference::{
    PathReferenceReason, ResolvedPathReferenceAttachmentOptions, infer_attachment_mime_from_path,
    is_data_or_artifact_url, is_text_like_path, resolved_inline_text_attachment,
    resolved_path_reference_attachment,
};
use super::attachment_placeholder::{
    ResolvedPlaceholderAttachmentOptions, resolved_placeholder_attachment,
};
use crate::agent::turn_state::{TurnAttachment, TurnAttachmentSourceKind, TurnAttachmentType};
use crate::runtime::deps::{basename, resolve_path};
use crate::runtime::types::ResolvedTurnAttachment;
use crate::tool::handlers::read_text::{ReadTextFileForModelOptions, read_text_file_for_model};

/// `ResolveAttachmentOptions`.
#[derive(Clone, Copy)]
pub struct ResolveAttachmentOptions<'a> {
    /// `abortSignal`.
    pub abort_signal: Option<&'a CancelToken>,
    /// `artifactStore`.
    pub artifact_store: Option<&'a dyn ToolArtifactStorePort>,
    /// `fileSystemPort`.
    pub file_system_port: Option<&'a dyn FileSystemPort>,
    /// `imageProcessorPort`.
    pub image_processor_port: Option<&'a dyn ImageProcessorPort>,
    /// `sessionId`.
    pub session_id: Option<&'a str>,
    /// `traceContext`.
    pub trace_context: &'a TraceContext,
    /// `turnId`.
    pub turn_id: Option<&'a str>,
    /// `workingDirectory`.
    pub working_directory: &'a str,
}

/// An attachment to the light display facts of the TurnStarted event (`TurnAttachmentMeta`).
/// Available before resolve/persist (TurnStarted is sent before resolveTurnAttachments), so it
/// only infers without I/O: filename, mimeType and sizeBytes prefer the values passed through
/// at the protocol boundary and fall back to the path's basename, the extension, the data URL
/// header and the content length.
pub fn summarize_turn_attachments_for_event(
    attachments: Option<&[TurnAttachment]>,
) -> Option<Vec<TurnAttachmentMeta>> {
    let attachments = attachments.filter(|attachments| !attachments.is_empty())?;
    Some(
        attachments
            .iter()
            .enumerate()
            .map(|(index, attachment)| {
                let path = attachment.path.as_deref().filter(|path| !path.is_empty());
                let file_name = attachment
                    .filename
                    .clone()
                    .or_else(|| path.map(basename))
                    .unwrap_or_else(|| format!("attachment-{}", index + 1));
                let data_url_mime = attachment
                    .content
                    .as_deref()
                    .and_then(parse_data_url_header)
                    .map(|header| header.media_type);
                let mime = attachment
                    .mime_type
                    .clone()
                    .or(data_url_mime)
                    .unwrap_or_else(|| {
                        if attachment.type_ == TurnAttachmentType::Url {
                            "text/uri-list".to_string()
                        } else if let Some(path) = path {
                            if attachment.type_ == TurnAttachmentType::Image {
                                infer_image_mime_from_path(path).to_string()
                            } else {
                                infer_attachment_mime_from_path(path)
                            }
                        } else {
                            "application/octet-stream".to_string()
                        }
                    });
                let bytes = attachment.size_bytes.unwrap_or_else(|| {
                    attachment
                        .content
                        .as_ref()
                        .map_or(0, |content| content.len() as i64)
                });
                // Data URL and inline content have no stable reference; a path or a URL is the
                // display layer's reference.
                let ref_ = match path {
                    Some(path) if !is_data_or_artifact_url(path) => Some(path.to_string()),
                    _ if attachment.type_ == TurnAttachmentType::Url => attachment
                        .content
                        .clone()
                        .or_else(|| attachment.path.clone()),
                    _ => None,
                };
                TurnAttachmentMeta {
                    file_name,
                    mime,
                    bytes,
                    ref_: ref_.filter(|value| !value.is_empty()),
                }
            })
            .collect(),
    )
}

/// `resolveTurnAttachments`: one resolved attachment per attachment, in order.
pub fn resolve_turn_attachments(
    attachments: Option<&[TurnAttachment]>,
    options: ResolveAttachmentOptions<'_>,
) -> Result<Vec<ResolvedTurnAttachment>, PortError> {
    let mut resolved = Vec::new();
    for (index, attachment) in attachments.unwrap_or_default().iter().enumerate() {
        resolved.push(resolve_turn_attachment(attachment, index, options)?);
    }
    Ok(resolved)
}

/// The pattern of a materializable text attachment's data URL.
fn text_attachment_data_url_pattern() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        JsRegex::new(
            r"^data:text\/plain(?:;charset=utf-8)?;base64,([A-Za-z0-9+/]*={0,2})$",
            "",
        )
        .expect("the text attachment pattern is a valid regular expression")
    })
}

/// `resolveTurnAttachment`.
fn resolve_turn_attachment(
    attachment: &TurnAttachment,
    index: usize,
    options: ResolveAttachmentOptions<'_>,
) -> Result<ResolvedTurnAttachment, PortError> {
    let numbered = || format!("attachment-{}", index + 1);
    if attachment.type_ == TurnAttachmentType::Url {
        let uri = attachment
            .content
            .clone()
            .or_else(|| attachment.path.clone())
            .unwrap_or_else(numbered);
        return Ok(ResolvedTurnAttachment {
            content_block: ModelMessageContentBlock::ResourceLink(ModelResourceLinkContentBlock {
                uri: uri.clone(),
                name: None,
                title: None,
            }),
            filename: None,
            metadata: AttachmentStorageMetadata {
                original_url: Some(uri.clone()),
                recoverability: Some(AttachmentRecoverability::MetadataOnly),
                storage_kind: Some(AttachmentStorageKind::RemoteRef),
                ..AttachmentStorageMetadata::default()
            },
            mime: "text/uri-list".to_string(),
            source: None,
            url: uri,
        });
    }

    let content = attachment
        .content
        .as_deref()
        .filter(|content| !content.is_empty());
    let source_kind = attachment.source_kind;
    if content.is_some()
        && matches!(
            source_kind,
            Some(TurnAttachmentSourceKind::TopicHistory | TurnAttachmentSourceKind::ClipboardText)
        )
    {
        // Uploaded text material is stored by its owning runtime; it must not be decoded and
        // injected as body text, and the host's local path is not used.
        let inline = read_inline_attachment_content(
            attachment,
            ReadInlineAttachmentContentOptions {
                artifact_store: options.artifact_store,
                trace_context: options.trace_context,
            },
        );
        let write = options.artifact_store.filter(|store| {
            store.implements(ToolArtifactStoreOptionalMethod::WriteToolResultBinaryArtifact)
        });
        let session_id = options
            .session_id
            .filter(|session_id| !session_id.is_empty());
        let (Some(inline), Some(write), Some(session_id)) = (inline, write, session_id) else {
            return Err(PortError::failed(
                "Text attachment materialization unavailable",
            ));
        };
        let Some(encoded) = text_attachment_data_url_pattern().captures(&inline.data_url) else {
            return Err(PortError::failed("Invalid text attachment encoding"));
        };
        let data = base64_decode_lenient(encoded.get(1).map_or("", |group| group.as_str()));
        let data_length = data.len() as i64;
        let never = CancelToken::new();
        let file = write.write_tool_result_binary_artifact(
            &ToolBinaryArtifactWriteRequest {
                session_id: session_id.to_string(),
                turn_id: options.turn_id.map(str::to_string),
                tool_call_id: format!("text-attachment-{index}"),
                tool_name: "prompt-attachment:text".to_string(),
                content: data,
                content_type: "text/plain".to_string(),
                extension: Some("txt".to_string()),
                retention: Some(ToolArtifactRetention::Session),
                trace: Some(options.trace_context.clone()),
            },
            options.abort_signal.unwrap_or(&never),
        )?;
        let Some(file_path) = file.path.filter(|path| !path.is_empty()) else {
            return Err(PortError::failed("Text attachment path unavailable"));
        };
        let mut with_path = attachment.clone();
        with_path.path = Some(file_path.clone());
        return Ok(resolved_path_reference_attachment(
            &with_path,
            &file_path,
            ResolvedPathReferenceAttachmentOptions {
                filename: attachment.filename.clone(),
                mime: Some("text/plain".to_string()),
                reason: if source_kind == Some(TurnAttachmentSourceKind::TopicHistory) {
                    PathReferenceReason::DeferredTopicHistory
                } else {
                    PathReferenceReason::DeferredClipboardText
                },
                size_bytes: Some(data_length),
                source: None,
            },
        ));
    }
    if let Some(content) = content {
        if attachment.type_ == TurnAttachmentType::Pdf && !is_data_or_artifact_url(content) {
            // A PDF once went through the plain file's inline text branch, so a damaged or forged
            // body was UTF-8 decoded and sent to the provider; a PDF accepts only a data URL or an
            // artifact URI and is degraded explicitly before the request.
            return Ok(resolved_placeholder_attachment(
                attachment,
                &attachment.path.clone().unwrap_or_else(numbered),
                "attachment_pdf_invalid",
                ResolvedPlaceholderAttachmentOptions {
                    filename: attachment.filename.clone(),
                    mime: Some("application/pdf".to_string()),
                    size_bytes: attachment.size_bytes,
                    source: None,
                },
            ));
        }
        if attachment.type_ != TurnAttachmentType::Image && !is_data_or_artifact_url(content) {
            return Ok(resolved_inline_text_attachment(attachment, index));
        }

        let Some(inline) = read_inline_attachment_content(
            attachment,
            ReadInlineAttachmentContentOptions {
                artifact_store: options.artifact_store,
                trace_context: options.trace_context,
            },
        ) else {
            let placeholder = attachment.path.clone().unwrap_or_else(numbered);
            return Ok(resolved_placeholder_attachment(
                attachment,
                &placeholder,
                "attachment_read_failed",
                ResolvedPlaceholderAttachmentOptions::default(),
            ));
        };
        let mut with_content = attachment.clone();
        with_content.content = Some(inline.data_url);
        return resolved_inline_attachment(
            &with_content,
            index,
            InlineMediaResolverOptions {
                abort_signal: options.abort_signal,
                artifact_store: options.artifact_store,
                existing_artifact_uri: inline.artifact_uri.as_deref(),
                image_processor_port: options.image_processor_port,
                session_id: options.session_id,
                trace_context: options.trace_context,
                turn_id: options.turn_id,
            },
        );
    }

    if attachment
        .path
        .as_deref()
        .is_some_and(|path| !path.is_empty())
        && let Some(file_system_port) = options.file_system_port
    {
        if matches!(
            attachment.type_,
            TurnAttachmentType::Image | TurnAttachmentType::Video | TurnAttachmentType::Pdf
        ) {
            return resolve_local_media_attachment(
                attachment,
                index,
                LocalMediaResolverOptions {
                    abort_signal: options.abort_signal,
                    artifact_store: options.artifact_store,
                    image_processor_port: options.image_processor_port,
                    session_id: options.session_id,
                    trace_context: options.trace_context,
                    turn_id: options.turn_id,
                    file_system_port,
                    working_directory: options.working_directory,
                },
            );
        }
        return Ok(resolve_local_file_attachment(
            attachment,
            LocalFileAttachmentOptions {
                abort_signal: options.abort_signal,
                file_system_port,
                trace_context: options.trace_context,
                working_directory: options.working_directory,
            },
        ));
    }

    let placeholder = attachment.path.clone().unwrap_or_else(numbered);
    Ok(resolved_placeholder_attachment(
        attachment,
        &placeholder,
        "attachment_read_failed",
        ResolvedPlaceholderAttachmentOptions::default(),
    ))
}

/// `resolvedInlineAttachment`.
fn resolved_inline_attachment(
    attachment: &TurnAttachment,
    index: usize,
    options: InlineMediaResolverOptions<'_>,
) -> Result<ResolvedTurnAttachment, PortError> {
    let parsed = attachment
        .content
        .as_deref()
        .filter(|content| content.starts_with("data:"))
        .and_then(parse_data_url_header);
    let parsed_media_type = parsed.as_ref().map(|header| header.media_type.as_str());
    if let Some(media) =
        resolve_inline_media_attachment(attachment, index, parsed_media_type, options)?
    {
        return Ok(media);
    }

    let content = attachment.content.clone().unwrap_or_default();
    let byte_length = content.len() as i64;
    Ok(ResolvedTurnAttachment {
        content_block: ModelMessageContentBlock::Text(ModelTextContentBlock {
            text: content.clone(),
        }),
        filename: None,
        metadata: AttachmentStorageMetadata {
            original_url: attachment
                .path
                .clone()
                .or_else(|| attachment.content.clone()),
            preview: Some(AttachmentPreview {
                text: Some(content),
                truncated: Some(false),
                original_bytes: Some(byte_length),
                ..AttachmentPreview::default()
            }),
            recoverability: Some(AttachmentRecoverability::ProviderReady),
            size_bytes: Some(byte_length),
            storage_kind: Some(AttachmentStorageKind::Inline),
            ..AttachmentStorageMetadata::default()
        },
        mime: parsed_media_type.map_or_else(
            || {
                if attachment.type_ == TurnAttachmentType::Image {
                    "image/*".to_string()
                } else {
                    "text/plain".to_string()
                }
            },
            str::to_string,
        ),
        source: None,
        url: attachment.content.clone().unwrap_or_default(),
    })
}

/// The `options` of `resolveLocalFileAttachment`.
#[derive(Clone, Copy)]
struct LocalFileAttachmentOptions<'a> {
    abort_signal: Option<&'a CancelToken>,
    file_system_port: &'a dyn FileSystemPort,
    trace_context: &'a TraceContext,
    working_directory: &'a str,
}

/// `resolveLocalFileAttachment`: every failure becomes the read-failure placeholder.
fn resolve_local_file_attachment(
    attachment: &TurnAttachment,
    options: LocalFileAttachmentOptions<'_>,
) -> ResolvedTurnAttachment {
    let attachment_path = attachment.path.clone().unwrap_or_default();
    let absolute_path = resolve_path(&[options.working_directory, &attachment_path]);
    let filename = basename(&absolute_path);
    let mime = "text/plain";
    let source = FilePartSource::File {
        path: absolute_path.clone(),
        text: FilePartSourceText {
            value: attachment_path.clone(),
            start: 0,
            end: utf16::len(&attachment_path) as i64,
        },
    };
    let never = CancelToken::new();
    let cancel = options.abort_signal.unwrap_or(&never);

    let Ok(stat) = options.file_system_port.stat(
        &FileSystemStatRequest {
            path: absolute_path.clone(),
            trace: Some(options.trace_context.clone()),
        },
        &FileSystemOperationOptions::default(),
        cancel,
    ) else {
        return local_file_read_failure(attachment, &attachment_path, &filename, mime, &source);
    };
    if stat.kind != FileSystemNodeKind::File {
        return resolved_placeholder_attachment(
            attachment,
            &attachment_path,
            "attachment_not_file",
            ResolvedPlaceholderAttachmentOptions {
                filename: Some(filename),
                mime: Some(mime.to_string()),
                size_bytes: Some(stat.size_bytes),
                source: Some(source),
            },
        );
    }

    if !is_text_like_path(&absolute_path) {
        // A suspected binary file must not be read into the prompt as text; only a path
        // reference is delivered for later tools.
        return resolved_path_reference_attachment(
            attachment,
            &attachment_path,
            ResolvedPathReferenceAttachmentOptions {
                filename: Some(filename),
                mime: Some(infer_attachment_mime_from_path(&absolute_path)),
                reason: PathReferenceReason::BinaryFile,
                size_bytes: Some(stat.size_bytes),
                source: Some(source),
            },
        );
    }

    if let Some(
        source_kind @ (TurnAttachmentSourceKind::ClipboardText
        | TurnAttachmentSourceKind::TopicHistory),
    ) = attachment.source_kind
    {
        // A long paste already became a temporary file; reading it ahead would put the body
        // back into the prompt_attachment system prompt. Only the real local attachment
        // reference is delivered; the model reads it through the file tools when it needs it.
        return resolved_path_reference_attachment(
            attachment,
            &attachment_path,
            ResolvedPathReferenceAttachmentOptions {
                filename: Some(filename),
                mime: Some(mime.to_string()),
                reason: if source_kind == TurnAttachmentSourceKind::TopicHistory {
                    PathReferenceReason::DeferredTopicHistory
                } else {
                    PathReferenceReason::DeferredClipboardText
                },
                size_bytes: Some(stat.size_bytes),
                source: Some(source),
            },
        );
    }

    let is_oversized_text = stat.size_bytes > READ_MAX_FILE_SIZE_BYTES as i64;
    let Ok(read) = read_text_file_for_model(ReadTextFileForModelOptions {
        cancel,
        allow_partial_fallback: is_oversized_text.then_some(true),
        file_path: &absolute_path,
        file_system_port: options.file_system_port,
        limit: is_oversized_text.then_some(READ_DEFAULT_MAX_LINES as i64),
        on_read: None,
        offset: is_oversized_text.then_some(1),
        trace: Some(options.trace_context.clone()),
    }) else {
        return local_file_read_failure(attachment, &attachment_path, &filename, mime, &source);
    };
    let truncated = read.truncated.unwrap_or(false);
    ResolvedTurnAttachment {
        content_block: ModelMessageContentBlock::Text(ModelTextContentBlock {
            text: read.content.clone(),
        }),
        filename: Some(filename),
        metadata: AttachmentStorageMetadata {
            original_url: attachment.path.clone(),
            preview: Some(AttachmentPreview {
                text: Some(read.content),
                truncated: Some(truncated),
                original_bytes: read.size_bytes,
                start_line: Some(read.start_line),
                total_lines: Some(read.total_lines),
                truncated_by_token_cap: read.truncated_by_token_cap,
                partial_view_notice: read.partial_view_notice,
            }),
            recoverability: Some(if truncated {
                AttachmentRecoverability::PreviewOnly
            } else {
                AttachmentRecoverability::ProviderReady
            }),
            size_bytes: read.size_bytes,
            storage_kind: Some(AttachmentStorageKind::Inline),
            ..AttachmentStorageMetadata::default()
        },
        mime: "text/plain".to_string(),
        source: Some(source),
        url: attachment_path,
    }
}

/// The `catch` of `resolveLocalFileAttachment`.
fn local_file_read_failure(
    attachment: &TurnAttachment,
    attachment_path: &str,
    filename: &str,
    mime: &str,
    source: &FilePartSource,
) -> ResolvedTurnAttachment {
    resolved_placeholder_attachment(
        attachment,
        attachment_path,
        "attachment_read_failed",
        ResolvedPlaceholderAttachmentOptions {
            filename: Some(filename.to_string()),
            mime: Some(mime.to_string()),
            size_bytes: None,
            source: Some(source.clone()),
        },
    )
}

pub use super::attachment_data_url::parse_data_url_header;
pub use super::attachment_image::{infer_image_mime_from_path, prepare_image_data_url};

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::{Value, json};
    use zc_contracts::interfaces::tool_artifact_store_port::{
        ToolArtifactReadRequest, ToolArtifactReadResult, ToolArtifactWriteRequest,
        ToolArtifactWriteResult,
    };

    use super::super::attachment_media_resolver::tests::{ScriptedFileSystem, printed};
    use super::*;

    /// The store of `lanes/t6/batch4_probe.ts`.
    #[derive(Default)]
    struct ProbeStore {
        written: Mutex<Vec<ToolBinaryArtifactWriteRequest>>,
    }

    impl ToolArtifactStorePort for ProbeStore {
        fn implements(&self, method: ToolArtifactStoreOptionalMethod) -> bool {
            method == ToolArtifactStoreOptionalMethod::WriteToolResultBinaryArtifact
        }

        fn write_tool_result_artifact(
            &self,
            _request: &ToolArtifactWriteRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactWriteResult, PortError> {
            Err(PortError::failed("unused"))
        }

        fn write_tool_result_binary_artifact(
            &self,
            request: &ToolBinaryArtifactWriteRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactWriteResult, PortError> {
            self.written
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(request.clone());
            Ok(ToolArtifactWriteResult {
                id: "a".to_string(),
                uri: "zcode-artifact://s/t".to_string(),
                path: Some("/store/text-attachment.txt".to_string()),
                bytes: request.content.len() as i64,
                content_type: "text/plain".to_string(),
                created_at: 0,
            })
        }

        fn read_tool_result_artifact(
            &self,
            request: &ToolArtifactReadRequest,
            _cancel: &CancelToken,
        ) -> Result<ToolArtifactReadResult, PortError> {
            Ok(ToolArtifactReadResult {
                uri: request.uri.clone(),
                content: "data:text/plain;base64,aGVsbG8=".to_string(),
                content_type: "text/plain".to_string(),
                bytes: 1,
                path: None,
            })
        }
    }

    fn attachments(value: Value) -> Vec<TurnAttachment> {
        serde_json::from_value(value).expect("the probe's attachments parse")
    }

    #[test]
    fn event_summaries_match_the_original() {
        assert_eq!(summarize_turn_attachments_for_event(None), None);
        assert_eq!(summarize_turn_attachments_for_event(Some(&[])), None);
        let list = attachments(json!([
            {"type": "file", "path": "/d/notes.md"},
            {"type": "image", "path": "/d/pic.JPG"},
            {"type": "image", "content": "data:image/webp;base64,AA"},
            {"type": "url", "content": "https://example.invalid/x"},
            {"type": "url", "path": "u"},
            {"type": "file", "content": "h\u{e9}llo", "filename": "given.txt", "mimeType": "text/x-given", "sizeBytes": 42},
            {"type": "pdf", "path": "data:application/pdf;base64,AA"},
            {"type": "video"},
            {"type": "file", "path": "zcode-artifact://s/a"}
        ]));
        let summary = summarize_turn_attachments_for_event(Some(&list))
            .expect("a non-empty list is summarized");
        assert_eq!(
            serde_json::to_value(summary).expect("the summary serializes"),
            json!([{"fileName":"notes.md","mime":"text/markdown","bytes":0,"ref":"/d/notes.md"},{"fileName":"pic.JPG","mime":"image/jpeg","bytes":0,"ref":"/d/pic.JPG"},{"fileName":"attachment-3","mime":"image/webp","bytes":25},{"fileName":"attachment-4","mime":"text/uri-list","bytes":25,"ref":"https://example.invalid/x"},{"fileName":"u","mime":"text/uri-list","bytes":0,"ref":"u"},{"fileName":"given.txt","mime":"text/x-given","bytes":42},{"fileName":"pdf;base64,AA","mime":"application/octet-stream","bytes":0},{"fileName":"attachment-8","mime":"application/octet-stream","bytes":0},{"fileName":"a","mime":"application/octet-stream","bytes":0}])
        );
    }

    #[test]
    fn attachments_resolve_as_the_original() {
        let trace = TraceContext::new("trace_1");
        let store = ProbeStore::default();
        let binary = ScriptedFileSystem {
            stat: Some((FileSystemNodeKind::File, 10)),
            ..Default::default()
        };
        let directory = ScriptedFileSystem {
            stat: Some((FileSystemNodeKind::Directory, 0)),
            ..Default::default()
        };
        let paste = ScriptedFileSystem {
            stat: Some((FileSystemNodeKind::File, 7)),
            ..Default::default()
        };
        let failing = ScriptedFileSystem::default();
        let base = ResolveAttachmentOptions {
            abort_signal: None,
            artifact_store: None,
            file_system_port: None,
            image_processor_port: None,
            session_id: None,
            trace_context: &trace,
            turn_id: None,
            working_directory: "/w",
        };
        let with_store = ResolveAttachmentOptions {
            artifact_store: Some(&store),
            session_id: Some("ses_1"),
            ..base
        };
        let with_fs = |file_system: &'static str| match file_system {
            "binary" => ResolveAttachmentOptions {
                file_system_port: Some(&binary),
                ..base
            },
            "directory" => ResolveAttachmentOptions {
                file_system_port: Some(&directory),
                ..base
            },
            "paste" => ResolveAttachmentOptions {
                file_system_port: Some(&paste),
                ..base
            },
            _ => ResolveAttachmentOptions {
                file_system_port: Some(&failing),
                ..base
            },
        };
        let source = |path: &str, value: &str| json!({"type":"file","path":path,"text":{"value":value,"start":0,"end":value.len()}});
        let reason = |mime: &str, placeholder: &str, why: &str| {
            format!(
                "Attached {mime}: {placeholder}\nThe file was sent by local path because {why}.\nUse the available file reading tools if you need to inspect the file contents."
            )
        };
        let clipboard_text = reason(
            "text/plain",
            "/store/text-attachment.txt",
            "it is a pasted-text temporary attachment that is deferred to keep the model context small",
        );
        let topic_text = reason(
            "text/plain",
            "/store/text-attachment.txt",
            "topic history is provided for on-demand reading",
        );
        let binary_text = reason(
            "application/octet-stream",
            "bin/a.so",
            "the file is not a known text attachment",
        );
        let local_paste_text = reason(
            "text/plain",
            "tmp/paste.txt",
            "it is a pasted-text temporary attachment that is deferred to keep the model context small",
        );
        let cases = [
            (
                json!([{"type":"url","content":"https://example.invalid/x"}]),
                base,
                json!([{"contentBlock":{"type":"resource_link","uri":"https://example.invalid/x"},"metadata":{"originalUrl":"https://example.invalid/x","recoverability":"metadata_only","storageKind":"remote_ref"},"mime":"text/uri-list","url":"https://example.invalid/x"}]),
            ),
            (
                json!([{"type":"url"}]),
                base,
                json!([{"contentBlock":{"type":"resource_link","uri":"attachment-1"},"metadata":{"originalUrl":"attachment-1","recoverability":"metadata_only","storageKind":"remote_ref"},"mime":"text/uri-list","url":"attachment-1"}]),
            ),
            (
                json!([{"type":"file","path":"/d/a.txt","content":"body"}]),
                base,
                json!([{"contentBlock":{"type":"text","text":"body"},"filename":"a.txt","metadata":{"originalUrl":"/d/a.txt","preview":{"text":"body","truncated":false,"originalBytes":4},"recoverability":"provider_ready","sizeBytes":4,"storageKind":"inline"},"mime":"text/plain","url":"/d/a.txt"}]),
            ),
            (
                json!([{"type":"pdf","content":"not a data url","filename":"p.pdf","sizeBytes":5}]),
                base,
                json!([{"contentBlock":{"type":"text","text":"[Attached application/pdf: attachment-1]"},"filename":"p.pdf","metadata":{"errorCode":"attachment_pdf_invalid","originalUrl":"not a data url","recoverability":"metadata_only","sizeBytes":5,"storageKind":"metadata_only"},"mime":"application/pdf","url":"inline:pdf"}]),
            ),
            (
                json!([{"type":"image","content":"data:image/png;base64,iVBORw0KGgo="}]),
                base,
                json!([{"contentBlock":{"type":"image","mediaType":"image/png","dataUrl":"data:image/png;base64,iVBORw0KGgo=","source":{"id":"turn-attachment-1","kind":"inline","mimeType":"image/png","placeholder":"attachment-1"}},"metadata":{"recoverability":"provider_ready","sizeBytes":34,"storageKind":"inline"},"mime":"image/png","url":"data:image/png;base64,iVBORw0KGgo="}]),
            ),
            (
                json!([{"type":"file","content":"data:text/plain;base64,QQ=="}]),
                base,
                json!([{"contentBlock":{"type":"text","text":"data:text/plain;base64,QQ=="},"metadata":{"originalUrl":"data:text/plain;base64,QQ==","preview":{"text":"data:text/plain;base64,QQ==","truncated":false,"originalBytes":27},"recoverability":"provider_ready","sizeBytes":27,"storageKind":"inline"},"mime":"text/plain","url":"data:text/plain;base64,QQ=="}]),
            ),
            (
                json!([{"type":"image","content":"zcode-artifact://s/x"}]),
                base,
                json!([{"contentBlock":{"type":"text","text":"[Attached image/*: attachment-1]"},"metadata":{"errorCode":"attachment_read_failed","originalUrl":"zcode-artifact://s/x","recoverability":"metadata_only","storageKind":"metadata_only"},"mime":"image/*","url":"zcode-artifact://s/x"}]),
            ),
            (
                json!([{"type":"file","content":"data:text/plain;base64,aGVsbG8=","sourceKind":"clipboard-text","filename":"paste.txt"}]),
                ResolveAttachmentOptions {
                    turn_id: Some("turn_1"),
                    ..with_store
                },
                json!([{"contentBlock":{"type":"text","text":clipboard_text},"filename":"paste.txt","metadata":{"originalUrl":"/store/text-attachment.txt","recoverability":"metadata_only","sizeBytes":5,"storageKind":"local_ref","pathReferenceText":clipboard_text},"mime":"text/plain","url":"/store/text-attachment.txt"}]),
            ),
            (
                json!([{"type":"file","content":"zcode-artifact://s/h","sourceKind":"topic-history"}]),
                with_store,
                json!([{"contentBlock":{"type":"text","text":topic_text},"metadata":{"originalUrl":"/store/text-attachment.txt","recoverability":"metadata_only","sizeBytes":5,"storageKind":"local_ref","pathReferenceText":topic_text},"mime":"text/plain","url":"/store/text-attachment.txt"}]),
            ),
            (
                json!([{"type":"file"}]),
                base,
                json!([{"contentBlock":{"type":"text","text":"[Attached text/plain: attachment-1]"},"metadata":{"errorCode":"attachment_read_failed","recoverability":"metadata_only","storageKind":"metadata_only"},"mime":"text/plain","url":""}]),
            ),
            (
                json!([{"type":"file","path":"bin/a.so"}]),
                with_fs("binary"),
                json!([{"contentBlock":{"type":"text","text":binary_text},"filename":"a.so","metadata":{"originalUrl":"bin/a.so","recoverability":"metadata_only","sizeBytes":10,"storageKind":"local_ref","pathReferenceText":binary_text},"mime":"application/octet-stream","source":source("/w/bin/a.so","bin/a.so"),"url":"bin/a.so"}]),
            ),
            (
                json!([{"type":"file","path":"src"}]),
                with_fs("directory"),
                json!([{"contentBlock":{"type":"text","text":"[Attached text/plain: src]"},"filename":"src","metadata":{"errorCode":"attachment_not_file","originalUrl":"src","recoverability":"metadata_only","sizeBytes":0,"storageKind":"local_ref"},"mime":"text/plain","source":source("/w/src","src"),"url":"src"}]),
            ),
            (
                json!([{"type":"file","path":"tmp/paste.txt","sourceKind":"clipboard-text"}]),
                with_fs("paste"),
                json!([{"contentBlock":{"type":"text","text":local_paste_text},"filename":"paste.txt","metadata":{"originalUrl":"tmp/paste.txt","recoverability":"metadata_only","sizeBytes":7,"storageKind":"local_ref","pathReferenceText":local_paste_text},"mime":"text/plain","source":source("/w/tmp/paste.txt","tmp/paste.txt"),"url":"tmp/paste.txt"}]),
            ),
            (
                json!([{"type":"file","path":"a.txt"}]),
                with_fs("failing"),
                json!([{"contentBlock":{"type":"text","text":"[Attached text/plain: a.txt]"},"filename":"a.txt","metadata":{"errorCode":"attachment_read_failed","originalUrl":"a.txt","recoverability":"metadata_only","storageKind":"local_ref"},"mime":"text/plain","source":source("/w/a.txt","a.txt"),"url":"a.txt"}]),
            ),
            (
                json!([{"type":"pdf","path":"docs/a.pdf"}]),
                with_fs("failing"),
                json!([{"contentBlock":{"type":"text","text":"[Attached application/pdf: docs/a.pdf]"},"filename":"a.pdf","metadata":{"errorCode":"attachment_read_failed","originalUrl":"docs/a.pdf","recoverability":"metadata_only","storageKind":"local_ref"},"mime":"application/pdf","source":source("/w/docs/a.pdf","docs/a.pdf"),"url":"docs/a.pdf"}]),
            ),
        ];
        for (input, options, expected) in cases {
            let list = attachments(input.clone());
            let resolved =
                resolve_turn_attachments(Some(&list), options).expect("the probe's case resolves");
            assert_eq!(
                Value::Array(resolved.iter().map(printed).collect()),
                expected,
                "{input}"
            );
        }
        let written = store.written.lock().unwrap_or_else(|p| p.into_inner());
        assert_eq!(written.len(), 2);
        assert_eq!(written[0].tool_call_id, "text-attachment-0");
        assert_eq!(written[0].tool_name, "prompt-attachment:text");
        assert_eq!(written[0].content, b"hello");
        assert_eq!(written[0].turn_id.as_deref(), Some("turn_1"));
        assert_eq!(written[0].extension.as_deref(), Some("txt"));
        assert_eq!(written[1].turn_id, None);

        let errors = [
            (
                json!([{"type":"file","content":"data:text/plain;base64,aGVsbG8=","sourceKind":"clipboard-text"}]),
                base,
                "Text attachment materialization unavailable",
            ),
            (
                json!([{"type":"file","content":"data:text/html;base64,aGVsbG8=","sourceKind":"clipboard-text"}]),
                with_store,
                "Invalid text attachment encoding",
            ),
        ];
        for (input, options, expected) in errors {
            let list = attachments(input);
            let error =
                resolve_turn_attachments(Some(&list), options).expect_err("the original throws");
            assert!(error.to_string().contains(expected), "{error}");
        }
    }
}
