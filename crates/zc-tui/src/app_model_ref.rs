//! Port of `apps/zcode-cli/packages/tui/src/app-model-ref.ts`: a `provider/model` reference
//! split for display, and a model option's display value.

use crate::types::TuiModelOption;

const MODEL_REF_SEPARATOR: &str = "/";
/// The display of an unknown provider or model.
pub const UNKNOWN_MODEL_FIELD: &str = "-";

/// `ModelDisplayParts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelDisplayParts {
    /// The model.
    pub model: String,
    /// The provider.
    pub provider: String,
}

fn js_trim(text: &str) -> &str {
    text.trim_matches(zc_json::number::is_js_whitespace)
}

fn or_unknown(text: &str) -> String {
    if text.is_empty() {
        UNKNOWN_MODEL_FIELD.to_string()
    } else {
        text.to_string()
    }
}

/// The provider and model of `model_selection` (`-` for a missing part).
pub fn model_display_parts(model_selection: &str) -> ModelDisplayParts {
    let value = js_trim(model_selection);
    if value.is_empty() {
        return ModelDisplayParts {
            model: UNKNOWN_MODEL_FIELD.to_string(),
            provider: UNKNOWN_MODEL_FIELD.to_string(),
        };
    }
    match value.find(MODEL_REF_SEPARATOR) {
        Some(separator_index) if separator_index > 0 => ModelDisplayParts {
            model: or_unknown(js_trim(
                &value[separator_index + MODEL_REF_SEPARATOR.len()..],
            )),
            provider: or_unknown(js_trim(&value[..separator_index])),
        },
        _ => ModelDisplayParts {
            model: value.to_string(),
            provider: UNKNOWN_MODEL_FIELD.to_string(),
        },
    }
}

/// Display only; model commands carry the reference directly instead of parsing this value.
pub fn model_option_value(model: &TuiModelOption) -> String {
    format!("{}/{}", model.ref_.provider_id, model.ref_.model_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn references_split_as_the_original() {
        let parts = |provider: &str, model: &str| ModelDisplayParts {
            model: model.to_string(),
            provider: provider.to_string(),
        };
        assert_eq!(model_display_parts("  "), parts("-", "-"));
        assert_eq!(model_display_parts("glm"), parts("-", "glm"));
        assert_eq!(model_display_parts("/glm"), parts("-", "/glm"));
        assert_eq!(model_display_parts("zai / glm-5 "), parts("zai", "glm-5"));
        assert_eq!(model_display_parts("zai/"), parts("zai", "-"));
    }
}
