//! Port of `apps/zcode-cli/packages/adapters/src/fs/index.ts`: the Node file-system adapter
//! (`NodeFileSystemAdapter`), the `FileSystemPort` on the local disk.
//!
//! Ported: directory creation, stat, text reads (whole and range), binary reads, text writes
//! (atomic through a temporary file with `O_NOFOLLOW`, the mode of the replaced file kept, a
//! symbolic link refused; an expected revision checked first), file removal and directory
//! listings, with the error mapping of `toFileSystemError`.
//!
//! `searchFiles` (the directory walk with its glob-to-regex matcher, newest first) and
//! `searchText` are ported in the `search` module below (lane t2). Text search differs in one
//! place: the original runs a bundled WebAssembly build of ripgrep 15.1.0 in a worker thread;
//! the port runs the `rg` program found on `PATH` with the original's arguments plus three that
//! reproduce the bundled build's environment: `-j1` (it is single-threaded, so its file order
//! is the directory order), `--no-ignore-parent` (its sandbox contains only the search root, so
//! it never reads ignore files of parent directories) and, when the root has no `.git`,
//! `--no-ignore-vcs` (it cannot see a repository above the root, so `.gitignore` files do not
//! apply there). Where the original falls back to its JavaScript engine because the bundled
//! build cannot run, the port falls back to the same engine (ported here) when `rg` is missing
//! or cannot be started. The worker test seams (`setRipgrepWorkerFactoryForTests`,
//! `setRipgrepTimeoutMsForTests`) are not carried. The storage fault injection hook of the
//! TypeScript is a test seam of the storage lane and is not carried.
//! `localeCompare` is `zc_libs::locale_compare`; its header says for which names it is proven.

use std::cmp::Ordering;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::time::Instant;

use ring::digest;
use zc_contracts::interfaces::file_system_port::{
    FileSystemCreateDirectoryRequest, FileSystemCreateDirectoryResult, FileSystemErrorCode,
    FileSystemErrorDetails, FileSystemListDirectoryEntry, FileSystemListDirectoryRequest,
    FileSystemListDirectoryResult, FileSystemNodeKind, FileSystemOperationOptions, FileSystemPort,
    FileSystemPortError, FileSystemReadBytesRequest, FileSystemReadBytesResult,
    FileSystemReadTextRangeRequest, FileSystemReadTextRangeResult, FileSystemReadTextRequest,
    FileSystemReadTextResult, FileSystemRemoveFileRequest, FileSystemRemoveFileResult,
    FileSystemRevision, FileSystemSearchFilesRequest, FileSystemSearchFilesResult,
    FileSystemSearchTextRequest, FileSystemSearchTextResult, FileSystemStatRequest,
    FileSystemStatResult, FileSystemTextEncoding, FileSystemWriteTextRequest,
    FileSystemWriteTextResult, create_file_system_error,
};
use zc_libs::locale_compare::{CompareOptions, locale_compare};
use zc_rt::CancelToken;

use crate::fs::text_metadata::{
    apply_requested_line_endings, decode_text_buffer, detect_line_endings, encode_text_content,
    normalize_line_endings, should_normalize_line_endings,
};
use crate::fs::text_range_reader::{mtime_ms, read_text_file_range_from_node, revision_id};

/// Which text search engine the adapter uses (`textSearchEngine`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextSearchEngine {
    /// The bundled ripgrep.
    Ripgrep,
    /// The JavaScript fallback.
    Javascript,
}

/// The adapter's options.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NodeFileSystemAdapterOptions {
    /// The text search engine.
    pub text_search_engine: Option<TextSearchEngine>,
}

/// The local-disk file-system port.
#[derive(Debug, Clone, Default)]
pub struct NodeFileSystemAdapter {
    adapter_options: NodeFileSystemAdapterOptions,
}

impl NodeFileSystemAdapter {
    /// An adapter with these options.
    pub fn new(adapter_options: NodeFileSystemAdapterOptions) -> Self {
        NodeFileSystemAdapter { adapter_options }
    }

    /// The options the adapter was made with.
    pub fn options(&self) -> NodeFileSystemAdapterOptions {
        self.adapter_options
    }

    fn assert_expected_revision(
        &self,
        path: &str,
        expected: &FileSystemRevision,
    ) -> Result<(), FileSystemPortError> {
        let info = fs::metadata(path).map_err(|error| to_file_system_error(&error, path))?;
        let actual = revision_id(mtime_ms(&info), info.len());
        if actual != expected.id {
            return Err(fs_error(
                FileSystemErrorCode::StaleWrite,
                path,
                format!("File changed since it was read: {path}"),
            ));
        }
        Ok(())
    }

    fn regular_file(path: &str, what: &str) -> Result<fs::Metadata, FileSystemPortError> {
        let info = fs::metadata(path).map_err(|error| to_file_system_error(&error, path))?;
        if info.is_dir() {
            return Err(fs_error(
                FileSystemErrorCode::IsDirectory,
                path,
                format!("Cannot read directory as {what} file: {path}"),
            ));
        }
        if !info.is_file() {
            return Err(fs_error(
                FileSystemErrorCode::NotFile,
                path,
                format!("Cannot read non-file path as {what}: {path}"),
            ));
        }
        Ok(info)
    }
}

impl FileSystemPort for NodeFileSystemAdapter {
    fn create_directory(
        &self,
        request: &FileSystemCreateDirectoryRequest,
        _options: &FileSystemOperationOptions,
        _cancel: &CancelToken,
    ) -> Result<FileSystemCreateDirectoryResult, FileSystemPortError> {
        let path = resolve_absolute_request_path(&request.path)?;
        fs::create_dir_all(&path).map_err(|error| to_file_system_error(&error, &path))?;
        Ok(FileSystemCreateDirectoryResult { path })
    }

    fn stat(
        &self,
        request: &FileSystemStatRequest,
        _options: &FileSystemOperationOptions,
        _cancel: &CancelToken,
    ) -> Result<FileSystemStatResult, FileSystemPortError> {
        let path = resolve_absolute_request_path(&request.path)?;
        let info = fs::metadata(&path).map_err(|error| to_file_system_error(&error, &path))?;
        let kind = node_kind(&info);
        let mtime = mtime_ms(&info);
        Ok(FileSystemStatResult {
            path,
            kind,
            size_bytes: info.len() as i64,
            mtime_ms: Some(mtime),
            revision: (kind == FileSystemNodeKind::File).then(|| FileSystemRevision {
                id: revision_id(mtime, info.len()),
                mtime_ms: Some(mtime),
                size_bytes: Some(info.len() as i64),
                hash: None,
            }),
        })
    }

    fn read_text_file(
        &self,
        request: &FileSystemReadTextRequest,
        _options: &FileSystemOperationOptions,
        _cancel: &CancelToken,
    ) -> Result<FileSystemReadTextResult, FileSystemPortError> {
        let path = resolve_absolute_request_path(&request.path)?;
        let info = Self::regular_file(&path, "text")?;
        let max_bytes = request.max_bytes.map(|max| max.max(0) as u64);
        let truncated = max_bytes.is_some_and(|max| info.len() > max);
        let mut buffer = fs::read(&path).map_err(|error| to_file_system_error(&error, &path))?;
        if let (true, Some(max)) = (truncated, max_bytes) {
            buffer.truncate(max as usize);
        }
        let decoded = decode_text_buffer(&buffer, request.encoding, Some(&path))?;
        let is_text = should_normalize_line_endings(decoded.encoding);
        let line_endings = is_text.then(|| detect_line_endings(&decoded.content));
        let content = if is_text {
            normalize_line_endings(&decoded.content)
        } else {
            decoded.content
        };
        let mtime = mtime_ms(&info);
        Ok(FileSystemReadTextResult {
            path,
            content,
            encoding: decoded.encoding,
            line_endings,
            bytes_read: buffer.len() as i64,
            size_bytes: info.len() as i64,
            truncated,
            revision: Some(FileSystemRevision {
                id: revision_id(mtime, info.len()),
                mtime_ms: Some(mtime),
                size_bytes: Some(info.len() as i64),
                hash: Some(hash_buffer(&buffer)),
            }),
        })
    }

