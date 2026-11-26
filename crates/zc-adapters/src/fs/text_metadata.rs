//! Port of `apps/zcode-cli/packages/adapters/src/fs/text-metadata.ts`: text encoding detection,
//! decoding and encoding, and line ending handling for the file-system adapter.
//!
//! Node's `Buffer.toString` and `StringDecoder` become `zc_libs::encoding` (a BOM stays in the
//! text, as Node keeps it); `iconv-lite` for the legacy Chinese code pages is the same module.
//! Base64, base64url and hex "encodings" decode and encode through `zc_libs::codec`.

use zc_contracts::interfaces::file_system_port::{
    FileSystemErrorCode, FileSystemErrorDetails, FileSystemLineEndings, FileSystemPortError,
    FileSystemTextEncoding, create_file_system_error,
};
use zc_libs::codec;
use zc_libs::encoding::{Decoder, Encoding};

const UTF8_BOM: [u8; 3] = [0xef, 0xbb, 0xbf];
const UTF16LE_BOM: [u8; 2] = [0xff, 0xfe];
const LEGACY_CHINESE_ENCODINGS: [FileSystemTextEncoding; 3] = [
    FileSystemTextEncoding::Gb2312,
    FileSystemTextEncoding::Gbk,
    FileSystemTextEncoding::Gb18030,
];
const BINARY_CONTROL_BYTE_THRESHOLD: f64 = 0.3;
const MAX_DETECTION_TRAILING_DROP_BYTES: usize = 3;
const MAX_UTF8_SEQUENCE_BYTES: usize = 4;

/// Decoded text and the encoding it was decoded with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedTextBuffer {
    /// The text.
    pub content: String,
    /// The encoding.
    pub encoding: FileSystemTextEncoding,
}

/// Detects the encoding of a file's bytes: a UTF-8 or UTF-16LE BOM, else binary content is
/// refused, else strict UTF-8, else the legacy Chinese code pages that round-trip.
pub fn detect_text_encoding(
    buffer: &[u8],
    path: Option<&str>,
) -> Result<FileSystemTextEncoding, FileSystemPortError> {
    if buffer.len() >= 3 && buffer.starts_with(&UTF8_BOM) {
        return Ok(FileSystemTextEncoding::Utf8);
    }
    if buffer.len() >= 2 && buffer.starts_with(&UTF16LE_BOM) {
        return Ok(FileSystemTextEncoding::Utf16le);
    }
    if looks_like_binary(buffer) {
        return Err(create_unsupported_text_encoding_error(path));
    }
    if std::str::from_utf8(buffer).is_ok() {
        return Ok(FileSystemTextEncoding::Utf8);
    }
    for encoding in LEGACY_CHINESE_ENCODINGS {
        if round_trips_with_optional_trailing_drop(buffer, encoding) {
            return Ok(encoding);
        }
    }
    Err(create_unsupported_text_encoding_error(path))
}

/// Decodes `buffer` with `encoding`, or with the detected one.
pub fn decode_text_buffer(
    buffer: &[u8],
    encoding: Option<FileSystemTextEncoding>,
    path: Option<&str>,
) -> Result<DecodedTextBuffer, FileSystemPortError> {
    let encoding = match encoding {
        Some(encoding) => encoding,
        None => detect_text_encoding(buffer, path)?,
    };
    Ok(DecodedTextBuffer {
        content: decode_buffer_with_encoding(buffer, encoding),
        encoding,
    })
}

/// Encodes text for writing (UTF-8 by default); a legacy Chinese code page must round-trip.
pub fn encode_text_content(
    content: &str,
    encoding: Option<FileSystemTextEncoding>,
    path: Option<&str>,
) -> Result<Vec<u8>, FileSystemPortError> {
    let encoding = encoding.unwrap_or(FileSystemTextEncoding::Utf8);
    if let Some(legacy) = legacy_encoding(encoding) {
        let encoded = legacy.encode(content);
        if legacy.decode(&encoded) != content {
            return Err(create_file_system_error(FileSystemErrorDetails {
                code: FileSystemErrorCode::Unsupported,
                path: path.map(str::to_string),
                message: format!(
                    "Content cannot be encoded as {}{}",
                    legacy.name(),
                    path.map_or_else(String::new, |path| format!(": {path}"))
                ),
                cause: None,
            }));
        }
        return Ok(encoded);
    }
    Ok(match encoding {
        FileSystemTextEncoding::Base64 => codec::base64_decode_lenient(content),
        FileSystemTextEncoding::Base64url => codec::base64_decode_lenient(content),
        FileSystemTextEncoding::Hex => codec::hex_decode_lenient(content),
        other => node_encoding(other).encode(content),
    })
}

