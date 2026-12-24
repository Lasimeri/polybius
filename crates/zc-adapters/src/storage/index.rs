//! Port of `apps/zcode-cli/packages/adapters/src/storage/index.ts`: the storage adapters barrel
//! and the file-backed tool artifact store.
//!
//! Differences from the TypeScript:
//! - The URI-keyed singleflight of media attachment paths (`Map<uri, Promise>`) is a map of
//!   result slots: the first caller materializes, concurrent callers of the same URI wait on the
//!   slot and receive the same result.
//! - File system errors carry Node's message shape (`ENOENT: no such file or directory, scandir
//!   '<path>'`) as plain `Error`s.
//! - `new Date()` / `crypto.randomUUID()` are the store's clock and `zc_libs::ids::uuid_v4`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};

use zc_contracts::interfaces::session_port::PortError;
use zc_contracts::interfaces::tool_artifact_store_port::{
    ImageAttachmentPathPrimeRequest, MediaAttachmentPathEnsureRequest,
    MediaAttachmentPathPrimeRequest, MediaAttachmentPathResult, ToolArtifactReadRequest,
    ToolArtifactReadResult, ToolArtifactStatRequest, ToolArtifactStatResult,
    ToolArtifactStoreOptionalMethod, ToolArtifactStorePort, ToolArtifactWriteRequest,
    ToolArtifactWriteResult, ToolBinaryArtifactReadResult, ToolBinaryArtifactWriteRequest,
};
use zc_rt::{CancelToken, Clock, RtError, SystemClock};

use super::fs_fault_injection::{
    StorageFsFaultInput, StorageFsFaultOperation, maybe_throw_storage_fs_fault,
};
use super::session_store::errors::StorageError;

pub use super::session_store::*;
pub use super::workspace_hook_trust_store::*;
// The in-memory event store moved down into zc-contracts; the storage export path stays.
pub use zc_contracts::events::in_memory_session_event_store::{
    InMemorySessionEventStore, InMemorySessionEventStoreOptions,
    create_in_memory_session_event_store,
};

/// The directories of a [`NodeToolArtifactStore`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeToolArtifactStoreOptions {
    pub image_cache_root_dir: String,
    pub pdf_cache_root_dir: Option<String>,
    pub root_dir: String,
    pub video_cache_root_dir: String,
}

type FlightResult = Result<MediaAttachmentPathResult, StorageError>;

/// One in-flight materialization of a media attachment path.
#[derive(Default)]
struct Flight {
    result: Mutex<Option<FlightResult>>,
    done: Condvar,
}

/// The file-backed tool artifact store (`<rootDir>/<session>/<toolCall>-<artifactId><ext>`).
pub struct NodeToolArtifactStore {
    image_cache_root_dir: String,
    pdf_cache_root_dir: String,
    root_dir: String,
    video_cache_root_dir: String,
    media_attachment_path_flights: Mutex<HashMap<String, Arc<Flight>>>,
    clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for NodeToolArtifactStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeToolArtifactStore")
            .field("root_dir", &self.root_dir)
            .finish_non_exhaustive()
    }
}

fn cancelled(cancel: &CancelToken) -> Result<(), StorageError> {
    cancel.check().map_err(|error| match error {
        RtError::Cancelled(reason) => StorageError::Cancelled(reason),
        other => StorageError::error(other.to_string()),
    })
}

/// Node's message of a failed file system call.
fn fs_error(error: &std::io::Error, syscall: &str, path: &Path) -> StorageError {
    let message = match zc_libs::fsx::io_error_code(error) {
        Some(code) => {
            let description = match code {
                "ENOENT" => "no such file or directory",
                "EACCES" => "permission denied",
                "EEXIST" => "file already exists",
                "ENOTDIR" => "not a directory",
                "EISDIR" => "illegal operation on a directory",
                "ENOSPC" => "no space left on device",
                "EPERM" => "operation not permitted",
                _ => "error",
            };
            format!("{code}: {description}, {syscall} '{}'", path.display())
        }
        None => format!("{error}, {syscall} '{}'", path.display()),
    };
    StorageError::error(message)
}

fn fault(operation: StorageFsFaultOperation, path: &Path) -> Result<(), StorageError> {
    maybe_throw_storage_fs_fault(&StorageFsFaultInput {
        operation,
        path: &path.to_string_lossy(),
    })
}

impl NodeToolArtifactStore {
    /// A store over the given directories.
    pub fn new(options: &NodeToolArtifactStoreOptions) -> NodeToolArtifactStore {
        NodeToolArtifactStore::with_clock(options, Arc::new(SystemClock::new()))
    }

