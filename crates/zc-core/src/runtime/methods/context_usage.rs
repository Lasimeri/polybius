//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/context-usage.ts` (421 lines): the
//! context-usage snapshot of a model request (sections, tools, skills, messages, categories and
//! their breakdown), its log line, the steering-context log line and the message tail
//! diagnostics. Each function has the parameters and return type of the trait method of the same
//! name (`internal_methods.rs`), with `runtime: &AgentRuntime` first.
//!
//! Differences, each forced by the port:
//! - The snapshot is the original's `Record<string, unknown>`: a JSON object built with the
//!   original's key order (`serde_json` keeps insertion order in this workspace).
//! - `content.length` is the UTF-16 length (`zc_json::string::utf16_len`).
//! - The enum fields of a context section (`source`, `injectionTarget`, `cacheHint`) are written as
//!   their wire strings (`wire_string`).
//! - `buildModelMessageTailDiagnostics(messages, limit = 8)`: the trait passes `limit` as an
//!   optional JSON value; a non-number takes the default, as `undefined` does (any other value
//!   would make `slice` coerce it, which no caller does).
//!
//! - `buildModelMessageTailDiagnostics`: `slice(-limit)` is ported with its edge cases (a limit
//!   of 0 keeps every message, a negative limit drops that many from the front, a fraction is
//!   truncated), pinned by `lanes/t10/context_usage_tail_probe.ts`.
//! - Lane t6's `is_meta_user_context_message` and `find_latest_user_message_from_end` take the
//!   contracts' `ModelInputMessage`; the options carry the agent's (`message_history`), so the
//!   snapshot and the steering log convert with `contract_message` (request R-T10-9).
//!
//! The whole file compiles: group 1 (pure helpers and metric builders), group 2 (`on_runtime`:
//! tool, skill and role details), group 3 (`snapshot`: the snapshot, tail and log lines).

use serde::Serialize;
use serde_json::{Map, Value};
use zc_contracts::events::session_events::{
    ContextUsageBreakdownItem, ContextUsageBreakdownSource,
};

use crate::context::utils::estimate_tokens;
use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::internal_methods::ContextUsageMetricSize;
use crate::runtime::types::{
    ContextUsageCategory, ContextUsageCategorySource, ContextUsageConfidence, ContextUsageMetric,
    ContextUsageTokenMethod,
};

pub use on_runtime::{
    build_message_role_breakdown, build_skill_usage_details, build_tool_usage_detail,
};
pub(crate) use snapshot::contract_message;
pub use snapshot::{
    build_context_usage_snapshot, build_model_message_tail_diagnostics, log_context_usage_snapshot,
    log_model_request_steering_context,
};

/// Group 3: the snapshot, the message tail diagnostics and the two log lines.
mod snapshot {
    use serde_json::{Map, Value, json};
    use zc_contracts::interfaces::runtime_input_presentation::RuntimeInputPresentation;
    use zc_contracts::model::index::{ModelMessageRole, model_message_content_to_text};

    use crate::agent::message_history::{ModelInputMessage, RuntimeMessageEntry};
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::deps::trace_log_context;
    use crate::runtime::helpers::context_usage_breakdown::{
        ContextUsageSectionDetail, build_category_breakdown, message_role_contributor,
        section_contributor, skill_contributor, tool_contributor,
    };
    use crate::runtime::helpers::conversation::is_meta_user_context_message;
    use crate::runtime::helpers::steering::{
        find_latest_user_message_from_end, measure_utf8_bytes,
    };
    use crate::runtime::internal_methods::{
        ContextUsageMetricSize, ModelRequestSteeringContextOptions,
    };
    use crate::runtime::methods::context_usage_log_compact::compact_context_usage_snapshot;
    use crate::runtime::types::{
        ContextUsageCategory, ContextUsageCategorySource, ContextUsageConfidence,
        ContextUsageMetric, ContextUsageToolDetail, ContextUsageToolDetailSource,
        RunModelTextRequestOptions,
    };

    use super::{
        TOKENIZER, build_context_usage_category, build_message_role_breakdown,
        build_skill_usage_details, build_tool_usage_detail, estimated_metric_from_known,
        sum_metrics, wire_string,
    };

    /// The agent's `ModelInputMessage` as the contracts' one, for the helpers of lane t6 that
    /// take the contracts' type (the original's two interfaces are one structural type). Every
    /// field maps; `modelCallWrapper` has no contracts field and is not read by those helpers.
    pub(crate) fn contract_message(
        message: &ModelInputMessage,
    ) -> zc_contracts::model::index::ModelInputMessage {
        zc_contracts::model::index::ModelInputMessage {
            role: message.role,
            content: message.content.clone(),
            cache_control: message.cache_control,
            tool_calls: message.tool_calls.as_ref().map(|calls| {
                calls
                    .iter()
                    .map(|call| zc_contracts::model::index::ModelToolCall {
                        id: call.id.clone(),
                        name: call.name.clone(),
                        input: call.input.clone(),
                        provider_executed: None,
                    })
                    .collect()
            }),
            tool_call_id: message.tool_call_id.clone(),
            tool_name: message.tool_name.clone(),
            is_error: message.is_error,
            provider_id: message.provider_id.clone(),
            model_id: message.model_id.clone(),
        }
    }

