//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/attachment-pdf.ts`: inline PDF data
//! URLs and the PDF magic bytes.
//!
//! `Buffer.from(payload, "base64")` is `zc_libs::codec::base64_decode_lenient` (the payload has
//! passed the strict check before, so both decoders agree).

use zc_json::number::is_js_whitespace;
use zc_libs::codec::base64_decode_lenient;

use super::attachment_data_url::{base64_payload_byte_length, is_strict_base64_payload};

/// `PDF_INPUT_MAX_BYTES`: 20 MiB.
pub const PDF_INPUT_MAX_BYTES: i64 = 20 * 1024 * 1024;

/// The result of [`parse_inline_pdf_data_url`] (`{ mediaType, sizeBytes, bytes }`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlinePdfDataUrl {
    /// Always `application/pdf`.
    pub media_type: &'static str,
    /// The decoded size.
    pub size_bytes: i64,
    /// The decoded bytes.
    pub bytes: Vec<u8>,
}

/// `parseInlinePdfDataUrl`: a `data:application/pdf;...;base64,` URL whose payload is strict
/// base64 and decodes to bytes that start like a PDF.
pub fn parse_inline_pdf_data_url(data_url: &str) -> Option<InlinePdfDataUrl> {
    let comma_index = data_url.find(',');
    let has_scheme = data_url
        .get(.."data:".len())
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("data:"));
    let comma_index = match comma_index {
        Some(index) if has_scheme => index,
        _ => return None,
    };
    let mut header_parts: Vec<&str> = data_url["data:".len()..comma_index].split(';').collect();
    let media_type = if header_parts.is_empty() {
        None
    } else {
        Some(
            header_parts
                .remove(0)
                .trim_matches(is_js_whitespace)
                .to_lowercase(),
        )
    };
    let payload = &data_url[comma_index + 1..];
    let base64_marker = header_parts
        .last()
        .map(|part| part.trim_matches(is_js_whitespace).to_lowercase());
    if media_type.as_deref() != Some("application/pdf")
        || base64_marker.as_deref() != Some("base64")
        || !is_strict_base64_payload(payload)
    {
        return None;
    }
    let bytes = base64_decode_lenient(payload);
    if !is_pdf_bytes(&bytes) {
        return None;
    }
    Some(InlinePdfDataUrl {
        media_type: "application/pdf",
        size_bytes: base64_payload_byte_length(payload),
        bytes,
    })
}

/// `isPdfBytes`: the bytes start with `%PDF-`.
pub fn is_pdf_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 5
        && bytes[0] == 0x25
        && bytes[1] == 0x50
        && bytes[2] == 0x44
        && bytes[3] == 0x46
        && bytes[4] == 0x2d
}

#[cfg(test)]
mod tests {
    use zc_libs::codec::hex_encode;

    use super::*;

    // Every expected value below is printed by the original: lanes/t6/batch1_probe.ts.

    #[test]
    fn inline_pdf_data_urls() {
        let valid = [
            "data:application/pdf;base64,JVBERi0xLjQ=",
            "data:application/pdf;name=a.pdf;base64,JVBERi0xLjQ=",
            "data:Application/PDF; BASE64 ,JVBERi0xLjQ=",
        ];
        for value in valid {
            let parsed = parse_inline_pdf_data_url(value).expect(value);
            assert_eq!(parsed.media_type, "application/pdf");
            assert_eq!(parsed.size_bytes, 8);
            assert_eq!(hex_encode(&parsed.bytes), "255044462d312e34");
        }
        let invalid = [
            "data:application/pdf,JVBERi0=",
            "data:application/pdf;base64,aGVsbG8=",
            "data:application/pdf;base64,JVBER",
            "data:image/png;base64,JVBERi0xLjQ=",
        ];
        for value in invalid {
            assert_eq!(parse_inline_pdf_data_url(value), None, "{value}");
        }
    }

    #[test]
    fn limit_and_magic() {
        assert_eq!(PDF_INPUT_MAX_BYTES, 20_971_520);
        assert!(is_pdf_bytes(b"%PDF-"));
        assert!(!is_pdf_bytes(b"%PDF"));
        assert!(!is_pdf_bytes(b"%PDX-1"));
    }
}