    /// A store whose creation times come from `clock`.
    pub fn with_clock(
        options: &NodeToolArtifactStoreOptions,
        clock: Arc<dyn Clock>,
    ) -> NodeToolArtifactStore {
        let pdf_cache_root_dir = options.pdf_cache_root_dir.clone().unwrap_or_else(|| {
            let parent = Path::new(&options.root_dir)
                .parent()
                .unwrap_or_else(|| Path::new("."));
            let parent = if parent.as_os_str().is_empty() {
                Path::new(".")
            } else {
                parent
            };
            parent.join("pdf-cache").to_string_lossy().into_owned()
        });
        NodeToolArtifactStore {
            image_cache_root_dir: options.image_cache_root_dir.clone(),
            pdf_cache_root_dir,
            root_dir: options.root_dir.clone(),
            video_cache_root_dir: options.video_cache_root_dir.clone(),
            media_attachment_path_flights: Mutex::new(HashMap::new()),
            clock,
        }
    }

    fn write_artifact(
        &self,
        session_id: &str,
        tool_call_id: &str,
        extension: &str,
        content: &[u8],
        content_type: String,
    ) -> Result<ToolArtifactWriteResult, StorageError> {
        let artifact_id = format!("tool-result-{}", zc_libs::ids::uuid_v4());
        let session_dir = Path::new(&self.root_dir).join(sanitize_path_segment(session_id));
        let file_name = format!(
            "{}-{artifact_id}{extension}",
            sanitize_path_segment(tool_call_id)
        );
        let path = session_dir.join(file_name);

        fault(StorageFsFaultOperation::Mkdir, &session_dir)?;
        std::fs::create_dir_all(&session_dir)
            .map_err(|error| fs_error(&error, "mkdir", &session_dir))?;
        fault(StorageFsFaultOperation::WriteFile, &path)?;
        std::fs::write(&path, content).map_err(|error| fs_error(&error, "open", &path))?;

        Ok(ToolArtifactWriteResult {
            uri: format!(
                "zcode-artifact://{}/{}",
                zc_net::url::encode_uri_component(session_id),
                zc_net::url::encode_uri_component(&artifact_id)
            ),
            id: artifact_id,
            path: Some(path.to_string_lossy().into_owned()),
            bytes: i64::try_from(content.len()).unwrap_or(i64::MAX),
            content_type,
            created_at: self.clock.wall_ms(),
        })
    }

    /// Writes a text artifact.
    pub fn write_tool_result_artifact(
        &self,
        request: &ToolArtifactWriteRequest,
        cancel: &CancelToken,
    ) -> Result<ToolArtifactWriteResult, StorageError> {
        cancelled(cancel)?;
        let content_type = request
            .content_type
            .clone()
            .unwrap_or_else(|| "application/json".to_string());
        let extension = extension_for_content_type(&content_type);
        self.write_artifact(
            &request.session_id,
            &request.tool_call_id,
            extension,
            request.content.as_bytes(),
            content_type,
        )
    }

    /// Writes a binary artifact.
    pub fn write_tool_result_binary_artifact(
        &self,
        request: &ToolBinaryArtifactWriteRequest,
        cancel: &CancelToken,
    ) -> Result<ToolArtifactWriteResult, StorageError> {
        cancelled(cancel)?;
        let extension = normalize_artifact_extension(
            &request
                .extension
                .clone()
                .unwrap_or_else(|| extension_for_binary_content_type(&request.content_type)),
        );
        self.write_artifact(
            &request.session_id,
            &request.tool_call_id,
            &extension,
            &request.content,
            request.content_type.clone(),
        )
    }

    /// Reads an artifact: text content types as UTF-8, everything else as base64.
    pub fn read_tool_result_artifact(
        &self,
        request: &ToolArtifactReadRequest,
        cancel: &CancelToken,
    ) -> Result<ToolArtifactReadResult, StorageError> {
        cancelled(cancel)?;
        let (path, content_type, bytes) = self.read_artifact_file(&request.uri)?;
        let content = if is_text_artifact_content_type(&content_type) {
            String::from_utf8_lossy(&bytes).into_owned()
        } else {
            zc_libs::codec::base64_encode(&bytes)
        };
        Ok(ToolArtifactReadResult {
            uri: request.uri.clone(),
            path: Some(path.to_string_lossy().into_owned()),
            content,
            bytes: i64::try_from(bytes.len()).unwrap_or(i64::MAX),
            content_type,
        })
    }

