//! Port of `apps/zcode-cli/packages/adapters/src/fs/text-range-reader.ts`: reading a line range of
//! a text file. Files up to 10 MiB are read whole; larger ones stream, keeping only the selected
//! lines.
//!
//! Line counting follows the TypeScript: the text (CRLF normalized) is split on `\n`, so a file
//! that ends with a newline has an empty last line; an empty file has no lines. The cancel token
//! is checked before the read and between streamed chunks.

use std::fs::{self, File, Metadata};
use std::io::Read;

use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemErrorDetails, FileSystemLineEndings, FileSystemPortError,
    FileSystemReadTextRangeRequest, FileSystemReadTextRangeResult, FileSystemRevision,
    FileSystemTextEncoding, create_file_system_error,
};
use zc_rt::CancelToken;

use crate::fs::text_metadata::{
    create_streaming_text_decoder, decode_text_buffer, detect_line_endings, detect_text_encoding,
    get_utf8_completion_bytes, normalize_line_endings, should_normalize_line_endings,
};

const FAST_PATH_MAX_BYTES: u64 = 10 * 1024 * 1024;
const ENCODING_SAMPLE_BYTES: usize = 4096;
const STREAM_CHUNK_BYTES: usize = 64 * 1024;

/// Reads the requested range of a regular file whose metadata is `info`.
pub fn read_text_file_range_from_node(
    request: &FileSystemReadTextRangeRequest,
    info: &Metadata,
    cancel: &CancelToken,
) -> Result<FileSystemReadTextRangeResult, FileSystemPortError> {
    throw_if_aborted(cancel, &request.path)?;
    assert_within_max_bytes(&request.path, info.len(), request.max_bytes)?;
    if info.len() <= FAST_PATH_MAX_BYTES {
        read_range_fast(request, info, cancel)
    } else {
        read_range_streaming(request, info, cancel)
    }
}

fn assert_within_max_bytes(
    path: &str,
    size_bytes: u64,
    max_bytes: Option<i64>,
) -> Result<(), FileSystemPortError> {
    let Some(max_bytes) = max_bytes else {
        return Ok(());
    };
    if size_bytes <= max_bytes.max(0) as u64 {
        return Ok(());
    }
    Err(create_file_system_error(FileSystemErrorDetails {
        code: FileSystemErrorCode::TooLarge,
        path: Some(path.to_string()),
        message: format!(
            "File content ({}) exceeds maximum allowed size ({}). Use offset and limit parameters to read specific portions of the file, or search for specific content instead of reading the whole file.",
            format_file_size(size_bytes as f64),
            format_file_size(max_bytes as f64)
        ),
        cause: None,
    }))
}

fn read_range_fast(
    request: &FileSystemReadTextRangeRequest,
    info: &Metadata,
    cancel: &CancelToken,
) -> Result<FileSystemReadTextRangeResult, FileSystemPortError> {
    throw_if_aborted(cancel, &request.path)?;
    let buffer = fs::read(&request.path).map_err(|error| io_error(&error, &request.path))?;
    throw_if_aborted(cancel, &request.path)?;
    let decoded = decode_text_buffer(&buffer, request.encoding, Some(&request.path))?;
    let is_text = should_normalize_line_endings(decoded.encoding);
    let normalized = if is_text {
        normalize_line_endings(&decoded.content)
    } else {
        decoded.content.clone()
    };
    let lines: Vec<&str> = if normalized.is_empty() {
        Vec::new()
    } else {
        normalized.split('\n').collect()
    };
    let offset_line = normalize_offset_line(request.offset_line);
    let selected = select_lines(&lines, offset_line, request.limit_lines);
    Ok(FileSystemReadTextRangeResult {
        path: request.path.clone(),
        content: selected.join("\n"),
        encoding: decoded.encoding,
        line_endings: is_text.then(|| detect_line_endings(&decoded.content)),
        bytes_read: buffer.len() as i64,
        size_bytes: info.len() as i64,
        truncated: false,
        start_line: offset_line as i64 + 1,
        line_count: selected.len() as i64,
        total_lines: lines.len() as i64,
        revision: Some(revision(info)),
    })
}

