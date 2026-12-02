//! Port of `apps/zcode-cli/packages/core/src/runtime/model-selection.ts` (9 lines).
//!
//! The selection's options are a closed shape in Rust (`ModelSelectionOptions`), so the
//! original's spread copy of `options` is a clone of that value.

use zc_shared::model_selection::ModelSelection;

/// `cloneModelSelection(selection)`: a copy with `providerId`, `modelId` and, when present,
/// a copy of `options`.
pub fn clone_model_selection(selection: &ModelSelection) -> ModelSelection {
    ModelSelection {
        provider_id: selection.provider_id.clone(),
        model_id: selection.model_id.clone(),
        options: selection.options.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_shared::model_selection::ModelSelectionOptions;

    /// Pinned by `lanes/t5/foundation_probe.ts` (section `cloneModelSelection`).
    #[test]
    fn the_clone_keeps_the_original_key_order_and_drops_absent_options() {
        let bare = ModelSelection {
            provider_id: "openai".into(),
            model_id: "gpt-5".into(),
            options: None,
        };
        let with_options = ModelSelection {
            provider_id: "anthropic".into(),
            model_id: "claude".into(),
            options: Some(ModelSelectionOptions {
                reasoning_level: Some("high".into()),
            }),
        };
        let cases = [
            (&bare, r#"{"providerId":"openai","modelId":"gpt-5"}"#),
            (
                &with_options,
                r#"{"providerId":"anthropic","modelId":"claude","options":{"reasoningLevel":"high"}}"#,
            ),
        ];
        for (selection, expected) in cases {
            let cloned = clone_model_selection(selection);
            assert_eq!(&cloned, selection);
            let value = serde_json::to_value(&cloned).expect("a selection serializes");
            assert_eq!(zc_json::stringify::to_string(&value), expected);
        }
    }
}
