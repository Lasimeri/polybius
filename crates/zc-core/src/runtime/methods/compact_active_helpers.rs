//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/compact-active-helpers.ts`: the
//! errors of a summary request (too long, context overflow by finish reason, a tool call, an
//! empty summary) and the cleanup of its answer.
//!
//! Differences: `persistCompactTimelineEvent` and `buildCompactSummaryRequestMessages` belong to
//! the runtime and the provider-request builder, which are not ported; the caller of
//! [`super::compact_active::compact_active_conversation`] persists the timeline and builds the
//! request messages. `createModelContextExceededFinishError` (model-errors.ts, not ported and not
//! lane t2's) is here. A summary's tool calls are read from the result (`extractToolCallsFromResult`).

use serde_json::{Map, Value};
use zc_contracts::errors::index::{
    CoreError, CoreErrorType, CreateCoreErrorOptions, create_core_error,
};

use super::compact_summary_model_request::{
    CompactSummaryResult, is_model_context_exceeded_marker,
};
use crate::compact::manual::COMPACT_PROMPT_TOO_LONG_USER_MESSAGE;
use crate::compact::prompt::format_compact_summary;

/// The error of a summary answer that calls a tool.
pub const COMPACT_TOOL_USE_DENIAL_MESSAGE: &str = "Tool use is not allowed during compaction";
/// Its decision reason.
pub const COMPACT_TOOL_USE_DENIAL_REASON: &str =
    "compaction agent should only produce text summary";
/// The error of an empty summary.
pub const COMPACT_EMPTY_SUMMARY_MESSAGE: &str = "Failed to generate compact summary";
/// The error of a request that overflowed the window by its finish reason.
pub const MODEL_CONTEXT_EXCEEDED_FINISH_MESSAGE: &str =
    "Model request exceeded the provider context window.";

fn context(fields: &[(&str, Value)]) -> Map<String, Value> {
    fields
        .iter()
        .map(|(key, value)| (key.to_string(), value.clone()))
        .collect()
}

/// `createCompactPromptTooLongError`: the summary request stayed too long after its retries.
/// Not retryable: the compaction already retried with less history, so the automatic retry
/// must not multiply it.
pub fn create_compact_prompt_too_long_error(
    attempt: i64,
    pre_compact_token_count: i64,
) -> CoreError {
    create_core_error(
        CoreErrorType::ModelContextExceeded,
        COMPACT_PROMPT_TOO_LONG_USER_MESSAGE,
        Some(CreateCoreErrorOptions {
            cause: None,
            context: Some(context(&[
                ("compactPromptTooLongAttempts", Value::from(attempt)),
                ("preCompactTokenCount", Value::from(pre_compact_token_count)),
            ])),
            recoverable: Some(true),
            retryable: Some(false),
        }),
    )
}

/// `createModelContextExceededFinishError` (model-errors.ts).
pub fn create_model_context_exceeded_finish_error(
    finish_reason: Option<&str>,
    raw_finish_reason: Option<&str>,
) -> CoreError {
    let text = |value: Option<&str>| value.map_or(Value::Null, Value::from);
    let mut fields = Map::new();
    if finish_reason.is_some() {
        fields.insert("finishReason".to_string(), text(finish_reason));
    }
    if raw_finish_reason.is_some() {
        fields.insert("rawFinishReason".to_string(), text(raw_finish_reason));
    }
    create_core_error(
        CoreErrorType::ModelContextExceeded,
        MODEL_CONTEXT_EXCEEDED_FINISH_MESSAGE,
        Some(CreateCoreErrorOptions {
            cause: None,
            context: Some(fields),
            recoverable: Some(true),
            retryable: Some(true),
        }),
    )
}

