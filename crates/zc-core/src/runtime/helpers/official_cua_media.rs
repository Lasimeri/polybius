//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/official-cua-media.ts`: the image
//! reference text of an official CUA raster that a request cannot show.
//!
//! The credential check is `zc_cua::frame_contract::contains_official_cua_image_ref_credential_text`
//! (in this edition it finds none, so [`official_cua_image_ref_indexes_for_unavailable_media`]
//! returns an empty set; the control flow is the original's). A JavaScript `Set<number>` is a
//! `BTreeSet<usize>`: the callers only ask for membership.

use std::collections::BTreeSet;

use zc_contracts::model::{ModelMessageContentBlock, ModelTextContentBlock};
use zc_cua::frame_contract::contains_official_cua_image_ref_credential_text;

/// `OFFICIAL_CUA_RASTER_UNAVAILABLE_TEXT`.
pub const OFFICIAL_CUA_RASTER_UNAVAILABLE_TEXT: &str = concat!(
    "This CUA raster is not visible in this request. ",
    "Do not send a coordinate target; capture a new raster first."
);

/// `officialCuaImageRefIndexesForUnavailableMedia`: the indexes of the text blocks right after an
/// unavailable image that carry an official CUA image reference.
pub fn official_cua_image_ref_indexes_for_unavailable_media(
    content: &[ModelMessageContentBlock],
    unavailable_media_indexes: &BTreeSet<usize>,
) -> BTreeSet<usize> {
    let mut image_ref_indexes = BTreeSet::new();
    for &media_index in unavailable_media_indexes {
        if !matches!(
            content.get(media_index),
            Some(ModelMessageContentBlock::Image(_))
        ) {
            continue;
        }
        if let Some(ModelMessageContentBlock::Text(candidate)) = content.get(media_index + 1)
            && contains_official_cua_image_ref_credential_text(&candidate.text)
        {
            image_ref_indexes.insert(media_index + 1);
        }
    }
    image_ref_indexes
}

/// `officialCuaRasterUnavailableBlock`: the text block that replaces the unavailable raster.
pub fn official_cua_raster_unavailable_block() -> ModelMessageContentBlock {
    ModelMessageContentBlock::Text(ModelTextContentBlock {
        text: OFFICIAL_CUA_RASTER_UNAVAILABLE_TEXT.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use zc_contracts::model::ModelImageContentBlock;

    use super::*;

    #[test]
    fn the_unavailable_block_carries_the_original_text() {
        let ModelMessageContentBlock::Text(block) = official_cua_raster_unavailable_block() else {
            panic!("a text block");
        };
        assert_eq!(
            block.text,
            "This CUA raster is not visible in this request. Do not send a coordinate target; capture a new raster first."
        );
    }

    #[test]
    fn plain_text_after_an_image_is_no_image_reference() {
        let content = [
            ModelMessageContentBlock::Image(ModelImageContentBlock {
                media_type: "image/png".to_string(),
                data_url: "data:image/png;base64,aGk=".to_string(),
                detail: None,
                source: None,
            }),
            ModelMessageContentBlock::Text(ModelTextContentBlock {
                text: "describe this".to_string(),
            }),
        ];
        let unavailable = BTreeSet::from([0, 1, 5]);
        assert!(
            official_cua_image_ref_indexes_for_unavailable_media(&content, &unavailable).is_empty()
        );
    }
}