    /// `logContextUsageSnapshot(options, snapshot = this.buildContextUsageSnapshot(options))`.
    pub fn log_context_usage_snapshot(
        runtime: &AgentRuntime,
        options: &RunModelTextRequestOptions,
        snapshot: Option<&Map<String, Value>>,
    ) {
        // The default parameter is evaluated even when no logger exists, as in the original.
        let built;
        let snapshot = match snapshot {
            Some(snapshot) => snapshot,
            None => {
                built = build_context_usage_snapshot(runtime, options);
                &built
            }
        };
        let Some(logger) = runtime.lock().logger.clone() else {
            return;
        };
        let mut fields = Map::new();
        fields.insert("event".into(), json!("context_usage_snapshot"));
        fields.insert("module".into(), json!("core.runtime"));
        fields.insert("status".into(), json!("completed"));
        fields.extend(compact_context_usage_snapshot(snapshot));
        let context = trace_log_context(&options.trace_context, Value::Object(fields));
        logger.debug("Context usage snapshot", Some(&context));
    }

    /// `logModelRequestSteeringContext(options)`.
    pub fn log_model_request_steering_context(
        runtime: &AgentRuntime,
        options: ModelRequestSteeringContextOptions<'_>,
    ) {
        if options.active_turn.is_none() && options.drained.is_none() {
            return;
        }

        let drained_count = options
            .drained
            .map_or(0, |drained| drained.pending_input_ids.len());
        let drained_tail: &[ModelInputMessage] = if drained_count > 0 {
            &options.messages[options.messages.len().saturating_sub(drained_count)..]
        } else {
            &[]
        };
        let drained_input_visible_at_tail = drained_count > 0
            && drained_tail.len() == drained_count
            && drained_tail
                .iter()
                .all(|message| message.role == ModelMessageRole::User);
        let message_tail = build_model_message_tail_diagnostics(runtime, options.messages, None);

        let Some(logger) = runtime.lock().logger.clone() else {
            return;
        };
        let contract_messages: Vec<_> = options.messages.iter().map(contract_message).collect();
        let mut fields = Map::new();
        let mut put = |key: &str, value: Value| {
            if !value.is_null() {
                fields.insert(key.to_owned(), value);
            }
        };
        put(
            "activeTurnId",
            json!(options.active_turn.map(|turn| turn.turn_id.clone())),
        );
        put(
            "activeTurnKind",
            json!(options.active_turn.map(|turn| turn.kind)),
        );
        put(
            "activeTurnQueueLength",
            json!(options.active_turn.map(|turn| turn.pending_inputs.len())),
        );
        put(
            "activeTurnSteerable",
            json!(options.active_turn.map(|turn| turn.steerable)),
        );
        put("drainedInputCount", json!(drained_count));
        put(
            "drainedInputVisibleAtTail",
            json!(drained_input_visible_at_tail),
        );
        put(
            "drainedPendingInputIds",
            json!(
                options
                    .drained
                    .map(|drained| drained.pending_input_ids.clone())
            ),
        );
        put("event", json!("model.request.steering_context"));
        put(
            "injectedMessageIds",
            json!(
                options
                    .drained
                    .map(|drained| drained.injected_message_ids.clone())
            ),
        );
        put(
            "latestUserMessageFromEnd",
            json!(find_latest_user_message_from_end(&contract_messages)),
        );
        put("messageCount", json!(options.messages.len()));
        put(
            "messageTailRoles",
            json!(
                message_tail
                    .iter()
                    .map(|message| message.get("role").cloned().unwrap_or(Value::Null))
                    .collect::<Vec<_>>()
            ),
        );
        put("messageTail", json!(message_tail));
        put("modelStepCount", json!(options.model_step_count));
        put("module", json!("core.runtime"));
        put("status", json!("completed"));
        let context = trace_log_context(options.trace_context, Value::Object(fields));
        logger.debug("Model request steering context", Some(&context));
    }

