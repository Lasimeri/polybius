//! Port of `apps/zcode-cli/packages/adapters/src/model/media-transform-policy.ts` (33 lines).

use zc_contracts::model::index::ModelMessageContentBlock;
use zc_contracts::model::media_policy::{
    create_unsupported_model_input_media_text, get_unsupported_model_input_media_kind,
};
use zc_contracts::model::model::ModelInputFormat;

/// The placeholder text of a media block the model cannot read (`unsupportedInputMediaText`).
pub fn unsupported_input_media_text(
    block: &ModelMessageContentBlock,
    input_format: Option<&ModelInputFormat>,
) -> Option<String> {
    let input_format = input_format?;
    get_unsupported_model_input_media_kind(block, input_format)
        .map(|kind| create_unsupported_model_input_media_text(block, kind))
}

/// The media type and base64 data of a data URL (`dataUrlToDataContent`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataContent {
    /// `mediaType` (lower case).
    pub media_type: String,
    /// `data`.
    pub data: String,
}

/// Splits a base64 data URL (`dataUrlToDataContent`).
pub fn data_url_to_data_content(data_url: &str) -> Option<DataContent> {
    // A merge of the provider format refactor with PDF support once spliced the old regex parse
    // and the new return statement together and left mediaType undefined. The unified
    // ModelInputFormat stays, and only the parser that accepts parameterized data URLs is used.
    let comma_index = data_url.find(',')?;
    let prefix: String = data_url.chars().take("data:".len()).collect();
    if prefix.to_lowercase() != "data:" {
        return None;
    }
    let header = data_url.get("data:".len()..comma_index)?;
    let mut header_parts: Vec<&str> = header.split(';').collect();
    let media_type = if header_parts.is_empty() {
        None
    } else {
        Some(header_parts.remove(0).trim())
    };
    if header_parts
        .last()
        .map(|p| p.trim().to_lowercase())
        .as_deref()
        != Some("base64")
    {
        return None;
    }
    let media_type = media_type.filter(|m| !m.is_empty())?;
    let data = &data_url[comma_index + 1..];
    if data.is_empty() {
        return None;
    }
    Some(DataContent {
        media_type: media_type.to_lowercase(),
        data: data.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_parameterized_base64_data_urls() {
        assert_eq!(
            data_url_to_data_content("DATA:Image/PNG;name=x;base64,QUJD"),
            Some(DataContent {
                media_type: "image/png".into(),
                data: "QUJD".into()
            })
        );
        let rejected = [
            "data:image/png,QUJD",
            "data:;base64,QUJD",
            "data:image/png;base64,",
            "http:x,y",
        ];
        for case in rejected {
            assert_eq!(data_url_to_data_content(case), None, "{case}");
        }
    }
}