    /// Reads the raw bytes, for v4 chunk queries and viewers (no decoding changes the content;
    /// the content type is inferred from the file name only as a fallback).
    pub fn read_tool_result_binary_artifact(
        &self,
        request: &ToolArtifactReadRequest,
        cancel: &CancelToken,
    ) -> Result<ToolBinaryArtifactReadResult, StorageError> {
        cancelled(cancel)?;
        let (path, content_type, bytes) = self.read_artifact_file(&request.uri)?;
        Ok(ToolBinaryArtifactReadResult {
            uri: request.uri.clone(),
            path: Some(path.to_string_lossy().into_owned()),
            bytes,
            content_type,
        })
    }

    /// The file of an artifact: the entry of its session directory containing the artifact id.
    fn find_artifact_file(&self, uri: &str) -> Result<(PathBuf, String), StorageError> {
        let (artifact_id, session_id) = parse_artifact_uri(uri)?;
        let session_dir = Path::new(&self.root_dir).join(sanitize_path_segment(&session_id));
        let entries = std::fs::read_dir(&session_dir)
            .and_then(|entries| entries.collect::<Result<Vec<_>, _>>())
            .map_err(|error| fs_error(&error, "scandir", &session_dir))?;
        let mut names: Vec<String> = entries
            .iter()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        // node's readdir gives the names sorted by their bytes.
        names.sort();
        let file_name = names
            .into_iter()
            .find(|name| name.contains(&artifact_id))
            .ok_or_else(|| StorageError::error(format!("Tool artifact not found: {uri}")))?;
        Ok((session_dir.join(&file_name), file_name))
    }

    fn read_artifact_file(&self, uri: &str) -> Result<(PathBuf, String, Vec<u8>), StorageError> {
        let (path, file_name) = self.find_artifact_file(uri)?;
        let bytes = std::fs::read(&path).map_err(|error| fs_error(&error, "open", &path))?;
        Ok((
            path,
            content_type_for_file_name(&file_name).to_string(),
            bytes,
        ))
    }

