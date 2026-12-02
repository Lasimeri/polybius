//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/attachment-media-resolver.ts`: an
//! image, PDF or video attachment resolved into the model content block it becomes, from an
//! inline data URL or from a local file, with the placeholder or path-reference fallbacks.
//!
//! `abortSignal?` is `Option<&CancelToken>` (absent: a token that never fires); the file system
//! port's `{ signal }` is that token with default operation options. A failure of the artifact
//! store write is returned (`PortError`); every other failure resolves to a placeholder, as in
//! the original. `attachment.path!` is the path or an empty string. `isFileSystemPortError(error)
//! && error.code === "too_large"` is the code of the typed `FileSystemPortError`.
//! `InlineMediaResolverOptions`, `LocalMediaResolverOptions` (the inline options without
//! `existingArtifactUri`, plus the file system and the working directory) and `LocalMediaContext`
//! are structs of borrowed values.

use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemNodeKind, FileSystemOperationOptions, FileSystemPort,
    FileSystemReadBytesRequest, FileSystemReadTextRequest, FileSystemStatRequest,
    FileSystemStatResult, FileSystemTextEncoding,
};
use zc_contracts::interfaces::image_processor_port::ImageProcessorPort;
use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::session_store_port::{
    AttachmentStorageMetadata, FilePartSource, FilePartSourceText,
};
use zc_contracts::interfaces::tool_artifact_store_port::ToolArtifactStorePort;
use zc_contracts::model::index::{
    AttachmentKind, AttachmentRef, ModelFileContentBlock, ModelImageContentBlock,
    ModelMessageContentBlock, ModelVideoContentBlock,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_json::utf16;
use zc_libs::codec::base64_encode;
use zc_rt::CancelToken;
use zc_shared::zcode_media_policy::VIDEO_INPUT_MAX_BYTES;

use super::attachment_artifacts::{PersistAttachmentDataUrlOptions, persist_attachment_data_url};
use super::attachment_image::{
    PrepareImageDataUrlOptions, infer_image_mime_from_path, prepare_image_data_url,
};
use super::attachment_path_reference::{
    PathReferenceReason, ResolvedPathReferenceAttachmentOptions,
    resolved_path_reference_attachment, video_mime_text,
};
use super::attachment_pdf::{PDF_INPUT_MAX_BYTES, is_pdf_bytes, parse_inline_pdf_data_url};
use super::attachment_placeholder::{
    ResolvedPlaceholderAttachmentOptions, resolved_placeholder_attachment,
};
use super::attachment_video::{infer_video_mime_from_path, parse_inline_video_data_url};
use crate::agent::turn_state::{TurnAttachment, TurnAttachmentType};
use crate::runtime::deps::{basename, resolve_path};
use crate::runtime::types::{INLINE_MEDIA_ATTACHMENT_MAX_BYTES, ResolvedTurnAttachment};

/// `InlineMediaResolverOptions`.
#[derive(Clone, Copy)]
pub struct InlineMediaResolverOptions<'a> {
    /// `abortSignal`.
    pub abort_signal: Option<&'a CancelToken>,
    /// `artifactStore`.
    pub artifact_store: Option<&'a dyn ToolArtifactStorePort>,
    /// `existingArtifactUri`.
    pub existing_artifact_uri: Option<&'a str>,
    /// `imageProcessorPort`.
    pub image_processor_port: Option<&'a dyn ImageProcessorPort>,
    /// `sessionId`.
    pub session_id: Option<&'a str>,
    /// `traceContext`.
    pub trace_context: &'a TraceContext,
    /// `turnId`.
    pub turn_id: Option<&'a str>,
}

/// `LocalMediaResolverOptions`.
#[derive(Clone, Copy)]
pub struct LocalMediaResolverOptions<'a> {
    /// `abortSignal`.
    pub abort_signal: Option<&'a CancelToken>,
    /// `artifactStore`.
    pub artifact_store: Option<&'a dyn ToolArtifactStorePort>,
    /// `imageProcessorPort`.
    pub image_processor_port: Option<&'a dyn ImageProcessorPort>,
    /// `sessionId`.
    pub session_id: Option<&'a str>,
    /// `traceContext`.
    pub trace_context: &'a TraceContext,
    /// `turnId`.
    pub turn_id: Option<&'a str>,
    /// `fileSystemPort`.
    pub file_system_port: &'a dyn FileSystemPort,
    /// `workingDirectory`.
    pub working_directory: &'a str,
}

/// `LocalMediaContext`.
struct LocalMediaContext<'a> {
    absolute_path: String,
    attachment: &'a TurnAttachment,
    filename: String,
    index: usize,
    mime: String,
    options: LocalMediaResolverOptions<'a>,
    source: FilePartSource,
    stat: FileSystemStatResult,
}

/// `{ ...(artifactUri ? { uri: artifactUri } : {}) }`: a non-empty artifact URI.
fn truthy(value: &Option<String>) -> Option<String> {
    value.clone().filter(|value| !value.is_empty())
}

