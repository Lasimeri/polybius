//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/turn-model-step-usage.ts` (201
//! lines): the usage fact of a main-turn model request, the query source of a task, the
//! committed usage baseline and the main-turn cache-hit aggregate. Written, not compiled
//! (wrapped).
//!
//! Differences, each forced by the port: the usage numbers are `Option<i64>` (integers already),
//! so `Number.isFinite` always holds and `Math.floor` is the identity; the aggregate counters are
//! the `u64` fields of `MainTurnCacheHitAggregate`.

pub use items::*;

mod items {
    use std::sync::Arc;

    use serde::Serialize;
    use zc_contracts::interfaces::session_store_port::MessageInfo;
    use zc_contracts::interfaces::shared::MessageId;
    use zc_contracts::model::index::{ModelMessageRole, ModelUsage};
    use zc_contracts::model::model::Model;
    use zc_contracts::tracing::tracer::TraceContext;

    use crate::agent::message_history::RuntimeMessageEntry;
    use crate::agent::message_history_usage::{
        PersistedTokenUsageBaseline, persisted_token_usage_baseline,
    };
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::deps::MessageWithParts;
    use crate::runtime::methods::turn_loop_state::RegularTurnLoopState;
    use crate::runtime::types::{MainTurnCacheHitAggregate, RuntimeError, RuntimeModelTextResult};

