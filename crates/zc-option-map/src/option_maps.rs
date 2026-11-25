//! Port of `packages/model-option-map/src/option-maps.ts`: the compiled option maps of one model.
//!
//! Differences from the TypeScript: `ModelOptionValues::reasoning_level` is an `Option<String>`
//! because the TypeScript checks the runtime value against `undefined` (callers can hand over a
//! model without an effective reasoning level); `max_output_tokens` is a `u64` since a token
//! limit is always a whole number. `CompiledModelOptionMaps` is a struct instead of an interface
//! with a frozen object; it is cheap to clone (it holds two `Arc`s).

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::compiler::compile_model_option_map;
use crate::merge_patch::{NamedJsonMergePatch, apply_ordered_json_merge_patches};
use crate::types::{
    JsonObject, ModelOptionMapError, ModelOptionMapProgram, ModelOptionName, OptionMapError,
    RestrictedCelError, RestrictedCelValue,
};

/// The source of one option map (`{ readonly map: string }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelOptionMapSpec {
    /// The restricted CEL source of the map.
    pub map: String,
}

/// The option maps a model declares (`ModelOptionMapSpecs`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOptionMapSpecs {
    /// The map from the reasoning level to a request body patch.
    pub reasoning_level: ModelOptionMapSpec,
    /// The map from the maximum output tokens to a request body patch.
    pub max_output_tokens: ModelOptionMapSpec,
}

/// The option values of one request (`ModelOptionValues`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelOptionValues {
    /// The effective reasoning level; `None` is rejected by `apply`.
    pub reasoning_level: Option<String>,
    /// The maximum output tokens.
    pub max_output_tokens: u64,
}

/// The two option maps of a model, compiled (`CompiledModelOptionMaps`).
#[derive(Debug, Clone)]
pub struct CompiledModelOptionMaps {
    reasoning_level: Arc<ModelOptionMapProgram>,
    max_output_tokens: Arc<ModelOptionMapProgram>,
}

/// Compiles the option maps of a model once, when the model is created; every request then only
/// binds the values of its turn.
pub fn compile_model_option_maps(
    specs: &ModelOptionMapSpecs,
) -> Result<CompiledModelOptionMaps, RestrictedCelError> {
    let reasoning_level =
        compile_model_option_map(&specs.reasoning_level.map, ModelOptionName::ReasoningLevel)?;
    let max_output_tokens = compile_model_option_map(
        &specs.max_output_tokens.map,
        ModelOptionName::MaxOutputTokens,
    )?;
    Ok(CompiledModelOptionMaps {
        reasoning_level,
        max_output_tokens,
    })
}

impl CompiledModelOptionMaps {
    /// Applies the reasoning level patch, then the maximum output tokens patch, to a copy of
    /// `body`. Fails when no effective reasoning level is given, when a map cannot be evaluated
    /// for the value, or when the two patches write overlapping paths.
    pub fn apply(
        &self,
        body: &JsonObject,
        values: &ModelOptionValues,
    ) -> Result<JsonObject, OptionMapError> {
        let Some(reasoning_level) = &values.reasoning_level else {
            return Err(
                ModelOptionMapError::new("reasoningLevel requires an effective value").into(),
            );
        };
        let patches = [
            option_patch(
                "reasoningLevel",
                &self.reasoning_level,
                &RestrictedCelValue::String(reasoning_level.clone()),
            )?,
            option_patch(
                "maxOutputTokens",
                &self.max_output_tokens,
                &RestrictedCelValue::from(values.max_output_tokens),
            )?,
        ];
        Ok(apply_ordered_json_merge_patches(body, &patches)?)
    }
}

