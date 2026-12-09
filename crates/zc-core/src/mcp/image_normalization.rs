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

/// The executor's part of image-normalization.ts (lane t7): `hasOfficialCuaFrameAuthority`,
/// which the call runner asks before it opens the official frame protection of a shared
/// node_repl result.
///
/// Difference: `isOfficialCuaImageRefText` comes from `zc_cua::frame_contract`, which answers
/// `false` for every text in this build; so no result has the authority here, while the
/// original answers `true` for an image followed by a real image-reference text.
pub mod on_executor {
    use serde_json::Value;
    use zc_cua::frame_contract::{
        OFFICIAL_CUA_FRAME_INTEGRITY_META_KEY, is_official_cua_image_ref_text,
    };

    /// JavaScript truthiness of a JSON value.
    fn truthy(value: &Value) -> bool {
        match value {
            Value::Null => false,
            Value::Bool(flag) => *flag,
            Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
            Value::String(text) => !text.is_empty(),
            Value::Array(_) | Value::Object(_) => true,
        }
    }

    /// `hasOfficialCuaFrameAuthority(result)`.
    pub fn has_official_cua_frame_authority(result: &Value) -> bool {
        let Some(candidate) = result.as_object() else {
            return false;
        };
        let Some(blocks) = candidate.get("content").and_then(Value::as_array) else {
            return false;
        };
        let authorized = candidate
            .get("_meta")
            .and_then(Value::as_object)
            .and_then(|meta| meta.get(OFFICIAL_CUA_FRAME_INTEGRITY_META_KEY))
            .is_some_and(truthy);
        if !authorized {
            return false;
        }
        blocks.iter().enumerate().any(|(index, block)| {
            if block.get("type").and_then(Value::as_str) != Some("image") {
                return false;
            }
            blocks
                .get(index + 1)
                .and_then(|next| next.get("text"))
                .and_then(Value::as_str)
                .is_some_and(is_official_cua_image_ref_text)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lanes/t7/callees_probe.ts, lines `authority-*`: the structural refusals.
    #[test]
    fn frame_authority_needs_meta_content_and_an_image_ref() {
        use super::on_executor::has_official_cua_frame_authority;
        use serde_json::json;
        let key = zc_cua::frame_contract::OFFICIAL_CUA_FRAME_INTEGRITY_META_KEY;
        for (label, value, expected) in [
            ("null", json!(null), false),
            ("array", json!([]), false),
            ("nocontent", json!({"_meta": {key: true}}), false),
            (
                "nometa",
                json!({"content": [{"type": "image"}, {"type": "text", "text": "x"}]}),
                false,
            ),
            (
                "falsymeta",
                json!({"_meta": {key: 0}, "content": [{"type": "image"}, {"type": "text", "text": "x"}]}),
                false,
            ),
            (
                "plaintext",
                json!({"_meta": {key: true}, "content": [{"type": "image"}, {"type": "text", "text": "hello"}]}),
                false,
            ),
            (
                "noimage",
                json!({"_meta": {key: true}, "content": [{"type": "text", "text": "hello"}]}),
                false,
            ),
        ] {
            assert_eq!(
                has_official_cua_frame_authority(&value),
                expected,
                "{label}"
            );
        }
    }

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
