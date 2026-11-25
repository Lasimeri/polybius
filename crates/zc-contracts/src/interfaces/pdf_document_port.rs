//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/pdf-document.port.ts`: page counting
//! and page rendering of PDF documents.
//!
//! The port's methods fail with [`PdfDocumentPortError`] (the error class the TypeScript
//! implementations reject with), whose code includes `cancelled`.

use std::fmt;

use serde::{Deserialize, Serialize};
use zc_rt::{CancelReason, CancelToken};

use crate::tracing::tracer::TraceContext;

/// What [`PdfDocumentPort::get_page_count`] counts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfDocumentPageCountRequest {
    pub file_path: String,
    pub trace: TraceContext,
}

/// What [`PdfDocumentPort::render_pages`] renders (extends [`PdfDocumentPageCountRequest`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfDocumentRenderPagesRequest {
    pub file_path: String,
    pub trace: TraceContext,
    pub first_page: i64,
    pub last_page: i64,
}

/// The `mediaType: "image/jpeg"` of a rendered page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PdfDocumentRenderedPageMediaType {
    /// `"image/jpeg"`
    #[default]
    #[serde(rename = "image/jpeg")]
    ImageJpeg,
}

/// One rendered page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfDocumentRenderedPage {
    pub data: Vec<u8>,
    pub media_type: PdfDocumentRenderedPageMediaType,
    pub page_number: i64,
}

/// Why a PDF operation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PdfDocumentErrorCode {
    /// `"cancelled"`
    #[serde(rename = "cancelled")]
    Cancelled,
    /// `"corrupted"`
    #[serde(rename = "corrupted")]
    Corrupted,
    /// `"io_error"`
    #[serde(rename = "io_error")]
    IoError,
    /// `"page_out_of_range"`
    #[serde(rename = "page_out_of_range")]
    PageOutOfRange,
    /// `"password_protected"`
    #[serde(rename = "password_protected")]
    PasswordProtected,
    /// `"permission_denied"`
    #[serde(rename = "permission_denied")]
    PermissionDenied,
    /// `"process_failed"`
    #[serde(rename = "process_failed")]
    ProcessFailed,
    /// `"timeout"`
    #[serde(rename = "timeout")]
    Timeout,
    /// `"unavailable"`
    #[serde(rename = "unavailable")]
    Unavailable,
}

/// `class PdfDocumentPortError extends Error` (`name` is `PdfDocumentPortError`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PdfDocumentPortError {
    pub code: PdfDocumentErrorCode,
    pub message: String,
}

impl PdfDocumentPortError {
    /// The error class name.
    pub const NAME: &'static str = "PdfDocumentPortError";

    pub fn new(code: PdfDocumentErrorCode, message: impl Into<String>) -> PdfDocumentPortError {
        PdfDocumentPortError {
            code,
            message: message.into(),
        }
    }
}

impl fmt::Display for PdfDocumentPortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PdfDocumentPortError {}

impl From<CancelReason> for PdfDocumentPortError {
    fn from(reason: CancelReason) -> Self {
        PdfDocumentPortError::new(PdfDocumentErrorCode::Cancelled, reason.to_string())
    }
}

/// The PDF document boundary.
pub trait PdfDocumentPort: Send + Sync {
    /// The number of pages, `None` when it cannot be told.
    fn get_page_count(
        &self,
        request: &PdfDocumentPageCountRequest,
        cancel: &CancelToken,
    ) -> Result<Option<i64>, PdfDocumentPortError>;

    /// Renders the pages from `first_page` to `last_page` as JPEG images.
    fn render_pages(
        &self,
        request: &PdfDocumentRenderPagesRequest,
        cancel: &CancelToken,
    ) -> Result<Vec<PdfDocumentRenderedPage>, PdfDocumentPortError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_error_carries_code_and_message() {
        let error = PdfDocumentPortError::new(PdfDocumentErrorCode::PasswordProtected, "locked");
        assert_eq!(error.to_string(), "locked");
        assert_eq!(
            serde_json::to_value(error.code).expect("serializes"),
            serde_json::json!("password_protected")
        );
        assert_eq!(PdfDocumentPortError::NAME, "PdfDocumentPortError");
    }
}