    fn read_binary_file(
        &self,
        request: &FileSystemReadBytesRequest,
        _options: &FileSystemOperationOptions,
        _cancel: &CancelToken,
    ) -> Result<FileSystemReadBytesResult, FileSystemPortError> {
        let path = resolve_absolute_request_path(&request.path)?;
        let info = Self::regular_file(&path, "binary")?;
        let max_bytes = request.max_bytes.map(|max| max.max(0) as u64);
        if let Some(max) = max_bytes.filter(|max| info.len() > *max) {
            return Err(fs_error(
                FileSystemErrorCode::TooLarge,
                &path,
                format!(
                    "File content ({}) exceeds maximum allowed size ({}). Use a smaller file.",
                    format_byte_count(info.len()),
                    format_byte_count(max)
                ),
            ));
        }
        let buffer = fs::read(&path).map_err(|error| to_file_system_error(&error, &path))?;
        if let Some(max) = max_bytes.filter(|max| buffer.len() as u64 > *max) {
            // The file may grow between stat and read; the read itself stays bounded.
            return Err(fs_error(
                FileSystemErrorCode::TooLarge,
                &path,
                format!(
                    "File content exceeds maximum allowed size ({}). Use a smaller file.",
                    format_byte_count(max)
                ),
            ));
        }
        let mtime = mtime_ms(&info);
        let hash = hash_buffer(&buffer);
        Ok(FileSystemReadBytesResult {
            path,
            bytes_read: buffer.len() as i64,
            content: buffer,
            size_bytes: info.len() as i64,
            revision: Some(FileSystemRevision {
                id: revision_id(mtime, info.len()),
                mtime_ms: Some(mtime),
                size_bytes: Some(info.len() as i64),
                hash: Some(hash),
            }),
        })
    }

