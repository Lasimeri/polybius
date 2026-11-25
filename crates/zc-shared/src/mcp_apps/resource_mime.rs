//! Port of `packages/shared/src/mcp-apps/resourceMime.ts`: the size limit and the mimeType
//! allowlist of page-initiated `resources/read` (`mcp/uiReadResource`).
//!
//! Differences from the TypeScript:
//! - The allowlist is a constant slice of string slices.
//! - `trim` and `toLowerCase` of the JavaScript string are the JavaScript trim set (which holds
//!   U+FEFF and not U+0085) and the Unicode lower-casing of `str::to_lowercase`.

use zc_json::number::is_js_whitespace;

/// The upper bound on the total size of one result of a page-initiated `resources/read`
/// (`mcp/uiReadResource`), and (below) the mimeType allowlist. An allowlist entry that ends in
/// `/` is a prefix match (such as `text/`); any other entry is an exact match (parameters and
/// case are ignored).
pub const MCP_APPS_UI_READ_RESOURCE_MAX_BYTES: usize = 8 * 1024 * 1024;

/// The allowed mimeTypes. The original list missed common resources such as PDF, so a plugin
/// that had completed the handshake could not read its files; the list is extended with
/// explicit MIME types and the rule that rejects unknown types is kept.
pub const MCP_APPS_UI_READ_RESOURCE_MIME_ALLOWLIST: &[&str] = &[
    "text/",
    "application/json",
    "application/xml",
    "application/yaml",
    "application/x-yaml",
    // Documents and office files.
    "application/pdf",
    "application/rtf",
    "application/msword",
    "application/vnd.ms-excel",
    "application/vnd.ms-powerpoint",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    "application/vnd.oasis.opendocument.text",
    "application/vnd.oasis.opendocument.spreadsheet",
    "application/vnd.oasis.opendocument.presentation",
    // Images.
    "image/png",
    "image/jpeg",
    "image/webp",
    "image/svg+xml",
    "image/gif",
    "image/avif",
    "image/bmp",
    "image/tiff",
    "image/x-icon",
    "image/vnd.microsoft.icon",
    "image/heic",
    "image/heif",
    // Audio and video.
    "audio/mpeg",
    "audio/mp4",
    "audio/ogg",
    "audio/wav",
    "audio/x-wav",
    "audio/webm",
    "audio/aac",
    "audio/flac",
    "video/mp4",
    "video/webm",
    "video/ogg",
    "video/quicktime",
    "video/mpeg",
    // Archives, fonts and models are only transferred; the plugin decides how to use them.
    "application/zip",
    "application/gzip",
    "application/x-gzip",
    "application/x-tar",
    "application/x-7z-compressed",
    "application/vnd.rar",
    "font/woff",
    "font/woff2",
    "font/ttf",
    "font/otf",
    "model/gltf+json",
    "model/gltf-binary",
    "application/octet-stream",
];

/// True when `mime_type` (parameters after the first `;` ignored, case ignored) is allowed.
pub fn is_mcp_apps_ui_read_resource_mime_allowed(mime_type: &str) -> bool {
    let first = mime_type.split(';').next().unwrap_or_default();
    let essence = first.trim_matches(is_js_whitespace).to_lowercase();
    if essence.is_empty() {
        return false;
    }
    MCP_APPS_UI_READ_RESOURCE_MIME_ALLOWLIST
        .iter()
        .any(|entry| {
            if entry.ends_with('/') {
                essence.starts_with(entry)
            } else {
                essence == *entry
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    // From src/mcp-apps/contract.test.ts.
    #[test]
    fn accepts_the_resource_types_the_original_accepts() {
        let cases = [
            " Application/PDF ; version=1.7 ",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            "application/vnd.ms-excel",
            "application/vnd.oasis.opendocument.presentation",
            "image/svg+xml; charset=utf-8",
            "image/heic",
            "image/gif",
            "audio/mpeg",
            "audio/x-wav",
            "video/mp4",
            "application/zip",
            "application/x-gzip",
            "font/woff2",
            "application/yaml",
            "model/gltf+json",
            "text/csv; charset=utf-8",
            "application/octet-stream",
            "model/gltf-binary",
        ];
        for mime_type in cases {
            assert!(
                is_mcp_apps_ui_read_resource_mime_allowed(mime_type),
                "{mime_type} must be allowed"
            );
        }
    }

    #[test]
    fn rejects_unknown_or_malformed_types() {
        let cases = [
            "application/x-msdownload",
            "application/x-executable",
            "application/vnd.example.unknown",
            "image/x-example-unknown",
            "application/pdf-malware",
            "application/pdf,application/x-msdownload",
            "",
            " ; charset=utf-8",
        ];
        for mime_type in cases {
            assert!(
                !is_mcp_apps_ui_read_resource_mime_allowed(mime_type),
                "{mime_type:?} must be rejected"
            );
        }
    }

    #[test]
    fn trims_the_javascript_whitespace_set() {
        // U+FEFF is trimmed by JavaScript (not by `char::is_whitespace`), U+0085 is not.
        assert!(is_mcp_apps_ui_read_resource_mime_allowed(
            "\u{feff}application/pdf\u{feff}"
        ));
        assert!(!is_mcp_apps_ui_read_resource_mime_allowed(
            "\u{85}application/pdf"
        ));
    }

    #[test]
    fn the_limit_is_eight_mebibytes() {
        assert_eq!(MCP_APPS_UI_READ_RESOURCE_MAX_BYTES, 8_388_608);
        assert_eq!(MCP_APPS_UI_READ_RESOURCE_MIME_ALLOWLIST.len(), 54);
    }
}