    /// `buildModelMessageTailDiagnostics(messages, limit = 8)`.
    pub fn build_model_message_tail_diagnostics(
        _runtime: &AgentRuntime,
        messages: &[ModelInputMessage],
        limit: Option<&Value>,
    ) -> Vec<Map<String, Value>> {
        // `messages.slice(-limit)`: the start is `-limit` truncated toward zero; a negative
        // start counts from the end, a start of 0 (limit 0) keeps every message.
        let limit = limit.and_then(Value::as_f64).unwrap_or(8.0);
        let length = messages.len() as f64;
        let start = -limit.trunc();
        let start = if start.is_nan() {
            0.0
        } else if start < 0.0 {
            (length + start).max(0.0)
        } else {
            start.min(length)
        } as usize;
        let tail = &messages[start..];
        let start_index = messages.len() - tail.len();
        tail.iter()
            .enumerate()
            .map(|(index, message)| {
                let mut entry = Map::new();
                entry.insert(
                    "contentBytes".into(),
                    json!(measure_utf8_bytes(&model_message_content_to_text(
                        &message.content
                    ))),
                );
                if let zc_contracts::model::index::ModelMessageContent::Blocks(blocks) =
                    &message.content
                {
                    entry.insert("contentBlockCount".into(), json!(blocks.len()));
                }
                let tool_call_count = message.tool_calls.as_ref().map_or(0, Vec::len);
                entry.insert("hasToolCalls".into(), json!(tool_call_count > 0));
                entry.insert("index".into(), json!(start_index + index));
                entry.insert("role".into(), json!(wire_string(&message.role)));
                entry.insert("toolCallCount".into(), json!(tool_call_count));
                if let Some(id) = &message.tool_call_id {
                    entry.insert("toolCallId".into(), json!(id));
                }
                if let Some(name) = &message.tool_name {
                    entry.insert("toolName".into(), json!(name));
                }
                entry
            })
            .collect()
    }

