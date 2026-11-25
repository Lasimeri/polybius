//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/model-catalog.port.ts`: the
//! read-only snapshot boundary of the models the host has configured.
//!
//! It exists for one reason only: the tool layer has to resolve a model name the user said
//! ("GLM-5.3-Flash") into the subagent choice of one workflow run, and core cannot see the
//! provider registry. The port hands in the host fact "which models exist"; the resolution
//! itself stays in core (a pure function, no I/O).
//!
//! Deliberately **synchronous, no I/O**: the call sites are `resolveInput` and the `ListModels`
//! handler, and neither should wait on the network to list a table; on the host side it is only
//! a read of an in-memory view of the registry anyway.

use serde::{Deserialize, Serialize};

/// One model entry of the catalog (one provider x model combination).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelCatalogEntry {
    pub provider_id: String,
    pub model_id: String,
    /// Human-readable provider name; absent when the registry gives none (readers fall back to
    /// `provider_id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_label: Option<String>,
    /// The reasoning levels the model supports (the valid values of `$level`). A model without
    /// levels has an **empty array**, not an absent field.
    pub reasoning_levels: Vec<String>,
    /// The registry's default level; absent when `reasoning_levels` is empty.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_reasoning_level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<i64>,
    /// Whether this entry is the session's current choice (same provider and model). At most one
    /// entry of the whole table is true.
    pub current: bool,
    /// Why the entry cannot be chosen (no key configured, disabled by policy, ...); absent when
    /// it can be chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<String>,
}

/// The model catalog boundary.
pub trait ModelCatalogPort: Send + Sync {
    /// Lists the models that can be chosen right now.
    ///
    /// **Every call must read the live view of the registry**, never a copy frozen at
    /// construction: providers can be added, removed and changed in the middle of a session (the
    /// lesson of the stale provider registry, where a subagent held on to the adapter of the
    /// parent session as it was at construction). A stale catalog lets the resolution pick a
    /// model that no longer exists, and the failure only surfaces when the subagent first
    /// speaks, long after the user pressed confirm.
    fn list_models(&self) -> Vec<ModelCatalogEntry>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn entries_cross_json_in_declaration_order_with_absent_optionals() {
        let entry = ModelCatalogEntry {
            provider_id: "zhipu".to_string(),
            model_id: "GLM-5.3".to_string(),
            provider_label: None,
            reasoning_levels: Vec::new(),
            default_reasoning_level: None,
            context_window: Some(200_000),
            current: true,
            disabled_reason: None,
        };
        let text = serde_json::to_string(&entry).expect("serializes");
        assert_eq!(
            text,
            r#"{"providerId":"zhipu","modelId":"GLM-5.3","reasoningLevels":[],"contextWindow":200000,"current":true}"#
        );
        let back: ModelCatalogEntry = serde_json::from_value(json!({
            "providerId": "zhipu",
            "modelId": "GLM-5.3",
            "reasoningLevels": [],
            "contextWindow": 200000,
            "current": true
        }))
        .expect("deserializes");
        assert_eq!(back, entry);
    }
}
