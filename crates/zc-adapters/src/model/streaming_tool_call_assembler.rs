//! Port of `apps/zcode-cli/packages/adapters/src/model/streaming-tool-call-assembler.ts`
//! (117 lines): normalizes the tool events of a stream and emits each final tool call once.
//!
//! Differences from the TypeScript: `handle` returns a `Result` (the TypeScript throws the
//! tool-name validation error); the maps keep insertion order as `Vec`s, which is what
//! `snapshotNormalizedToolCalls` reads.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use zc_contracts::Logger;
use zc_contracts::model::index::{ModelStreamEvent, ModelToolCall};

use super::errors::AiSdkModelAdapterError;
use super::tool_call_validation::normalize_model_tool_name;
use super::tool_input_normalization::{
    ModelToolInput, NormalizeModelToolInputOptions, ToolInputSource, normalize_model_tool_input,
};

/// `StreamingToolCallAssemblerOptions`.
#[derive(Clone, Default)]
pub struct StreamingToolCallAssemblerOptions {
    /// The logger.
    pub logger: Option<Arc<dyn Logger>>,
}

/// `StreamingToolCallAssembler`.
#[derive(Default)]
pub struct StreamingToolCallAssembler {
    completed_streaming_input_ids: HashSet<String>,
    logger: Option<Arc<dyn Logger>>,
    normalized_tool_calls: Vec<ModelToolCall>,
    provider_executed_by_id: Vec<(String, bool)>,
    streaming_input_ids: HashSet<String>,
}

type HandleResult = Result<Vec<ModelStreamEvent>, Box<AiSdkModelAdapterError>>;

fn name_context(
    provider_executed: Option<bool>,
    stream_event_type: &str,
    tool_call_id: &str,
) -> Map<String, Value> {
    let mut context = Map::new();
    if let Some(provider_executed) = provider_executed {
        context.insert("providerExecuted".into(), json!(provider_executed));
    }
    context.insert("source".into(), json!("streamText"));
    context.insert("streamEventType".into(), json!(stream_event_type));
    context.insert("toolCallId".into(), json!(tool_call_id));
    context
}

impl StreamingToolCallAssembler {
    /// `new StreamingToolCallAssembler(options)`.
    pub fn new(options: StreamingToolCallAssemblerOptions) -> Self {
        StreamingToolCallAssembler {
            logger: options.logger,
            ..Default::default()
        }
    }

    fn has_normalized(&self, id: &str) -> bool {
        self.normalized_tool_calls.iter().any(|call| call.id == id)
    }

    /// `snapshotNormalizedToolCalls`.
    pub fn snapshot_normalized_tool_calls(&self) -> Vec<ModelToolCall> {
        self.normalized_tool_calls.clone()
    }

    /// `handle`.
    pub fn handle(&mut self, event: ModelStreamEvent) -> HandleResult {
        match event {
            ModelStreamEvent::ToolInputStart {
                id,
                tool_name,
                provider_executed,
            } => self.handle_tool_input_start(id, tool_name, provider_executed),
            ModelStreamEvent::ToolInputDelta { ref id, .. } => Ok(if self.has_normalized(id) {
                Vec::new()
            } else {
                vec![event]
            }),
            ModelStreamEvent::ToolInputEnd { id } => Ok(self.handle_tool_input_end(id)),
            ModelStreamEvent::ToolCall { tool_call } => self.handle_tool_call(tool_call),
            ModelStreamEvent::Finish { .. } => {
                let mut events = self.flush();
                events.push(event);
                Ok(events)
            }
            other => Ok(vec![other]),
        }
    }

    /// `flush`.
    pub fn flush(&mut self) -> Vec<ModelStreamEvent> {
        self.completed_streaming_input_ids.clear();
        self.provider_executed_by_id.clear();
        self.streaming_input_ids.clear();
        Vec::new()
    }

    fn handle_tool_input_start(
        &mut self,
        id: String,
        tool_name: String,
        provider_executed: Option<bool>,
    ) -> HandleResult {
        if self.has_normalized(&id) {
            return Ok(Vec::new());
        }

        let tool_name = normalize_model_tool_name(
            &Value::String(tool_name),
            name_context(provider_executed, "tool_input_start", &id),
        )?;
        if let Some(provider_executed) = provider_executed {
            self.provider_executed_by_id.retain(|(key, _)| *key != id);
            self.provider_executed_by_id
                .push((id.clone(), provider_executed));
        }
        self.streaming_input_ids.insert(id.clone());
        Ok(vec![ModelStreamEvent::ToolInputStart {
            id,
            tool_name,
            provider_executed,
        }])
    }