    /// `buildContextUsageSnapshot(options)`.
    pub fn build_context_usage_snapshot(
        runtime: &AgentRuntime,
        options: &RunModelTextRequestOptions,
    ) -> Map<String, Value> {
        let context_sections = runtime
            .lock()
            .latest_context_build_result
            .as_ref()
            .map(|result| result.sections.clone())
            .unwrap_or_default();
        let system_prompt_sections: Vec<ContextUsageSectionDetail> = context_sections
            .iter()
            .map(|section| ContextUsageSectionDetail {
                name: section.name.clone(),
                source: wire_string(&section.source),
                injection_target: wire_string(&section.injection_target),
                cache_hint: wire_string(&section.cache_hint),
                metric: estimated_metric_from_known(
                    runtime,
                    section.chars,
                    section.tokens,
                    ContextUsageConfidence::Medium,
                ),
            })
            .collect();
        let system_sections: Vec<_> = system_prompt_sections
            .iter()
            .filter(|section| {
                section.injection_target == "system"
                    && section.source != "skills"
                    && section.source != "tools"
            })
            .cloned()
            .collect();
        let meta_user_sections: Vec<_> = system_prompt_sections
            .iter()
            .filter(|section| section.injection_target == "meta_user" && section.source != "skills")
            .cloned()
            .collect();
        let skill_sections: Vec<_> = system_prompt_sections
            .iter()
            .filter(|section| section.source == "skills")
            .cloned()
            .collect();
        let tool_prompt_sections: Vec<_> = system_prompt_sections
            .iter()
            .filter(|section| section.source == "tools")
            .cloned()
            .collect();
        let tool_details: Vec<ContextUsageToolDetail> = options
            .tools
            .iter()
            .map(|tool| build_tool_usage_detail(runtime, tool))
            .collect();
        let system_tools: Vec<_> = tool_details
            .iter()
            .filter(|tool| tool.source == ContextUsageToolDetailSource::SystemTool)
            .cloned()
            .collect();
        let mcp_tools: Vec<_> = tool_details
            .iter()
            .filter(|tool| tool.source == ContextUsageToolDetailSource::McpTool)
            .cloned()
            .collect();
        let skill_details = build_skill_usage_details(runtime);
        let message_breakdown = build_message_role_breakdown(runtime, &options.messages);
        let conversation_messages: Vec<ModelInputMessage> = options
            .messages
            .iter()
            .enumerate()
            .filter(|(index, message)| {
                // Root cause: a new-round notification carries a wrapper but is not counted in
                // the ContextBuilder sections; it is counted back into Messages by its trusted
                // source so that it is not missed.
                message.role != ModelMessageRole::System
                    && (!is_meta_user_context_message(&contract_message(message))
                        || options
                            .source_entries
                            .as_ref()
                            .and_then(|entries| entries.get(*index))
                            .and_then(|entry| entry.as_ref())
                            .and_then(|entry| match entry {
                                RuntimeMessageEntry::Attachment(entry) => Some(&entry.metadata),
                                RuntimeMessageEntry::Message(entry) => entry.metadata.as_ref(),
                            })
                            .and_then(|metadata| metadata.input_presentation)
                            == Some(RuntimeInputPresentation::TaskNotification))
            })
            .map(|(_, message)| message.clone())
            .collect();
        let conversation_message_breakdown =
            build_message_role_breakdown(runtime, &conversation_messages);
        let sizes = |metrics: Vec<&ContextUsageMetric>| -> Vec<ContextUsageMetricSize> {
            metrics
                .into_iter()
                .map(|metric| ContextUsageMetricSize {
                    chars: metric.chars,
                    tokens: metric.tokens,
                })
                .collect()
        };
        let non_system_message_metric = sum_metrics(
            runtime,
            &sizes(
                conversation_message_breakdown
                    .iter()
                    .map(|m| &m.metric)
                    .collect(),
            ),
            ContextUsageConfidence::Medium,
        );

        let categories: Vec<ContextUsageCategory> = [
            build_context_usage_category(
                runtime,
                "System prompt",
                ContextUsageCategorySource::SystemPrompt,
                sum_metrics(
                    runtime,
                    &sizes(system_sections.iter().map(|s| &s.metric).collect()),
                    ContextUsageConfidence::Medium,
                ),
            ),
            build_context_usage_category(
                runtime,
                "Meta user context",
                ContextUsageCategorySource::MetaUserContext,
                sum_metrics(
                    runtime,
                    &sizes(meta_user_sections.iter().map(|s| &s.metric).collect()),
                    ContextUsageConfidence::Medium,
                ),
            ),
            build_context_usage_category(
                runtime,
                "Skills",
                ContextUsageCategorySource::Skills,
                sum_metrics(
                    runtime,
                    &sizes(skill_sections.iter().map(|s| &s.metric).collect()),
                    ContextUsageConfidence::Medium,
                ),
            ),
            build_context_usage_category(
                runtime,
                "Tool prompt",
                ContextUsageCategorySource::ToolPrompt,
                sum_metrics(
                    runtime,
                    &sizes(tool_prompt_sections.iter().map(|s| &s.metric).collect()),
                    ContextUsageConfidence::Medium,
                ),
            ),
            build_context_usage_category(
                runtime,
                "System tool schemas",
                ContextUsageCategorySource::SystemToolSchemas,
                sum_metrics(
                    runtime,
                    &sizes(system_tools.iter().map(|t| &t.metric).collect()),
                    ContextUsageConfidence::Low,
                ),
            ),
            build_context_usage_category(
                runtime,
                "MCP tool schemas",
                ContextUsageCategorySource::McpToolSchemas,
                sum_metrics(
                    runtime,
                    &sizes(mcp_tools.iter().map(|t| &t.metric).collect()),
                    ContextUsageConfidence::Low,
                ),
            ),
            build_context_usage_category(
                runtime,
                "Messages",
                ContextUsageCategorySource::Messages,
                non_system_message_metric,
            ),
        ]
        .into_iter()
        .filter(|category| category.metric.tokens > 0)
        .collect();
        let total_tokens: u64 = categories
            .iter()
            .map(|category| category.metric.tokens)
            .sum();
        let total_chars: u64 = categories
            .iter()
            .map(|category| category.metric.chars)
            .sum();
        let categories_with_percent: Vec<ContextUsageCategory> = categories
            .into_iter()
            .map(|category| {
                let percent_tokens = if total_tokens > 0 {
                    category.metric.tokens as f64 / total_tokens as f64
                } else {
                    0.0
                };
                ContextUsageCategory {
                    percent_tokens,
                    ..category
                }
            })
            .collect();
        let category_by_source: Vec<(ContextUsageCategorySource, ContextUsageCategory)> =
            categories_with_percent
                .iter()
                .map(|category| (category.source, category.clone()))
                .collect();
        let category_breakdown: Vec<_> = [
            build_category_breakdown(
                &category_by_source,
                ContextUsageCategorySource::SystemPrompt,
                system_sections
                    .iter()
                    .map(|s| section_contributor(ContextUsageCategorySource::SystemPrompt, s))
                    .collect(),
            ),
            build_category_breakdown(
                &category_by_source,
                ContextUsageCategorySource::MetaUserContext,
                meta_user_sections
                    .iter()
                    .map(|s| section_contributor(ContextUsageCategorySource::MetaUserContext, s))
                    .collect(),
            ),
            build_category_breakdown(
                &category_by_source,
                ContextUsageCategorySource::Skills,
                skill_details
                    .iter()
                    .map(|s| skill_contributor(ContextUsageCategorySource::Skills, s))
                    .collect(),
            ),
            build_category_breakdown(
                &category_by_source,
                ContextUsageCategorySource::ToolPrompt,
                tool_prompt_sections
                    .iter()
                    .map(|s| section_contributor(ContextUsageCategorySource::ToolPrompt, s))
                    .collect(),
            ),
            build_category_breakdown(
                &category_by_source,
                ContextUsageCategorySource::SystemToolSchemas,
                system_tools
                    .iter()
                    .map(|t| tool_contributor(ContextUsageCategorySource::SystemToolSchemas, t))
                    .collect(),
            ),
            build_category_breakdown(
                &category_by_source,
                ContextUsageCategorySource::McpToolSchemas,
                mcp_tools
                    .iter()
                    .map(|t| tool_contributor(ContextUsageCategorySource::McpToolSchemas, t))
                    .collect(),
            ),
            build_category_breakdown(
                &category_by_source,
                ContextUsageCategorySource::Messages,
                conversation_message_breakdown
                    .iter()
                    .map(message_role_contributor)
                    .collect(),
            ),
        ]
        .into_iter()
        .flatten()
        .collect();

        let mut snapshot = Map::new();
        snapshot.insert("tokenMethod".into(), json!("estimated"));
        snapshot.insert("confidence".into(), json!("low"));
        snapshot.insert("tokenizer".into(), json!(TOKENIZER));
        snapshot.insert("totalChars".into(), json!(total_chars));
        snapshot.insert("totalTokens".into(), json!(total_tokens));
        snapshot.insert(
            "model".into(),
            json!(format!(
                "{}/{}",
                options.model.provider_id(),
                options.model.model_id()
            )),
        );
        snapshot.insert("categories".into(), json!(categories_with_percent));
        snapshot.insert("categoryBreakdown".into(), json!(category_breakdown));
        snapshot.insert("systemPromptSections".into(), json!(system_prompt_sections));
        snapshot.insert("systemTools".into(), json!(system_tools));
        snapshot.insert("mcpTools".into(), json!(mcp_tools));
        snapshot.insert("skills".into(), json!(skill_details));
        snapshot.insert("messageBreakdown".into(), json!(message_breakdown));
        snapshot.insert(
            "warnings".into(),
            json!([
                "\u{5f53}\u{524d} token \u{6765}\u{81ea}\u{672c}\u{5730}\u{4f30}\u{7b97}\u{ff0c}\u{4e0d}\u{662f} provider count\u{ff1b}tool schema \u{7684}\u{771f}\u{5b9e} token \u{53d6}\u{51b3}\u{4e8e} provider \u{5e8f}\u{5217}\u{5316}\u{3002}",
                "Messages \u{5206}\u{7c7b}\u{4e0d}\u{91cd}\u{590d}\u{8ba1}\u{7b97} system role \u{6216} meta user context\u{ff0c}\u{56e0}\u{4e3a}\u{5b83}\u{4eec}\u{5df2}\u{6309} sections \u{5355}\u{72ec}\u{7edf}\u{8ba1}\u{3002}",
            ]),
        );
        snapshot
    }
}

