//! Port of `apps/zcode-cli/packages/core/src/model/auxiliary-model-options.ts` (14 lines): the
//! options of an auxiliary model call.
//!
//! Differences from the original: `Required<ModelOptions>` is [`ModelOptions`] with both fields
//! set; `values[0]!` of an empty level list is `None` (the original's `undefined`).

use zc_contracts::model::model::{Model, ModelOptions};

const AUXILIARY_MAX_OUTPUT_TOKENS: i64 = 5_000;

/// `auxiliaryModelOptions`: auxiliary calls use the lowest public level and a bounded output
/// budget; the level order comes from the Model Config, protocol behaviour is never inferred
/// from names such as disabled/off.
pub fn auxiliary_model_options(model: &dyn Model) -> ModelOptions {
    let option_specs = model.option_specs();
    ModelOptions {
        reasoning_level: option_specs.reasoning_level.values.first().cloned(),
        max_output_tokens: Some(
            AUXILIARY_MAX_OUTPUT_TOKENS
                .min(i64::try_from(option_specs.max_output_tokens.max).unwrap_or(i64::MAX)),
        ),
    }
}
