//! Port of `packages/shared/src/model-selection-types.ts`: the result shapes of model selection.

use serde::{Deserialize, Serialize};

/// The error code of an agent whose provider is not ready yet.
pub const ZCODE_AGENT_PROVIDER_NOT_READY_CODE: &str = "ZCODE_AGENT_PROVIDER_NOT_READY";

/// The reason that goes with [`ZCODE_AGENT_PROVIDER_NOT_READY_CODE`].
pub const ZCODE_AGENT_PROVIDER_NOT_READY_REASON: &str = "provider_not_ready";

/// Why the selected supplier is a ghost (shown but not backed by a ready provider).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModelSelectionGhostReason {
    /// `"mismatch"`
    Mismatch,
    /// `"no-preference"`
    NoPreference,
    /// `"providers-not-ready"`
    ProvidersNotReady,
    /// `"unresolved-config"`
    UnresolvedConfig,
}

/// The configuration errors model selection reports to the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ModelSelectionUiErrorCode {
    /// `"CONFIG_READ_FAILED"`
    ConfigReadFailed,
    /// `"CONFIG_PARSE_FAILED"`
    ConfigParseFailed,
    /// `"CONFIG_INVALID_SCHEMA"`
    ConfigInvalidSchema,
    /// `"CONFIG_REQUIRED_FIELD_MISSING"`
    ConfigRequiredFieldMissing,
}

/// A configuration error shown by the model selector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionUiError {
    /// The error code.
    pub code: ModelSelectionUiErrorCode,
    /// The translation key of the message.
    pub i18n_key: String,
    /// Extra detail for the message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The outcome of resolving the model selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelSelectionResolution {
    /// The supplier key that is selected.
    pub selected_supplier_key: String,
    /// The selected model, `null` when none.
    pub selected_model: Option<String>,
    /// Whether the supplier is a ghost.
    pub is_ghost_supplier: bool,
    /// Why the supplier is a ghost, `null` when it is not.
    pub supplier_mismatch_reason: Option<ModelSelectionGhostReason>,
    /// The configuration error, `null` when none.
    pub ui_error: Option<ModelSelectionUiError>,
    /// Whether the local preference should be cleared.
    pub should_clear_local_preference: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn resolution_round_trips_with_nulls_kept() {
        let value = json!({
            "selectedSupplierKey": "zai",
            "selectedModel": null,
            "isGhostSupplier": true,
            "supplierMismatchReason": "providers-not-ready",
            "uiError": {"code": "CONFIG_REQUIRED_FIELD_MISSING", "i18nKey": "model.missing"},
            "shouldClearLocalPreference": false
        });
        let typed: ModelSelectionResolution =
            serde_json::from_value(value.clone()).expect("deserializes");
        assert_eq!(
            typed.supplier_mismatch_reason,
            Some(ModelSelectionGhostReason::ProvidersNotReady)
        );
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&value)
        );
    }
}