    fn read_text_file_range(
        &self,
        request: &FileSystemReadTextRangeRequest,
        _options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemReadTextRangeResult, FileSystemPortError> {
        let path = resolve_absolute_request_path(&request.path)?;
        let info = Self::regular_file(&path, "text")?;
        let mut normalized = request.clone();
        normalized.path = path;
        read_text_file_range_from_node(&normalized, &info, cancel)
    }

    fn write_text_file(
        &self,
        request: &FileSystemWriteTextRequest,
        _options: &FileSystemOperationOptions,
        _cancel: &CancelToken,
    ) -> Result<FileSystemWriteTextResult, FileSystemPortError> {
        let path = resolve_absolute_request_path(&request.path)?;
        let encoding = request.encoding.unwrap_or(FileSystemTextEncoding::Utf8);
        let text = apply_requested_line_endings(&request.content, request.line_endings);
        let content = encode_text_content(&text, Some(encoding), Some(&path))?;
        if let Some(expected) = &request.expected_revision {
            self.assert_expected_revision(&path, expected)?;
        }
        if request.create_parents == Some(true)
            && let Some(parent) = Path::new(&path).parent()
        {
            fs::create_dir_all(parent).map_err(|error| to_file_system_error(&error, &path))?;
        }
        if request.atomic.unwrap_or(true) {
            atomic_write(&path, &content)?;
        } else {
            fs::write(&path, &content).map_err(|error| to_file_system_error(&error, &path))?;
        }
        let info = fs::metadata(&path).map_err(|error| to_file_system_error(&error, &path))?;
        let mtime = mtime_ms(&info);
        Ok(FileSystemWriteTextResult {
            path,
            bytes_written: content.len() as i64,
            revision: Some(FileSystemRevision {
                id: revision_id(mtime, info.len()),
                mtime_ms: Some(mtime),
                size_bytes: Some(info.len() as i64),
                hash: Some(hash_buffer(&content)),
            }),
        })
    }

    fn remove_file(
        &self,
        request: &FileSystemRemoveFileRequest,
        _options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemRemoveFileResult, FileSystemPortError> {
        let path = resolve_absolute_request_path(&request.path)?;
        throw_if_aborted(cancel, &path)?;
        match fs::remove_file(&path) {
            Ok(()) => Ok(FileSystemRemoveFileResult {
                path,
                removed: true,
            }),
            Err(error) => {
                let normalized = to_file_system_error(&error, &path);
                if request.missing_ok == Some(true)
                    && normalized.code == FileSystemErrorCode::NotFound
                {
                    return Ok(FileSystemRemoveFileResult {
                        path,
                        removed: false,
                    });
                }
                Err(normalized)
            }
        }
    }

    fn list_directory(
        &self,
        request: &FileSystemListDirectoryRequest,
        _options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemListDirectoryResult, FileSystemPortError> {
        let path = resolve_absolute_request_path(&request.path)?;
        let started = Instant::now();
        throw_if_aborted(cancel, &path)?;
        let info = fs::metadata(&path).map_err(|error| to_file_system_error(&error, &path))?;
        if !info.is_dir() {
            return Err(fs_error(
                FileSystemErrorCode::NotFile,
                &path,
                format!("Directory listing path must be a directory: {path}"),
            ));
        }
        let mut entries = Vec::new();
        for entry in fs::read_dir(&path).map_err(|error| to_file_system_error(&error, &path))? {
            let entry = entry.map_err(|error| to_file_system_error(&error, &path))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let kind = entry
                .file_type()
                .map(|file_type| {
                    if file_type.is_file() {
                        FileSystemNodeKind::File
                    } else if file_type.is_dir() {
                        FileSystemNodeKind::Directory
                    } else if file_type.is_symlink() {
                        FileSystemNodeKind::Symlink
                    } else {
                        FileSystemNodeKind::Other
                    }
                })
                .unwrap_or(FileSystemNodeKind::Other);
            entries.push(FileSystemListDirectoryEntry {
                kind,
                path: Path::new(&path).join(&name).to_string_lossy().into_owned(),
                name,
            });
        }
        throw_if_aborted(cancel, &path)?;
        // Node lists a directory sorted by the bytes of the names; names that compare equal keep
        // that order.
        entries.sort_by(|left, right| left.name.cmp(&right.name));
        entries.sort_by(|left, right| compare_names(&left.name, &right.name));
        Ok(FileSystemListDirectoryResult {
            duration_ms: started.elapsed().as_millis() as i64,
            num_entries: entries.len() as i64,
            entries,
            path,
        })
    }

    fn search_files(
        &self,
        request: &FileSystemSearchFilesRequest,
        _options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemSearchFilesResult, FileSystemPortError> {
        search::search_files(request, cancel)
    }

    fn search_text(
        &self,
        request: &FileSystemSearchTextRequest,
        _options: &FileSystemOperationOptions,
        cancel: &CancelToken,
    ) -> Result<FileSystemSearchTextResult, FileSystemPortError> {
        let path = resolve_absolute_request_path(&request.path)?;
        let normalized = FileSystemSearchTextRequest {
            path: path.clone(),
            ..request.clone()
        };
        if self.adapter_options.text_search_engine == Some(TextSearchEngine::Javascript) {
            return search::search_text_with_java_script(&normalized, cancel);
        }
        match search::search_text_with_ripgrep(&normalized, cancel) {
            Ok(result) => Ok(result),
            Err(search::RipgrepError::RuntimeFailure) => {
                search::search_text_with_java_script(&normalized, cancel)
            }
            Err(search::RipgrepError::Port(error)) => Err(error),
        }
    }
}

/// `createNodeFileSystemAdapter(options)`.
pub fn create_node_file_system_adapter(
    options: NodeFileSystemAdapterOptions,
) -> NodeFileSystemAdapter {
    NodeFileSystemAdapter::new(options)
}

fn fs_error(code: FileSystemErrorCode, path: &str, message: String) -> FileSystemPortError {
    create_file_system_error(FileSystemErrorDetails {
        code,
        path: Some(path.to_string()),
        message,
        cause: None,
    })
}

fn atomic_write(path: &str, content: &[u8]) -> Result<(), FileSystemPortError> {
    let mut existing_mode: Option<u32> = None;
    match fs::symlink_metadata(path) {
        Ok(info) if info.file_type().is_symlink() => {
            return Err(fs_error(
                FileSystemErrorCode::IoError,
                path,
                format!(
                    "Refusing to write through symlink: {path}. Resolve the symlink and pass the real target path explicitly."
                ),
            ));
        }
        Ok(info) => existing_mode = Some(info.permissions().mode()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(to_file_system_error(&error, path)),
    }
    let suffix = zc_libs::codec::hex_encode(&zc_libs::ids::random_bytes(6));
    let temp_path = format!("{path}.tmp.{}.{suffix}", std::process::id());
    let attempt = || -> std::io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&temp_path)?;
        file.write_all(content)?;
        if let Some(mode) = existing_mode {
            // The temporary inode replaces the target: copy the mode first, or a script loses
            // its execute bit.
            file.set_permissions(fs::Permissions::from_mode(mode))?;
        }
        file.sync_all()?;
        drop(file);
        fs::rename(&temp_path, path)
    };
    if attempt().is_ok() {
        return Ok(());
    }
    let _ = fs::remove_file(&temp_path);
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|error| {
            if error.raw_os_error() == Some(libc::ELOOP) {
                fs_error(
                    FileSystemErrorCode::IoError,
                    path,
                    format!("Refusing to write through symlink: {path} (O_NOFOLLOW)"),
                )
            } else {
                to_file_system_error(&error, path)
            }
        })?;
    file.write_all(content)
        .and_then(|()| file.sync_all())
        .map_err(|error| to_file_system_error(&error, path))
}

fn node_kind(info: &fs::Metadata) -> FileSystemNodeKind {
    if info.is_file() {
        FileSystemNodeKind::File
    } else if info.is_dir() {
        FileSystemNodeKind::Directory
    } else if info.file_type().is_symlink() {
        FileSystemNodeKind::Symlink
    } else {
        FileSystemNodeKind::Other
    }
}

fn resolve_absolute_request_path(path: &str) -> Result<String, FileSystemPortError> {
    if !path.starts_with('/') {
        return Err(fs_error(
            FileSystemErrorCode::InvalidPath,
            path,
            format!("FileSystemPort requires an absolute path: {path}"),
        ));
    }
    Ok(posix_normalize(path))
}

/// Node's `path.posix.normalize` for an absolute path.
fn posix_normalize(path: &str) -> String {
    let trailing = path.ends_with('/') && path.len() > 1;
    let mut parts: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    let mut normalized = format!("/{}", parts.join("/"));
    if trailing && normalized.len() > 1 {
        normalized.push('/');
    }
    normalized
}

fn hash_buffer(buffer: &[u8]) -> String {
    let hash = digest::digest(&digest::SHA256, buffer);
    format!("sha256:{}", zc_libs::codec::hex_encode(hash.as_ref()))
}

fn format_byte_count(bytes: u64) -> String {
    let unit = |value: f64| -> String {
        if value.fract() == 0.0 {
            zc_json::number::to_js_string(value)
        } else {
            let fixed = zc_json::number::to_fixed(value, 1);
            fixed
                .strip_suffix(".0")
                .map_or(fixed.clone(), str::to_string)
        }
    };
    if bytes < 1024 {
        format!("{bytes}B")
    } else if bytes < 1024 * 1024 {
        format!("{}KB", unit(bytes as f64 / 1024.0))
    } else {
        format!("{}MB", unit(bytes as f64 / (1024.0 * 1024.0)))
    }
}

/// The file-system error of an I/O error (`toFileSystemError`).
pub fn to_file_system_error(error: &std::io::Error, path: &str) -> FileSystemPortError {
    let (code, message) = match error.raw_os_error() {
        Some(libc::ENOENT) => (
            FileSystemErrorCode::NotFound,
            format!("File not found: {path}"),
        ),
        Some(libc::EACCES) | Some(libc::EPERM) => (
            FileSystemErrorCode::PermissionDenied,
            format!("Permission denied for path: {path}"),
        ),
        Some(libc::EISDIR) => (
            FileSystemErrorCode::IsDirectory,
            format!("Path is a directory: {path}"),
        ),
        Some(libc::ENAMETOOLONG) => (
            FileSystemErrorCode::InvalidPath,
            format!("Invalid path: {path}"),
        ),
        _ => (FileSystemErrorCode::IoError, error.to_string()),
    };
    create_file_system_error(FileSystemErrorDetails {
        code,
        path: Some(path.to_string()),
        message,
        cause: Some(std::sync::Arc::new(std::io::Error::new(
            error.kind(),
            error.to_string(),
        ))),
    })
}

fn throw_if_aborted(cancel: &CancelToken, path: &str) -> Result<(), FileSystemPortError> {
    if cancel.is_cancelled() {
        return Err(fs_error(
            FileSystemErrorCode::Cancelled,
            path,
            format!("File system operation was cancelled: {path}"),
        ));
    }
    Ok(())
}

/// `left.localeCompare(right)`.
fn compare_names(left: &str, right: &str) -> Ordering {
    locale_compare(left, right, CompareOptions::default())
}

/// `searchFiles` and `searchText` with their helpers (the second half of `index.ts`).
mod search {
    use std::collections::{BTreeMap, BTreeSet, HashSet};
    use std::path::PathBuf;
    use std::time::Duration;

    use serde_json::Value;
    use zc_contracts::interfaces::file_system_port::{
        FileSystemSearchTextEntry, FileSystemTextSearchOutputMode,
    };
    use zc_json::number::is_js_whitespace;
    use zc_regex::JsRegex;
    use zc_rt::SystemClock;
    use zc_rt::child::{ChildSpec, run_child};

    use super::*;

    const DEFAULT_GLOB_MAX_RESULTS: i64 = 100;
    const DEFAULT_GREP_HEAD_LIMIT: i64 = 250;
    const DEFAULT_RIPGREP_TIMEOUT_MS: u64 = 30_000;
    const VCS_DIRECTORIES_TO_EXCLUDE: [&str; 6] = [".git", ".svn", ".hg", ".bzr", ".jj", ".sl"];
    /// The bundled engine buffers its whole output; this cap only guards memory.
    const RIPGREP_MAX_OUTPUT_BYTES: usize = 1 << 30;

    /// Why the ripgrep engine did not answer.
    pub(super) enum RipgrepError {
        /// It cannot run here (no `rg` on `PATH`, or it could not be started): the JavaScript
        /// engine answers instead (`RipgrepRuntimeFailure`).
        RuntimeFailure,
        /// The search failed.
        Port(FileSystemPortError),
    }

    impl From<FileSystemPortError> for RipgrepError {
        fn from(error: FileSystemPortError) -> Self {
            RipgrepError::Port(error)
        }
    }

    fn trim_pattern(pattern: &str) -> String {
        pattern.trim_matches(is_js_whitespace).to_string()
    }

    fn mtime_of(info: &fs::Metadata) -> f64 {
        crate::fs::text_range_reader::mtime_ms(info)
    }

    /// `[start, end)` of `items.slice(start, end)` for a list of `len` items.
    fn js_slice_range(len: usize, start: i64, end: i64) -> std::ops::Range<usize> {
        let len_i = len as i64;
        let clamp = |value: i64| -> usize {
            if value < 0 {
                (len_i + value).max(0) as usize
            } else {
                value.min(len_i) as usize
            }
        };
        let (from, to) = (clamp(start), clamp(end));
        if to <= from { from..from } else { from..to }
    }

    fn sort_by_mtime_then_path(items: &mut [(String, f64)]) {
        items.sort_by(|left, right| {
            right
                .1
                .partial_cmp(&left.1)
                .unwrap_or(Ordering::Equal)
                .then_with(|| compare_names(&left.0, &right.0))
        });
    }

    // ---- searchFiles ----

    pub(super) fn search_files(
        request: &FileSystemSearchFilesRequest,
        cancel: &CancelToken,
    ) -> Result<FileSystemSearchFilesResult, FileSystemPortError> {
        let path = resolve_absolute_request_path(&request.path)?;
        let pattern = trim_pattern(&request.pattern);
        let started = Instant::now();
        if pattern.is_empty() {
            return Err(fs_error(
                FileSystemErrorCode::InvalidPattern,
                &path,
                "Glob pattern must not be empty".to_string(),
            ));
        }
        throw_if_aborted(cancel, &path)?;
        let root_info = fs::metadata(&path).map_err(|error| to_file_system_error(&error, &path))?;
        if !root_info.is_dir() {
            return Err(fs_error(
                FileSystemErrorCode::NotFile,
                &path,
                format!("Glob search path must be a directory: {path}"),
            ));
        }
        let matcher = create_glob_matcher(&pattern)?;
        let mut matches: Vec<(String, f64)> = Vec::new();
        walk_files(&path, &path, cancel, &mut |file_path, info| {
            let relative = to_posix_relative(&path, file_path);
            if matcher.matches(&relative, base_name(file_path)) {
                matches.push((file_path.to_string(), mtime_of(info)));
            }
        })?;
        sort_by_mtime_then_path(&mut matches);
        let offset = request.offset.unwrap_or(0);
        let max_results = request.max_results.unwrap_or(DEFAULT_GLOB_MAX_RESULTS);
        let range = js_slice_range(matches.len(), offset, offset + max_results);
        let files: Vec<String> = matches[range]
            .iter()
            .map(|(file, _)| file.clone())
            .collect();
        Ok(FileSystemSearchFilesResult {
            path,
            pattern,
            duration_ms: started.elapsed().as_millis() as i64,
            num_files: files.len() as i64,
            files,
            truncated: matches.len() as i64 > offset + max_results,
        })
    }

    fn base_name(path: &str) -> &str {
        path.rsplit('/').next().unwrap_or(path)
    }

    fn dir_name(path: &str) -> String {
        match path.rfind('/') {
            Some(0) => "/".to_string(),
            Some(index) => path[..index].to_string(),
            None => ".".to_string(),
        }
    }

    /// Visits the regular files under `current`, skipping version-control directories, in
    /// the order of node's `readdir` (the bytes of the names); links are not followed. Errors go
    /// against `root`, as the original maps them with the request path.
    fn walk_files(
        root: &str,
        current: &str,
        cancel: &CancelToken,
        visitor: &mut dyn FnMut(&str, &fs::Metadata),
    ) -> Result<(), FileSystemPortError> {
        throw_if_aborted(cancel, root)?;
        let entries: std::io::Result<Vec<fs::DirEntry>> =
            fs::read_dir(current).and_then(Iterator::collect);
        let mut entries = entries.map_err(|error| to_file_system_error(&error, root))?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            throw_if_aborted(cancel, root)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let child = Path::new(current)
                .join(&name)
                .to_string_lossy()
                .into_owned();
            let kind = entry
                .file_type()
                .map_err(|error| to_file_system_error(&error, root))?;
            if kind.is_dir() {
                if VCS_DIRECTORIES_TO_EXCLUDE.contains(&name.as_str()) {
                    continue;
                }
                walk_files(root, &child, cancel, visitor)?;
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            let info = fs::metadata(&child).map_err(|error| to_file_system_error(&error, root))?;
            visitor(&child, &info);
        }
        Ok(())
    }

    /// Matches a path relative to the search root, or (for a pattern without `/`) a file name.
    pub(super) struct GlobMatcher {
        regex: JsRegex,
        basename: Option<JsRegex>,
    }

    impl GlobMatcher {
        pub(super) fn matches(&self, relative_path: &str, file_name: &str) -> bool {
            self.regex.is_match(relative_path)
                || self
                    .basename
                    .as_ref()
                    .is_some_and(|regex| regex.is_match(file_name))
        }
    }

    pub(super) fn create_glob_matcher(pattern: &str) -> Result<GlobMatcher, FileSystemPortError> {
        let normalized = normalize_glob_pattern(pattern);
        let regex = glob_pattern_to_reg_exp(&normalized)?;
        let basename = if normalized.contains('/') {
            None
        } else {
            Some(glob_pattern_to_reg_exp(&normalized)?)
        };
        Ok(GlobMatcher { regex, basename })
    }

    fn normalize_glob_pattern(pattern: &str) -> String {
        let slashed = pattern.replace('\\', "/");
        slashed
            .strip_prefix("./")
            .map_or(slashed.clone(), str::to_string)
    }

    fn escape_reg_exp(value: &str) -> String {
        let mut escaped = String::with_capacity(value.len());
        for character in value.chars() {
            if "\\^$.*+?()[]{}|".contains(character) {
                escaped.push('\\');
            }
            escaped.push(character);
        }
        escaped
    }

    pub(super) fn glob_pattern_to_reg_exp(pattern: &str) -> Result<JsRegex, FileSystemPortError> {
        let characters: Vec<char> = pattern.chars().collect();
        let mut regex = String::from("^");
        let mut index = 0;
        while index < characters.len() {
            let character = characters[index];
            let next = characters.get(index + 1).copied();
            if character == '*' {
                if next == Some('*') {
                    if characters.get(index + 2) == Some(&'/') {
                        regex.push_str("(?:.*/)?");
                        index += 3;
                    } else {
                        regex.push_str(".*");
                        index += 2;
                    }
                } else {
                    regex.push_str("[^/]*");
                    index += 1;
                }
                continue;
            }
            if character == '?' {
                regex.push_str("[^/]");
                index += 1;
                continue;
            }
            if character == '{'
                && let Some(offset) = characters[index + 1..].iter().position(|c| *c == '}')
            {
                let end = index + 1 + offset;
                let inner: String = characters[index + 1..end].iter().collect();
                let alternatives: Vec<String> = inner.split(',').map(escape_reg_exp).collect();
                regex.push_str(&format!("(?:{})", alternatives.join("|")));
                index = end + 1;
                continue;
            }
            regex.push_str(&escape_reg_exp(&character.to_string()));
            index += 1;
        }
        regex.push('$');
        JsRegex::new(&regex, "").map_err(|_| {
            create_file_system_error(FileSystemErrorDetails {
                code: FileSystemErrorCode::InvalidPattern,
                path: None,
                message: format!("Invalid glob pattern: {pattern}"),
                cause: None,
            })
        })
    }

    fn to_posix_relative(root: &str, file_path: &str) -> String {
        let root = root.trim_end_matches('/');
        file_path
            .strip_prefix(root)
            .map(|rest| rest.trim_start_matches('/').to_string())
            .unwrap_or_else(|| file_path.to_string())
    }

    // ---- searchText: ripgrep ----

    fn ripgrep_program() -> Option<PathBuf> {
        let path = std::env::var_os("PATH")?;
        std::env::split_paths(&path)
            .map(|dir| dir.join("rg"))
            .find(|candidate| {
                use std::os::unix::fs::PermissionsExt;
                fs::metadata(candidate)
                    .is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
            })
    }

    pub(super) fn search_text_with_ripgrep(
        request: &FileSystemSearchTextRequest,
        cancel: &CancelToken,
    ) -> Result<FileSystemSearchTextResult, RipgrepError> {
        let path = resolve_absolute_request_path(&request.path)?;
        let pattern = trim_pattern(&request.pattern);
        let started = Instant::now();
        if pattern.is_empty() {
            return Err(fs_error(
                FileSystemErrorCode::InvalidPattern,
                &path,
                "Grep pattern must not be empty".to_string(),
            )
            .into());
        }
        throw_if_aborted(cancel, &path)?;
        let root_info = fs::metadata(&path).map_err(|error| to_file_system_error(&error, &path))?;
        if !root_info.is_file() && !root_info.is_dir() {
            return Err(fs_error(
                FileSystemErrorCode::NotFile,
                &path,
                format!("Grep search path must be a file or directory: {path}"),
            )
            .into());
        }
        let mode = request
            .output_mode
            .unwrap_or(FileSystemTextSearchOutputMode::FilesWithMatches);
        let plan = create_ripgrep_search_plan(&path, root_info.is_dir(), request, mode);
        let program = ripgrep_program().ok_or(RipgrepError::RuntimeFailure)?;
        let spec = ChildSpec::new(program.to_string_lossy().into_owned())
            .args(plan.args)
            .cwd(&plan.output_root)
            .clear_env()
            .max_output(RIPGREP_MAX_OUTPUT_BYTES);
        let output = match run_child(
            &spec,
            cancel,
            Some(Duration::from_millis(DEFAULT_RIPGREP_TIMEOUT_MS)),
            &SystemClock::new(),
        ) {
            Ok(output) => output,
            Err(zc_rt::RtError::Cancelled(_)) => {
                throw_if_aborted(cancel, &path)?;
                return Err(RipgrepError::RuntimeFailure);
            }
            Err(_) => return Err(RipgrepError::RuntimeFailure),
        };
        throw_if_aborted(cancel, &path)?;
        if output.timed_out {
            return Err(fs_error(
                FileSystemErrorCode::IoError,
                &path,
                format!(
                    "ripgrep search timed out after {DEFAULT_RIPGREP_TIMEOUT_MS}ms. The search was terminated before it completed."
                ),
            )
            .into());
        }
        let stderr = output.stderr_lossy();
        if output.status == Some(2) {
            return Err(to_ripgrep_file_system_error(&stderr, &path, &pattern).into());
        }
        if output.status != Some(0) && output.status != Some(1) {
            let code = output
                .status
                .map_or_else(|| "null".to_string(), |code| code.to_string());
            let detail = if stderr.is_empty() {
                "unknown error"
            } else {
                stderr.as_str()
            };
            return Err(fs_error(
                FileSystemErrorCode::IoError,
                &path,
                format!("ripgrep exited with code {code}: {detail}"),
            )
            .into());
        }
        let stdout = output.stdout_lossy();
        let parsed = if mode == FileSystemTextSearchOutputMode::Content {
            parse_ripgrep_json_output(&stdout, &plan.output_root, request)?
        } else {
            parse_ripgrep_count_output(&stdout, &plan.output_root, request)?
        };
        let files = sort_paths_by_mtime(&parsed.files);
        let entries = if mode == FileSystemTextSearchOutputMode::FilesWithMatches {
            Vec::new()
        } else {
            parsed.entries
        };
        Ok(finish_text_search_result(FinishTextSearchParams {
            path,
            pattern,
            mode,
            started,
            request,
            files,
            entries,
            num_matches: parsed.num_matches,
        }))
    }

    struct RipgrepSearchPlan {
        args: Vec<String>,
        output_root: String,
    }

    fn create_ripgrep_search_plan(
        path: &str,
        is_directory: bool,
        request: &FileSystemSearchTextRequest,
        mode: FileSystemTextSearchOutputMode,
    ) -> RipgrepSearchPlan {
        let output_root = if is_directory {
            path.to_string()
        } else {
            dir_name(path)
        };
        let target = if is_directory {
            ".".to_string()
        } else {
            base_name(path).to_string()
        };
        let mut args: Vec<String> = [
            "--no-config",
            "--hidden",
            "--color",
            "never",
            "--no-heading",
            "--with-filename",
            "--max-columns",
            "500",
        ]
        .iter()
        .map(|arg| arg.to_string())
        .collect();
        // The bundled engine runs single-threaded inside a sandbox whose only directory is the
        // search root: one thread keeps its file order, and it sees neither ignore files of
        // parent directories nor a git repository above the root.
        args.extend(["-j1".to_string(), "--no-ignore-parent".to_string()]);
        if !Path::new(&output_root).join(".git").exists() {
            args.push("--no-ignore-vcs".to_string());
        }
        for dir in VCS_DIRECTORIES_TO_EXCLUDE {
            args.extend([
                "--glob".to_string(),
                format!("!{dir}"),
                "--glob".to_string(),
                format!("!**/{dir}/**"),
            ]);
        }
        if request.multiline == Some(true) {
            args.extend(["-U".to_string(), "--multiline-dotall".to_string()]);
        }
        if request.ignore_case == Some(true) {
            args.push("-i".to_string());
        }
        if mode == FileSystemTextSearchOutputMode::Content {
            args.push("--json".to_string());
            if request.only_matching == Some(true) {
                args.push("--only-matching".to_string());
            }
            if let Some(context) = request.context {
                args.extend(["-C".to_string(), context.to_string()]);
            } else {
                if let Some(before) = request.before_context {
                    args.extend(["-B".to_string(), before.to_string()]);
                }
                if let Some(after) = request.after_context {
                    args.extend(["-A".to_string(), after.to_string()]);
                }
            }
        } else {
            args.push("-c".to_string());
        }
        if let Some(glob) = &request.glob {
            for pattern in split_ripgrep_glob_patterns(glob) {
                args.extend(["--glob".to_string(), pattern]);
            }
        }
        if let Some(type_) = &request.type_ {
            for pattern in file_type_glob_patterns(type_) {
                args.extend(["--glob".to_string(), pattern]);
            }
        }
        args.extend([
            "-e".to_string(),
            trim_pattern(&request.pattern),
            "--".to_string(),
            target,
        ]);
        RipgrepSearchPlan { args, output_root }
    }

    fn split_ripgrep_glob_patterns(glob: &str) -> Vec<String> {
        let mut patterns: Vec<String> = Vec::new();
        for raw in glob.split(is_js_whitespace) {
            if raw.contains('{') && raw.contains('}') {
                patterns.push(raw.to_string());
                continue;
            }
            patterns.extend(raw.split(',').map(str::to_string));
        }
        patterns
            .into_iter()
            .map(|pattern| pattern.trim_matches(is_js_whitespace).to_string())
            .filter(|pattern| !pattern.is_empty())
            .collect()
    }

    fn type_extensions(normalized: &str) -> Option<&'static [&'static str]> {
        Some(match normalized {
            "c" => &[".c", ".h"],
            "cpp" => &[".cc", ".cpp", ".cxx", ".hpp", ".hh", ".hxx"],
            "csharp" => &[".cs"],
            "css" => &[".css"],
            "go" => &[".go"],
            "html" => &[".html", ".htm"],
            "java" => &[".java"],
            "js" => &[".js", ".jsx", ".mjs", ".cjs"],
            "json" => &[".json", ".jsonc"],
            "markdown" | "md" => &[".md", ".markdown"],
            "py" | "python" => &[".py"],
            "rs" | "rust" => &[".rs"],
            "sh" => &[".sh", ".bash", ".zsh"],
            "ts" => &[".ts", ".tsx", ".mts", ".cts"],
            "tsx" => &[".tsx"],
            "txt" => &[".txt"],
            "yaml" => &[".yaml", ".yml"],
            _ => return None,
        })
    }

    fn normalize_file_type(type_: &str) -> String {
        let lower = type_.to_lowercase();
        lower
            .strip_prefix('.')
            .map_or(lower.clone(), str::to_string)
    }

    fn file_type_glob_patterns(type_: &str) -> Vec<String> {
        let normalized = normalize_file_type(type_);
        let valid = !normalized.is_empty()
            && normalized
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'));
        if !valid {
            return Vec::new();
        }
        let extensions: Vec<String> = match type_extensions(&normalized) {
            Some(known) => known.iter().map(|ext| ext.to_string()).collect(),
            None => vec![format!(".{normalized}")],
        };
        extensions
            .iter()
            .flat_map(|ext| [format!("*{ext}"), format!("**/*{ext}")])
            .collect()
    }

    fn extension_of(path: &str) -> String {
        // `path.extname`: from the last dot of the file name, unless the name starts with it.
        let name = base_name(path);
        match name.rfind('.') {
            Some(0) | None => String::new(),
            Some(index) => name[index..].to_lowercase(),
        }
    }

    fn matches_file_type(path: &str, type_: &str) -> bool {
        let normalized = normalize_file_type(type_);
        let extension = extension_of(path);
        match type_extensions(&normalized) {
            Some(known) => known.contains(&extension.as_str()),
            None => extension == format!(".{normalized}"),
        }
    }

    struct ParsedTextSearch {
        entries: Vec<FileSystemSearchTextEntry>,
        files: Vec<String>,
        num_matches: i64,
    }

    /// Keeps the files a search returned that the glob and the type of the request accept.
    struct TextResultFilter {
        root: String,
        glob: Option<GlobMatcher>,
        type_: Option<String>,
    }

    impl TextResultFilter {
        fn new(
            root: &str,
            request: &FileSystemSearchTextRequest,
        ) -> Result<Self, FileSystemPortError> {
            Ok(TextResultFilter {
                root: root.to_string(),
                glob: request
                    .glob
                    .as_deref()
                    .map(create_glob_matcher)
                    .transpose()?,
                type_: request.type_.clone(),
            })
        }

        fn keeps(&self, path: &str) -> bool {
            let relative = to_posix_relative(&self.root, path);
            if let Some(glob) = &self.glob
                && !glob.matches(&relative, base_name(path))
            {
                return false;
            }
            if let Some(type_) = &self.type_
                && !matches_file_type(path, type_)
            {
                return false;
            }
            true
        }
    }

    fn split_output_lines(stdout: &str) -> Vec<&str> {
        let lines: Vec<&str> = stdout
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .collect();
        let last = lines.len().saturating_sub(1);
        lines
            .into_iter()
            .enumerate()
            .filter(|(index, line)| !line.is_empty() || *index < last)
            .map(|(_, line)| line)
            .collect()
    }

    fn resolve_ripgrep_output_path(root: &str, raw: &str) -> String {
        if raw.starts_with('/') {
            return posix_normalize(raw);
        }
        let relative = raw.strip_prefix("./").unwrap_or(raw);
        posix_normalize(&format!("{}/{relative}", root.trim_end_matches('/')))
    }

    fn strip_trailing_line_ending(value: &str) -> String {
        value
            .strip_suffix("\r\n")
            .or_else(|| value.strip_suffix('\n'))
            .unwrap_or(value)
            .to_string()
    }

    fn insert_unique(files: &mut Vec<String>, seen: &mut HashSet<String>, path: &str) {
        if seen.insert(path.to_string()) {
            files.push(path.to_string());
        }
    }

    fn parse_ripgrep_json_output(
        stdout: &str,
        output_root: &str,
        request: &FileSystemSearchTextRequest,
    ) -> Result<ParsedTextSearch, FileSystemPortError> {
        let filter = TextResultFilter::new(output_root, request)?;
        let mut entries = Vec::new();
        let mut files = Vec::new();
        let mut seen = HashSet::new();
        let mut num_matches = 0;
        for line in split_output_lines(stdout) {
            let event: Value = serde_json::from_str(line).map_err(|_| {
                fs_error(
                    FileSystemErrorCode::IoError,
                    &request.path,
                    "Failed to parse ripgrep JSON output".to_string(),
                )
            })?;
            let kind = event.get("type").and_then(Value::as_str);
            if kind != Some("match") && kind != Some("context") {
                continue;
            }
            let data = event.get("data");
            let Some(raw_path) = data
                .and_then(|data| data.pointer("/path/text"))
                .and_then(Value::as_str)
                .filter(|raw| !raw.is_empty())
            else {
                continue;
            };
            let path = resolve_ripgrep_output_path(output_root, raw_path);
            if !filter.keeps(&path) {
                continue;
            }
            let matched = kind == Some("match");
            if matched {
                insert_unique(&mut files, &mut seen, &path);
                num_matches += 1;
            }
            let line_number = data
                .and_then(|data| data.get("line_number"))
                .and_then(Value::as_f64)
                .map(|number| number as i64);
            if request.only_matching == Some(true) && matched {
                let submatches = data
                    .and_then(|data| data.get("submatches"))
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if !submatches.is_empty() {
                    for submatch in submatches {
                        let text = submatch
                            .pointer("/match/text")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        entries.extend(create_only_matching_entries(&path, line_number, text));
                    }
                    continue;
                }
            }
            let text = data
                .and_then(|data| data.pointer("/lines/text"))
                .and_then(Value::as_str)
                .unwrap_or("");
            entries.push(FileSystemSearchTextEntry {
                path,
                line_number,
                text: Some(strip_trailing_line_ending(text)),
                count: None,
                matched: Some(matched),
            });
        }
        Ok(ParsedTextSearch {
            entries,
            files,
            num_matches,
        })
    }

    fn parse_ripgrep_count_output(
        stdout: &str,
        output_root: &str,
        request: &FileSystemSearchTextRequest,
    ) -> Result<ParsedTextSearch, FileSystemPortError> {
        let filter = TextResultFilter::new(output_root, request)?;
        let mut entries = Vec::new();
        let mut files = Vec::new();
        let mut seen = HashSet::new();
        let mut num_matches = 0;
        for line in split_output_lines(stdout) {
            let Some(separator) = line.rfind(':').filter(|index| *index > 0) else {
                continue;
            };
            let count = zc_json::number::parse_int(&line[separator + 1..], 10);
            if !count.is_finite() || count <= 0.0 {
                continue;
            }
            let path = resolve_ripgrep_output_path(output_root, &line[..separator]);
            if !filter.keeps(&path) {
                continue;
            }
            insert_unique(&mut files, &mut seen, &path);
            num_matches += count as i64;
            entries.push(FileSystemSearchTextEntry {
                path,
                line_number: None,
                text: None,
                count: Some(count as i64),
                matched: None,
            });
        }
        Ok(ParsedTextSearch {
            entries,
            files,
            num_matches,
        })
    }

    struct FinishTextSearchParams<'a> {
        path: String,
        pattern: String,
        mode: FileSystemTextSearchOutputMode,
        started: Instant,
        request: &'a FileSystemSearchTextRequest,
        files: Vec<String>,
        entries: Vec<FileSystemSearchTextEntry>,
        num_matches: i64,
    }