/// `resolveInlineMediaAttachment`: `Ok(None)` when the attachment is no inline image, PDF or
/// video.
pub fn resolve_inline_media_attachment(
    attachment: &TurnAttachment,
    index: usize,
    parsed_media_type: Option<&str>,
    options: InlineMediaResolverOptions<'_>,
) -> Result<Option<ResolvedTurnAttachment>, PortError> {
    let placeholder = attachment
        .path
        .clone()
        .unwrap_or_else(|| format!("attachment-{}", index + 1));
    let content = attachment
        .content
        .as_deref()
        .filter(|content| !content.is_empty());
    let persist_options = PersistAttachmentDataUrlOptions {
        abort_signal: options.abort_signal,
        artifact_store: options.artifact_store,
        existing_artifact_uri: options.existing_artifact_uri,
        session_id: options.session_id,
        trace_context: options.trace_context,
        turn_id: options.turn_id,
    };
    if attachment.type_ == TurnAttachmentType::Image
        && let Some(content) = content
        && let Some(parsed_media_type) =
            parsed_media_type.filter(|media_type| media_type.starts_with("image/"))
    {
        let prepared = match prepare_image_data_url(
            content,
            parsed_media_type,
            PrepareImageDataUrlOptions {
                abort_signal: options.abort_signal,
                image_processor_port: options.image_processor_port,
                trace_context: options.trace_context,
            },
        ) {
            Ok(prepared) => prepared,
            Err(_) => {
                return Ok(Some(resolved_placeholder_attachment(
                    attachment,
                    &placeholder,
                    "attachment_image_resize_failed",
                    ResolvedPlaceholderAttachmentOptions::default(),
                )));
            }
        };
        let Some(prepared) = prepared else {
            return Ok(Some(resolved_placeholder_attachment(
                attachment,
                &placeholder,
                "attachment_image_invalid",
                ResolvedPlaceholderAttachmentOptions::default(),
            )));
        };
        let resource = persist_attachment_data_url(
            &prepared.data_url,
            index,
            &prepared.media_type,
            persist_options,
        )?;
        let has_existing = options
            .existing_artifact_uri
            .is_some_and(|uri| !uri.is_empty());
        return Ok(Some(ResolvedTurnAttachment {
            content_block: ModelMessageContentBlock::Image(ModelImageContentBlock {
                media_type: prepared.media_type.clone(),
                data_url: prepared.data_url.clone(),
                detail: None,
                source: Some(AttachmentRef {
                    id: format!("turn-attachment-{}", index + 1),
                    kind: AttachmentKind::Inline,
                    uri: truthy(&resource.metadata.artifact_uri),
                    path: None,
                    mime_type: Some(if has_existing {
                        parsed_media_type.to_string()
                    } else {
                        prepared.media_type.clone()
                    }),
                    size_bytes: None,
                    sha256: None,
                    placeholder: Some(placeholder),
                }),
            }),
            filename: None,
            metadata: AttachmentStorageMetadata {
                image: prepared.metadata,
                recoverability: Some(resource.metadata.recoverability),
                size_bytes: Some(content.len() as i64),
                storage_kind: Some(resource.metadata.storage_kind),
                artifact_uri: truthy(&resource.metadata.artifact_uri),
                ..AttachmentStorageMetadata::default()
            },
            mime: prepared.media_type,
            source: None,
            url: resource.url,
        }));
    }

    if attachment.type_ == TurnAttachmentType::Pdf
        && let Some(content) = content
    {
        let Some(pdf_data) = parse_inline_pdf_data_url(content) else {
            return Ok(Some(resolved_placeholder_attachment(
                attachment,
                &placeholder,
                "attachment_pdf_invalid",
                ResolvedPlaceholderAttachmentOptions {
                    filename: attachment.filename.clone(),
                    mime: Some("application/pdf".to_string()),
                    size_bytes: attachment.size_bytes,
                    source: None,
                },
            )));
        };
        if pdf_data.size_bytes == 0 || pdf_data.size_bytes > PDF_INPUT_MAX_BYTES {
            return Ok(Some(resolved_placeholder_attachment(
                attachment,
                &placeholder,
                "attachment_pdf_invalid",
                ResolvedPlaceholderAttachmentOptions {
                    filename: attachment.filename.clone(),
                    mime: Some("application/pdf".to_string()),
                    size_bytes: Some(pdf_data.size_bytes),
                    source: None,
                },
            )));
        }
        let resource =
            persist_attachment_data_url(content, index, pdf_data.media_type, persist_options)?;
        return Ok(Some(ResolvedTurnAttachment {
            content_block: ModelMessageContentBlock::File(ModelFileContentBlock {
                media_type: pdf_data.media_type.to_string(),
                name: attachment.filename.clone(),
                uri: None,
                data_url: Some(content.to_string()),
                text: None,
                source: Some(AttachmentRef {
                    id: format!("turn-attachment-{}", index + 1),
                    kind: AttachmentKind::Inline,
                    uri: truthy(&resource.metadata.artifact_uri),
                    path: None,
                    mime_type: Some(pdf_data.media_type.to_string()),
                    size_bytes: None,
                    sha256: None,
                    placeholder: Some(placeholder),
                }),
            }),
            filename: attachment.filename.clone(),
            metadata: AttachmentStorageMetadata {
                recoverability: Some(resource.metadata.recoverability),
                size_bytes: Some(pdf_data.size_bytes),
                storage_kind: Some(resource.metadata.storage_kind),
                artifact_uri: truthy(&resource.metadata.artifact_uri),
                ..AttachmentStorageMetadata::default()
            },
            mime: pdf_data.media_type.to_string(),
            source: None,
            url: resource.url,
        }));
    }

    let Some(content) = content.filter(|_| attachment.type_ == TurnAttachmentType::Video) else {
        return Ok(None);
    };

    let Some(video_data) = parse_inline_video_data_url(content) else {
        return Ok(Some(resolved_placeholder_attachment(
            attachment,
            &placeholder,
            "attachment_video_invalid",
            ResolvedPlaceholderAttachmentOptions {
                filename: attachment.filename.clone(),
                mime: Some(
                    attachment
                        .mime_type
                        .clone()
                        .or_else(|| parsed_media_type.map(str::to_string))
                        .unwrap_or_else(|| "video/*".to_string()),
                ),
                size_bytes: attachment.size_bytes,
                source: None,
            },
        )));
    };
    // An empty payload once bypassed the video size check and was persisted, so the live and the
    // cold-recovered message shapes differed.
    if video_data.size_bytes == 0 {
        return Ok(Some(resolved_placeholder_attachment(
            attachment,
            &placeholder,
            "attachment_video_invalid",
            ResolvedPlaceholderAttachmentOptions {
                filename: attachment.filename.clone(),
                mime: Some(video_data.media_type.clone()),
                size_bytes: Some(video_data.size_bytes),
                source: None,
            },
        )));
    }
    if video_data.size_bytes > VIDEO_INPUT_MAX_BYTES as i64 {
        return Ok(Some(resolved_path_reference_attachment(
            attachment,
            &placeholder,
            ResolvedPathReferenceAttachmentOptions {
                filename: attachment.filename.clone(),
                mime: Some(video_data.media_type.clone()),
                reason: PathReferenceReason::VideoTooLarge,
                size_bytes: Some(video_data.size_bytes),
                source: None,
            },
        )));
    }
    let resource =
        persist_attachment_data_url(content, index, &video_data.media_type, persist_options)?;
    Ok(Some(ResolvedTurnAttachment {
        content_block: ModelMessageContentBlock::Video(ModelVideoContentBlock {
            media_type: video_data.media_type.clone(),
            data_url: content.to_string(),
            source: Some(AttachmentRef {
                id: format!("turn-attachment-{}", index + 1),
                kind: AttachmentKind::Inline,
                uri: truthy(&resource.metadata.artifact_uri),
                path: None,
                mime_type: Some(video_data.media_type.clone()),
                size_bytes: None,
                sha256: None,
                placeholder: Some(placeholder),
            }),
        }),
        filename: None,
        metadata: AttachmentStorageMetadata {
            recoverability: Some(resource.metadata.recoverability),
            size_bytes: Some(video_data.size_bytes),
            storage_kind: Some(resource.metadata.storage_kind),
            artifact_uri: truthy(&resource.metadata.artifact_uri),
            ..AttachmentStorageMetadata::default()
        },
        mime: video_data.media_type,
        source: None,
        url: resource.url,
    }))
}