/// An incremental decoder (`StringDecoder` or an iconv decoder).
pub struct StreamingTextDecoder {
    decoder: Decoder,
}

impl StreamingTextDecoder {
    /// Decodes a chunk; an incomplete trailing sequence waits for the next chunk.
    pub fn write(&mut self, buffer: &[u8]) -> String {
        self.decoder.write(buffer)
    }

    /// Flushes what is left.
    pub fn end(&mut self) -> String {
        self.decoder.end()
    }
}

/// An incremental decoder for `encoding`.
pub fn create_streaming_text_decoder(encoding: FileSystemTextEncoding) -> StreamingTextDecoder {
    let decoder = match legacy_encoding(encoding) {
        Some(legacy) => legacy.decoder(),
        None => node_encoding(encoding).decoder().keep_bom(),
    };
    StreamingTextDecoder { decoder }
}

/// True for real text encodings (not base64, base64url or hex).
pub fn should_normalize_line_endings(encoding: FileSystemTextEncoding) -> bool {
    !matches!(
        encoding,
        FileSystemTextEncoding::Base64
            | FileSystemTextEncoding::Base64url
            | FileSystemTextEncoding::Hex
    )
}

fn decode_buffer_with_encoding(buffer: &[u8], encoding: FileSystemTextEncoding) -> String {
    if let Some(legacy) = legacy_encoding(encoding) {
        return legacy.decode(buffer);
    }
    match encoding {
        FileSystemTextEncoding::Base64 => codec::base64_encode(buffer),
        FileSystemTextEncoding::Base64url => codec::base64url_encode(buffer),
        FileSystemTextEncoding::Hex => codec::hex_encode(buffer),
        other => node_encoding(other).decode_with(buffer, false),
    }
}

fn legacy_encoding(encoding: FileSystemTextEncoding) -> Option<Encoding> {
    match encoding {
        FileSystemTextEncoding::Gb2312 => Some(Encoding::Gb2312),
        FileSystemTextEncoding::Gbk => Some(Encoding::Gbk),
        FileSystemTextEncoding::Gb18030 => Some(Encoding::Gb18030),
        _ => None,
    }
}

/// The Node buffer encoding of a name (the byte-to-text encodings only).
fn node_encoding(encoding: FileSystemTextEncoding) -> Encoding {
    match encoding {
        FileSystemTextEncoding::Ascii => Encoding::Ascii,
        FileSystemTextEncoding::Utf16le
        | FileSystemTextEncoding::Utf16leDash
        | FileSystemTextEncoding::Ucs2
        | FileSystemTextEncoding::Ucs2Dash => Encoding::Utf16Le,
        FileSystemTextEncoding::Latin1 | FileSystemTextEncoding::Binary => Encoding::Latin1,
        _ => Encoding::Utf8,
    }
}

fn round_trips_with_optional_trailing_drop(
    buffer: &[u8],
    encoding: FileSystemTextEncoding,
) -> bool {
    let Some(legacy) = legacy_encoding(encoding) else {
        return false;
    };
    if buffer.is_empty() {
        return true;
    }
    for drop in 0..=MAX_DETECTION_TRAILING_DROP_BYTES.min(buffer.len()) {
        let candidate = &buffer[..buffer.len() - drop];
        if candidate.is_empty() {
            continue;
        }
        let decoded = legacy.decode(candidate);
        if legacy.encode(&decoded) == candidate {
            return true;
        }
    }
    false
}

/// The bytes missing from the UTF-8 sequence that starts near the end of `buffer` (a sample cut
/// in the middle of a character is completed by this many bytes; the result still has to be
/// validated strictly).
pub fn get_utf8_completion_bytes(buffer: &[u8]) -> usize {
    if buffer.is_empty() {
        return 0;
    }
    let mut start = buffer.len() - 1;
    let earliest = buffer.len().saturating_sub(MAX_UTF8_SEQUENCE_BYTES);
    while start > earliest && buffer[start] & 0xc0 == 0x80 {
        start -= 1;
    }
    let lead = buffer[start];
    let sequence_bytes: usize = match lead {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => 0,
    };
    sequence_bytes.saturating_sub(buffer.len() - start)
}

