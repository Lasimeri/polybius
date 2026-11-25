//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/file-system.port.ts`: the file I/O
//! boundary.
//!
//! Differences from the TypeScript:
//! - `cause?: unknown` is an optional shared `dyn Error`.
//! - The port's methods fail with [`FileSystemPortError`], whose code includes `cancelled`.
//! - `FileSystemOperationOptions.signal` is the `cancel` parameter; the options keep `context`.
//! - `FileSystemTextEncoding` (`BufferEncoding` of Node plus three Chinese code pages) is an enum
//!   of the wire strings.
//! - `mtimeMs` values (fractional in Node) are `f64` written the way JavaScript writes numbers.

use std::error::Error;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use zc_rt::{CancelReason, CancelToken};

use crate::tracing::tracer::{ExecutionContext, TraceContext};

/// Why a file system operation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileSystemErrorCode {
    /// `"not_found"`
    #[serde(rename = "not_found")]
    NotFound,
    /// `"permission_denied"`
    #[serde(rename = "permission_denied")]
    PermissionDenied,
    /// `"is_directory"`
    #[serde(rename = "is_directory")]
    IsDirectory,
    /// `"not_file"`
    #[serde(rename = "not_file")]
    NotFile,
    /// `"too_large"`
    #[serde(rename = "too_large")]
    TooLarge,
    /// `"stale_write"`
    #[serde(rename = "stale_write")]
    StaleWrite,
    /// `"invalid_path"`
    #[serde(rename = "invalid_path")]
    InvalidPath,
    /// `"invalid_pattern"`
    #[serde(rename = "invalid_pattern")]
    InvalidPattern,
    /// `"unsupported"`
    #[serde(rename = "unsupported")]
    Unsupported,
    /// `"cancelled"`
    #[serde(rename = "cancelled")]
    Cancelled,
    /// `"io_error"`
    #[serde(rename = "io_error")]
    IoError,
}

/// What [`create_file_system_error`] builds an error from.
#[derive(Debug, Clone)]
pub struct FileSystemErrorDetails {
    pub code: FileSystemErrorCode,
    pub path: Option<String>,
    pub message: String,
    pub cause: Option<Arc<dyn Error + Send + Sync>>,
}

/// `class FileSystemPortError extends Error` (`name` is `FileSystemPortError`).
#[derive(Debug, Clone)]
pub struct FileSystemPortError {
    pub code: FileSystemErrorCode,
    pub path: Option<String>,
    pub message: String,
    pub cause: Option<Arc<dyn Error + Send + Sync>>,
}

impl FileSystemPortError {
    /// The error class name.
    pub const NAME: &'static str = "FileSystemPortError";

    pub fn new(details: FileSystemErrorDetails) -> FileSystemPortError {
        FileSystemPortError {
            code: details.code,
            path: details.path,
            message: details.message,
            cause: details.cause,
        }
    }
}

impl fmt::Display for FileSystemPortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for FileSystemPortError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.cause
            .as_deref()
            .map(|cause| cause as &(dyn Error + 'static))
    }
}

impl From<CancelReason> for FileSystemPortError {
    fn from(reason: CancelReason) -> Self {
        FileSystemPortError::new(FileSystemErrorDetails {
            code: FileSystemErrorCode::Cancelled,
            path: None,
            message: reason.to_string(),
            cause: None,
        })
    }
}

/// `createFileSystemError(details)`.
pub fn create_file_system_error(details: FileSystemErrorDetails) -> FileSystemPortError {
    FileSystemPortError::new(details)
}

/// `isFileSystemPortError(error)`.
pub fn is_file_system_port_error(error: &(dyn Error + 'static)) -> bool {
    error.downcast_ref::<FileSystemPortError>().is_some()
}

/// `"file" | "directory" | "symlink" | "other" | "missing"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileSystemNodeKind {
    /// `"file"`
    #[serde(rename = "file")]
    File,
    /// `"directory"`
    #[serde(rename = "directory")]
    Directory,
    /// `"symlink"`
    #[serde(rename = "symlink")]
    Symlink,
    /// `"other"`
    #[serde(rename = "other")]
    Other,
    /// `"missing"`
    #[serde(rename = "missing")]
    Missing,
}

/// The identity of one version of a file, for stale-write detection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemRevision {
    pub id: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub mtime_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

/// `"LF" | "CRLF"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileSystemLineEndings {
    /// `"LF"`
    #[serde(rename = "LF")]
    Lf,
    /// `"CRLF"`
    #[serde(rename = "CRLF")]
    Crlf,
}