/// `resolveLocalMediaAttachment`.
pub fn resolve_local_media_attachment(
    attachment: &TurnAttachment,
    index: usize,
    options: LocalMediaResolverOptions<'_>,
) -> Result<ResolvedTurnAttachment, PortError> {
    let attachment_path = attachment.path.clone().unwrap_or_default();
    let absolute_path = resolve_path(&[options.working_directory, &attachment_path]);
    let filename = basename(&absolute_path);
    let mime = match attachment.type_ {
        TurnAttachmentType::Image => infer_image_mime_from_path(&absolute_path).to_string(),
        TurnAttachmentType::Pdf => "application/pdf".to_string(),
        _ => infer_video_mime_from_path(&absolute_path)
            .map(|mime| video_mime_text(mime).to_string())
            .or_else(|| attachment.mime_type.clone())
            .unwrap_or_else(|| "video/mp4".to_string()),
    };
    let source = FilePartSource::File {
        path: absolute_path.clone(),
        text: FilePartSourceText {
            value: attachment_path.clone(),
            start: 0,
            end: utf16::len(&attachment_path) as i64,
        },
    };
    let never = CancelToken::new();
    let stat = match options.file_system_port.stat(
        &FileSystemStatRequest {
            path: absolute_path.clone(),
            trace: Some(options.trace_context.clone()),
        },
        &FileSystemOperationOptions::default(),
        options.abort_signal.unwrap_or(&never),
    ) {
        Ok(stat) => stat,
        Err(_) => {
            return Ok(local_media_read_failure(
                attachment, &filename, &mime, &source,
            ));
        }
    };
    if stat.kind != FileSystemNodeKind::File {
        return Ok(resolved_placeholder_attachment(
            attachment,
            &attachment_path,
            "attachment_not_file",
            ResolvedPlaceholderAttachmentOptions {
                filename: Some(filename),
                mime: Some(mime),
                size_bytes: Some(stat.size_bytes),
                source: Some(source),
            },
        ));
    }

    let context = LocalMediaContext {
        absolute_path,
        attachment,
        filename,
        index,
        mime,
        options,
        source,
        stat,
    };
    match attachment.type_ {
        TurnAttachmentType::Image => resolve_local_image_attachment(context),
        TurnAttachmentType::Pdf => resolve_local_pdf_attachment(context),
        _ => resolve_local_video_attachment(context),
    }
}

/// The persistence options of a local media file (no existing artifact).
fn local_persist_options<'a>(
    options: &LocalMediaResolverOptions<'a>,
) -> PersistAttachmentDataUrlOptions<'a> {
    PersistAttachmentDataUrlOptions {
        abort_signal: options.abort_signal,
        artifact_store: options.artifact_store,
        existing_artifact_uri: None,
        session_id: options.session_id,
        trace_context: options.trace_context,
        turn_id: options.turn_id,
    }
}