    /// The size, content type and modification time of an artifact.
    pub fn stat_tool_result_artifact(
        &self,
        request: &ToolArtifactStatRequest,
        cancel: &CancelToken,
    ) -> Result<ToolArtifactStatResult, StorageError> {
        cancelled(cancel)?;
        let (path, file_name) = self.find_artifact_file(&request.uri)?;
        let metadata = std::fs::metadata(&path).map_err(|error| fs_error(&error, "stat", &path))?;
        let mtime_ms = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs_f64() * 1000.0);
        Ok(ToolArtifactStatResult {
            uri: request.uri.clone(),
            bytes: i64::try_from(metadata.len()).unwrap_or(i64::MAX),
            content_type: content_type_for_file_name(&file_name).to_string(),
            path: Some(path.to_string_lossy().into_owned()),
            mtime_ms,
        })
    }

    /// Materializes the derived image path of pasted bytes.
    pub fn prime_image_attachment_path(
        &self,
        request: &ImageAttachmentPathPrimeRequest,
    ) -> FlightResult {
        self.prime_media_attachment_path(&MediaAttachmentPathPrimeRequest {
            uri: request.uri.clone(),
            bytes: request.bytes.clone(),
            media_type: request.media_type.clone(),
        })
    }

    /// Materializes the derived media path of given bytes.
    pub fn prime_media_attachment_path(
        &self,
        request: &MediaAttachmentPathPrimeRequest,
    ) -> FlightResult {
        self.run_media_attachment_path_flight(&request.uri, || {
            self.write_derived_media_attachment(&request.uri, &request.media_type, &request.bytes)
        })
    }

    /// The derived media path of an artifact, materialized from the artifact's data URL when it
    /// is missing.
    pub fn ensure_media_attachment_path(
        &self,
        request: &MediaAttachmentPathEnsureRequest,
    ) -> FlightResult {
        self.run_media_attachment_path_flight(&request.uri, || {
            let Some(requested_path) = derived_media_attachment_path(
                &self.image_cache_root_dir,
                &self.pdf_cache_root_dir,
                &self.video_cache_root_dir,
                &request.uri,
                &request.media_type,
            )?
            else {
                return Ok(MediaAttachmentPathResult::Unsupported);
            };
            if is_regular_file(&requested_path)? {
                return Ok(MediaAttachmentPathResult::Ready {
                    path: requested_path.to_string_lossy().into_owned(),
                });
            }

            let artifact = self.read_tool_result_artifact(
                &ToolArtifactReadRequest {
                    uri: request.uri.clone(),
                    trace: None,
                },
                &CancelToken::new(),
            )?;
            let expected = media_kind_for_content_type(&request.media_type)
                .expect("a derived path exists only for a known media kind");
            let (bytes, media_type) =
                decode_media_data_url_artifact(&artifact.content, &request.uri, expected)?;
            if media_kind_for_content_type(&media_type) == Some(DerivedMediaKind::Pdf)
                && !is_pdf_bytes(&bytes)
            {
                return Err(StorageError::error(format!(
                    "Media attachment artifact is not a PDF: {}",
                    request.uri
                )));
            }
            self.write_derived_media_attachment(&request.uri, &media_type, &bytes)
        })
    }

    fn run_media_attachment_path_flight(
        &self,
        uri: &str,
        materialize: impl FnOnce() -> FlightResult,
    ) -> FlightResult {
        let (flight, owner) = {
            let mut flights = self
                .media_attachment_path_flights
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match flights.get(uri) {
                Some(flight) => (flight.clone(), false),
                None => {
                    let flight = Arc::new(Flight::default());
                    flights.insert(uri.to_string(), flight.clone());
                    (flight, true)
                }
            }
        };
        if !owner {
            let mut result = flight
                .result
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            while result.is_none() {
                result = flight
                    .done
                    .wait(result)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
            return result
                .clone()
                .expect("the wait loop ends only with a result");
        }
        // A paste that writes to disk and the send right after it materialize concurrently; the
        // URI-level singleflight makes the send wait for the same write instead of writing the
        // same derived media twice.
        let outcome = materialize();
        {
            let mut flights = self
                .media_attachment_path_flights
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if flights
                .get(uri)
                .is_some_and(|current| Arc::ptr_eq(current, &flight))
            {
                flights.remove(uri);
            }
        }
        *flight
            .result
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(outcome.clone());
        flight.done.notify_all();
        outcome
    }

    fn write_derived_media_attachment(
        &self,
        uri: &str,
        media_type: &str,
        bytes: &[u8],
    ) -> FlightResult {
        // The existing media pipeline accepts formats the derived cache cannot name. The derived
        // path is an enhancement; an unsupported MIME type skips it instead of blocking the
        // original media / base64 request.
        let Some(path) = derived_media_attachment_path(
            &self.image_cache_root_dir,
            &self.pdf_cache_root_dir,
            &self.video_cache_root_dir,
            uri,
            media_type,
        )?
        else {
            return Ok(MediaAttachmentPathResult::Unsupported);
        };
        if is_regular_file(&path)? {
            return Ok(MediaAttachmentPathResult::Ready {
                path: path.to_string_lossy().into_owned(),
            });
        }

        let session_dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let temporary_path = PathBuf::from(format!(
            "{}.tmp-{}",
            path.to_string_lossy(),
            zc_libs::ids::uuid_v4()
        ));
        fault(StorageFsFaultOperation::Mkdir, &session_dir)?;
        std::fs::create_dir_all(&session_dir)
            .map_err(|error| fs_error(&error, "mkdir", &session_dir))?;
        let written = (|| -> Result<(), StorageError> {
            fault(StorageFsFaultOperation::WriteFile, &temporary_path)?;
            std::fs::write(&temporary_path, bytes)
                .map_err(|error| fs_error(&error, "open", &temporary_path))?;
            fault(StorageFsFaultOperation::Rename, &path)?;
            std::fs::rename(&temporary_path, &path)
                .map_err(|error| fs_error(&error, "rename", &temporary_path))
        })();
        if let Err(error) = written {
            // The temporary file may not exist; its removal failing is not the error to report.
            let _ = std::fs::remove_file(&temporary_path);
            return Err(error);
        }
        Ok(MediaAttachmentPathResult::Ready {
            path: path.to_string_lossy().into_owned(),
        })
    }
}

impl ToolArtifactStorePort for NodeToolArtifactStore {
    fn implements(&self, method: ToolArtifactStoreOptionalMethod) -> bool {
        let _ = method;
        true
    }

    fn write_tool_result_artifact(
        &self,
        request: &ToolArtifactWriteRequest,
        cancel: &CancelToken,
    ) -> Result<ToolArtifactWriteResult, PortError> {
        Ok(NodeToolArtifactStore::write_tool_result_artifact(
            self, request, cancel,
        )?)
    }

    fn write_tool_result_binary_artifact(
        &self,
        request: &ToolBinaryArtifactWriteRequest,
        cancel: &CancelToken,
    ) -> Result<ToolArtifactWriteResult, PortError> {
        Ok(NodeToolArtifactStore::write_tool_result_binary_artifact(
            self, request, cancel,
        )?)
    }