    struct Limited<T> {
        items: Vec<T>,
        applied_limit: Option<i64>,
        applied_offset: Option<i64>,
        truncated: bool,
    }

    fn apply_head_limit<T: Clone>(
        items: &[T],
        head_limit: Option<i64>,
        offset: Option<i64>,
    ) -> Limited<T> {
        let offset = offset.unwrap_or(0);
        let applied_offset = (offset > 0).then_some(offset);
        if head_limit == Some(0) {
            let range = js_slice_range(items.len(), offset, items.len() as i64);
            return Limited {
                items: items[range].to_vec(),
                applied_limit: None,
                applied_offset,
                truncated: false,
            };
        }
        let effective = head_limit.unwrap_or(DEFAULT_GREP_HEAD_LIMIT);
        let range = js_slice_range(items.len(), offset, offset + effective);
        let truncated = items.len() as i64 - offset > effective;
        Limited {
            items: items[range].to_vec(),
            applied_limit: truncated.then_some(effective),
            applied_offset,
            truncated,
        }
    }

    fn finish_text_search_result(params: FinishTextSearchParams<'_>) -> FileSystemSearchTextResult {
        let duration_ms = params.started.elapsed().as_millis() as i64;
        if params.mode == FileSystemTextSearchOutputMode::FilesWithMatches {
            let limited = apply_head_limit(
                &params.files,
                params.request.head_limit,
                params.request.offset,
            );
            return FileSystemSearchTextResult {
                path: params.path,
                pattern: params.pattern,
                mode: params.mode,
                duration_ms,
                files: limited.items,
                entries: Vec::new(),
                num_matches: params.num_matches,
                truncated: limited.truncated,
                applied_limit: limited.applied_limit,
                applied_offset: limited.applied_offset,
            };
        }
        let limited = apply_head_limit(
            &params.entries,
            params.request.head_limit,
            params.request.offset,
        );
        FileSystemSearchTextResult {
            path: params.path,
            pattern: params.pattern,
            mode: params.mode,
            duration_ms,
            files: params.files,
            entries: limited.items,
            num_matches: params.num_matches,
            truncated: limited.truncated,
            applied_limit: limited.applied_limit,
            applied_offset: limited.applied_offset,
        }
    }

