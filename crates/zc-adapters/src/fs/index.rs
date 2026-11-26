//! Port of `apps/zcode-cli/packages/adapters/src/fs/index.ts`: the Node file-system adapter
//! (`NodeFileSystemAdapter`), the `FileSystemPort` on the local disk.
//!
//! Ported: directory creation, stat, text reads (whole and range), binary reads, text writes
//! (atomic through a temporary file with `O_NOFOLLOW`, the mode of the replaced file kept, a
//! symbolic link refused; an expected revision checked first), file removal and directory
//! listings, with the error mapping of `toFileSystemError`.
//!
//! Not ported yet (lanes/t1/STATUS.md): `searchFiles` and `searchText` (glob walk, the bundled
//! ripgrep worker and the JavaScript text search, about 1,400 TypeScript lines). They answer with
//! an `unsupported` file-system error until the Glob and Grep tools are ported. The storage fault
//! injection hook of the TypeScript is a test seam of the storage lane and is not carried.
//! `localeCompare` of the listing is the ICU root order approximation used elsewhere in the port.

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
        entries.sort_by(|left, right| locale_compare(&left.name, &right.name));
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
        _cancel: &CancelToken,
    ) -> Result<FileSystemSearchFilesResult, FileSystemPortError> {
        Err(fs_error(
            FileSystemErrorCode::Unsupported,
            &request.path,
            "File search is not available in this build".to_string(),
        ))
    }

    fn search_text(
        &self,
        request: &FileSystemSearchTextRequest,
        _options: &FileSystemOperationOptions,
        _cancel: &CancelToken,
    ) -> Result<FileSystemSearchTextResult, FileSystemPortError> {
        Err(fs_error(
            FileSystemErrorCode::Unsupported,
            &request.path,
            "Text search is not available in this build".to_string(),
        ))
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

fn locale_compare(left: &str, right: &str) -> Ordering {
    let rank = |c: char| -> (u8, char) {
        if c.is_ascii_digit() {
            (1, c)
        } else if c.is_ascii_alphabetic() {
            (2, c.to_ascii_lowercase())
        } else if c.is_ascii() {
            (0, c)
        } else {
            (3, c)
        }
    };
    left.chars()
        .map(rank)
        .cmp(right.chars().map(rank))
        .then_with(|| {
            left.chars()
                .map(|c| c.is_ascii_uppercase())
                .cmp(right.chars().map(|c| c.is_ascii_uppercase()))
        })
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
        assert_eq!(locale_compare("b.txt", "A.txt"), Ordering::Greater);
    }
}
