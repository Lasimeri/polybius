//! Port of `apps/zcode-cli/packages/core/src/runtime/helpers/runtime-provider-request-messages.ts`:
//! one ToolSearch decision and the provider messages of an auxiliary request.
//!
//! `RequestRuntime` (`{ config: Pick<AgentRuntimeConfig, "midConversationSystem" |
//! "toolSearch"> }`) is [`RuntimeProviderRequestHost`], holding those two configuration values.
//! `prepareRuntimeProviderRequest`: `loadedToolCallIds` is returned as a `BTreeSet` (the
//! projection and every caller take one); the exposure's `ToolSearchModeError` (thrown in the
//! original) becomes a `RuntimeError` with the same message.

use std::collections::BTreeSet;

use zc_contracts::model::index::ModelToolContract;
use zc_contracts::model::model::Model;
use zc_contracts::model::{ModelInputMessage, ModelMessageRole};
use zc_contracts::tools::tool_search::{ResolvedToolSearchMode, ToolSearchExecutionContext};

use super::provider_mid_conversation_system::plain_message;
use super::provider_request_messages::{
    BuildProviderRequestMessagesInput, ProviderRequestMessageProjectionResult,
    build_provider_request_messages,
};
use crate::agent::message_history::{RuntimeMessageEntry, RuntimeMessageMessageEntry};
use crate::runtime::types::{
    AgentRuntimeConfigToolSearch, MidConversationSystemConfig, MidConversationSystemMode,
    RuntimeError,
};
use crate::tool::registry::ToolRegistry;
use crate::tool::search::exposure::{
    BuildToolExposureInput, ToolExposureReason, build_tool_exposure,
};

/// `RequestRuntime`: the two configuration values a request needs.
#[derive(Debug, Clone, Default)]
pub struct RuntimeProviderRequestHost {
    /// `config.midConversationSystem`.
    pub mid_conversation_system: Option<MidConversationSystemConfig>,
    /// `config.toolSearch`.
    pub tool_search: Option<AgentRuntimeConfigToolSearch>,
}

/// `MessageProjectionInput`.
#[derive(Clone, Copy)]
pub struct MessageProjectionInput<'a> {
    /// `entries`.
    pub entries: &'a [RuntimeMessageEntry],
    /// `applyCacheControl`.
    pub apply_cache_control: Option<bool>,
    /// `skipCacheWrite`.
    pub skip_cache_write: Option<bool>,
    /// `model`.
    pub model: &'a dyn Model,
    /// `loadedToolCallIds`.
    pub loaded_tool_call_ids: Option<&'a BTreeSet<String>>,
}

// Root cause of a bug: when auxiliary requests assembled history and tools separately, they
// kept references by model capability but sent `tools: []`. Request preparation makes one
// ToolSearch decision over the whole scoped catalog first, then gives the projection and the
// sender matching results.

/// The input of [`prepare_runtime_provider_request`]: `MessageProjectionInput & { tools,
/// registry?, prompt? }`.
#[derive(Clone)]
pub struct PrepareRuntimeProviderRequestInput<'a> {
    /// `model`.
    pub model: &'a dyn Model,
    /// `tools`.
    pub tools: &'a [ModelToolContract],
    /// `registry?` (`Pick<ToolRegistry, "get">`).
    pub registry: Option<&'a dyn ToolRegistry>,
    /// `entries`.
    pub entries: &'a [RuntimeMessageEntry],
    /// `prompt?`.
    pub prompt: Option<String>,
    /// `applyCacheControl?`.
    pub apply_cache_control: Option<bool>,
    /// `skipCacheWrite?`.
    pub skip_cache_write: Option<bool>,
}

/// `request` of the prepared request.
#[derive(Debug, Clone)]
pub struct PreparedRuntimeProviderRequestBody {
    /// `messages`.
    pub messages: Vec<ModelInputMessage>,
    /// `tools`.
    pub tools: Vec<ModelToolContract>,
    /// `toolSearchEnabled`.
    pub tool_search_enabled: bool,
}

/// The value `prepareRuntimeProviderRequest` returns.
#[derive(Clone)]
pub struct PreparedRuntimeProviderRequest {
    /// `request`.
    pub request: PreparedRuntimeProviderRequestBody,
    /// `projection`.
    pub projection: ProviderRequestMessageProjectionResult,
    /// `entries`.
    pub entries: Vec<RuntimeMessageEntry>,
    /// `loadedToolCallIds`.
    pub loaded_tool_call_ids: BTreeSet<String>,
    /// `toolSearch`.
    pub tool_search: ToolSearchExecutionContext,
    /// `reason`.
    pub reason: ToolExposureReason,
}