    /// `status: "completed" | "error" | "cancelled"`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum ModelUsageStatus {
        /// `"completed"`.
        Completed,
        /// `"error"`.
        Error,
        /// `"cancelled"`.
        Cancelled,
    }

    impl ModelUsageStatus {
        /// The wire string.
        pub fn as_str(self) -> &'static str {
            match self {
                ModelUsageStatus::Completed => "completed",
                ModelUsageStatus::Error => "error",
                ModelUsageStatus::Cancelled => "cancelled",
            }
        }
    }

    /// `RecordMainTurnModelUsageInput`.
    pub struct RecordMainTurnModelUsageOptions<'a> {
        /// `assistantMessageId`.
        pub assistant_message_id: MessageId,
        /// `error?`.
        pub error: Option<&'a RuntimeError>,
        /// `model`.
        pub model: Arc<dyn Model>,
        /// `modelTraceContext`.
        pub model_trace_context: TraceContext,
        /// `networkEventStartIndex`.
        pub network_event_start_index: usize,
        /// `result?`.
        pub result: Option<&'a RuntimeModelTextResult>,
        /// `startedAt`.
        pub started_at: i64,
        /// `status`.
        pub status: ModelUsageStatus,
        /// `toolCallCount?`.
        pub tool_call_count: Option<usize>,
    }

    /// `recordMainTurnModelUsage(runtime, state, input)`.
    pub fn record_main_turn_model_usage(
        runtime: &AgentRuntime,
        state: &mut RegularTurnLoopState,
        input: RecordMainTurnModelUsageOptions<'_>,
    ) -> Result<(), RuntimeError> {
        use zc_contracts::events::session_events::create_model_usage_summary_from_events;

        use crate::runtime::methods::usage_observability::{
            ModelUsageFactStatus, RecordModelUsageFactInput, record_model_usage_fact,
        };

        // The usage a failed request already reported is settled before recovery; the success
        // path keeps the existing count.
        if input.result.is_none() {
            let start = input.network_event_start_index.min(state.events.len());
            state.token_count += create_model_usage_summary_from_events(&state.events[start..])
                .map(|summary| summary.total_tokens)
                .unwrap_or(0);
        }
        let task_type = runtime.lock().config.task_type;
        record_model_usage_fact(
            runtime,
            RecordModelUsageFactInput {
                assistant_message_id: Some(input.assistant_message_id),
                attempt_index: None,
                error: input.error.cloned(),
                events: &state.events,
                // A model switch while running updates the session selection at once; reading it
                // again after the await would charge the old request's tokens to the new model.
                // Only the immutable snapshot of the step start is consumed here.
                model: input.model,
                network_event_start_index: input.network_event_start_index,
                parent_user_message_id: Some(state.current_user_message_id.clone()),
                query_source: query_source_for_task(task_type.map(|task_type| task_type.as_str()))
                    .to_owned(),
                result: input.result.cloned(),
                started_at: input.started_at,
                status: match input.status {
                    ModelUsageStatus::Completed => ModelUsageFactStatus::Completed,
                    ModelUsageStatus::Error => ModelUsageFactStatus::Error,
                    ModelUsageStatus::Cancelled => ModelUsageFactStatus::Cancelled,
                },
                tool_call_count: input.tool_call_count.map(|count| count as i64),
                trace_context: input.model_trace_context,
            },
        )
    }

    /// `querySourceForTask(taskType)`.
    pub fn query_source_for_task(task_type: Option<&str>) -> &'static str {
        match task_type {
            Some("subagent_child") => "subagent",
            Some("workflow_child") | Some("nested_workflow_child") => "workflow_child",
            _ => "main_turn",
        }
    }

    /// The result of [`find_latest_committed_assistant_usage`].
    #[derive(Clone, Debug, PartialEq)]
    pub struct LatestCommittedAssistantUsage {
        /// `messageIndex`.
        pub message_index: usize,
        /// `baseline`.
        pub baseline: PersistedTokenUsageBaseline,
    }

    /// `findLatestCommittedAssistantUsage(sourceEntries)`.
    pub fn find_latest_committed_assistant_usage(
        source_entries: &[Option<RuntimeMessageEntry>],
    ) -> Option<LatestCommittedAssistantUsage> {
        for (message_index, entry) in source_entries.iter().enumerate().rev() {
            let Some(RuntimeMessageEntry::Message(entry)) = entry else {
                continue;
            };
            if entry.message.role != ModelMessageRole::Assistant {
                continue;
            }
            if let Some(baseline) = persisted_token_usage_baseline(entry.tokens.as_ref()) {
                return Some(LatestCommittedAssistantUsage {
                    message_index,
                    baseline,
                });
            }
        }
        None
    }

    /// `mainTurnCacheHitAggregateFromMessages({ activeMessages, persistedMessages })`.
    pub fn main_turn_cache_hit_aggregate_from_messages(
        active_messages: &[MessageWithParts],
        persisted_messages: &[MessageWithParts],
    ) -> MainTurnCacheHitAggregate {
        let active_message_ids: std::collections::HashSet<String> = active_messages
            .iter()
            .map(|message| message.info.id().to_string())
            .collect();

        persisted_messages.iter().fold(
            MainTurnCacheHitAggregate::default(),
            |aggregate, message| {
                let MessageInfo::Assistant(assistant) = &message.info else {
                    return aggregate;
                };
                if !active_message_ids.contains(&message.info.id().to_string())
                    || assistant.summary == Some(true)
                {
                    return aggregate;
                }

                // activeMessages is the provider/context projection; the compact-preserved usage
                // may be zeroed there. The active ids only decide branch membership; the cache
                // aggregate must read the persisted raw tokens.
                let input_tokens = non_negative_integer(Some(assistant.tokens.input)).unwrap_or(0);
                let cache_read_tokens =
                    non_negative_integer(Some(assistant.tokens.cache.read)).unwrap_or(0);
                let cache_write_tokens =
                    non_negative_integer(Some(assistant.tokens.cache.write)).unwrap_or(0);
                if input_tokens <= 0 && cache_read_tokens <= 0 && cache_write_tokens <= 0 {
                    return aggregate;
                }

                MainTurnCacheHitAggregate {
                    request_count: aggregate.request_count + 1,
                    total_input_tokens: aggregate.total_input_tokens + input_tokens as u64,
                    total_cache_read_tokens: aggregate.total_cache_read_tokens
                        + cache_read_tokens as u64,
                    total_cache_write_tokens: aggregate.total_cache_write_tokens
                        + cache_write_tokens as u64,
                }
            },
        )
    }

    /// The object `recordMainTurnCacheHitUsage` returns (the ModelComplete `cacheHit`).
    #[derive(Clone, Debug, PartialEq, Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct MainTurnCacheHit {
        /// `inputTokens`.
        pub input_tokens: i64,
        /// `cacheReadTokens`.
        pub cache_read_tokens: i64,
        /// `cacheWriteTokens`.
        pub cache_write_tokens: i64,
        /// `latestHitRate` (`null` when no input).
        pub latest_hit_rate: Option<f64>,
        /// `hitRate` (`null` when no input).
        pub hit_rate: Option<f64>,
        /// `hitRateRequestCount`.
        pub hit_rate_request_count: u64,
        /// `totalInputTokens`.
        pub total_input_tokens: u64,
        /// `totalCacheReadTokens`.
        pub total_cache_read_tokens: u64,
        /// `totalCacheWriteTokens`.
        pub total_cache_write_tokens: u64,
    }

    /// `recordMainTurnCacheHitUsage(runtime, usage)`.
    pub fn record_main_turn_cache_hit_usage(
        runtime: &AgentRuntime,
        usage: &ModelUsage,
    ) -> Option<MainTurnCacheHit> {
        // AI SDK v6 already folds Anthropic cache read/write into inputTokens; the hit-rate
        // denominator is the total input, with no cache field added again to the denominator or
        // the context usage.
        let input_tokens = model_usage_input_window_tokens(usage).unwrap_or(0);
        let cache_read_tokens = non_negative_integer(usage.cache_read_tokens).unwrap_or(0);
        let cache_write_tokens = non_negative_integer(usage.cache_write_tokens).unwrap_or(0);
        if input_tokens <= 0 && cache_read_tokens <= 0 && cache_write_tokens <= 0 {
            return None;
        }

        let aggregate = {
            let mut internal = runtime.lock();
            let previous = internal.main_turn_cache_hit_aggregate;
            internal.main_turn_cache_hit_aggregate = MainTurnCacheHitAggregate {
                request_count: previous.request_count + 1,
                total_input_tokens: previous.total_input_tokens + input_tokens as u64,
                total_cache_read_tokens: previous.total_cache_read_tokens
                    + cache_read_tokens as u64,
                total_cache_write_tokens: previous.total_cache_write_tokens
                    + cache_write_tokens as u64,
            };
            internal.main_turn_cache_hit_aggregate
        };
        Some(MainTurnCacheHit {
            input_tokens,
            cache_read_tokens,
            cache_write_tokens,
            latest_hit_rate: (input_tokens > 0)
                .then(|| cache_read_tokens as f64 / input_tokens as f64),
            hit_rate: (aggregate.total_input_tokens > 0).then(|| {
                aggregate.total_cache_read_tokens as f64 / aggregate.total_input_tokens as f64
            }),
            hit_rate_request_count: aggregate.request_count,
            total_input_tokens: aggregate.total_input_tokens,
            total_cache_read_tokens: aggregate.total_cache_read_tokens,
            total_cache_write_tokens: aggregate.total_cache_write_tokens,
        })
    }

    /// `modelUsageInputWindowTokens(usage)`.
    pub fn model_usage_input_window_tokens(usage: &ModelUsage) -> Option<i64> {
        // The same algorithm as the contracts helper: the cache read of the current request is
        // folded into its input window, Anthropic style.
        if let Some(input_tokens) = positive_integer(usage.input_tokens) {
            // AI SDK v6's Anthropic inputTokens already is the total input (plain + cache
            // read/write); the provider-normalised input is used so that auto-compact and the UI
            // context meter never count the cache twice.
            return Some(input_tokens);
        }

        if let Some(total_tokens) = positive_integer(usage.total_tokens) {
            let output_tokens = non_negative_integer(usage.output_tokens).unwrap_or(0);
            return Some((total_tokens - output_tokens).max(0));
        }

        let cache_tokens = non_negative_integer(usage.cache_read_tokens).unwrap_or(0)
            + non_negative_integer(usage.cache_write_tokens).unwrap_or(0);
        (cache_tokens > 0).then_some(cache_tokens)
    }

    fn positive_integer(value: Option<i64>) -> Option<i64> {
        value.filter(|value| *value > 0)
    }

    fn non_negative_integer(value: Option<i64>) -> Option<i64> {
        value.filter(|value| *value >= 0)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use zc_contracts::model::index::ModelUsage;

    use super::*;

    // Values pinned by lanes/t10/turn_model_step_usage_probe.ts.
    #[test]
    fn query_source_and_input_window_match_the_original() {
        for (task, source) in [
            (None, "main_turn"),
            (Some("subagent_child"), "subagent"),
            (Some("workflow_child"), "workflow_child"),
            (Some("nested_workflow_child"), "workflow_child"),
            (Some("x"), "main_turn"),
        ] {
            assert_eq!(query_source_for_task(task), source);
        }
        for (usage, window) in [
            (
                json!({"inputTokens": 120, "outputTokens": 5, "totalTokens": 300}),
                Some(120),
            ),
            (
                json!({"inputTokens": 0, "outputTokens": 40, "totalTokens": 100}),
                Some(60),
            ),
            (json!({"outputTokens": 400, "totalTokens": 100}), Some(0)),
            (
                json!({"cacheReadTokens": 7, "cacheWriteTokens": 3}),
                Some(10),
            ),
            (json!({"cacheReadTokens": 0}), None),
            (json!({}), None),
        ] {
            let parsed: ModelUsage = serde_json::from_value(usage.clone()).unwrap();
            assert_eq!(model_usage_input_window_tokens(&parsed), window, "{usage}");
        }
    }
}