/// `BufferEncoding | "gb2312" | "gbk" | "gb18030"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileSystemTextEncoding {
    /// `"ascii"`
    #[serde(rename = "ascii")]
    Ascii,
    /// `"utf8"`
    #[serde(rename = "utf8")]
    Utf8,
    /// `"utf-8"`
    #[serde(rename = "utf-8")]
    Utf8Dash,
    /// `"utf16le"`
    #[serde(rename = "utf16le")]
    Utf16le,
    /// `"utf-16le"`
    #[serde(rename = "utf-16le")]
    Utf16leDash,
    /// `"ucs2"`
    #[serde(rename = "ucs2")]
    Ucs2,
    /// `"ucs-2"`
    #[serde(rename = "ucs-2")]
    Ucs2Dash,
    /// `"base64"`
    #[serde(rename = "base64")]
    Base64,
    /// `"base64url"`
    #[serde(rename = "base64url")]
    Base64url,
    /// `"latin1"`
    #[serde(rename = "latin1")]
    Latin1,
    /// `"binary"`
    #[serde(rename = "binary")]
    Binary,
    /// `"hex"`
    #[serde(rename = "hex")]
    Hex,
    /// `"gb2312"`
    #[serde(rename = "gb2312")]
    Gb2312,
    /// `"gbk"`
    #[serde(rename = "gbk")]
    Gbk,
    /// `"gb18030"`
    #[serde(rename = "gb18030")]
    Gb18030,
}

/// What [`FileSystemPort::stat`] looks at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileSystemStatRequest {
    /// Normalized absolute path. Relative paths are resolved by the tool layer.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// What [`FileSystemPort::stat`] found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemStatResult {
    pub path: String,
    pub kind: FileSystemNodeKind,
    pub size_bytes: i64,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::js_number_opt"
    )]
    pub mtime_ms: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<FileSystemRevision>,
}

/// What [`FileSystemPort::create_directory`] creates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileSystemCreateDirectoryRequest {
    /// Normalized absolute path. Parent directories are created recursively.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// The directory [`FileSystemPort::create_directory`] created.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSystemCreateDirectoryResult {
    pub path: String,
}

/// What [`FileSystemPort::read_text_file`] reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemReadTextRequest {
    /// Normalized absolute path. Relative paths are resolved by the tool layer.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<FileSystemTextEncoding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// A text file read whole.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemReadTextResult {
    pub path: String,
    /// Text content normalized to LF line endings for tool/core consumption. The original
    /// dominant file line ending is reported via `line_endings`.
    pub content: String,
    pub encoding: FileSystemTextEncoding,
    /// Dominant line ending style observed before LF normalization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_endings: Option<FileSystemLineEndings>,
    pub bytes_read: i64,
    pub size_bytes: i64,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<FileSystemRevision>,
}

/// What [`FileSystemPort::read_binary_file`] reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemReadBytesRequest {
    /// Normalized absolute path. Relative paths are resolved by the tool layer.
    pub path: String,
    /// Optional total file size guard. Exceeding it fails with `too_large`; it does not
    /// truncate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// A binary file read whole.
#[derive(Debug, Clone, PartialEq)]
pub struct FileSystemReadBytesResult {
    pub path: String,
    pub content: Vec<u8>,
    pub bytes_read: i64,
    pub size_bytes: i64,
    pub revision: Option<FileSystemRevision>,
}

/// What [`FileSystemPort::read_text_file_range`] reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemReadTextRangeRequest {
    /// Normalized absolute path. Relative paths are resolved by the tool layer.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<FileSystemTextEncoding>,
    /// Zero-based logical line offset. Tool-facing one-based offsets are translated before this
    /// port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset_line: Option<i64>,
    /// Number of logical lines to return. Omit to return from offset through EOF.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_lines: Option<i64>,
    /// Optional total file size guard. Exceeding it fails with `too_large`; it does not
    /// truncate.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// A range of lines of a text file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemReadTextRangeResult {
    pub path: String,
    /// Selected text content normalized to LF line endings for tool/core consumption. The
    /// original dominant file line ending is reported via `line_endings`.
    pub content: String,
    pub encoding: FileSystemTextEncoding,
    /// Dominant line ending style observed before LF normalization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_endings: Option<FileSystemLineEndings>,
    /// Number of bytes consumed by the adapter while producing this range.
    pub bytes_read: i64,
    /// Total file size in bytes.
    pub size_bytes: i64,
    /// True only for adapters that intentionally truncate range reads. Node adapter range reads
    /// fail instead.
    pub truncated: bool,
    /// One-based line number of the first returned/requested line.
    pub start_line: i64,
    /// Number of lines returned in `content`.
    pub line_count: i64,
    /// Total logical line count in the file.
    pub total_lines: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<FileSystemRevision>,
}

/// What [`FileSystemPort::write_text_file`] writes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemWriteTextRequest {
    /// Normalized absolute path. Relative paths are resolved by the tool layer.
    pub path: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<FileSystemTextEncoding>,
    /// Restore this line ending style while writing logical LF-normalized text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_endings: Option<FileSystemLineEndings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub create_parents: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub atomic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<FileSystemRevision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// What [`FileSystemPort::write_text_file`] wrote.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemWriteTextResult {
    pub path: String,
    pub bytes_written: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<FileSystemRevision>,
}

/// What [`FileSystemPort::remove_file`] removes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemRemoveFileRequest {
    /// Normalized absolute path. Relative paths are resolved by the tool layer.
    pub path: String,
    /// Treat a missing file as a completed no-op.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub missing_ok: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// Whether [`FileSystemPort::remove_file`] removed something.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSystemRemoveFileResult {
    pub path: String,
    pub removed: bool,
}