fn read_range_streaming(
    request: &FileSystemReadTextRangeRequest,
    info: &Metadata,
    cancel: &CancelToken,
) -> Result<FileSystemReadTextRangeResult, FileSystemPortError> {
    let encoding = match request.encoding {
        Some(encoding) => encoding,
        None => detect_encoding_from_head(&request.path, cancel)?,
    };
    let mut decoder = create_streaming_text_decoder(encoding);
    let offset_line = normalize_offset_line(request.offset_line);
    let limit_lines = normalize_limit_lines(request.limit_lines);
    let mut selected: Vec<String> = Vec::new();
    let mut carry = String::new();
    let mut line_index = 0usize;
    let mut bytes_read = 0usize;
    let (mut crlf_count, mut lf_count) = (0usize, 0usize);
    let mut saw_any_bytes = false;
    let mut file = File::open(&request.path).map_err(|error| io_error(&error, &request.path))?;
    let mut chunk = vec![0u8; STREAM_CHUNK_BYTES];
    loop {
        throw_if_aborted(cancel, &request.path)?;
        let read = file
            .read(&mut chunk)
            .map_err(|error| io_error(&error, &request.path))?;
        if read == 0 {
            break;
        }
        saw_any_bytes = true;
        bytes_read += read;
        let text = decoder.write(&chunk[..read]);
        let joined = format!("{carry}{text}");
        let mut parts: Vec<&str> = joined.split('\n').collect();
        carry = parts.pop().unwrap_or_default().to_string();
        for part in parts {
            if part.ends_with('\r') {
                crlf_count += 1;
            } else {
                lf_count += 1;
            }
            if should_select_line(line_index, offset_line, limit_lines, selected.len()) {
                selected.push(normalize_completed_line(part).to_string());
            }
            line_index += 1;
        }
    }
    carry.push_str(&decoder.end());
    if saw_any_bytes {
        if should_select_line(line_index, offset_line, limit_lines, selected.len()) {
            selected.push(normalize_completed_line(&carry).to_string());
        }
        line_index += 1;
    }
    Ok(FileSystemReadTextRangeResult {
        path: request.path.clone(),
        content: selected.join("\n"),
        encoding,
        line_endings: Some(if crlf_count > lf_count {
            FileSystemLineEndings::Crlf
        } else {
            FileSystemLineEndings::Lf
        }),
        bytes_read: bytes_read as i64,
        size_bytes: info.len() as i64,
        truncated: false,
        start_line: offset_line as i64 + 1,
        line_count: selected.len() as i64,
        total_lines: line_index as i64,
        revision: Some(revision(info)),
    })
}

fn detect_encoding_from_head(
    path: &str,
    cancel: &CancelToken,
) -> Result<FileSystemTextEncoding, FileSystemPortError> {
    throw_if_aborted(cancel, path)?;
    let mut file = File::open(path).map_err(|error| io_error(&error, path))?;
    let mut sample = vec![0u8; ENCODING_SAMPLE_BYTES];
    let mut total = 0usize;
    while total < sample.len() {
        throw_if_aborted(cancel, path)?;
        let read = file
            .read(&mut sample[total..])
            .map_err(|error| io_error(&error, path))?;
        if read == 0 {
            break;
        }
        total += read;
        if total == ENCODING_SAMPLE_BYTES {
            // The sample may end inside a UTF-8 character; complete only the current candidate
            // (a fixed larger sample would cut the next character instead).
            let missing = get_utf8_completion_bytes(&sample);
            if missing > 0 {
                sample.resize(sample.len() + missing, 0);
            }
        }
    }
    throw_if_aborted(cancel, path)?;
    detect_text_encoding(&sample[..total], Some(path))
}

fn normalize_offset_line(offset_line: Option<i64>) -> usize {
    offset_line.unwrap_or(0).max(0) as usize
}