fn option_patch(
    option: &str,
    program: &ModelOptionMapProgram,
    value: &RestrictedCelValue,
) -> Result<NamedJsonMergePatch, RestrictedCelError> {
    Ok(NamedJsonMergePatch {
        option: option.to_owned(),
        patch: program.evaluate(value)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn specs(reasoning: &str, max_output: &str) -> ModelOptionMapSpecs {
        ModelOptionMapSpecs {
            reasoning_level: ModelOptionMapSpec {
                map: reasoning.to_owned(),
            },
            max_output_tokens: ModelOptionMapSpec {
                map: max_output.to_owned(),
            },
        }
    }

    fn object(value: Value) -> JsonObject {
        match value {
            Value::Object(map) => map,
            other => panic!("object expected, got {other}"),
        }
    }

    fn compile(specs: &ModelOptionMapSpecs) -> CompiledModelOptionMaps {
        compile_model_option_maps(specs).unwrap_or_else(|e| panic!("compile failed: {e}"))
    }

    #[test]
    fn compiles_once_and_applies_reasoning_before_max_output() {
        let maps = compile(&specs(
            "{'reasoning': {'effort': reasoningLevel}}",
            "{'max_output_tokens': maxOutputTokens}",
        ));

        let result = maps.apply(
            &object(json!({"model": "example"})),
            &ModelOptionValues {
                reasoning_level: Some("high".into()),
                max_output_tokens: 32_000,
            },
        );
        assert_eq!(
            result.map(Value::Object).map_err(|e| e.to_string()),
            Ok(
                json!({"model": "example", "reasoning": {"effort": "high"}, "max_output_tokens": 32_000})
            )
        );
    }

    #[test]
    fn key_order_follows_the_application_order() {
        let maps = compile(&specs(
            "{'reasoning_effort': reasoningLevel}",
            "{'max_tokens': maxOutputTokens}",
        ));
        let result = maps.apply(
            &object(json!({"model": "example"})),
            &ModelOptionValues {
                reasoning_level: Some("low".into()),
                max_output_tokens: 7,
            },
        );
        assert_eq!(
            result.ok().and_then(|o| serde_json::to_string(&o).ok()),
            Some(
                "{\"model\":\"example\",\"reasoning_effort\":\"low\",\"max_tokens\":7}".to_string()
            )
        );
    }

    #[test]
    fn fails_closed_when_a_declared_reasoning_map_has_no_effective_value() {
        let maps = compile(&specs(
            "{'reasoning_effort': reasoningLevel}",
            "{'max_completion_tokens': maxOutputTokens}",
        ));

        let result = maps.apply(
            &JsonObject::new(),
            &ModelOptionValues {
                reasoning_level: None,
                max_output_tokens: 32_000,
            },
        );
        assert_eq!(
            result.map_err(|e| e.to_string()),
            Err("reasoningLevel requires an effective value".to_string())
        );
    }

    #[test]
    fn conflicting_maps_are_reported_with_both_option_names() {
        let maps = compile(&specs(
            "{'limit': reasoningLevel}",
            "{'limit': maxOutputTokens}",
        ));
        let result = maps.apply(
            &JsonObject::new(),
            &ModelOptionValues {
                reasoning_level: Some("high".into()),
                max_output_tokens: 1,
            },
        );
        assert_eq!(
            result.map_err(|e| e.to_string()),
            Err("Model option maps write conflicting JSON path $.limit: reasoningLevel and maxOutputTokens".to_string())
        );
    }

    #[test]
    fn evaluation_errors_surface_as_restricted_cel_errors() {
        let maps = compile(&specs(
            "{'effort': reasoningLevel * 2}",
            "{'max': maxOutputTokens}",
        ));
        let result = maps.apply(
            &JsonObject::new(),
            &ModelOptionValues {
                reasoning_level: Some("high".into()),
                max_output_tokens: 1,
            },
        );
        assert!(matches!(result, Err(OptionMapError::RestrictedCel(_))));
        assert_eq!(
            result.map_err(|e| e.to_string()),
            Err("numeric operand required at offset 11".to_string())
        );
    }

    #[test]
    fn maps_that_cannot_compile_are_reported_when_the_model_is_created() {
        let error =
            compile_model_option_maps(&specs("{'a': maxOutputTokens}", "{'b': maxOutputTokens}"));
        assert_eq!(
            error.err().map(|e| e.message),
            Some("unknown identifier \"maxOutputTokens\" at offset 6".to_string())
        );
        let error = compile_model_option_maps(&specs("{'a': reasoningLevel}", "maxOutputTokens"));
        assert_eq!(
            error.err().map(|e| e.message),
            Some("model option map must return a JSON object at offset 0".to_string())
        );
    }

    #[test]
    fn specs_read_from_json_with_camel_case_keys() {
        let parsed: Result<ModelOptionMapSpecs, _> = serde_json::from_value(json!({
            "reasoningLevel": {"map": "{'a': reasoningLevel}"},
            "maxOutputTokens": {"map": "{'b': maxOutputTokens}"}
        }));
        assert_eq!(
            parsed.ok(),
            Some(specs("{'a': reasoningLevel}", "{'b': maxOutputTokens}"))
        );
    }

    #[test]
    fn compiled_maps_are_shared_between_clones_and_between_models() {
        let first = compile(&specs("{'p': reasoningLevel}", "{'q': maxOutputTokens}"));
        let second = compile(&specs("{'p': reasoningLevel}", "{'q': maxOutputTokens}"));
        assert!(Arc::ptr_eq(&first.reasoning_level, &second.reasoning_level));
        assert!(Arc::ptr_eq(
            &first.max_output_tokens,
            &first.clone().max_output_tokens
        ));
    }
}
