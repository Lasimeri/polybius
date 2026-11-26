//! Port of `apps/zcode-cli/packages/contracts/src/tools/read-pdf.ts`: the PDF contract of the
//! Read tool (limits, page ranges and their validation).
//!
//! Differences from the TypeScript: `ReadErrorCode` (an `as const` object of numbers) is an enum
//! that crosses JSON as the number; an open-ended range (`"3-"`) has `last_page: None` where the
//! TypeScript uses `Number.POSITIVE_INFINITY`.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use zc_json::number::is_js_whitespace;

/// The largest PDF sent natively to the model.
pub const READ_PDF_NATIVE_MAX_INPUT_BYTES: usize = 20 * 1024 * 1024;
/// The largest PDF text is extracted from.
pub const READ_PDF_EXTRACT_MAX_INPUT_BYTES: usize = 100 * 1024 * 1024;
/// The most pages sent natively.
pub const READ_PDF_NATIVE_MAX_PAGES: usize = 10;
/// The most pages per request.
pub const READ_PDF_MAX_PAGES_PER_REQUEST: i64 = 20;
/// The timeout of reading the PDF info.
pub const READ_PDF_INFO_TIMEOUT_MS: u64 = 10_000;
/// The timeout of checking the PDF tools.
pub const READ_PDF_AVAILABILITY_TIMEOUT_MS: u64 = 5_000;
/// The timeout of rendering pages.
pub const READ_PDF_RENDER_TIMEOUT_MS: u64 = 120_000;
/// The description of the `pages` field.
pub const READ_PDF_PAGES_DESCRIPTION: &str = "Page range for PDF files (e.g., \"1-5\", \"3\", \"10-20\"). Only applicable to PDF files. Maximum 20 pages per request.";

/// The PDF error codes of Read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReadErrorCode {
    /// `PDF_INVALID_PAGES: 7`
    PdfInvalidPages,
    /// `PDF_PAGE_RANGE_TOO_LARGE: 8`
    PdfPageRangeTooLarge,
    /// `PDF_PAGES_IMAGES_UNSUPPORTED: 10`
    PdfPagesImagesUnsupported,
    /// `PDF_CONFIGURATION_ERROR: 11`
    PdfConfigurationError,
    /// `PDF_INVALID: 12`
    PdfInvalid,
    /// `PDF_TOO_LARGE: 13`
    PdfTooLarge,
    /// `PDF_TOO_MANY_PAGES: 14`
    PdfTooManyPages,
    /// `PDF_TIMEOUT: 15`
    PdfTimeout,
    /// `PDF_PASSWORD_PROTECTED: 16`
    PdfPasswordProtected,
    /// `PDF_PAGE_OUT_OF_RANGE: 17`
    PdfPageOutOfRange,
    /// `PDF_PERMISSION_DENIED: 18`
    PdfPermissionDenied,
    /// `PDF_IO_ERROR: 19`
    PdfIoError,
    /// `PDF_PROCESS_FAILED: 20`
    PdfProcessFailed,
}

impl ReadErrorCode {
    /// Every code with its key, in declaration order (the `ReadErrorCode` object).
    pub const ALL: [(&'static str, ReadErrorCode); 13] = [
        ("PDF_INVALID_PAGES", ReadErrorCode::PdfInvalidPages),
        (
            "PDF_PAGE_RANGE_TOO_LARGE",
            ReadErrorCode::PdfPageRangeTooLarge,
        ),
        (
            "PDF_PAGES_IMAGES_UNSUPPORTED",
            ReadErrorCode::PdfPagesImagesUnsupported,
        ),
        (
            "PDF_CONFIGURATION_ERROR",
            ReadErrorCode::PdfConfigurationError,
        ),
        ("PDF_INVALID", ReadErrorCode::PdfInvalid),
        ("PDF_TOO_LARGE", ReadErrorCode::PdfTooLarge),
        ("PDF_TOO_MANY_PAGES", ReadErrorCode::PdfTooManyPages),
        ("PDF_TIMEOUT", ReadErrorCode::PdfTimeout),
        (
            "PDF_PASSWORD_PROTECTED",
            ReadErrorCode::PdfPasswordProtected,
        ),
        ("PDF_PAGE_OUT_OF_RANGE", ReadErrorCode::PdfPageOutOfRange),
        ("PDF_PERMISSION_DENIED", ReadErrorCode::PdfPermissionDenied),
        ("PDF_IO_ERROR", ReadErrorCode::PdfIoError),
        ("PDF_PROCESS_FAILED", ReadErrorCode::PdfProcessFailed),
    ];

    /// The numeric code.
    pub fn code(self) -> i64 {
        match self {
            ReadErrorCode::PdfInvalidPages => 7,
            ReadErrorCode::PdfPageRangeTooLarge => 8,
            ReadErrorCode::PdfPagesImagesUnsupported => 10,
            ReadErrorCode::PdfConfigurationError => 11,
            ReadErrorCode::PdfInvalid => 12,
            ReadErrorCode::PdfTooLarge => 13,
            ReadErrorCode::PdfTooManyPages => 14,
            ReadErrorCode::PdfTimeout => 15,
            ReadErrorCode::PdfPasswordProtected => 16,
            ReadErrorCode::PdfPageOutOfRange => 17,
            ReadErrorCode::PdfPermissionDenied => 18,
            ReadErrorCode::PdfIoError => 19,
            ReadErrorCode::PdfProcessFailed => 20,
        }
    }

    /// The code of a number.
    pub fn from_i64(value: i64) -> Option<ReadErrorCode> {
        ReadErrorCode::ALL
            .iter()
            .map(|(_, code)| *code)
            .find(|code| code.code() == value)
    }
}

impl Serialize for ReadErrorCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(self.code())
    }
}