/// `prepareRuntimeProviderRequest`.
pub fn prepare_runtime_provider_request(
    runtime: &RuntimeProviderRequestHost,
    input: PrepareRuntimeProviderRequestInput<'_>,
) -> Result<PreparedRuntimeProviderRequest, RuntimeError> {
    let exposure = build_tool_exposure(BuildToolExposureInput {
        model: input.model,
        mode: runtime
            .tool_search
            .as_ref()
            .and_then(|tool_search| tool_search.mode),
        tools: input.tools,
        registry: input.registry,
        entries: input.entries,
    })
    .map_err(|error| RuntimeError::new(error.message))?;
    let loaded_tool_call_ids: BTreeSet<String> =
        exposure.loaded_tool_call_ids.iter().cloned().collect();
    let mut entries = exposure.entries.clone();
    if let Some(prompt) = input.prompt {
        entries.push(RuntimeMessageEntry::Message(RuntimeMessageMessageEntry {
            kind: None,
            message: plain_message(ModelMessageRole::User, prompt),
            metadata: None,
            tokens: None,
            query_scope: None,
        }));
    }
    let projection = build_runtime_provider_request_messages(
        runtime,
        MessageProjectionInput {
            entries: &entries,
            model: input.model,
            loaded_tool_call_ids: Some(&loaded_tool_call_ids),
            apply_cache_control: input.apply_cache_control,
            skip_cache_write: input.skip_cache_write,
        },
    )?;
    Ok(PreparedRuntimeProviderRequest {
        request: PreparedRuntimeProviderRequestBody {
            messages: projection.messages.clone(),
            tools: exposure.tools,
            tool_search_enabled: exposure.context.mode == ResolvedToolSearchMode::Native,
        },
        projection,
        entries: exposure.entries,
        // The record projection re-renders after filtering Continue; it reuses the references
        // of this request so that no success notice is lost and history is not scanned again.
        loaded_tool_call_ids,
        tool_search: exposure.context,
        reason: exposure.reason,
    })
}

