//! Port of `apps/zcode-cli/packages/core/src/mcp/image-normalization.ts`, the two helpers the
//! result formatting of `mcp/index.rs` uses: [`as_data_url`] and
//! [`base64_payload_from_mcp_image_data`].
//!
//! Not ported (MCP stage 1 of the chat screen, lanes/t2/BRIEF-13.md decision O4: an image in a
//! result reaches the model as the stored text placeholder `[Attached <mime>: MCP image]`, so
//! nothing is stored or resized): `normalizeMcpToolResultForModel` (the artifact copy of
//! oversized images, the node_repl compression, the official CUA frame checks), the size
//! constants `MCP_IMAGE_INLINE_BASE64_BYTES`, `MCP_IMAGE_INLINE_RAW_BYTES`,
//! `HOST_NODE_REPL_IMAGE_MAX_DIMENSION` and the file name helpers.

/// `asDataUrl`: the data itself when it is a data URL, else `data:<mime>;base64,<data>`.
pub fn as_data_url(data: &str, mime_type: &str) -> String {
    if data.starts_with("data:") {
        data.to_string()
    } else {
        format!("data:{mime_type};base64,{data}")
    }
}

/// `base64PayloadFromMcpImageData`: the part after the first comma of a data URL, else the
/// data.
pub fn base64_payload_from_mcp_image_data(data: &str) -> &str {
    if !data.starts_with("data:") {
        return data;
    }
    data.find(',').map_or(data, |comma| &data[comma + 1..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_urls_are_kept_and_payloads_cut_out() {
        assert_eq!(
            as_data_url("AAAA", "image/png"),
            "data:image/png;base64,AAAA"
        );
        assert_eq!(
            as_data_url("data:x;base64,QQ", "image/png"),
            "data:x;base64,QQ"
        );
        assert_eq!(base64_payload_from_mcp_image_data("data:x;base64,QQ"), "QQ");
        assert_eq!(
            base64_payload_from_mcp_image_data("data:nocomma"),
            "data:nocomma"
        );
        assert_eq!(base64_payload_from_mcp_image_data("AAAA"), "AAAA");
    }
}