fn looks_like_binary(buffer: &[u8]) -> bool {
    if buffer.is_empty() {
        return false;
    }
    let mut control_bytes = 0usize;
    for &byte in buffer {
        if byte == 0 {
            return true;
        }
        if byte < 0x09 || (byte > 0x0d && byte < 0x20) {
            control_bytes += 1;
        }
    }
    control_bytes as f64 / buffer.len() as f64 > BINARY_CONTROL_BYTE_THRESHOLD
}

fn create_unsupported_text_encoding_error(path: Option<&str>) -> FileSystemPortError {
    create_file_system_error(FileSystemErrorDetails {
        code: FileSystemErrorCode::Unsupported,
        path: path.map(str::to_string),
        message: format!(
            "Unsupported or binary text encoding{}",
            path.map_or_else(String::new, |path| format!(": {path}"))
        ),
        cause: None,
    })
}

/// `CRLF` when more line breaks are CRLF than LF, else `LF`.
pub fn detect_line_endings(content: &str) -> FileSystemLineEndings {
    let bytes = content.as_bytes();
    let (mut crlf, mut lf) = (0usize, 0usize);
    for (index, &byte) in bytes.iter().enumerate() {
        if byte != b'\n' {
            continue;
        }
        if index > 0 && bytes[index - 1] == b'\r' {
            crlf += 1;
        } else {
            lf += 1;
        }
    }
    if crlf > lf {
        FileSystemLineEndings::Crlf
    } else {
        FileSystemLineEndings::Lf
    }
}

/// Every CRLF as LF.
pub fn normalize_line_endings(content: &str) -> String {
    content.replace("\r\n", "\n")
}

/// The text with the requested line endings (unchanged when none is requested).
pub fn apply_requested_line_endings(
    content: &str,
    line_endings: Option<FileSystemLineEndings>,
) -> String {
    match line_endings {
        None => content.to_string(),
        Some(FileSystemLineEndings::Lf) => normalize_line_endings(content),
        Some(FileSystemLineEndings::Crlf) => normalize_line_endings(content).replace('\n', "\r\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodings_are_detected_from_boms_utf8_and_binary_bytes() {
        assert_eq!(
            detect_text_encoding(b"\xef\xbb\xbfhi", None).unwrap(),
            FileSystemTextEncoding::Utf8
        );
        assert_eq!(
            detect_text_encoding(b"\xff\xfeh\0", None).unwrap(),
            FileSystemTextEncoding::Utf16le
        );
        assert_eq!(
            detect_text_encoding("caf\u{e9}".as_bytes(), None).unwrap(),
            FileSystemTextEncoding::Utf8
        );
        let binary = detect_text_encoding(b"a\0b", Some("/x.bin")).unwrap_err();
        assert_eq!(
            binary.message,
            "Unsupported or binary text encoding: /x.bin"
        );
        // GBK for "中文".
        assert_eq!(
            detect_text_encoding(b"\xd6\xd0\xce\xc4", None).unwrap(),
            FileSystemTextEncoding::Gb2312
        );
    }

    #[test]
    fn a_utf8_bom_stays_in_the_text_as_node_keeps_it() {
        let decoded = decode_text_buffer(b"\xef\xbb\xbfhi", None, None).unwrap();
        assert_eq!(decoded.content, "\u{feff}hi");
    }

    #[test]
    fn line_endings_are_counted_normalized_and_applied() {
        assert_eq!(
            detect_line_endings("a\r\nb\r\nc\n"),
            FileSystemLineEndings::Crlf
        );
        assert_eq!(detect_line_endings("a\nb\r\n"), FileSystemLineEndings::Lf);
        assert_eq!(normalize_line_endings("a\r\nb"), "a\nb");
        assert_eq!(
            apply_requested_line_endings("a\nb\r\n", Some(FileSystemLineEndings::Crlf)),
            "a\r\nb\r\n"
        );
        assert_eq!(get_utf8_completion_bytes(&[b'a', 0xe4, 0xb8]), 1);
        assert_eq!(get_utf8_completion_bytes(b"abc"), 0);
    }
}