    fn sort_paths_by_mtime(paths: &[String]) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut with_stats: Vec<(String, f64)> = paths
            .iter()
            .filter(|path| seen.insert((*path).clone()))
            .map(|path| {
                let mtime = fs::metadata(path)
                    .map(|info| mtime_of(&info))
                    .unwrap_or(0.0);
                (path.clone(), mtime)
            })
            .collect();
        sort_by_mtime_then_path(&mut with_stats);
        with_stats.into_iter().map(|(path, _)| path).collect()
    }

    fn to_ripgrep_file_system_error(
        stderr: &str,
        path: &str,
        pattern: &str,
    ) -> FileSystemPortError {
        let trimmed = stderr.trim_matches(is_js_whitespace);
        let message = if trimmed.is_empty() {
            format!("ripgrep failed while searching {path}")
        } else {
            trimmed.to_string()
        };
        let normalized = message.to_lowercase();
        if normalized.contains("regex parse error")
            || normalized.contains("error parsing regex")
            || normalized.contains("unclosed")
        {
            return fs_error(
                FileSystemErrorCode::InvalidPattern,
                path,
                format!("Invalid grep regular expression: {pattern}"),
            );
        }
        if normalized.contains("permission denied") || normalized.contains("os error 13") {
            return fs_error(FileSystemErrorCode::PermissionDenied, path, message);
        }
        if normalized.contains("no such file") || normalized.contains("os error 2") {
            return fs_error(FileSystemErrorCode::NotFound, path, message);
        }
        fs_error(FileSystemErrorCode::IoError, path, message)
    }

    // ---- searchText: the JavaScript engine ----

    fn search_flags(request: &FileSystemSearchTextRequest, extra: &str) -> String {
        let mut flags = String::new();
        if request.ignore_case == Some(true) {
            flags.push('i');
        }
        flags.push_str(extra);
        flags
    }

    fn compile_search_regex(
        pattern: &str,
        request: &FileSystemSearchTextRequest,
        extra_flags: &str,
    ) -> Result<JsRegex, FileSystemPortError> {
        let multiline = if request.multiline == Some(true) && !extra_flags.contains('s') {
            "s"
        } else {
            ""
        };
        JsRegex::new(
            pattern,
            &search_flags(request, &format!("{multiline}{extra_flags}")),
        )
        .map_err(|_| {
            fs_error(
                FileSystemErrorCode::InvalidPattern,
                &request.path,
                format!("Invalid grep regular expression: {pattern}"),
            )
        })
    }

    pub(super) fn search_text_with_java_script(
        request: &FileSystemSearchTextRequest,
        cancel: &CancelToken,
    ) -> Result<FileSystemSearchTextResult, FileSystemPortError> {
        let path = resolve_absolute_request_path(&request.path)?;
        let pattern = trim_pattern(&request.pattern);
        let started = Instant::now();
        if pattern.is_empty() {
            return Err(fs_error(
                FileSystemErrorCode::InvalidPattern,
                &path,
                "Grep pattern must not be empty".to_string(),
            ));
        }
        throw_if_aborted(cancel, &path)?;
        let regex = compile_search_regex(&pattern, request, "")?;
        let global = compile_search_regex(&pattern, request, "g")?;
        let root_info = fs::metadata(&path).map_err(|error| to_file_system_error(&error, &path))?;
        let mode = request
            .output_mode
            .unwrap_or(FileSystemTextSearchOutputMode::FilesWithMatches);
        let candidates = collect_text_search_candidates(&path, &root_info, request, cancel)?;
        let mut search_request = request.clone();
        if mode != FileSystemTextSearchOutputMode::Content {
            search_request.only_matching = Some(false);
        }
        let mut content_entries = Vec::new();
        let mut count_entries = Vec::new();
        let mut matching_files: Vec<(String, f64)> = Vec::new();
        let mut num_matches = 0;
        for (candidate, mtime) in candidates {
            throw_if_aborted(cancel, &path)?;
            let bytes =
                fs::read(&candidate).map_err(|error| to_file_system_error(&error, &path))?;
            let content = String::from_utf8_lossy(&bytes).into_owned();
            if content.contains('\0') {
                continue;
            }
            let search = if request.multiline == Some(true) {
                search_multiline_content(&candidate, &content, &global, &search_request)
            } else {
                search_line_content(&candidate, &content, &regex, &global, &search_request)
            };
            if search.match_count == 0 {
                continue;
            }
            num_matches += search.match_count;
            matching_files.push((candidate.clone(), mtime));
            match mode {
                FileSystemTextSearchOutputMode::Content => content_entries.extend(search.entries),
                FileSystemTextSearchOutputMode::Count => {
                    count_entries.push(FileSystemSearchTextEntry {
                        path: candidate,
                        line_number: None,
                        text: None,
                        count: Some(search.match_count),
                        matched: None,
                    })
                }
                FileSystemTextSearchOutputMode::FilesWithMatches => {}
            }
        }
        sort_by_mtime_then_path(&mut matching_files);
        Ok(finish_text_search_result(FinishTextSearchParams {
            path,
            pattern,
            mode,
            started,
            request,
            files: matching_files.into_iter().map(|(file, _)| file).collect(),
            entries: if mode == FileSystemTextSearchOutputMode::Content {
                content_entries
            } else {
                count_entries
            },
            num_matches,
        }))
    }

    fn collect_text_search_candidates(
        path: &str,
        root_info: &fs::Metadata,
        request: &FileSystemSearchTextRequest,
        cancel: &CancelToken,
    ) -> Result<Vec<(String, f64)>, FileSystemPortError> {
        let root = if root_info.is_dir() {
            path.to_string()
        } else {
            dir_name(path)
        };
        let glob = request
            .glob
            .as_deref()
            .map(create_glob_matcher)
            .transpose()?;
        let accept = |file_path: &str| -> bool {
            let relative = to_posix_relative(&root, file_path);
            if let Some(glob) = &glob
                && !glob.matches(&relative, base_name(file_path))
            {
                return false;
            }
            request
                .type_
                .as_deref()
                .is_none_or(|type_| matches_file_type(file_path, type_))
        };
        let mut candidates = Vec::new();
        if root_info.is_file() {
            if accept(path) {
                candidates.push((path.to_string(), mtime_of(root_info)));
            }
            return Ok(candidates);
        }
        if !root_info.is_dir() {
            return Err(fs_error(
                FileSystemErrorCode::NotFile,
                path,
                format!("Grep search path must be a file or directory: {path}"),
            ));
        }
        walk_files(&root, &root, cancel, &mut |file_path, info| {
            if info.is_file() && accept(file_path) {
                candidates.push((file_path.to_string(), mtime_of(info)));
            }
        })?;
        candidates.sort_by(|left, right| compare_names(&left.0, &right.0));
        Ok(candidates)
    }

    struct TextSearchResult {
        match_count: i64,
        entries: Vec<FileSystemSearchTextEntry>,
    }

    #[derive(Clone, Copy)]
    struct LineRange {
        start: i64,
        end: i64,
    }

    struct OnlyMatchingMatches {
        match_count: i64,
        ranges: Vec<LineRange>,
        entries_by_line: BTreeMap<i64, Vec<FileSystemSearchTextEntry>>,
    }

    fn matched_entry(
        path: &str,
        line_number: Option<i64>,
        text: &str,
    ) -> FileSystemSearchTextEntry {
        FileSystemSearchTextEntry {
            path: path.to_string(),
            line_number,
            text: Some(text.to_string()),
            count: None,
            matched: Some(true),
        }
    }

    fn search_line_content(
        path: &str,
        content: &str,
        regex: &JsRegex,
        global: &JsRegex,
        request: &FileSystemSearchTextRequest,
    ) -> TextSearchResult {
        let lines = split_ripgrep_search_lines(content);
        if request.only_matching == Some(true) {
            let matches = collect_line_only_matching_matches(path, &lines, global);
            return create_only_matching_search_result(path, &lines, request, matches);
        }
        let matching: Vec<i64> = lines
            .iter()
            .enumerate()
            .filter(|(_, line)| regex.is_match(line))
            .map(|(index, _)| index as i64)
            .collect();
        let ranges: Vec<LineRange> = matching
            .iter()
            .map(|index| LineRange {
                start: *index,
                end: *index,
            })
            .collect();
        let matched: BTreeSet<i64> = matching.iter().copied().collect();
        let entries = create_context_line_indexes(lines.len() as i64, &ranges, request)
            .into_iter()
            .map(|index| FileSystemSearchTextEntry {
                path: path.to_string(),
                line_number: Some(index + 1),
                text: Some(lines.get(index as usize).cloned().unwrap_or_default()),
                count: None,
                matched: Some(matched.contains(&index)),
            })
            .collect();
        TextSearchResult {
            match_count: matching.len() as i64,
            entries,
        }
    }

    fn search_multiline_content(
        path: &str,
        content: &str,
        global: &JsRegex,
        request: &FileSystemSearchTextRequest,
    ) -> TextSearchResult {
        let lines = split_ripgrep_search_lines(content);
        if request.only_matching == Some(true) {
            let matches = collect_multiline_only_matching_matches(path, content, global);
            return create_only_matching_search_result(path, &lines, request, matches);
        }
        let mut entries = Vec::new();
        for found in global.find_iter(content) {
            let line_number = line_number_for_index(content, found.start());
            entries.push(matched_entry(
                path,
                Some(line_number),
                &first_line(found.as_str()),
            ));
        }
        TextSearchResult {
            match_count: entries.len() as i64,
            entries,
        }
    }

    fn collect_line_only_matching_matches(
        path: &str,
        lines: &[String],
        global: &JsRegex,
    ) -> OnlyMatchingMatches {
        let mut entries_by_line = BTreeMap::new();
        for (index, line) in lines.iter().enumerate() {
            let line_index = index as i64;
            let entries: Vec<FileSystemSearchTextEntry> = global
                .find_iter(line)
                .flat_map(|found| {
                    create_only_matching_entries(path, Some(line_index + 1), found.as_str())
                })
                .collect();
            if !entries.is_empty() {
                entries_by_line.insert(line_index, entries);
            }
        }
        OnlyMatchingMatches {
            match_count: entries_by_line.len() as i64,
            ranges: entries_by_line
                .keys()
                .map(|index| LineRange {
                    start: *index,
                    end: *index,
                })
                .collect(),
            entries_by_line,
        }
    }

    fn collect_multiline_only_matching_matches(
        path: &str,
        content: &str,
        global: &JsRegex,
    ) -> OnlyMatchingMatches {
        let mut matches = OnlyMatchingMatches {
            match_count: 0,
            ranges: Vec::new(),
            entries_by_line: BTreeMap::new(),
        };
        for found in global.find_iter(content) {
            let start_line = line_number_for_index(content, found.start());
            for entry in create_only_matching_entries(path, Some(start_line), found.as_str()) {
                let line_index = entry.line_number.unwrap_or(start_line) - 1;
                matches
                    .entries_by_line
                    .entry(line_index)
                    .or_default()
                    .push(entry);
            }
            let end_index = found.start().max(found.end().saturating_sub(1));
            matches.ranges.push(LineRange {
                start: start_line - 1,
                end: line_number_for_index(content, end_index) - 1,
            });
            matches.match_count += 1;
        }
        matches
    }

    fn create_only_matching_search_result(
        path: &str,
        lines: &[String],
        request: &FileSystemSearchTextRequest,
        matches: OnlyMatchingMatches,
    ) -> TextSearchResult {
        let matched_lines = create_matched_line_indexes(&matches.ranges);
        let entries = create_context_line_indexes(lines.len() as i64, &matches.ranges, request)
            .into_iter()
            .flat_map(|index| {
                if let Some(entries) = matches.entries_by_line.get(&index) {
                    return entries.clone();
                }
                if matched_lines.contains(&index) {
                    return Vec::new();
                }
                vec![FileSystemSearchTextEntry {
                    path: path.to_string(),
                    line_number: Some(index + 1),
                    text: Some(lines.get(index as usize).cloned().unwrap_or_default()),
                    count: None,
                    matched: Some(false),
                }]
            })
            .collect();
        TextSearchResult {
            match_count: matches.match_count,
            entries,
        }
    }

    fn create_context_line_indexes(
        line_count: i64,
        ranges: &[LineRange],
        request: &FileSystemSearchTextRequest,
    ) -> Vec<i64> {
        let context = request.context.unwrap_or(0);
        let before = request.before_context.unwrap_or(context);
        let after = request.after_context.unwrap_or(context);
        let mut indexes = BTreeSet::new();
        for range in ranges {
            let start = (range.start - before).max(0);
            let end = (line_count - 1).min(range.end + after);
            let mut index = start;
            while index <= end {
                indexes.insert(index);
                index += 1;
            }
        }
        indexes.into_iter().collect()
    }

    fn create_matched_line_indexes(ranges: &[LineRange]) -> BTreeSet<i64> {
        let mut indexes = BTreeSet::new();
        for range in ranges {
            for index in range.start..=range.end {
                indexes.insert(index);
            }
        }
        indexes
    }

    /// ripgrep ends output lines at LF or CRLF only; a lone CR is matched text. Blank lines
    /// inside a multi-line match get no entry, but a whole zero-length match keeps one.
    fn create_only_matching_entries(
        path: &str,
        line_number: Option<i64>,
        text: &str,
    ) -> Vec<FileSystemSearchTextEntry> {
        if text.is_empty() {
            return vec![matched_entry(path, line_number, "")];
        }
        split_crlf_lines(text)
            .into_iter()
            .enumerate()
            .filter(|(_, line)| !line.is_empty())
            .map(|(index, line)| {
                matched_entry(path, line_number.map(|number| number + index as i64), &line)
            })
            .collect()
    }

    /// `text.split(/\r?\n/)`.
    fn split_crlf_lines(text: &str) -> Vec<String> {
        let parts: Vec<&str> = text.split('\n').collect();
        let last = parts.len() - 1;
        parts
            .iter()
            .enumerate()
            .map(|(index, part)| {
                if index < last {
                    part.strip_suffix('\r').unwrap_or(part).to_string()
                } else {
                    (*part).to_string()
                }
            })
            .collect()
    }

    fn split_ripgrep_search_lines(content: &str) -> Vec<String> {
        if content.is_empty() {
            return Vec::new();
        }
        let trimmed = content
            .strip_suffix("\r\n")
            .or_else(|| content.strip_suffix('\n'))
            .unwrap_or(content);
        split_crlf_lines(trimmed)
    }

    fn first_line(value: &str) -> String {
        split_crlf_lines(value)
            .into_iter()
            .next()
            .unwrap_or_default()
    }

    fn line_number_for_index(content: &str, byte_index: usize) -> i64 {
        1 + content.as_bytes()[..byte_index.min(content.len())]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count() as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_paths_must_be_absolute_and_are_normalized() {
        assert_eq!(resolve_absolute_request_path("/a//b/../c").unwrap(), "/a/c");
        let error = resolve_absolute_request_path("rel").unwrap_err();
        assert_eq!(error.code, FileSystemErrorCode::InvalidPath);
        assert_eq!(
            error.message,
            "FileSystemPort requires an absolute path: rel"
        );
    }

    #[test]
    fn byte_counts_and_hashes_print_like_the_reference() {
        assert_eq!(format_byte_count(10), "10B");
        assert_eq!(format_byte_count(5 * 1024 * 1024), "5MB");
        assert_eq!(
            hash_buffer(b"abc"),
            "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    /// The rows of the sites `list` and `search` (every file with one time of change) in
    /// lanes/t23/locale_compare_probe.out: the original under node.
    #[test]
    fn the_order_of_names_equals_the_original() {
        let base = std::env::current_exe()
            .expect("the test executable path")
            .with_file_name(format!("fs-order-{}", std::process::id()));
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let adapter = NodeFileSystemAdapter::default();
        let (options, cancel) = (FileSystemOperationOptions::default(), CancelToken::new());
        let mut rows = 0;
        let mut wrong = Vec::new();
        for line in include_str!("../../../../lanes/t23/locale_compare_probe.out").lines() {
            let row: serde_json::Value = serde_json::from_str(line).expect("a row");
            let site = row["site"].as_str().unwrap_or("");
            if site != "list" && site != "search" {
                continue;
            }
            rows += 1;
            let root = base.join(row["case"].as_str().expect("a case"));
            fs::create_dir_all(&root).expect("mkdir");
            for name in row["names"].as_array().expect("names") {
                let file = fs::File::create(root.join(name.as_str().expect("a name")));
                file.expect("create").set_modified(time).expect("the time");
            }
            let path = root.to_string_lossy().into_owned();
            let answer: Vec<String> = if site == "list" {
                let request = FileSystemListDirectoryRequest { path, trace: None };
                let listed = adapter.list_directory(&request, &options, &cancel);
                let entries = listed.expect("a listing").entries;
                entries.into_iter().map(|entry| entry.name).collect()
            } else {
                let cut = path.len() + 1;
                let request = FileSystemSearchFilesRequest {
                    path,
                    pattern: "**".to_string(),
                    max_results: None,
                    offset: None,
                    trace: None,
                };
                let found = adapter.search_files(&request, &options, &cancel);
                let files = found.expect("the files").files;
                files.iter().map(|file| file[cut..].to_string()).collect()
            };
            let expected = row["out"].as_array().expect("out");
            assert_eq!(answer.len(), expected.len());
            if let Some(at) = (0..answer.len()).find(|at| expected[*at] != answer[*at]) {
                let (case, want) = (&row["case"], &expected[at]);
                wrong.push(format!(
                    "{site} {case} at {at}: {want}, not {:?}",
                    answer[at]
                ));
            }
        }
        assert_eq!(rows, 10);
        fs::remove_dir_all(&base).expect("remove the scratch directory");
        let first = &wrong[..wrong.len().min(5)];
        assert!(wrong.is_empty(), "{} rows differ: {first:?}", wrong.len());
    }
}
