//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/reasoning-stream.ts` (28 lines): the
//! reasoning block of a stream id, created on first use.
//!
//! Mapping: the original keeps the same block object in two places (`reasoning` and the
//! `reasoningById` map) and mutates it later through either. Here the map holds the block's
//! index in `reasoning` (an insertion-ordered list of `(id, index)`, the JavaScript `Map`), and
//! the function returns the block by mutable reference.

use serde_json::{Map, Value};
use zc_contracts::model::index::ModelReasoningContentBlock;

const DEFAULT_REASONING_STREAM_ID: &str = "__zcode_default_reasoning__";

/// The `input` of `getOrCreateReasoningBlock`.
pub struct GetOrCreateReasoningBlockInput<'a> {
    /// `id?`.
    pub id: Option<&'a str>,
    /// `providerMetadata?`.
    pub provider_metadata: Option<Map<String, Value>>,
    /// `reasoning`.
    pub reasoning: &'a mut Vec<ModelReasoningContentBlock>,
    /// `reasoningById`: each id with the index of its block in `reasoning`.
    pub reasoning_by_id: &'a mut Vec<(String, usize)>,
}

/// `getOrCreateReasoningBlock(input)`.
pub fn get_or_create_reasoning_block(
    input: GetOrCreateReasoningBlockInput<'_>,
) -> &mut ModelReasoningContentBlock {
    let id = input.id.unwrap_or(DEFAULT_REASONING_STREAM_ID);
    if let Some(&(_, index)) = input.reasoning_by_id.iter().find(|(key, _)| key == id) {
        return &mut input.reasoning[index];
    }

    // Anthropic-compatible providers can emit thinking deltas without a distinct start event.
    // Preserve the block so later tool_result requests can replay assistant thinking alongside
    // tool_use.
    let block = ModelReasoningContentBlock {
        text: String::new(),
        provider_options: input.provider_metadata,
    };
    input
        .reasoning_by_id
        .push((id.to_string(), input.reasoning.len()));
    input.reasoning.push(block);
    input
        .reasoning
        .last_mut()
        .expect("a block was pushed on the line above")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows "reasoning ..." of `lanes/t5/run5_probe.ts`: the default id with metadata, a second
    /// id, the default id again (the same block: the later write shows in the list).
    #[test]
    fn blocks_are_created_once_per_id_and_shared() {
        let mut reasoning = Vec::new();
        let mut by_id = Vec::new();
        let mut metadata = Map::new();
        metadata.insert("signature".to_string(), Value::from("s1"));
        get_or_create_reasoning_block(GetOrCreateReasoningBlockInput {
            id: None,
            provider_metadata: Some(metadata),
            reasoning: &mut reasoning,
            reasoning_by_id: &mut by_id,
        })
        .text
        .push('a');
        get_or_create_reasoning_block(GetOrCreateReasoningBlockInput {
            id: Some("r2"),
            provider_metadata: None,
            reasoning: &mut reasoning,
            reasoning_by_id: &mut by_id,
        })
        .text
        .push('x');
        get_or_create_reasoning_block(GetOrCreateReasoningBlockInput {
            id: None,
            provider_metadata: None,
            reasoning: &mut reasoning,
            reasoning_by_id: &mut by_id,
        })
        .text
        .push('b');
        assert_eq!(
            serde_json::to_string(&reasoning).expect("serializes"),
            r#"[{"text":"ab","providerOptions":{"signature":"s1"}},{"text":"x"}]"#
        );
        assert_eq!(
            by_id,
            vec![
                (DEFAULT_REASONING_STREAM_ID.to_string(), 0),
                ("r2".to_string(), 1)
            ]
        );
    }
}