    fn handle_tool_input_end(&mut self, id: String) -> Vec<ModelStreamEvent> {
        if self.has_normalized(&id) {
            return Vec::new();
        }
        self.completed_streaming_input_ids.insert(id.clone());
        vec![ModelStreamEvent::ToolInputEnd { id }]
    }

    fn handle_tool_call(&mut self, tool_call: ModelToolCall) -> HandleResult {
        if self.has_normalized(&tool_call.id) {
            return Ok(Vec::new());
        }
        if self.streaming_input_ids.contains(&tool_call.id)
            && !self.completed_streaming_input_ids.contains(&tool_call.id)
        {
            // Once the streaming input lifecycle has begun, the final call cannot replace a
            // missing tool-input-end; only the "first parsable JSON" synthesis is removed, the
            // existing end gate is unchanged.
            return Ok(Vec::new());
        }

        let provider_executed = tool_call.provider_executed.or_else(|| {
            self.provider_executed_by_id
                .iter()
                .find(|(key, _)| *key == tool_call.id)
                .map(|(_, value)| *value)
        });
        let tool_name = normalize_model_tool_name(
            &Value::String(tool_call.name.clone()),
            name_context(provider_executed, "tool_call", &tool_call.id),
        )?;
        let input = match tool_call.input.clone() {
            Value::String(text) => ModelToolInput::Text(text),
            other => ModelToolInput::Value(other),
        };
        let normalized_tool_call = ModelToolCall {
            input: normalize_model_tool_input(
                input,
                &NormalizeModelToolInputOptions {
                    logger: self.logger.clone(),
                    source: ToolInputSource::StreamText,
                    tool_name: Some(tool_name.clone()),
                },
            ),
            name: tool_name,
            // The streaming start may carry the provider-executed flag the final call omits;
            // only that metadata is restored here.
            provider_executed,
            ..tool_call
        };
        self.completed_streaming_input_ids
            .remove(&normalized_tool_call.id);
        self.provider_executed_by_id
            .retain(|(key, _)| *key != normalized_tool_call.id);
        self.streaming_input_ids.remove(&normalized_tool_call.id);
        self.normalized_tool_calls
            .push(normalized_tool_call.clone());
        Ok(vec![ModelStreamEvent::ToolCall {
            tool_call: normalized_tool_call,
        }])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn final_call_waits_for_input_end_and_is_emitted_once() {
        let mut assembler = StreamingToolCallAssembler::new(Default::default());
        let call = ModelToolCall {
            id: "c".into(),
            name: " Read ".into(),
            input: json!("{\"a\":1}"),
            provider_executed: None,
        };
        let start = assembler
            .handle(ModelStreamEvent::ToolInputStart {
                id: "c".into(),
                tool_name: " Read ".into(),
                provider_executed: Some(false),
            })
            .unwrap_or_default();
        assert_eq!(
            serde_json::to_string(&start).unwrap_or_default(),
            r#"[{"type":"tool_input_start","id":"c","toolName":"Read","providerExecuted":false}]"#
        );
        let early = assembler
            .handle(ModelStreamEvent::ToolCall {
                tool_call: call.clone(),
            })
            .unwrap_or_default();
        assert!(early.is_empty());
        assembler
            .handle(ModelStreamEvent::ToolInputEnd { id: "c".into() })
            .unwrap_or_default();
        let done = assembler
            .handle(ModelStreamEvent::ToolCall {
                tool_call: call.clone(),
            })
            .unwrap_or_default();
        assert_eq!(
            serde_json::to_string(&done).unwrap_or_default(),
            r#"[{"type":"tool_call","toolCall":{"id":"c","name":"Read","input":{"a":1},"providerExecuted":false}}]"#
        );
        assert!(
            assembler
                .handle(ModelStreamEvent::ToolCall { tool_call: call })
                .unwrap_or_default()
                .is_empty()
        );
    }
}