/// `createCompactContextExceededFinishError`: an answer whose finish reason reports an overflow,
/// or an empty answer cut by its length (some models finish a summary that way when the input
/// left no room).
pub fn create_compact_context_exceeded_finish_error(
    result: &CompactSummaryResult,
) -> Option<CoreError> {
    let raw = result.raw_finish_reason.as_deref();
    if !is_model_context_exceeded_marker(Some(&result.finish_reason))
        && !is_model_context_exceeded_marker(raw)
        && !is_compact_empty_length_finish(result)
    {
        return None;
    }
    Some(create_model_context_exceeded_finish_error(
        Some(&result.finish_reason),
        raw,
    ))
}

fn is_compact_empty_length_finish(result: &CompactSummaryResult) -> bool {
    let trim = |text: &str| {
        text.trim_matches(zc_json::number::is_js_whitespace)
            .to_string()
    };
    trim(&result.finish_reason).to_lowercase() == "length" && trim(&result.text).is_empty()
}

/// `formatCompactSummaryOrThrow`: a tool call in the answer fails the compaction (not
/// retryable); an empty cleaned summary fails it (retryable).
pub fn format_compact_summary_or_throw(
    result: &CompactSummaryResult,
) -> Result<String, Box<CoreError>> {
    if !result.tool_call_names.is_empty() {
        let mut decision_reason = Map::new();
        decision_reason.insert(
            "reason".to_string(),
            Value::from(COMPACT_TOOL_USE_DENIAL_REASON),
        );
        decision_reason.insert("type".to_string(), Value::from("other"));
        return Err(Box::new(create_core_error(
            CoreErrorType::ModelError,
            COMPACT_TOOL_USE_DENIAL_MESSAGE,
            Some(CreateCoreErrorOptions {
                cause: None,
                context: Some(context(&[
                    ("behavior", Value::from("deny")),
                    ("decisionReason", Value::Object(decision_reason)),
                    ("toolNames", Value::from(result.tool_call_names.clone())),
                ])),
                recoverable: Some(true),
                retryable: Some(false),
            }),
        )));
    }

    let summary = format_compact_summary(Some(&result.text));
    if summary.is_empty() {
        return Err(Box::new(create_core_error(
            CoreErrorType::ModelError,
            COMPACT_EMPTY_SUMMARY_MESSAGE,
            Some(CreateCoreErrorOptions {
                recoverable: Some(true),
                retryable: Some(true),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    }
    Ok(summary)
}

/// The two functions of compact-active-helpers.ts that take the runtime or its provider-request
/// builder (lane t5, thirteenth run); the screen's code above is unchanged.
pub mod on_runtime {
    use std::collections::BTreeSet;

    use zc_contracts::compact::index::CompactTimelinePayload;
    use zc_contracts::events::session_events::{SessionEvent, SessionEventType};
    use zc_contracts::model::index::{ModelInputMessage, ModelMessageContent, ModelMessageRole};
    use zc_contracts::tracing::tracer::TraceContext;

    use crate::agent::message_history::{RuntimeMessageEntry, RuntimeMessageMessageEntry};
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::helpers::provider_request_messages::{
        BuildProviderRequestMessagesInput, build_provider_request_messages,
    };
    use crate::runtime::methods::compact_persistence::persist_compact_timeline;
    use crate::runtime::methods::events::{append_event, create_event};
    use crate::runtime::types::RuntimeError;

    /// `persistCompactTimelineEvent(runtime, type, payload, traceContext, events)`.
    pub fn persist_compact_timeline_event(
        runtime: &AgentRuntime,
        type_: SessionEventType,
        payload: &CompactTimelinePayload,
        trace_context: &TraceContext,
        events: &mut Vec<SessionEvent>,
    ) -> Result<(), RuntimeError> {
        persist_compact_timeline(runtime, payload, trace_context)?;
        let event = create_event(
            runtime,
            type_,
            serde_json::to_value(payload).unwrap_or(serde_json::Value::Null),
            trace_context,
        );
        append_event(runtime, event.clone(), trace_context)?;
        events.push(event);
        Ok(())
    }

    /// The options of `buildCompactSummaryRequestMessages`.
    #[derive(Debug, Clone, Default)]
    pub struct BuildCompactSummaryRequestMessagesOptions<'a> {
        /// `useMidConversationSystem?`.
        pub use_mid_conversation_system: Option<bool>,
        /// `loadedToolCallIds?`.
        pub loaded_tool_call_ids: Option<&'a BTreeSet<String>>,
    }

    /// `buildCompactSummaryRequestMessages(entriesForSummary, compactPrompt, options?)`.
    pub fn build_compact_summary_request_messages(
        entries_for_summary: &[RuntimeMessageEntry],
        compact_prompt: &str,
        options: BuildCompactSummaryRequestMessagesOptions<'_>,
    ) -> Result<Vec<ModelInputMessage>, RuntimeError> {
        let mut entries = entries_for_summary.to_vec();
        entries.push(RuntimeMessageEntry::Message(RuntimeMessageMessageEntry {
            kind: None,
            message: crate::agent::message_history::ModelInputMessage {
                role: ModelMessageRole::User,
                content: ModelMessageContent::Text(compact_prompt.to_string()),
                cache_control: None,
                tool_calls: None,
                tool_call_id: None,
                tool_name: None,
                model_call_wrapper: None,
                is_error: None,
                provider_id: None,
                model_id: None,
            },
            metadata: None,
            tokens: None,
            query_scope: None,
        }));
        Ok(
            build_provider_request_messages(BuildProviderRequestMessagesInput {
                entries: &entries,
                apply_cache_control: Some(true),
                skip_cache_write: Some(true),
                use_mid_conversation_system: options.use_mid_conversation_system,
                loaded_tool_call_ids: options.loaded_tool_call_ids,
            })?
            .messages,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(text: &str, finish: &str) -> CompactSummaryResult {
        CompactSummaryResult {
            text: text.to_string(),
            finish_reason: finish.to_string(),
            ..CompactSummaryResult::default()
        }
    }

    #[test]
    fn answers_fail_as_the_original() {
        let tool = CompactSummaryResult {
            tool_call_names: vec!["Read".to_string()],
            ..result("<summary>s</summary>", "tool-calls")
        };
        let error = format_compact_summary_or_throw(&tool).expect_err("a tool call fails");
        assert_eq!(
            (error.message.as_str(), error.retryable),
            (COMPACT_TOOL_USE_DENIAL_MESSAGE, false)
        );
        assert_eq!(error.type_.as_str(), "model_error");
        let empty = format_compact_summary_or_throw(&result("<analysis>x</analysis>", "stop"))
            .expect_err("an empty summary fails");
        assert_eq!(
            (empty.message.as_str(), empty.retryable),
            (COMPACT_EMPTY_SUMMARY_MESSAGE, true)
        );
        assert_eq!(
            format_compact_summary_or_throw(&result("<summary>ok</summary>", "stop"))
                .ok()
                .as_deref(),
            Some("Summary:\nok")
        );
    }

    #[test]
    fn overflow_by_finish_reason() {
        assert!(create_compact_context_exceeded_finish_error(&result("s", "stop")).is_none());
        assert!(create_compact_context_exceeded_finish_error(&result("s", "length")).is_none());
        let empty = create_compact_context_exceeded_finish_error(&result(" ", "length"))
            .expect("an empty length finish is an overflow");
        assert_eq!(empty.message, MODEL_CONTEXT_EXCEEDED_FINISH_MESSAGE);
        let raw = CompactSummaryResult {
            raw_finish_reason: Some("model_context_window_exceeded".to_string()),
            ..result("s", "other")
        };
        assert!(create_compact_context_exceeded_finish_error(&raw).is_some());
        let too_long = create_compact_prompt_too_long_error(3, 6_013);
        assert_eq!(
            (too_long.message.as_str(), too_long.retryable),
            (COMPACT_PROMPT_TOO_LONG_USER_MESSAGE, false)
        );
        assert_eq!(too_long.type_.as_str(), "model_context_exceeded");
    }
}