/// Group 2: the per-tool, per-skill and per-role details.
mod on_runtime {
    use serde_json::{Map, Value, json};

    use crate::agent::message_history::ModelInputMessage;
    use crate::runtime::deps::ModelToolContract;

    use crate::context::utils::estimate_tokens;
    use crate::runtime::agent_runtime::AgentRuntime;
    use crate::runtime::helpers::tool_result::{parse_mcp_tool_name, stringify_for_estimation};
    use crate::runtime::types::{
        ContextUsageConfidence, ContextUsageMessageRoleBreakdown, ContextUsageSkillDetail,
        ContextUsageToolDetail, ContextUsageToolDetailSource,
    };

    use super::{estimated_metric, estimated_metric_from_known, object_of, utf16_len, wire_string};

    /// `buildToolUsageDetail(tool)`.
    pub fn build_tool_usage_detail(
        runtime: &AgentRuntime,
        tool: &ModelToolContract,
    ) -> ContextUsageToolDetail {
        let mut record = Map::new();
        let tool_json = object_of(tool);
        for key in [
            "name",
            "description",
            "capability",
            "inputSchema",
            "outputSchema",
            "readOnly",
            "destructive",
            "sideEffectScope",
            "permission",
            "resultBudget",
        ] {
            if let Some(value) = tool_json.get(key) {
                record.insert(key.to_owned(), value.clone());
            }
        }
        let content = stringify_for_estimation(&Value::Object(record));
        let mcp = parse_mcp_tool_name(&tool.name);
        ContextUsageToolDetail {
            name: tool.name.clone(),
            source: if mcp.is_some() {
                ContextUsageToolDetailSource::McpTool
            } else {
                ContextUsageToolDetailSource::SystemTool
            },
            server_name: mcp.map(|mcp| mcp.server_name),
            read_only: tool.read_only,
            side_effect_scope: tool.side_effect_scope.as_ref().map(wire_string),
            metric: estimated_metric(runtime, &content, ContextUsageConfidence::Low),
        }
    }