/// What [`FileSystemPort::list_directory`] lists.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileSystemListDirectoryRequest {
    /// Normalized absolute directory path. Relative paths are resolved by the caller.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// One entry of a directory listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileSystemListDirectoryEntry {
    pub kind: FileSystemNodeKind,
    pub name: String,
    pub path: String,
}

/// A directory listing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemListDirectoryResult {
    pub duration_ms: i64,
    pub entries: Vec<FileSystemListDirectoryEntry>,
    pub num_entries: i64,
    pub path: String,
}

/// What [`FileSystemPort::search_files`] looks for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemSearchFilesRequest {
    /// Normalized absolute directory path. Relative paths are resolved by the tool layer.
    pub path: String,
    /// Glob pattern relative to path unless the adapter documents additional support.
    pub pattern: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_results: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// The files [`FileSystemPort::search_files`] found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemSearchFilesResult {
    pub path: String,
    pub pattern: String,
    pub duration_ms: i64,
    pub files: Vec<String>,
    pub num_files: i64,
    pub truncated: bool,
}

/// `"content" | "files_with_matches" | "count"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FileSystemTextSearchOutputMode {
    /// `"content"`
    #[serde(rename = "content")]
    Content,
    /// `"files_with_matches"`
    #[serde(rename = "files_with_matches")]
    FilesWithMatches,
    /// `"count"`
    #[serde(rename = "count")]
    Count,
}

/// What [`FileSystemPort::search_text`] looks for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemSearchTextRequest {
    /// Normalized absolute file or directory path. Relative paths are resolved by the tool
    /// layer.
    pub path: String,
    pub pattern: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glob: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_mode: Option<FileSystemTextSearchOutputMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_context: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_context: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_line_numbers: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only_matching: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ignore_case: Option<bool>,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head_limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<TraceContext>,
}

/// One match, line or count of a text search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemSearchTextEntry {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_number: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched: Option<bool>,
}

/// The result of a text search.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemSearchTextResult {
    pub path: String,
    pub pattern: String,
    pub mode: FileSystemTextSearchOutputMode,
    pub duration_ms: i64,
    pub files: Vec<String>,
    pub entries: Vec<FileSystemSearchTextEntry>,
    pub num_matches: i64,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_limit: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_offset: Option<i64>,
}

/// The `options` of the [`FileSystemPort`] methods.
#[derive(Clone, Default)]
pub struct FileSystemOperationOptions {
    pub context: Option<ExecutionContext>,
}

/// The file I/O boundary.
pub trait FileSystemPort: Send + Sync {
    fn create_directory(
        &self,
        request: &FileSystemCreateDirectoryRequest,
        options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemCreateDirectoryResult, FileSystemPortError>;
    fn stat(
        &self,
        request: &FileSystemStatRequest,
        options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemStatResult, FileSystemPortError>;
    fn read_text_file(
        &self,
        request: &FileSystemReadTextRequest,
        options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemReadTextResult, FileSystemPortError>;
    fn read_binary_file(
        &self,
        request: &FileSystemReadBytesRequest,
        options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemReadBytesResult, FileSystemPortError>;
    fn read_text_file_range(
        &self,
        request: &FileSystemReadTextRangeRequest,
        options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemReadTextRangeResult, FileSystemPortError>;
    fn write_text_file(
        &self,
        request: &FileSystemWriteTextRequest,
        options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemWriteTextResult, FileSystemPortError>;
    fn remove_file(
        &self,
        request: &FileSystemRemoveFileRequest,
        options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemRemoveFileResult, FileSystemPortError>;
    fn list_directory(
        &self,
        request: &FileSystemListDirectoryRequest,
        options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemListDirectoryResult, FileSystemPortError>;
    fn search_files(
        &self,
        request: &FileSystemSearchFilesRequest,
        options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemSearchFilesResult, FileSystemPortError>;
    fn search_text(
        &self,
        request: &FileSystemSearchTextRequest,
        options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemSearchTextResult, FileSystemPortError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn errors_and_wire_shapes() {
        let error = create_file_system_error(FileSystemErrorDetails {
            code: FileSystemErrorCode::StaleWrite,
            path: Some("/a".to_string()),
            message: "changed on disk".to_string(),
            cause: None,
        });
        assert_eq!(error.to_string(), "changed on disk");
        assert!(is_file_system_port_error(&error));
        assert_eq!(
            FileSystemPortError::from(CancelReason::User).code,
            FileSystemErrorCode::Cancelled
        );
        let revision = json!({ "id": "r1", "mtimeMs": 1714000000123.5, "sizeBytes": 3 });
        let parsed: FileSystemRevision = serde_json::from_value(revision.clone()).expect("reads");
        assert_eq!(serde_json::to_value(&parsed).expect("writes"), revision);
        for (encoding, text) in [
            (FileSystemTextEncoding::Utf8Dash, "utf-8"),
            (FileSystemTextEncoding::Gb18030, "gb18030"),
            (FileSystemTextEncoding::Base64url, "base64url"),
        ] {
            assert_eq!(serde_json::to_value(encoding).expect("writes"), json!(text));
        }
    }
}
