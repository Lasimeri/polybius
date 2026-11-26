//! Port of `packages/provider-node/src/model-selection-facade.ts`: the model selection facade
//! with the identity classification the host and managed workers share.

use std::sync::Arc;

use zc_provider::effective_model_selection::ModelSelectionProviderKind;
use zc_provider::facades::{ModelSelectionFacade, ProviderRegistryFacadeSource};
use zc_shared::model_provider_types::{
    is_builtin_model_provider_id, is_start_plan_model_provider_id,
};
use zc_shared::off_peak_types::OFF_PEAK_PROVIDER_IDS;

use crate::legacy_reasoning_level::resolve_legacy_reasoning_level;

/// The host and managed workers share the identity classification; the resolution itself stays
/// in the pure provider facade.
pub fn create_node_model_selection_facade(
    source: Arc<dyn ProviderRegistryFacadeSource>,
) -> ModelSelectionFacade {
    ModelSelectionFacade::new(
        source,
        Some(Arc::new(|provider_id: &str| {
            // Start resolves by its real id; it must not take part in the uniqueness check of
            // the paid connection or be mapped onto the paid quota.
            if is_start_plan_model_provider_id(provider_id) {
                return ModelSelectionProviderKind::Ordinary;
            }
            if is_builtin_model_provider_id(provider_id) {
                return ModelSelectionProviderKind::AccountPlan;
            }
            if [OFF_PEAK_PROVIDER_IDS.zai, OFF_PEAK_PROVIDER_IDS.bigmodel].contains(&provider_id) {
                return ModelSelectionProviderKind::AccountOffpeak;
            }
            ModelSelectionProviderKind::Ordinary
        })),
        Some(Arc::new(resolve_legacy_reasoning_level)),
    )
}
