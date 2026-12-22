//! Port of `apps/zcode-cli/packages/adapters/src/model/anthropic-reasoning-metadata.ts`
//! (70 lines): the provider options of a reasoning block sent to the AI SDK.
//!
//! The TypeScript returns `{ providerOptions }` or `{}`; here `Some(options)` or `None`.

use serde_json::{Map, Value, json};
use zc_contracts::model::index::ModelReasoningContentBlock;

use super::tool_transform::ToolTransformProviderKind;

/// `ReasoningTransformOptions`.
#[derive(Debug, Clone, Copy, Default)]
pub struct ReasoningTransformOptions {
    /// The provider API kind.
    pub provider_kind: Option<ToolTransformProviderKind>,
}

/// `providerOptionsForReasoningBlock`.
pub fn provider_options_for_reasoning_block(
    block: &ModelReasoningContentBlock,
    options: ReasoningTransformOptions,
) -> Option<Map<String, Value>> {
    if options.provider_kind != Some(ToolTransformProviderKind::Anthropic) {
        return block.provider_options.clone();
    }

    if has_anthropic_reasoning_metadata(block.provider_options.as_ref()) {
        return block.provider_options.clone();
    }

    // Treating "no signature" as "incompatible" would silently drop unsigned thinking of the
    // same model's history before provider serialization. Cross-model, orphan and trailing
    // cleanup is decided by the request-level history normalization; here an empty signature,
    // which the serializer supports, marks a kept unsigned block.
    let mut provider_options = block.provider_options.clone().unwrap_or_default();
    let mut anthropic = anthropic_provider_options(block.provider_options.as_ref());
    anthropic.insert("signature".into(), json!(""));
    provider_options.insert("anthropic".into(), Value::Object(anthropic));
    Some(provider_options)
}

fn has_anthropic_reasoning_metadata(provider_options: Option<&Map<String, Value>>) -> bool {
    let anthropic = anthropic_provider_options(provider_options);
    anthropic.get("signature").is_some_and(Value::is_string)
        || anthropic.get("redactedData").is_some_and(Value::is_string)
}

fn anthropic_provider_options(provider_options: Option<&Map<String, Value>>) -> Map<String, Value> {
    provider_options
        .and_then(|options| options.get("anthropic"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsigned_anthropic_reasoning_gets_an_empty_signature() {
        let block = ModelReasoningContentBlock {
            text: "t".into(),
            provider_options: Some(
                serde_json::from_value(json!({"x": 1, "anthropic": {"k": 2}})).unwrap_or_default(),
            ),
        };
        let anthropic = ReasoningTransformOptions {
            provider_kind: Some(ToolTransformProviderKind::Anthropic),
        };
        assert_eq!(
            serde_json::to_string(&provider_options_for_reasoning_block(&block, anthropic))
                .unwrap_or_default(),
            r#"{"x":1,"anthropic":{"k":2,"signature":""}}"#
        );
        let bare = ModelReasoningContentBlock {
            text: "t".into(),
            provider_options: None,
        };
        assert!(
            provider_options_for_reasoning_block(&bare, ReasoningTransformOptions::default())
                .is_none()
        );
    }
}