    /// `buildSkillUsageDetails()`.
    pub fn build_skill_usage_details(runtime: &AgentRuntime) -> Vec<ContextUsageSkillDetail> {
        let skills = runtime
            .lock()
            .skill_load_outcome
            .as_ref()
            .map(|outcome| outcome.skills.clone())
            .unwrap_or_default();
        skills
            .iter()
            .map(|skill| {
                let source = wire_string(&skill.source);
                let scope = wire_string(&skill.scope);
                let content = [
                    Some(skill.name.as_str()),
                    Some(skill.description.as_str()),
                    skill.when_to_use.as_deref(),
                    Some(source.as_str()),
                    Some(scope.as_str()),
                    Some(skill.path.as_str()),
                ]
                .into_iter()
                .flatten()
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
                ContextUsageSkillDetail {
                    name: skill.name.clone(),
                    source,
                    scope,
                    path: skill.path.clone(),
                    metric: estimated_metric(runtime, &content, ContextUsageConfidence::Medium),
                }
            })
            .collect()
    }

    /// `buildMessageRoleBreakdown(messages)`: roles in first-seen order (JS `Map`).
    pub fn build_message_role_breakdown(
        runtime: &AgentRuntime,
        messages: &[ModelInputMessage],
    ) -> Vec<ContextUsageMessageRoleBreakdown> {
        let mut by_role: Vec<(String, u64, u64, u64)> = Vec::new();
        for message in messages {
            let role = wire_string(&message.role);
            let mut record = Map::new();
            record.insert("role".into(), json!(role));
            record.insert("content".into(), json!(message.content));
            if let Some(tool_calls) = &message.tool_calls {
                record.insert("toolCalls".into(), json!(tool_calls));
            }
            if let Some(id) = &message.tool_call_id {
                record.insert("toolCallId".into(), json!(id));
            }
            if let Some(name) = &message.tool_name {
                record.insert("toolName".into(), json!(name));
            }
            let content = stringify_for_estimation(&Value::Object(record));
            let index = match by_role.iter().position(|(known, ..)| *known == role) {
                Some(index) => index,
                None => {
                    by_role.push((role, 0, 0, 0));
                    by_role.len() - 1
                }
            };
            let current = &mut by_role[index];
            current.1 += utf16_len(&content);
            current.2 += 1;
            current.3 += estimate_tokens(&content);
        }

        by_role
            .into_iter()
            .map(
                |(role, chars, count, tokens)| ContextUsageMessageRoleBreakdown {
                    role,
                    count,
                    metric: estimated_metric_from_known(
                        runtime,
                        chars,
                        tokens,
                        ContextUsageConfidence::Medium,
                    ),
                },
            )
            .collect()
    }
}

// GROUP 1 (compiles): the pure helpers and metric builders.

/// `zcode.estimateTokens.v1`.
const TOKENIZER: &str = "zcode.estimateTokens.v1";

/// `content.length`: the UTF-16 length.
fn utf16_len(text: &str) -> u64 {
    text.encode_utf16().count() as u64
}

/// The wire string of a serialisable enum (used by the still-wrapped group).
#[allow(dead_code)]
fn wire_string<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        Ok(other) => other.to_string(),
        Err(_) => String::new(),
    }
}