    fn read_tool_result_artifact(
        &self,
        request: &ToolArtifactReadRequest,
        cancel: &CancelToken,
    ) -> Result<ToolArtifactReadResult, PortError> {
        Ok(NodeToolArtifactStore::read_tool_result_artifact(
            self, request, cancel,
        )?)
    }

    fn read_tool_result_binary_artifact(
        &self,
        request: &ToolArtifactReadRequest,
        cancel: &CancelToken,
    ) -> Result<ToolBinaryArtifactReadResult, PortError> {
        Ok(NodeToolArtifactStore::read_tool_result_binary_artifact(
            self, request, cancel,
        )?)
    }

    fn stat_tool_result_artifact(
        &self,
        request: &ToolArtifactStatRequest,
        cancel: &CancelToken,
    ) -> Result<ToolArtifactStatResult, PortError> {
        Ok(NodeToolArtifactStore::stat_tool_result_artifact(
            self, request, cancel,
        )?)
    }

    fn prime_image_attachment_path(
        &self,
        request: &ImageAttachmentPathPrimeRequest,
    ) -> Result<MediaAttachmentPathResult, PortError> {
        Ok(NodeToolArtifactStore::prime_image_attachment_path(
            self, request,
        )?)
    }

    fn prime_media_attachment_path(
        &self,
        request: &MediaAttachmentPathPrimeRequest,
    ) -> Result<MediaAttachmentPathResult, PortError> {
        Ok(NodeToolArtifactStore::prime_media_attachment_path(
            self, request,
        )?)
    }

    fn ensure_media_attachment_path(
        &self,
        request: &MediaAttachmentPathEnsureRequest,
    ) -> Result<MediaAttachmentPathResult, PortError> {
        Ok(NodeToolArtifactStore::ensure_media_attachment_path(
            self, request,
        )?)
    }
}

/// A tool artifact store over the given directories.
pub fn create_node_tool_artifact_store(
    options: &NodeToolArtifactStoreOptions,
) -> NodeToolArtifactStore {
    NodeToolArtifactStore::new(options)
}

/// `value.replace(/[^a-zA-Z0-9._-]/g, "_").slice(0, 120) || "unknown"` (per UTF-16 unit, as
/// the regular expression without `u` matches).
fn sanitize_path_segment(value: &str) -> String {
    let sanitized: String = zc_json::utf16::code_units(value)
        .take(120)
        .map(|unit| match u8::try_from(unit) {
            Ok(byte) if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'-') => {
                char::from(byte)
            }
            _ => '_',
        })
        .collect();
    if sanitized.is_empty() {
        "unknown".to_string()
    } else {
        sanitized
    }
}

/// The lowercased MIME type before any parameters.
fn mime_of(content_type: &str) -> String {
    content_type
        .split(';')
        .next()
        .map(|mime| {
            mime.trim_matches(zc_json::number::is_js_whitespace)
                .to_lowercase()
        })
        .unwrap_or_default()
}

fn extension_for_content_type(content_type: &str) -> &'static str {
    match mime_of(content_type).as_str() {
        "text/plain" => ".txt",
        "text/markdown" => ".md",
        "application/json" => ".json",
        "image/png" => ".png",
        "image/jpeg" | "image/jpg" => ".jpg",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "application/pdf" => ".pdf",
        _ => ".json",
    }
}

fn extension_for_binary_content_type(content_type: &str) -> String {
    let extension = extension_for_content_type(content_type);
    if extension == ".json" && !content_type.to_lowercase().contains("json") {
        ".bin".to_string()
    } else {
        extension.to_string()
    }
}

fn normalize_artifact_extension(extension: &str) -> String {
    let with_dot = if extension.starts_with('.') {
        extension.to_string()
    } else {
        format!(".{extension}")
    };
    let sanitized: String = with_dot
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
        .take(16)
        .collect::<String>()
        .to_lowercase();
    let valid = sanitized.len() > 1
        && sanitized.starts_with('.')
        && sanitized[1..]
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    if valid { sanitized } else { ".bin".to_string() }
}