impl<'de> Deserialize<'de> for ReadErrorCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = i64::deserialize(deserializer)?;
        ReadErrorCode::from_i64(value)
            .ok_or_else(|| serde::de::Error::custom(format!("invalid read error code {value}")))
    }
}

/// A page range (1-indexed, inclusive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadPdfPageRange {
    /// The first page.
    pub first_page: i64,
    /// The last page; `None` for an open-ended range (`"3-"`).
    pub last_page: Option<i64>,
}

/// Why the `pages` parameter was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadPdfPagesValidationFailure {
    /// `PDF_INVALID_PAGES` or `PDF_PAGE_RANGE_TOO_LARGE`.
    pub error_code: ReadErrorCode,
    /// The message for the model.
    pub message: String,
}

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// `Number(digits)` for an ASCII digit string, when it is a safe integer.
fn safe_integer(digits: &str) -> Option<i64> {
    let value: f64 = digits.parse().ok()?;
    (value <= MAX_SAFE_INTEGER).then_some(value as i64)
}

/// Parses `"3"`, `"1-5"` or `"3-"`.
pub fn parse_read_pdf_page_range(value: &str) -> Option<ReadPdfPageRange> {
    let normalized = value.trim_matches(is_js_whitespace);
    let is_digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if let Some(first) = normalized.strip_suffix('-')
        && is_digits(first)
    {
        let first_page = safe_integer(first)?;
        return (first_page >= 1).then_some(ReadPdfPageRange {
            first_page,
            last_page: None,
        });
    }
    let (first, last) = match normalized.split_once('-') {
        Some((first, last)) => (first, last),
        None => (normalized, normalized),
    };
    if !is_digits(first) || !is_digits(last) {
        return None;
    }
    let first_page = safe_integer(first)?;
    let last_page = safe_integer(last)?;
    if first_page < 1 || last_page < first_page {
        return None;
    }
    Some(ReadPdfPageRange {
        first_page,
        last_page: Some(last_page),
    })
}

fn read_pdf_page_count(range: &ReadPdfPageRange) -> i64 {
    match range.last_page {
        None => READ_PDF_MAX_PAGES_PER_REQUEST + 1,
        Some(last_page) => last_page - range.first_page + 1,
    }
}

/// Why `pages` cannot be used for `file_path`, or `None` when it can (or does not apply).
pub fn get_read_pdf_pages_validation_failure(
    file_path: &str,
    pages: Option<&str>,
) -> Option<ReadPdfPagesValidationFailure> {
    let pages = pages?;
    if !file_path.to_lowercase().ends_with(".pdf") {
        return None;
    }
    let Some(range) = parse_read_pdf_page_range(pages) else {
        return Some(ReadPdfPagesValidationFailure {
            error_code: ReadErrorCode::PdfInvalidPages,
            message: format!(
                "Invalid pages parameter: \"{pages}\". Use formats like \"1-5\", \"3\", or \"10-20\". Pages are 1-indexed."
            ),
        });
    };
    if read_pdf_page_count(&range) > READ_PDF_MAX_PAGES_PER_REQUEST {
        return Some(ReadPdfPagesValidationFailure {
            error_code: ReadErrorCode::PdfPageRangeTooLarge,
            message: format!(
                "Page range \"{pages}\" exceeds maximum of {READ_PDF_MAX_PAGES_PER_REQUEST} pages per request. Please use a smaller range."
            ),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_ranges_parse_like_the_original() {
        let cases = [
            ("3", Some((3, Some(3)))),
            (" 1-5 ", Some((1, Some(5)))),
            ("3-", Some((3, None))),
            ("0", None),
            ("5-2", None),
            ("1-2-3", None),
            ("-3", None),
            ("a", None),
            ("", None),
        ];
        for (input, expected) in cases {
            assert_eq!(
                parse_read_pdf_page_range(input).map(|range| (range.first_page, range.last_page)),
                expected,
                "{input:?}"
            );
        }
    }

    #[test]
    fn validation_only_applies_to_pdf_files() {
        assert_eq!(
            get_read_pdf_pages_validation_failure("a.txt", Some("x")),
            None
        );
        assert_eq!(get_read_pdf_pages_validation_failure("a.PDF", None), None);
        let invalid =
            get_read_pdf_pages_validation_failure("a.PDF", Some("x")).expect("invalid pages");
        assert_eq!(invalid.error_code, ReadErrorCode::PdfInvalidPages);
        assert_eq!(
            invalid.message,
            "Invalid pages parameter: \"x\". Use formats like \"1-5\", \"3\", or \"10-20\". Pages are 1-indexed."
        );
        let too_large =
            get_read_pdf_pages_validation_failure("a.pdf", Some("3-")).expect("too large");
        assert_eq!(too_large.error_code, ReadErrorCode::PdfPageRangeTooLarge);
        assert_eq!(
            too_large.message,
            "Page range \"3-\" exceeds maximum of 20 pages per request. Please use a smaller range."
        );
        assert_eq!(
            get_read_pdf_pages_validation_failure("a.pdf", Some("1-20")),
            None
        );
    }
}
