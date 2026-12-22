//! Port of `apps/zcode-cli/packages/adapters/src/model/system-message-compat.ts` (36 lines).

use zc_contracts::model::index::{
    ModelInputMessage, ModelMessageContent, ModelMessageRole, model_message_content_to_text,
};

/// Merges the leading system messages into one for OpenAI-compatible chat templates
/// (`normalizeOpenAiCompatibleSystemMessages`).
pub fn normalize_open_ai_compatible_system_messages(
    messages: &[ModelInputMessage],
) -> Vec<ModelInputMessage> {
    let leading_system_count = messages
        .iter()
        .take_while(|m| m.role == ModelMessageRole::System)
        .count();
    if leading_system_count <= 1 {
        return messages.to_vec();
    }

    let leading = &messages[..leading_system_count];
    let last_leading_system = leading.last();

    // Some older OpenAI-compatible chat templates accept a single leading system message. Core
    // keeps several on purpose for the Anthropic cache boundary, so they are merged in their
    // original order only at the compatible protocol's serialization boundary. By design every
    // following block carries its own left boundary; the adapter neither infers nor adds
    // whitespace.
    let merged = ModelInputMessage {
        role: ModelMessageRole::System,
        content: ModelMessageContent::Text(
            leading
                .iter()
                .map(|m| model_message_content_to_text(&m.content))
                .collect::<String>(),
        ),
        cache_control: last_leading_system.and_then(|m| m.cache_control),
        ..system_message_template(leading)
    };
    let mut out = Vec::with_capacity(messages.len() - leading_system_count + 1);
    out.push(merged);
    out.extend_from_slice(&messages[leading_system_count..]);
    out
}

/// A message with only role, content and cache control set: the TypeScript builds the merged
/// message as a fresh literal, so every other field is absent.
fn system_message_template(leading: &[ModelInputMessage]) -> ModelInputMessage {
    let mut template = leading[0].clone();
    template.tool_calls = None;
    template.tool_call_id = None;
    template.tool_name = None;
    template.is_error = None;
    template.provider_id = None;
    template.model_id = None;
    template
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// `lanes/t15/claims_probe.ts`, lines SYSTEM of the original.
    #[test]
    fn merges_only_the_leading_system_messages_like_the_original() {
        let cases = [
            (
                json!([
                    { "role": "system", "content": "A", "providerId": "p" },
                    { "role": "system", "content": [{ "type": "text", "text": "B" }],
                      "cacheControl": { "type": "ephemeral" } },
                    { "role": "user", "content": "hi" },
                    { "role": "system", "content": "late" },
                ]),
                r#"[{"role":"system","content":"AB","cacheControl":{"type":"ephemeral"}},{"role":"user","content":"hi"},{"role":"system","content":"late"}]"#,
            ),
            (
                json!([
                    { "role": "system", "content": "only", "modelId": "m" },
                    { "role": "user", "content": "hi" },
                ]),
                r#"[{"role":"system","content":"only","modelId":"m"},{"role":"user","content":"hi"}]"#,
            ),
        ];
        for (input, original) in cases {
            let messages: Vec<ModelInputMessage> =
                serde_json::from_value(input).expect("the fixture parses");
            let out = normalize_open_ai_compatible_system_messages(&messages);
            assert_eq!(
                serde_json::to_string(&out).expect("messages serialize"),
                original
            );
        }
    }
}