/// `buildRuntimeProviderRequestMessages`: only renders the messages, for the record projection
/// and history estimates of a prepared request; it does not guess the tool state again.
pub fn build_runtime_provider_request_messages(
    runtime: &RuntimeProviderRequestHost,
    input: MessageProjectionInput<'_>,
) -> Result<ProviderRequestMessageProjectionResult, RuntimeError> {
    let use_mid_conversation_system = runtime
        .mid_conversation_system
        .as_ref()
        .and_then(|config| config.mode)
        == Some(MidConversationSystemMode::Force)
        || input.model.properties().supports_mid_conversation_system;
    build_provider_request_messages(BuildProviderRequestMessagesInput {
        entries: input.entries,
        apply_cache_control: input.apply_cache_control,
        skip_cache_write: input.skip_cache_write,
        use_mid_conversation_system: Some(use_mid_conversation_system),
        loaded_tool_call_ids: input.loaded_tool_call_ids,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_contracts::model::index::{
        ModelErrorCode, ModelId, ModelProtocolError, ModelProviderId, create_model_id,
        create_model_provider_id,
    };
    use zc_contracts::model::invocation_context::ModelInvocationContext;
    use zc_contracts::model::model::{
        ModelEventStream, ModelOptionSpecs, ModelOptions, ModelProperties, ModelRequest,
        ModelResult,
    };
    use zc_contracts::tools::tool_search::ToolSearchMode;

    use super::*;

    struct ScriptedModel {
        provider_id: ModelProviderId,
        model_id: ModelId,
        properties: ModelProperties,
        option_specs: ModelOptionSpecs,
        options: ModelOptions,
    }

    fn scripted_model() -> ScriptedModel {
        ScriptedModel {
            provider_id: create_model_provider_id("test").expect("provider id"),
            model_id: create_model_id("m").expect("model id"),
            properties: serde_json::from_value(json!({
                "requiresMfjsToolSchema": false,
                "contextWindow": 200000,
                "inputFormat": {
                    "supportsText": true, "supportsImage": false, "supportsVideo": false,
                    "supportsAudio": false, "supportsPdf": false
                },
                "outputFormat": { "supportsText": true },
                "supportsToolCall": true,
                "supportsJsonSchemaOutput": false,
                "supportsNativeWebSearch": false,
                "supportsMidConversationSystem": false
            }))
            .expect("properties"),
            // `map` is a field of the Rust mirror only (the original's specs carry none).
            option_specs: serde_json::from_value(json!({
                "reasoningLevel": { "values": ["low", "high"], "map": "" },
                "maxOutputTokens": { "max": 32000, "map": "" }
            }))
            .expect("option specs"),
            options: serde_json::from_value(json!({})).expect("options"),
        }
    }

    impl Model for ScriptedModel {
        fn provider_id(&self) -> &ModelProviderId {
            &self.provider_id
        }
        fn model_id(&self) -> &ModelId {
            &self.model_id
        }
        fn properties(&self) -> &ModelProperties {
            &self.properties
        }
        fn option_specs(&self) -> &ModelOptionSpecs {
            &self.option_specs
        }
        fn options(&self) -> &ModelOptions {
            &self.options
        }
        fn bind(&self, _options: Option<ModelOptions>) -> Box<dyn Model> {
            Box::new(scripted_model())
        }
        fn generate_text(
            &self,
            _request: &ModelRequest,
            _invocation: &ModelInvocationContext,
        ) -> Result<ModelResult, ModelProtocolError> {
            Err(ModelProtocolError::new(
                ModelErrorCode::InvalidModelRequest,
                "the scripted model sends nothing",
                None,
            ))
        }
        fn stream_text(
            &self,
            _request: &ModelRequest,
            _invocation: &ModelInvocationContext,
        ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError> {
            Err(ModelProtocolError::new(
                ModelErrorCode::InvalidModelRequest,
                "the scripted model sends nothing",
                None,
            ))
        }
    }

    // Pinned by `lanes/t6/run6_probe.ts` (rows `prep none`, `prep off`, `prep local`, run
    // 2026-12-08).
    #[test]
    fn prepares_one_tool_search_decision_like_the_original() {
        let model = scripted_model();
        let tools: Vec<ModelToolContract> = ["Read", "ToolSearch", "DeferredToolCall", "mcp__s__t"]
            .iter()
            .map(|name| {
                serde_json::from_value(json!({
                    "name": name, "description": name, "inputSchema": {"type": "object"}
                }))
                .expect("contract")
            })
            .collect();
        let entries = vec![RuntimeMessageEntry::Message(RuntimeMessageMessageEntry {
            kind: None,
            message: plain_message(ModelMessageRole::User, "hello".to_string()),
            metadata: None,
            tokens: None,
            query_scope: None,
        })];
        let cases = [
            (None, "provider_disabled"),
            (Some(ToolSearchMode::Off), "provider_disabled"),
            (Some(ToolSearchMode::Local), "no_deferred_tools"),
        ];
        for (mode, reason) in cases {
            let host = RuntimeProviderRequestHost {
                mid_conversation_system: None,
                tool_search: mode.map(|mode| AgentRuntimeConfigToolSearch { mode: Some(mode) }),
            };
            let prepared = prepare_runtime_provider_request(
                &host,
                PrepareRuntimeProviderRequestInput {
                    model: &model,
                    tools: &tools,
                    registry: None,
                    entries: &entries,
                    prompt: Some("summarize".to_string()),
                    apply_cache_control: Some(false),
                    skip_cache_write: None,
                },
            )
            .expect("prepared");
            let names: Vec<&str> = prepared
                .request
                .tools
                .iter()
                .map(|tool| tool.name.as_str())
                .collect();
            assert_eq!(names, ["Read", "mcp__s__t"], "{mode:?}");
            assert!(!prepared.request.tool_search_enabled);
            assert_eq!(prepared.reason.as_str(), reason, "{mode:?}");
            assert_eq!(prepared.tool_search.mode, ResolvedToolSearchMode::Off);
            assert_eq!(prepared.entries.len(), 1);
            assert!(prepared.loaded_tool_call_ids.is_empty());
            assert_eq!(
                serde_json::to_value(&prepared.request.messages).expect("messages"),
                json!([
                    {"role": "user", "content": "hello"},
                    {"role": "user", "content": "summarize"}
                ])
            );
        }
    }
}