/// A serialisable value as a JSON object, empty when it is not one (used by the still-wrapped
/// group).
#[allow(dead_code)]
fn object_of<T: Serialize>(value: &T) -> Map<String, Value> {
    match serde_json::to_value(value) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

/// `buildContextUsageBreakdownFromSnapshot(snapshot)` (pure; the runtime is unused, as in the
/// original, which is a plain function).
pub fn build_context_usage_breakdown_from_snapshot(
    _runtime: &AgentRuntime,
    snapshot: &Map<String, Value>,
) -> Vec<ContextUsageBreakdownItem> {
    context_usage_breakdown_from_snapshot(snapshot)
}

/// The pure body of [`build_context_usage_breakdown_from_snapshot`].
pub fn context_usage_breakdown_from_snapshot(
    snapshot: &Map<String, Value>,
) -> Vec<ContextUsageBreakdownItem> {
    let Some(Value::Array(categories)) = snapshot.get("categories") else {
        return Vec::new();
    };
    let mut breakdown = Vec::new();
    for category in categories {
        let Some(category) = category.as_object() else {
            continue;
        };
        let source = context_usage_breakdown_source(category.get("source"));
        let chars = non_negative_integer(category.get("chars"));
        let (Some(source), Some(chars)) = (source, chars) else {
            continue;
        };
        if chars <= 0 {
            continue;
        }
        breakdown.push(ContextUsageBreakdownItem { source, chars });
    }
    breakdown
}

/// `buildContextUsageCategory(name, source, metric)`.
pub fn build_context_usage_category(
    _runtime: &AgentRuntime,
    name: &str,
    source: ContextUsageCategorySource,
    metric: ContextUsageMetric,
) -> ContextUsageCategory {
    ContextUsageCategory {
        metric,
        name: name.to_owned(),
        percent_tokens: 0.0,
        source,
    }
}

/// `contextUsageBreakdownSource(value)`: one of the seven sources, by its wire string.
fn context_usage_breakdown_source(value: Option<&Value>) -> Option<ContextUsageBreakdownSource> {
    let text = value?.as_str()?;
    const SOURCES: [&str; 7] = [
        "system_prompt",
        "meta_user_context",
        "skills",
        "tool_prompt",
        "system_tool_schemas",
        "mcp_tool_schemas",
        "messages",
    ];
    if !SOURCES.contains(&text) {
        return None;
    }
    serde_json::from_value(Value::String(text.to_owned())).ok()
}

/// `nonNegativeInteger(value)`: a finite number >= 0, truncated.
fn non_negative_integer(value: Option<&Value>) -> Option<i64> {
    let number = value?.as_f64()?;
    if !number.is_finite() || number < 0.0 {
        return None;
    }
    Some(number.trunc() as i64)
}

/// `estimatedMetric(content, confidence)`.
pub fn estimated_metric(
    runtime: &AgentRuntime,
    content: &str,
    confidence: ContextUsageConfidence,
) -> ContextUsageMetric {
    estimated_metric_from_known(
        runtime,
        utf16_len(content),
        estimate_tokens(content),
        confidence,
    )
}

/// `estimatedMetricFromKnown(chars, tokens, confidence)`.
pub fn estimated_metric_from_known(
    _runtime: &AgentRuntime,
    chars: u64,
    tokens: u64,
    confidence: ContextUsageConfidence,
) -> ContextUsageMetric {
    ContextUsageMetric {
        chars,
        tokens,
        token_method: ContextUsageTokenMethod::Estimated,
        confidence,
        tokenizer: TOKENIZER.to_owned(),
    }
}

/// `sumMetrics(values, confidence)`.
pub fn sum_metrics(
    _runtime: &AgentRuntime,
    values: &[ContextUsageMetricSize],
    confidence: ContextUsageConfidence,
) -> ContextUsageMetric {
    ContextUsageMetric {
        chars: values.iter().map(|value| value.chars).sum(),
        tokens: values.iter().map(|value| value.tokens).sum(),
        token_method: ContextUsageTokenMethod::Estimated,
        confidence,
        tokenizer: TOKENIZER.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Values pinned by `lanes/t10/context_usage_probe.ts`.
    #[test]
    fn context_usage_breakdown_from_snapshot_matches_the_original() {
        let snapshots = [
            (json!({}), json!([])),
            (json!({"categories": "x"}), json!([])),
            (
                json!({"categories": [
                    {"source": "system_prompt", "chars": 12.9},
                    {"source": "messages", "chars": 0},
                    {"source": "skills", "chars": -1},
                    {"source": "nope", "chars": 5},
                    {"source": "tool_prompt", "chars": "7"},
                    null,
                    {"source": "mcp_tool_schemas", "chars": 3}
                ]}),
                json!([
                    {"source": "system_prompt", "chars": 12},
                    {"source": "mcp_tool_schemas", "chars": 3}
                ]),
            ),
        ];
        for (snapshot, expected) in snapshots {
            let breakdown = context_usage_breakdown_from_snapshot(snapshot.as_object().unwrap());
            assert_eq!(serde_json::to_value(&breakdown).unwrap(), expected);
        }
    }

    fn runtime() -> std::sync::Arc<AgentRuntime> {
        crate::runtime::agent_runtime::test_support::test_runtime(Default::default())
    }

    // The metric builders take the runtime, unused as in the original. Values pinned by the
    // same probe.
    #[test]
    fn metric_builders_match_the_original() {
        let runtime = runtime();
        let metric = estimated_metric(
            &runtime,
            "h\u{00e9}llo \u{1f600} world",
            ContextUsageConfidence::Low,
        );
        assert_eq!(
            serde_json::to_value(&metric).unwrap(),
            json!({"chars": 14, "tokens": 5, "tokenMethod": "estimated", "confidence": "low",
                "tokenizer": "zcode.estimateTokens.v1"})
        );
        let summed = sum_metrics(
            &runtime,
            &[
                ContextUsageMetricSize {
                    chars: 3,
                    tokens: 1,
                },
                ContextUsageMetricSize {
                    chars: 10,
                    tokens: 4,
                },
            ],
            ContextUsageConfidence::High,
        );
        assert_eq!((summed.chars, summed.tokens), (13, 5));
    }

    // Group 2 takes the runtime; the role and tool details use it only for the metric
    // builders, the skills read `skill_load_outcome`. Values pinned by
    // lanes/t10/context_usage_group2_probe.ts.
    #[test]
    fn group2_details_match_the_original() {
        let runtime = runtime();
        let messages: Vec<crate::agent::message_history::ModelInputMessage> =
            serde_json::from_value(json!([
                {"role": "system", "content": "You are a helper."},
                {"role": "user", "content": "hello \u{00e9}"},
                {"role": "assistant", "content": "",
                    "toolCalls": [{"id": "c1", "name": "read", "input": {"path": "a.txt"}}]},
                {"role": "tool", "content": "file text", "toolCallId": "c1", "toolName": "read"},
                {"role": "user", "content": "again"}
            ]))
            .unwrap();
        let tail = |chars, tokens| {
            json!({"chars": chars, "tokens": tokens, "tokenMethod": "estimated",
                "confidence": "medium", "tokenizer": "zcode.estimateTokens.v1"})
        };
        let roles =
            serde_json::to_value(build_message_role_breakdown(&runtime, &messages)).unwrap();
        let expected = [
            ("system", 1, 47, 16),
            ("user", 2, 68, 23),
            ("assistant", 1, 98, 33),
            ("tool", 1, 73, 25),
        ];
        for (index, (role, count, chars, tokens)) in expected.into_iter().enumerate() {
            let mut want = tail(chars, tokens);
            want["role"] = json!(role);
            want["count"] = json!(count);
            assert_eq!(roles[index], want);
        }
        let tools: Vec<crate::runtime::deps::ModelToolContract> = serde_json::from_value(json!([
            {"name": "read", "description": "Read a file",
                "inputSchema": {"type": "object", "properties": {"path": {"type": "string"}}},
                "readOnly": true},
            {"name": "mcp__srv__lookup", "description": "Lookup", "inputSchema": {"type": "object"},
                "readOnly": false, "sideEffectScope": "network"}
        ]))
        .unwrap();
        // The tool details: lanes/t11/context_usage_tools_probe.ts (tenth run; the t10 probe's
        // "external" is outside the original's sideEffectScope union).
        assert_eq!(
            serde_json::to_value(build_tool_usage_detail(&runtime, &tools[0])).unwrap(),
            json!({"name": "read", "source": "system_tool", "readOnly": true, "chars": 131,
                "tokens": 44, "tokenMethod": "estimated", "confidence": "low",
                "tokenizer": "zcode.estimateTokens.v1"})
        );
        assert_eq!(
            serde_json::to_value(build_tool_usage_detail(&runtime, &tools[1])).unwrap(),
            json!({"name": "mcp__srv__lookup", "source": "mcp_tool", "serverName": "srv",
                "readOnly": false, "sideEffectScope": "network", "chars": 127, "tokens": 43,
                "tokenMethod": "estimated", "confidence": "low",
                "tokenizer": "zcode.estimateTokens.v1"})
        );
    }

    // The runtime is unused, as in the original. Values pinned by
    // lanes/t10/context_usage_tail_probe.ts (`slice(-limit)`: 0 keeps all, -1 drops one).
    #[test]
    fn message_tail_diagnostics_match_the_original() {
        let runtime = runtime();
        let messages: Vec<crate::agent::message_history::ModelInputMessage> =
            serde_json::from_value(json!([
                {"role": "system", "content": "sys"},
                {"role": "user", "content": [{"type": "text", "text": "h\u{00e9}"},
                    {"type": "text", "text": ""}]},
                {"role": "assistant", "content": "",
                    "toolCalls": [{"id": "c1", "name": "read", "input": {}}]},
                {"role": "tool", "content": "out", "toolCallId": "c1", "toolName": "read"}
            ]))
            .unwrap();
        let first_index = |limit: Option<Value>| {
            let tail = build_model_message_tail_diagnostics(&runtime, &messages, limit.as_ref());
            tail[0]["index"].as_u64().unwrap()
        };
        assert_eq!(first_index(None), 0);
        assert_eq!(first_index(Some(json!(2))), 2);
        assert_eq!(first_index(Some(json!(0))), 0);
        assert_eq!(first_index(Some(json!(-1))), 1);
        assert_eq!(first_index(Some(json!(2.7))), 2);
        let all = build_model_message_tail_diagnostics(&runtime, &messages, None);
        assert_eq!(
            Value::Object(all[1].clone()),
            json!({"contentBytes": 3, "contentBlockCount": 2, "hasToolCalls": false, "index": 1,
                "role": "user", "toolCallCount": 0})
        );
        assert_eq!(
            Value::Object(all[3].clone()),
            json!({"contentBytes": 3, "hasToolCalls": false, "index": 3, "role": "tool",
                "toolCallCount": 0, "toolCallId": "c1", "toolName": "read"})
        );
    }
}