/// `resolveLocalPdfAttachment`.
fn resolve_local_pdf_attachment(
    context: LocalMediaContext<'_>,
) -> Result<ResolvedTurnAttachment, PortError> {
    let LocalMediaContext {
        absolute_path,
        attachment,
        filename,
        index,
        mime,
        options,
        source,
        stat,
    } = context;
    let attachment_path = attachment.path.clone().unwrap_or_default();
    if stat.size_bytes > PDF_INPUT_MAX_BYTES {
        return Ok(resolved_path_reference_attachment(
            attachment,
            &attachment_path,
            ResolvedPathReferenceAttachmentOptions {
                filename: Some(filename),
                mime: Some(mime),
                reason: PathReferenceReason::PdfTooLarge,
                size_bytes: Some(stat.size_bytes),
                source: Some(source),
            },
        ));
    }
    let never = CancelToken::new();
    let read = match options.file_system_port.read_binary_file(
        &FileSystemReadBytesRequest {
            path: absolute_path.clone(),
            max_bytes: Some(PDF_INPUT_MAX_BYTES),
            trace: Some(options.trace_context.clone()),
        },
        &FileSystemOperationOptions::default(),
        options.abort_signal.unwrap_or(&never),
    ) {
        Ok(read) => read,
        Err(error) => {
            if error.code == FileSystemErrorCode::TooLarge {
                return Ok(resolved_path_reference_attachment(
                    attachment,
                    &attachment_path,
                    ResolvedPathReferenceAttachmentOptions {
                        filename: Some(filename),
                        mime: Some(mime),
                        reason: PathReferenceReason::PdfTooLarge,
                        size_bytes: None,
                        source: Some(source),
                    },
                ));
            }
            return Ok(local_media_read_failure(
                attachment, &filename, &mime, &source,
            ));
        }
    };
    if read.bytes_read == 0 || !is_pdf_bytes(&read.content) {
        return Ok(resolved_placeholder_attachment(
            attachment,
            &attachment_path,
            "attachment_pdf_invalid",
            ResolvedPlaceholderAttachmentOptions {
                filename: Some(filename),
                mime: Some(mime),
                size_bytes: Some(read.size_bytes),
                source: Some(source),
            },
        ));
    }
    let data_url = format!("data:{mime};base64,{}", base64_encode(&read.content));
    let resource =
        persist_attachment_data_url(&data_url, index, &mime, local_persist_options(&options))?;
    let sha256 = read
        .revision
        .as_ref()
        .and_then(|revision| revision.hash.clone());
    Ok(ResolvedTurnAttachment {
        content_block: ModelMessageContentBlock::File(ModelFileContentBlock {
            media_type: mime.clone(),
            name: Some(filename.clone()),
            uri: None,
            data_url: Some(data_url),
            text: None,
            source: Some(AttachmentRef {
                id: format!("turn-attachment-{}", index + 1),
                kind: AttachmentKind::LocalFile,
                uri: truthy(&resource.metadata.artifact_uri),
                path: Some(absolute_path),
                mime_type: Some(mime.clone()),
                size_bytes: Some(read.size_bytes),
                sha256: sha256.clone(),
                placeholder: attachment.path.clone(),
            }),
        }),
        filename: Some(filename),
        metadata: AttachmentStorageMetadata {
            original_url: attachment.path.clone(),
            recoverability: Some(resource.metadata.recoverability),
            sha256,
            size_bytes: Some(read.size_bytes),
            storage_kind: Some(resource.metadata.storage_kind),
            artifact_uri: truthy(&resource.metadata.artifact_uri),
            ..AttachmentStorageMetadata::default()
        },
        mime,
        source: Some(source),
        url: resource.url,
    })
}

/// `resolveLocalImageAttachment`.
fn resolve_local_image_attachment(
    context: LocalMediaContext<'_>,
) -> Result<ResolvedTurnAttachment, PortError> {
    let LocalMediaContext {
        absolute_path,
        attachment,
        filename,
        index,
        mime,
        options,
        source,
        stat,
    } = context;
    let attachment_path = attachment.path.clone().unwrap_or_default();
    if stat.size_bytes as u64 > INLINE_MEDIA_ATTACHMENT_MAX_BYTES {
        return Ok(resolved_path_reference_attachment(
            attachment,
            &attachment_path,
            ResolvedPathReferenceAttachmentOptions {
                filename: Some(filename),
                mime: Some(mime),
                reason: PathReferenceReason::ImageTooLarge,
                size_bytes: Some(stat.size_bytes),
                source: Some(source),
            },
        ));
    }
    let never = CancelToken::new();
    let read = match options.file_system_port.read_text_file(
        &FileSystemReadTextRequest {
            path: absolute_path.clone(),
            encoding: Some(FileSystemTextEncoding::Base64),
            max_bytes: None,
            trace: Some(options.trace_context.clone()),
        },
        &FileSystemOperationOptions::default(),
        options.abort_signal.unwrap_or(&never),
    ) {
        Ok(read) => read,
        Err(_) => {
            return Ok(local_media_read_failure(
                attachment, &filename, &mime, &source,
            ));
        }
    };
    let data_url = format!("data:{mime};base64,{}", read.content);
    let prepared = match prepare_image_data_url(
        &data_url,
        &mime,
        PrepareImageDataUrlOptions {
            abort_signal: options.abort_signal,
            image_processor_port: options.image_processor_port,
            trace_context: options.trace_context,
        },
    ) {
        Ok(prepared) => prepared,
        Err(_) => {
            return Ok(resolved_placeholder_attachment(
                attachment,
                &attachment_path,
                "attachment_image_resize_failed",
                ResolvedPlaceholderAttachmentOptions {
                    filename: Some(filename),
                    mime: Some(mime),
                    size_bytes: Some(stat.size_bytes),
                    source: Some(source),
                },
            ));
        }
    };
    let Some(prepared) = prepared else {
        return Ok(resolved_placeholder_attachment(
            attachment,
            &attachment_path,
            "attachment_image_invalid",
            ResolvedPlaceholderAttachmentOptions {
                filename: Some(filename),
                mime: Some(mime),
                size_bytes: Some(stat.size_bytes),
                source: Some(source),
            },
        ));
    };
    let resource = persist_attachment_data_url(
        &prepared.data_url,
        index,
        &prepared.media_type,
        local_persist_options(&options),
    )?;
    let sha256 = read
        .revision
        .as_ref()
        .and_then(|revision| revision.hash.clone());
    Ok(ResolvedTurnAttachment {
        content_block: ModelMessageContentBlock::Image(ModelImageContentBlock {
            media_type: prepared.media_type.clone(),
            data_url: prepared.data_url.clone(),
            detail: None,
            source: Some(AttachmentRef {
                id: format!("turn-attachment-{}", index + 1),
                kind: AttachmentKind::LocalFile,
                uri: None,
                path: Some(absolute_path),
                mime_type: Some(prepared.media_type.clone()),
                size_bytes: Some(stat.size_bytes),
                sha256: sha256.clone(),
                placeholder: attachment.path.clone(),
            }),
        }),
        filename: Some(filename),
        metadata: AttachmentStorageMetadata {
            image: prepared.metadata,
            original_url: attachment.path.clone(),
            recoverability: Some(resource.metadata.recoverability),
            sha256,
            size_bytes: Some(stat.size_bytes),
            storage_kind: Some(resource.metadata.storage_kind),
            artifact_uri: truthy(&resource.metadata.artifact_uri),
            ..AttachmentStorageMetadata::default()
        },
        mime: prepared.media_type,
        source: Some(source),
        url: resource.url,
    })
}