fn normalize_limit_lines(limit_lines: Option<i64>) -> Option<usize> {
    limit_lines.map(|limit| limit.max(0) as usize)
}

fn select_lines<'a>(
    lines: &[&'a str],
    offset_line: usize,
    limit_lines: Option<i64>,
) -> Vec<&'a str> {
    let start = offset_line.min(lines.len());
    let end = match normalize_limit_lines(limit_lines) {
        Some(limit) => (offset_line.saturating_add(limit)).min(lines.len()),
        None => lines.len(),
    };
    lines[start..end.max(start)].to_vec()
}

fn should_select_line(
    line_index: usize,
    offset_line: usize,
    limit_lines: Option<usize>,
    selected_count: usize,
) -> bool {
    line_index >= offset_line && limit_lines.is_none_or(|limit| selected_count < limit)
}

fn normalize_completed_line(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}

/// The modification time of `info` in milliseconds, as Node's `mtimeMs` (fractional).
pub fn mtime_ms(info: &Metadata) -> f64 {
    use std::os::unix::fs::MetadataExt;
    info.mtime() as f64 * 1000.0 + info.mtime_nsec() as f64 / 1_000_000.0
}

/// `mtime:<whole ms>:size:<bytes>`.
pub fn revision_id(mtime_ms: f64, size_bytes: u64) -> String {
    format!("mtime:{}:size:{size_bytes}", mtime_ms.trunc() as i64)
}

fn revision(info: &Metadata) -> FileSystemRevision {
    let mtime = mtime_ms(info);
    FileSystemRevision {
        id: revision_id(mtime, info.len()),
        mtime_ms: Some(mtime),
        size_bytes: Some(info.len() as i64),
        hash: None,
    }
}

fn format_file_size(bytes: f64) -> String {
    if bytes < 1024.0 {
        return format!("{}B", zc_json::number::to_js_string(bytes));
    }
    if bytes < 1024.0 * 1024.0 {
        return format!("{}KB", format_unit(bytes / 1024.0));
    }
    format!("{}MB", format_unit(bytes / (1024.0 * 1024.0)))
}

fn format_unit(value: f64) -> String {
    if value.fract() == 0.0 {
        zc_json::number::to_js_string(value)
    } else {
        let fixed = zc_json::number::to_fixed(value, 1);
        fixed
            .strip_suffix(".0")
            .map_or(fixed.clone(), str::to_string)
    }
}

fn throw_if_aborted(cancel: &CancelToken, path: &str) -> Result<(), FileSystemPortError> {
    if !cancel.is_cancelled() {
        return Ok(());
    }
    Err(create_file_system_error(FileSystemErrorDetails {
        code: FileSystemErrorCode::Cancelled,
        path: Some(path.to_string()),
        message: format!("File system operation was cancelled: {path}"),
        cause: None,
    }))
}

fn io_error(error: &std::io::Error, path: &str) -> FileSystemPortError {
    crate::fs::index::to_file_system_error(error, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_selected_by_offset_and_limit() {
        let lines = ["a", "b", "c", ""];
        assert_eq!(select_lines(&lines, 0, None), ["a", "b", "c", ""]);
        assert_eq!(select_lines(&lines, 1, Some(2)), ["b", "c"]);
        assert!(select_lines(&lines, 9, Some(2)).is_empty());
        assert!(should_select_line(3, 2, None, 0));
        assert!(!should_select_line(1, 2, None, 0));
        assert!(!should_select_line(5, 2, Some(1), 1));
    }

    #[test]
    fn sizes_print_like_the_reference() {
        assert_eq!(format_file_size(512.0), "512B");
        assert_eq!(format_file_size(262_144.0), "256KB");
        assert_eq!(format_file_size(300_000.0), "293KB");
        assert_eq!(format_file_size(1_572_864.0), "1.5MB");
        assert_eq!(
            revision_id(1714000000123.9, 3),
            "mtime:1714000000123:size:3"
        );
    }
}