fn content_type_for_file_name(file_name: &str) -> &'static str {
    let lower = file_name.to_lowercase();
    let ends = |suffix: &str| lower.ends_with(suffix);
    if ends(".txt") {
        return "text/plain";
    }
    if ends(".md") {
        return "text/markdown";
    }
    if ends(".png") {
        return "image/png";
    }
    if ends(".jpg") || ends(".jpeg") {
        return "image/jpeg";
    }
    if ends(".gif") {
        return "image/gif";
    }
    if ends(".webp") {
        return "image/webp";
    }
    if ends(".pdf") {
        return "application/pdf";
    }
    if ends(".bin") {
        return "application/octet-stream";
    }
    // dwf artifacts keep their original extension (the `extension` input); text kinds get
    // text/* (read back as UTF-8), unknown binaries octet-stream: an unknown extension must never
    // fall back to application/json read as UTF-8 again (the root cause of corrupted reads).
    if ends(".html") || ends(".htm") {
        return "text/html";
    }
    if ends(".csv") {
        return "text/csv";
    }
    if ends(".svg") {
        return "image/svg+xml";
    }
    // The default extension of text writes is .json, so existing files all land in the branches
    // above; only binary artifacts with their original extension (.xlsx / .docx / .pptx ...)
    // reach this point.
    if ends(".json") {
        return "application/json";
    }
    "application/octet-stream"
}

fn is_text_artifact_content_type(content_type: &str) -> bool {
    content_type == "application/json" || content_type.starts_with("text/")
}

fn is_pdf_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 5 && bytes[..5] == *b"%PDF-"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DerivedMediaKind {
    Image,
    Video,
    Pdf,
}

impl DerivedMediaKind {
    fn as_str(self) -> &'static str {
        match self {
            DerivedMediaKind::Image => "image",
            DerivedMediaKind::Video => "video",
            DerivedMediaKind::Pdf => "pdf",
        }
    }
}

fn derived_media_attachment_path(
    image_cache_root_dir: &str,
    pdf_cache_root_dir: &str,
    video_cache_root_dir: &str,
    uri: &str,
    media_type: &str,
) -> Result<Option<PathBuf>, StorageError> {
    let (_, session_id) = parse_artifact_uri(uri)?;
    let (Some(kind), Some(extension)) = (
        media_kind_for_content_type(media_type),
        extension_for_derived_media_content_type(media_type),
    ) else {
        return Ok(None);
    };
    let cache_root_dir = match kind {
        DerivedMediaKind::Image => image_cache_root_dir,
        DerivedMediaKind::Video => video_cache_root_dir,
        DerivedMediaKind::Pdf => pdf_cache_root_dir,
    };
    let digest = ring::digest::digest(&ring::digest::SHA256, uri.as_bytes());
    let uri_hash = &zc_libs::codec::hex_encode(digest.as_ref())[..32];
    Ok(Some(
        Path::new(cache_root_dir)
            .join(sanitize_path_segment(&session_id))
            .join(format!("{}-{uri_hash}{extension}", kind.as_str())),
    ))
}

fn media_kind_for_content_type(media_type: &str) -> Option<DerivedMediaKind> {
    let normalized = mime_of(media_type);
    if normalized.starts_with("image/") {
        Some(DerivedMediaKind::Image)
    } else if normalized.starts_with("video/") {
        Some(DerivedMediaKind::Video)
    } else if normalized == "application/pdf" {
        Some(DerivedMediaKind::Pdf)
    } else {
        None
    }
}

fn extension_for_derived_media_content_type(media_type: &str) -> Option<&'static str> {
    Some(match mime_of(media_type).as_str() {
        "image/png" => ".png",
        "image/jpeg" | "image/jpg" => ".jpg",
        "image/gif" => ".gif",
        "image/webp" => ".webp",
        "video/mp4" => ".mp4",
        "video/quicktime" => ".mov",
        "video/webm" => ".webm",
        "video/x-matroska" => ".mkv",
        "video/x-m4v" => ".m4v",
        "video/x-msvideo" => ".avi",
        "application/pdf" => ".pdf",
        _ => return None,
    })
}