/// `resolveLocalVideoAttachment`.
fn resolve_local_video_attachment(
    context: LocalMediaContext<'_>,
) -> Result<ResolvedTurnAttachment, PortError> {
    let LocalMediaContext {
        absolute_path,
        attachment,
        filename,
        index,
        mime,
        options,
        source,
        stat,
    } = context;
    let attachment_path = attachment.path.clone().unwrap_or_default();
    if stat.size_bytes > VIDEO_INPUT_MAX_BYTES as i64 {
        return Ok(resolved_path_reference_attachment(
            attachment,
            &attachment_path,
            ResolvedPathReferenceAttachmentOptions {
                filename: Some(filename),
                mime: Some(mime),
                reason: PathReferenceReason::VideoTooLarge,
                size_bytes: Some(stat.size_bytes),
                source: Some(source),
            },
        ));
    }
    let never = CancelToken::new();
    let read = match options.file_system_port.read_binary_file(
        &FileSystemReadBytesRequest {
            path: absolute_path.clone(),
            max_bytes: Some(VIDEO_INPUT_MAX_BYTES as i64),
            trace: Some(options.trace_context.clone()),
        },
        &FileSystemOperationOptions::default(),
        options.abort_signal.unwrap_or(&never),
    ) {
        Ok(read) => read,
        Err(error) => {
            if error.code == FileSystemErrorCode::TooLarge {
                // The file can still grow after the outer stat; the reader's maxBytes result is
                // the final boundary.
                return Ok(resolved_path_reference_attachment(
                    attachment,
                    &attachment_path,
                    ResolvedPathReferenceAttachmentOptions {
                        filename: Some(filename),
                        mime: Some(mime),
                        reason: PathReferenceReason::VideoTooLarge,
                        size_bytes: None,
                        source: Some(source),
                    },
                ));
            }
            return Ok(local_media_read_failure(
                attachment, &filename, &mime, &source,
            ));
        }
    };
    // The file can be emptied after the stat; whether it is a valid video is decided by what was
    // actually read.
    if read.bytes_read == 0 {
        return Ok(resolved_placeholder_attachment(
            attachment,
            &attachment_path,
            "attachment_video_invalid",
            ResolvedPlaceholderAttachmentOptions {
                filename: Some(filename),
                mime: Some(mime),
                size_bytes: Some(read.size_bytes),
                source: Some(source),
            },
        ));
    }
    let data_url = format!("data:{mime};base64,{}", base64_encode(&read.content));
    let resource =
        persist_attachment_data_url(&data_url, index, &mime, local_persist_options(&options))?;
    let sha256 = read
        .revision
        .as_ref()
        .and_then(|revision| revision.hash.clone());
    Ok(ResolvedTurnAttachment {
        content_block: ModelMessageContentBlock::Video(ModelVideoContentBlock {
            media_type: mime.clone(),
            data_url,
            source: Some(AttachmentRef {
                id: format!("turn-attachment-{}", index + 1),
                kind: AttachmentKind::LocalFile,
                uri: None,
                path: Some(absolute_path),
                mime_type: Some(mime.clone()),
                size_bytes: Some(read.size_bytes),
                sha256: sha256.clone(),
                placeholder: attachment.path.clone(),
            }),
        }),
        filename: Some(filename),
        metadata: AttachmentStorageMetadata {
            original_url: attachment.path.clone(),
            recoverability: Some(resource.metadata.recoverability),
            sha256,
            size_bytes: Some(read.size_bytes),
            storage_kind: Some(resource.metadata.storage_kind),
            artifact_uri: truthy(&resource.metadata.artifact_uri),
            ..AttachmentStorageMetadata::default()
        },
        mime,
        source: Some(source),
        url: resource.url,
    })
}

/// `localMediaReadFailure`.
fn local_media_read_failure(
    attachment: &TurnAttachment,
    filename: &str,
    mime: &str,
    source: &FilePartSource,
) -> ResolvedTurnAttachment {
    resolved_placeholder_attachment(
        attachment,
        attachment.path.as_deref().unwrap_or_default(),
        "attachment_read_failed",
        ResolvedPlaceholderAttachmentOptions {
            filename: Some(filename.to_string()),
            mime: Some(mime.to_string()),
            size_bytes: None,
            source: Some(source.clone()),
        },
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use serde_json::{Value, json};
    use zc_contracts::interfaces::file_system_port::*;

    use super::*;

    /// The JSON the original prints for a resolved attachment (absent keys left out).
    pub(crate) fn printed(resolved: &ResolvedTurnAttachment) -> Value {
        let mut value = json!({
            "contentBlock": serde_json::to_value(&resolved.content_block)
                .expect("a content block serializes"),
            "metadata": serde_json::to_value(&resolved.metadata).expect("metadata serializes"),
            "mime": resolved.mime,
            "url": resolved.url,
        });
        if let Some(filename) = &resolved.filename {
            value["filename"] = json!(filename);
        }
        if let Some(source) = &resolved.source {
            value["source"] = serde_json::to_value(source).expect("a source serializes");
        }
        value
    }

    /// The scripted file system of `lanes/t6/batch4_probe.ts` (`fsFor`).
    #[derive(Default)]
    pub(crate) struct ScriptedFileSystem {
        pub(crate) stat: Option<(FileSystemNodeKind, i64)>,
        pub(crate) bytes: Option<Vec<u8>>,
        pub(crate) bytes_error: Option<FileSystemErrorCode>,
        pub(crate) text: Option<String>,
    }

    fn failure(code: FileSystemErrorCode, message: &str) -> FileSystemPortError {
        create_file_system_error(FileSystemErrorDetails {
            code,
            path: None,
            message: message.to_string(),
            cause: None,
        })
    }

    fn revision(id: &str, hash: &str) -> FileSystemRevision {
        serde_json::from_value(json!({"id": id, "hash": hash})).expect("a revision parses")
    }

    macro_rules! unused {
        ($name:ident, $request:ty, $result:ty) => {
            fn $name(
                &self,
                _request: &$request,
                _options: &FileSystemOperationOptions,
                _cancel: &CancelToken,
            ) -> Result<$result, FileSystemPortError> {
                Err(failure(FileSystemErrorCode::InvalidPath, "unused"))
            }
        };
    }

    impl FileSystemPort for ScriptedFileSystem {
        unused!(
            create_directory,
            FileSystemCreateDirectoryRequest,
            FileSystemCreateDirectoryResult
        );
        unused!(
            read_text_file_range,
            FileSystemReadTextRangeRequest,
            FileSystemReadTextRangeResult
        );
        unused!(
            write_text_file,
            FileSystemWriteTextRequest,
            FileSystemWriteTextResult
        );
        unused!(
            remove_file,
            FileSystemRemoveFileRequest,
            FileSystemRemoveFileResult
        );
        unused!(
            list_directory,
            FileSystemListDirectoryRequest,
            FileSystemListDirectoryResult
        );
        unused!(
            search_files,
            FileSystemSearchFilesRequest,
            FileSystemSearchFilesResult
        );
        unused!(
            search_text,
            FileSystemSearchTextRequest,
            FileSystemSearchTextResult
        );

        fn stat(
            &self,
            request: &FileSystemStatRequest,
            _options: &FileSystemOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<FileSystemStatResult, FileSystemPortError> {
            let Some((kind, size_bytes)) = self.stat else {
                return Err(failure(FileSystemErrorCode::NotFound, "stat failed"));
            };
            Ok(FileSystemStatResult {
                path: request.path.clone(),
                kind,
                size_bytes,
                mtime_ms: None,
                revision: None,
            })
        }

        fn read_text_file(
            &self,
            request: &FileSystemReadTextRequest,
            _options: &FileSystemOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<FileSystemReadTextResult, FileSystemPortError> {
            Ok(FileSystemReadTextResult {
                path: request.path.clone(),
                content: self.text.clone().unwrap_or_default(),
                encoding: FileSystemTextEncoding::Base64,
                line_endings: None,
                bytes_read: 8,
                size_bytes: 8,
                truncated: false,
                revision: Some(revision("r2", "h2")),
            })
        }

        fn read_binary_file(
            &self,
            request: &FileSystemReadBytesRequest,
            _options: &FileSystemOperationOptions,
            _cancel: &CancelToken,
        ) -> Result<FileSystemReadBytesResult, FileSystemPortError> {
            if let Some(code) = self.bytes_error {
                return Err(failure(code, "io"));
            }
            let content = self.bytes.clone().unwrap_or_default();
            Ok(FileSystemReadBytesResult {
                path: request.path.clone(),
                bytes_read: content.len() as i64,
                size_bytes: content.len() as i64,
                content,
                revision: Some(revision("r1", "h1")),
            })
        }
    }

    fn attachment(value: Value) -> TurnAttachment {
        serde_json::from_value(value).expect("the probe's attachment parses")
    }

    #[test]
    fn inline_media_resolves_as_the_original() {
        let trace = TraceContext::new("trace_1");
        let base = InlineMediaResolverOptions {
            abort_signal: None,
            artifact_store: None,
            existing_artifact_uri: None,
            image_processor_port: None,
            session_id: None,
            trace_context: &trace,
            turn_id: None,
        };
        let existing = InlineMediaResolverOptions {
            existing_artifact_uri: Some("zcode-artifact://s/a1"),
            ..base
        };
        let pdf = "data:application/pdf;base64,JVBERi0xLjQK";
        let cases = [
            (
                json!({"type":"image","content":"data:image/png;base64,iVBORw0KGgo="}),
                "image/png",
                base,
                json!({"contentBlock":{"type":"image","mediaType":"image/png","dataUrl":"data:image/png;base64,iVBORw0KGgo=","source":{"id":"turn-attachment-2","kind":"inline","mimeType":"image/png","placeholder":"attachment-2"}},"metadata":{"recoverability":"provider_ready","sizeBytes":34,"storageKind":"inline"},"mime":"image/png","url":"data:image/png;base64,iVBORw0KGgo="}),
            ),
            (
                json!({"type":"image","content":"data:image/png;base64,iVBORw0KGgo="}),
                "image/jpeg",
                existing,
                json!({"contentBlock":{"type":"image","mediaType":"image/jpeg","dataUrl":"data:image/png;base64,iVBORw0KGgo=","source":{"id":"turn-attachment-2","kind":"inline","mimeType":"image/jpeg","placeholder":"attachment-2","uri":"zcode-artifact://s/a1"}},"metadata":{"recoverability":"provider_ready","sizeBytes":34,"storageKind":"artifact","artifactUri":"zcode-artifact://s/a1"},"mime":"image/jpeg","url":"zcode-artifact://s/a1"}),
            ),
            (
                json!({"type":"image","content":"data:text/plain;base64,QQ=="}),
                "text/plain",
                base,
                Value::Null,
            ),
            (
                json!({"type":"pdf","content":"data:application/pdf;base64,!!","filename":"f.pdf","sizeBytes":3}),
                "application/pdf",
                base,
                json!({"contentBlock":{"type":"text","text":"[Attached application/pdf: attachment-2]"},"filename":"f.pdf","metadata":{"errorCode":"attachment_pdf_invalid","originalUrl":"inline:data-url","recoverability":"metadata_only","sizeBytes":3,"storageKind":"metadata_only"},"mime":"application/pdf","url":"inline:pdf"}),
            ),
            (
                json!({"type":"pdf","content":pdf,"filename":"f.pdf"}),
                "application/pdf",
                base,
                json!({"contentBlock":{"type":"file","mediaType":"application/pdf","name":"f.pdf","dataUrl":pdf,"source":{"id":"turn-attachment-2","kind":"inline","mimeType":"application/pdf","placeholder":"attachment-2"}},"filename":"f.pdf","metadata":{"recoverability":"provider_ready","sizeBytes":9,"storageKind":"inline"},"mime":"application/pdf","url":pdf}),
            ),
            (
                json!({"type":"pdf","content":"data:application/pdf;base64,"}),
                "application/pdf",
                base,
                json!({"contentBlock":{"type":"text","text":"[Attached application/pdf: attachment-2]"},"metadata":{"errorCode":"attachment_pdf_invalid","originalUrl":"inline:data-url","recoverability":"metadata_only","storageKind":"metadata_only"},"mime":"application/pdf","url":"inline:pdf"}),
            ),
            (
                json!({"type":"video","content":"data:video/mp4;base64,AAAA"}),
                "video/mp4",
                base,
                json!({"contentBlock":{"type":"video","mediaType":"video/mp4","dataUrl":"data:video/mp4;base64,AAAA","source":{"id":"turn-attachment-2","kind":"inline","mimeType":"video/mp4","placeholder":"attachment-2"}},"metadata":{"recoverability":"provider_ready","sizeBytes":3,"storageKind":"inline"},"mime":"video/mp4","url":"data:video/mp4;base64,AAAA"}),
            ),
            (
                json!({"type":"video","content":"data:video/mp4;base64,!!!","mimeType":"video/webm"}),
                "video/mp4",
                base,
                json!({"contentBlock":{"type":"text","text":"[Attached video/webm: attachment-2]"},"metadata":{"errorCode":"attachment_video_invalid","originalUrl":"inline:data-url","recoverability":"metadata_only","storageKind":"metadata_only"},"mime":"video/webm","url":"inline:data-url"}),
            ),
            (
                json!({"type":"video","content":"data:video/mp4;base64,"}),
                "video/mp4",
                base,
                json!({"contentBlock":{"type":"text","text":"[Attached video/mp4: attachment-2]"},"metadata":{"errorCode":"attachment_video_invalid","originalUrl":"inline:data-url","recoverability":"metadata_only","sizeBytes":0,"storageKind":"metadata_only"},"mime":"video/mp4","url":"inline:data-url"}),
            ),
            (
                json!({"type":"file","content":"data:text/plain;base64,QQ=="}),
                "text/plain",
                base,
                Value::Null,
            ),
        ];
        for (input, parsed, options, expected) in cases {
            let resolved = resolve_inline_media_attachment(
                &attachment(input.clone()),
                1,
                Some(parsed),
                options,
            )
            .expect("no store write can fail here");
            assert_eq!(
                resolved.as_ref().map_or(Value::Null, printed),
                expected,
                "{input}"
            );
        }
    }

    #[test]
    fn local_media_resolves_as_the_original() {
        let trace = TraceContext::new("trace_1");
        let source = |path: &str, value: &str| json!({"type":"file","path":path,"text":{"value":value,"start":0,"end":value.len()}});
        let file = FileSystemNodeKind::File;
        let too_large = 20 * 1024 * 1024 + 1;
        let pdf_ref_text = "Attached application/pdf: docs/a.pdf\nThe file was sent by local path because the PDF is larger than the inline PDF input limit.\nUse the available file reading tools if you need to inspect the file contents.";
        let image_ref_text = "Attached image/png: pics/a.png\nThe file was sent by local path because the image is larger than the inline media budget.\nUse the available file reading tools if you need to inspect the file contents.";
        let pdf_source = source("/w/docs/a.pdf", "docs/a.pdf");
        let read_failed = json!({"contentBlock":{"type":"text","text":"[Attached application/pdf: docs/a.pdf]"},"filename":"a.pdf","metadata":{"errorCode":"attachment_read_failed","originalUrl":"docs/a.pdf","recoverability":"metadata_only","storageKind":"local_ref"},"mime":"application/pdf","source":pdf_source,"url":"docs/a.pdf"});
        let cases = [
            (
                json!({"type":"pdf","path":"docs/a.pdf"}),
                ScriptedFileSystem::default(),
                read_failed.clone(),
            ),
            (
                json!({"type":"image","path":"pics"}),
                ScriptedFileSystem {
                    stat: Some((FileSystemNodeKind::Directory, 0)),
                    ..Default::default()
                },
                json!({"contentBlock":{"type":"text","text":"[Attached image/png: pics]"},"filename":"pics","metadata":{"errorCode":"attachment_not_file","originalUrl":"pics","recoverability":"metadata_only","sizeBytes":0,"storageKind":"local_ref"},"mime":"image/png","source":source("/w/pics","pics"),"url":"pics"}),
            ),
            (
                json!({"type":"pdf","path":"docs/a.pdf"}),
                ScriptedFileSystem {
                    stat: Some((file, 9)),
                    bytes: Some(b"%PDF-1.4\n".to_vec()),
                    ..Default::default()
                },
                json!({"contentBlock":{"type":"file","mediaType":"application/pdf","name":"a.pdf","dataUrl":"data:application/pdf;base64,JVBERi0xLjQK","source":{"id":"turn-attachment-3","kind":"local_file","mimeType":"application/pdf","path":"/w/docs/a.pdf","placeholder":"docs/a.pdf","sizeBytes":9,"sha256":"h1"}},"filename":"a.pdf","metadata":{"originalUrl":"docs/a.pdf","recoverability":"provider_ready","sha256":"h1","sizeBytes":9,"storageKind":"inline"},"mime":"application/pdf","source":pdf_source,"url":"data:application/pdf;base64,JVBERi0xLjQK"}),
            ),
            (
                json!({"type":"pdf","path":"docs/a.pdf"}),
                ScriptedFileSystem {
                    stat: Some((file, too_large)),
                    ..Default::default()
                },
                json!({"contentBlock":{"type":"text","text":pdf_ref_text},"filename":"a.pdf","metadata":{"originalUrl":"docs/a.pdf","recoverability":"metadata_only","sizeBytes":too_large,"storageKind":"local_ref","pathReferenceText":pdf_ref_text},"mime":"application/pdf","source":pdf_source,"url":"docs/a.pdf"}),
            ),
            (
                json!({"type":"pdf","path":"docs/a.pdf"}),
                ScriptedFileSystem {
                    stat: Some((file, 9)),
                    bytes_error: Some(FileSystemErrorCode::NotFound),
                    ..Default::default()
                },
                read_failed,
            ),
            (
                json!({"type":"pdf","path":"docs/a.pdf"}),
                ScriptedFileSystem {
                    stat: Some((file, 3)),
                    bytes: Some(vec![1, 2, 3]),
                    ..Default::default()
                },
                json!({"contentBlock":{"type":"text","text":"[Attached application/pdf: docs/a.pdf]"},"filename":"a.pdf","metadata":{"errorCode":"attachment_pdf_invalid","originalUrl":"docs/a.pdf","recoverability":"metadata_only","sizeBytes":3,"storageKind":"local_ref"},"mime":"application/pdf","source":pdf_source,"url":"docs/a.pdf"}),
            ),
            (
                json!({"type":"image","path":"pics/a.png"}),
                ScriptedFileSystem {
                    stat: Some((file, 8)),
                    text: Some("iVBORw0KGgo=".to_string()),
                    ..Default::default()
                },
                json!({"contentBlock":{"type":"image","mediaType":"image/png","dataUrl":"data:image/png;base64,iVBORw0KGgo=","source":{"id":"turn-attachment-3","kind":"local_file","mimeType":"image/png","path":"/w/pics/a.png","placeholder":"pics/a.png","sizeBytes":8,"sha256":"h2"}},"filename":"a.png","metadata":{"originalUrl":"pics/a.png","recoverability":"provider_ready","sha256":"h2","sizeBytes":8,"storageKind":"inline"},"mime":"image/png","source":source("/w/pics/a.png","pics/a.png"),"url":"data:image/png;base64,iVBORw0KGgo="}),
            ),
            (
                json!({"type":"image","path":"pics/a.png"}),
                ScriptedFileSystem {
                    stat: Some((file, too_large)),
                    ..Default::default()
                },
                json!({"contentBlock":{"type":"text","text":image_ref_text},"filename":"a.png","metadata":{"originalUrl":"pics/a.png","recoverability":"metadata_only","sizeBytes":too_large,"storageKind":"local_ref","pathReferenceText":image_ref_text},"mime":"image/png","source":source("/w/pics/a.png","pics/a.png"),"url":"pics/a.png"}),
            ),
            (
                json!({"type":"video","path":"clips/a.mov"}),
                ScriptedFileSystem {
                    stat: Some((file, 4)),
                    bytes: Some(vec![0, 0, 0, 1]),
                    ..Default::default()
                },
                json!({"contentBlock":{"type":"video","mediaType":"video/quicktime","dataUrl":"data:video/quicktime;base64,AAAAAQ==","source":{"id":"turn-attachment-3","kind":"local_file","mimeType":"video/quicktime","path":"/w/clips/a.mov","placeholder":"clips/a.mov","sizeBytes":4,"sha256":"h1"}},"filename":"a.mov","metadata":{"originalUrl":"clips/a.mov","recoverability":"provider_ready","sha256":"h1","sizeBytes":4,"storageKind":"inline"},"mime":"video/quicktime","source":source("/w/clips/a.mov","clips/a.mov"),"url":"data:video/quicktime;base64,AAAAAQ=="}),
            ),
            (
                json!({"type":"video","path":"clips/a.bin","mimeType":"video/webm"}),
                ScriptedFileSystem {
                    stat: Some((file, 4)),
                    bytes: Some(Vec::new()),
                    ..Default::default()
                },
                json!({"contentBlock":{"type":"text","text":"[Attached video/webm: clips/a.bin]"},"filename":"a.bin","metadata":{"errorCode":"attachment_video_invalid","originalUrl":"clips/a.bin","recoverability":"metadata_only","sizeBytes":0,"storageKind":"local_ref"},"mime":"video/webm","source":source("/w/clips/a.bin","clips/a.bin"),"url":"clips/a.bin"}),
            ),
        ];
        for (input, file_system, expected) in cases {
            let file_system = Arc::new(file_system);
            let resolved = resolve_local_media_attachment(
                &attachment(input.clone()),
                2,
                LocalMediaResolverOptions {
                    abort_signal: None,
                    artifact_store: None,
                    image_processor_port: None,
                    session_id: None,
                    trace_context: &trace,
                    turn_id: None,
                    file_system_port: file_system.as_ref(),
                    working_directory: "/w",
                },
            )
            .expect("no store write can fail here");
            assert_eq!(printed(&resolved), expected, "{input}");
        }
    }
}