fn decode_media_data_url_artifact(
    content: &str,
    uri: &str,
    expected_kind: DerivedMediaKind,
) -> Result<(Vec<u8>, String), StorageError> {
    let comma_index = content.find(',');
    let is_data = content
        .get(..5)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("data:"));
    let mut header_parts: Vec<&str> = match (is_data, comma_index) {
        (true, Some(comma)) => content[5..comma].split(';').collect(),
        _ => Vec::new(),
    };
    let media_type = if header_parts.is_empty() {
        None
    } else {
        Some(
            header_parts
                .remove(0)
                .trim_matches(zc_json::number::is_js_whitespace)
                .to_string(),
        )
    };
    let base64_last = header_parts.last().is_some_and(|last| {
        last.trim_matches(zc_json::number::is_js_whitespace)
            .to_lowercase()
            == "base64"
    });
    let (Some(media_type), Some(comma), true) = (media_type, comma_index, base64_last) else {
        return Err(StorageError::error(format!(
            "Media attachment artifact is not a base64 {} data URL: {uri}",
            expected_kind.as_str()
        )));
    };
    if media_kind_for_content_type(&media_type) != Some(expected_kind) {
        return Err(StorageError::error(format!(
            "Media attachment artifact is not a base64 {} data URL: {uri}",
            expected_kind.as_str()
        )));
    }
    let bytes = zc_libs::codec::base64_decode_lenient(&content[comma + 1..]);
    if bytes.is_empty() {
        return Err(StorageError::error(format!(
            "Media attachment artifact is empty: {uri}"
        )));
    }
    Ok((bytes, media_type))
}

fn is_regular_file(path: &Path) -> Result<bool, StorageError> {
    match std::fs::metadata(path) {
        Ok(metadata) => Ok(metadata.is_file()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(fs_error(&error, "stat", path)),
    }
}

fn parse_artifact_uri(uri: &str) -> Result<(String, String), StorageError> {
    let parsed = zc_net::url::Url::parse(uri)
        .map_err(|_| StorageError::error(format!("Invalid tool artifact URI: {uri}")))?;
    if parsed.scheme() != "zcode-artifact" {
        return Err(StorageError::error(format!(
            "Unsupported tool artifact URI: {uri}"
        )));
    }
    let malformed = || StorageError::Error {
        name: "URIError".to_string(),
        message: "URI malformed".to_string(),
    };
    let session_id = zc_net::url::decode_uri_component(parsed.hostname()).ok_or_else(malformed)?;
    let artifact_id = zc_net::url::decode_uri_component(parsed.pathname().trim_start_matches('/'))
        .ok_or_else(malformed)?;
    if session_id.is_empty() || artifact_id.is_empty() {
        return Err(StorageError::error(format!(
            "Invalid tool artifact URI: {uri}"
        )));
    }
    Ok((artifact_id, session_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The rows of site `artifact` of lanes/t23/listing_order_probe.out: of two files that hold the
    /// id, the first of node's sorted listing is the artifact.
    #[test]
    fn the_order_of_a_listing_equals_the_original() {
        let base = std::env::current_exe()
            .expect("the test executable has a path")
            .with_file_name(format!("artifact-order-{}", std::process::id()));
        let mut rows = 0;
        for line in include_str!("../../../../lanes/t23/listing_order_probe.out").lines() {
            let row: serde_json::Value = serde_json::from_str(line).expect("a row");
            if row["site"] != "artifact" {
                continue;
            }
            rows += 1;
            let root = base.join(row["case"].as_str().expect("a case"));
            for file in row["files"].as_array().expect("files") {
                let path = root.join(file[0].as_str().expect("a path"));
                std::fs::create_dir_all(path.parent().expect("a parent")).expect("mkdir");
                std::fs::write(path, file[1].as_str().expect("a text")).expect("write");
            }
            let root = root.display().to_string();
            let store = NodeToolArtifactStore::new(&NodeToolArtifactStoreOptions {
                image_cache_root_dir: format!("{root}/i"),
                pdf_cache_root_dir: None,
                root_dir: format!("{root}/artifacts"),
                video_cache_root_dir: format!("{root}/v"),
            });
            let id = row["input"].as_str().expect("an id");
            let uri = format!("zcode-artifact://ses_1/{id}");
            let cancel = CancelToken::new();
            let request = ToolArtifactStatRequest {
                uri: uri.clone(),
                trace: None,
            };
            let stat = store
                .stat_tool_result_artifact(&request, &cancel)
                .expect("stat");
            let request = ToolArtifactReadRequest { uri, trace: None };
            let read = store
                .read_tool_result_artifact(&request, &cancel)
                .expect("read");
            let answer = serde_json::json!({ "stat": stat.path, "read": read.path });
            assert_eq!(
                answer.to_string().replace(&root, "SCRATCH"),
                row["out"].to_string(),
                "{}",
                row["case"]
            );
        }
        assert_eq!(rows, 2);
        std::fs::remove_dir_all(&base).expect("the scratch directory is removed");
    }

    #[test]
    fn segments_extensions_and_content_types() {
        assert_eq!(sanitize_path_segment("ses_1/../x y"), "ses_1_.._x_y");
        assert_eq!(sanitize_path_segment(""), "unknown");
        assert_eq!(
            sanitize_path_segment("\u{1F600}"),
            "__",
            "a surrogate pair is two units"
        );
        assert_eq!(
            extension_for_content_type("Text/Plain; charset=utf-8"),
            ".txt"
        );
        assert_eq!(extension_for_binary_content_type("application/zip"), ".bin");
        assert_eq!(normalize_artifact_extension("XLSX"), ".xlsx");
        assert_eq!(normalize_artifact_extension(".a-b"), ".ab");
        assert_eq!(normalize_artifact_extension("."), ".bin");
        assert_eq!(
            content_type_for_file_name("a.XLSX"),
            "application/octet-stream"
        );
        assert_eq!(content_type_for_file_name("a.json"), "application/json");
    }

    #[test]
    fn artifacts_round_trip_through_the_file_system() {
        let exe = std::env::current_exe().expect("test executable");
        let root = exe
            .parent()
            .expect("directory")
            .join(format!("a1-scratch-{}", std::process::id()))
            .join("artifacts");
        let store = NodeToolArtifactStore::new(&NodeToolArtifactStoreOptions {
            image_cache_root_dir: root.join("images").to_string_lossy().into_owned(),
            pdf_cache_root_dir: None,
            root_dir: root.join("tool-results").to_string_lossy().into_owned(),
            video_cache_root_dir: root.join("videos").to_string_lossy().into_owned(),
        });
        let cancel = CancelToken::new();
        let written = store
            .write_tool_result_artifact(
                &ToolArtifactWriteRequest {
                    session_id: "ses 1".into(),
                    turn_id: None,
                    tool_call_id: "call/1".into(),
                    tool_name: "Read".into(),
                    content: "{\"a\":1}".into(),
                    content_type: None,
                    retention: None,
                    trace: None,
                },
                &cancel,
            )
            .expect("write");
        assert!(
            written
                .uri
                .starts_with("zcode-artifact://ses%201/tool-result-"),
            "{}",
            written.uri
        );
        assert!(
            written
                .path
                .as_deref()
                .is_some_and(|path| path.contains("/ses_1/call_1-tool-result-"))
        );
        let read = store
            .read_tool_result_artifact(
                &ToolArtifactReadRequest {
                    uri: written.uri.clone(),
                    trace: None,
                },
                &cancel,
            )
            .expect("read");
        assert_eq!(
            (
                read.content.as_str(),
                read.content_type.as_str(),
                read.bytes
            ),
            ("{\"a\":1}", "application/json", 7)
        );
        let stat = store
            .stat_tool_result_artifact(
                &ToolArtifactStatRequest {
                    uri: written.uri.clone(),
                    trace: None,
                },
                &cancel,
            )
            .expect("stat");
        assert_eq!(stat.bytes, 7);
        let png = [0x89_u8, b'P', b'N', b'G'];
        let primed = store
            .prime_media_attachment_path(&MediaAttachmentPathPrimeRequest {
                uri: written.uri.clone(),
                bytes: png.to_vec(),
                media_type: "image/png".into(),
            })
            .expect("prime");
        let MediaAttachmentPathResult::Ready { path } = primed else {
            panic!("ready expected")
        };
        assert_eq!(std::fs::read(&path).expect("derived file"), png);
        let unsupported = store
            .prime_media_attachment_path(&MediaAttachmentPathPrimeRequest {
                uri: written.uri.clone(),
                bytes: png.to_vec(),
                media_type: "image/tiff".into(),
            })
            .expect("unsupported");
        assert_eq!(unsupported, MediaAttachmentPathResult::Unsupported);
        assert!(
            store
                .read_tool_result_artifact(
                    &ToolArtifactReadRequest {
                        uri: "http://x/y".into(),
                        trace: None
                    },
                    &cancel
                )
                .is_err()
        );
        let error = store
            .read_tool_result_artifact(
                &ToolArtifactReadRequest {
                    uri: "zcode-artifact://ses%201/missing".into(),
                    trace: None,
                },
                &cancel,
            )
            .expect_err("missing");
        assert_eq!(
            error.message(),
            "Tool artifact not found: zcode-artifact://ses%201/missing"
        );
        let decoded = decode_media_data_url_artifact(
            "data:image/png;base64,iVBO",
            "u",
            DerivedMediaKind::Image,
        )
        .expect("data url");
        assert_eq!(decoded.0, vec![0x89, 0x50, 0x4e]);
        assert!(
            decode_media_data_url_artifact(
                "data:text/plain;base64,aGk=",
                "u",
                DerivedMediaKind::Image
            )
            .is_err()
        );
    }
}
