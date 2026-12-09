//! Port of `apps/zcode-cli/packages/core/src/compact/microcompact.ts` (291 lines): the local
//! microcompaction that replaces the content of old tool results by a fixed marker.
//!
//! Deviations from one to one:
//! - `LocalMicrocompactMessage` (the original's interface extending `CompactModelMessage`,
//!   used as the bound `T extends LocalMicrocompactMessage`) is a trait with the accessors the
//!   algorithm reads, implemented for `ModelInputMessage` (the provider message the runtime
//!   projects). `estimateMessageTokens` reads a message through
//!   [`LocalMicrocompactMessage::to_compact_model_message`].
//! - Numbers of the configuration and the clock are `i64` (the convention of
//!   `compact/policy.rs`): `positiveInt` keeps a value `>= 0`; the floor and the
//!   `Number.isFinite` test have nothing to act on for an integer.
//! - `cloneLocalMicrocompactMessage` / `cloneContent` are a deep `Clone` (Rust owns its
//!   values; the original copies one level to keep the caller's objects untouched).
//! - `nowMs` absent reads the system clock (`Date.now()`).

use serde::{Deserialize, Serialize};
use zc_contracts::compact::index::{MicrocompactStrategy, MicrocompactTrigger};
use zc_contracts::interfaces::shared::ToolCallId;
use zc_contracts::model::index::{
    ModelInputMessage, ModelMessageContent, ModelMessageContentBlock, ModelMessageRole,
    model_message_content_to_text,
};

use super::manual::{CompactModelMessage, CompactToolCall, estimate_message_tokens};

/// `MICROCOMPACT_CLEARED_TOOL_RESULT_PREFIX`.
pub const MICROCOMPACT_CLEARED_TOOL_RESULT_PREFIX: &str = "[Old tool result content cleared]";
/// `MICROCOMPACT_CLEARED_TOOL_RESULT_MESSAGE`.
pub const MICROCOMPACT_CLEARED_TOOL_RESULT_MESSAGE: &str = "[Old tool result content cleared]";
/// `DEFAULT_MICROCOMPACT_KEEP_RECENT_TOOL_RESULTS`.
pub const DEFAULT_MICROCOMPACT_KEEP_RECENT_TOOL_RESULTS: i64 = 5;
/// `DEFAULT_MICROCOMPACT_IDLE_THRESHOLD_MINUTES`.
pub const DEFAULT_MICROCOMPACT_IDLE_THRESHOLD_MINUTES: i64 = 60;
/// `DEFAULT_MICROCOMPACT_MIN_TOKEN_SAVINGS`.
pub const DEFAULT_MICROCOMPACT_MIN_TOKEN_SAVINGS: i64 = 256;
/// `DEFAULT_MICROCOMPACT_THRESHOLD_RATIO`.
pub const DEFAULT_MICROCOMPACT_THRESHOLD_RATIO: f64 = 0.9;
/// `DEFAULT_MICROCOMPACT_THRESHOLD_BUFFER_TOKENS`.
pub const DEFAULT_MICROCOMPACT_THRESHOLD_BUFFER_TOKENS: i64 = 2_000;
/// `DEFAULT_MICROCOMPACT_COMPACTABLE_TOOLS`.
pub const DEFAULT_MICROCOMPACT_COMPACTABLE_TOOLS: [&str; 9] = [
    "Read",
    "Bash",
    "Grep",
    "Glob",
    "WebFetch",
    "WebSearch",
    "Edit",
    "Write",
    "ApplyPatch",
];

/// `LocalMicrocompactPolicyConfig`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMicrocompactPolicyConfig {
    /// `enabled`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// `thresholdTokens`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_tokens: Option<i64>,
    /// `idleThresholdMinutes`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_threshold_minutes: Option<i64>,
    /// `keepRecentToolResults`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keep_recent_tool_results: Option<i64>,
    /// `compactableToolNames`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compactable_tool_names: Option<Vec<String>>,
    /// `clearErrorResults`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear_error_results: Option<bool>,
    /// `minTokenSavings`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_token_savings: Option<i64>,
}

/// `LocalMicrocompactMessage`: what microcompaction reads and writes of a message.
pub trait LocalMicrocompactMessage: Clone {
    /// `role` as its wire text (`system`, `user`, `assistant`, `tool`).
    fn role(&self) -> &str;
    /// `content`.
    fn content(&self) -> &ModelMessageContent;
    /// Replaces `content` (`{ ...message, content }`).
    fn set_content(&mut self, content: ModelMessageContent);
    /// `toolCalls && toolCalls.length > 0`.
    fn has_tool_calls(&self) -> bool;
    /// `toolCallId`.
    fn tool_call_id(&self) -> Option<&str>;
    /// `toolName`.
    fn tool_name(&self) -> Option<&str>;
    /// `isError` (absent reads `false`).
    fn is_error(&self) -> bool;
    /// The message as `CompactModelMessage` for `estimateMessageTokens`.
    fn to_compact_model_message(&self) -> CompactModelMessage;
}

impl LocalMicrocompactMessage for ModelInputMessage {
    fn role(&self) -> &str {
        match self.role {
            ModelMessageRole::System => "system",
            ModelMessageRole::User => "user",
            ModelMessageRole::Assistant => "assistant",
            ModelMessageRole::Tool => "tool",
        }
    }

    fn content(&self) -> &ModelMessageContent {
        &self.content
    }

    fn set_content(&mut self, content: ModelMessageContent) {
        self.content = content;
    }

    fn has_tool_calls(&self) -> bool {
        self.tool_calls
            .as_ref()
            .is_some_and(|calls| !calls.is_empty())
    }

    fn tool_call_id(&self) -> Option<&str> {
        self.tool_call_id.as_deref()
    }

    fn tool_name(&self) -> Option<&str> {
        self.tool_name.as_deref()
    }

    fn is_error(&self) -> bool {
        self.is_error == Some(true)
    }

    fn to_compact_model_message(&self) -> CompactModelMessage {
        CompactModelMessage {
            role: LocalMicrocompactMessage::role(self).to_string(),
            content: self.content.clone(),
            tool_calls: self.tool_calls.as_ref().map(|calls| {
                calls
                    .iter()
                    .map(|call| CompactToolCall {
                        name: call.name.clone(),
                        input: call.input.clone(),
                    })
                    .collect()
            }),
        }
    }
}

/// `LocalMicrocompactBoundaryPayload`: `MicrocompactBoundaryPayload` without `traceId` and
/// `turnId`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMicrocompactBoundaryPayload {
    /// `clearedMessageCount`.
    pub cleared_message_count: i64,
    /// `clearedToolCallIds`.
    pub cleared_tool_call_ids: Vec<ToolCallId>,
    /// `keptToolCallIds`.
    pub kept_tool_call_ids: Vec<ToolCallId>,
    /// `postMicrocompactTokenCount`.
    pub post_microcompact_token_count: i64,
    /// `preMicrocompactTokenCount`.
    pub pre_microcompact_token_count: i64,
    /// `strategy`.
    pub strategy: MicrocompactStrategy,
    /// `tokensSaved`.
    pub tokens_saved: i64,
    /// `trigger`.
    pub trigger: MicrocompactTrigger,
}

/// The `reason` of a `LocalMicrocompactDecision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalMicrocompactDecisionReason {
    /// `disabled`.
    Disabled,
    /// `not_triggered`.
    NotTriggered,
    /// `no_candidates`.
    NoCandidates,
    /// `nothing_to_clear`.
    NothingToClear,
    /// `below_min_savings`.
    BelowMinSavings,
    /// `applied`.
    Applied,
}

impl LocalMicrocompactDecisionReason {
    /// The wire text.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::NotTriggered => "not_triggered",
            Self::NoCandidates => "no_candidates",
            Self::NothingToClear => "nothing_to_clear",
            Self::BelowMinSavings => "below_min_savings",
            Self::Applied => "applied",
        }
    }
}

/// `LocalMicrocompactDecision`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalMicrocompactDecision {
    /// `estimatedTokenCount`.
    pub estimated_token_count: i64,
    /// `reason`.
    pub reason: LocalMicrocompactDecisionReason,
    /// `thresholdTokens`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_tokens: Option<i64>,
    /// `trigger`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger: Option<MicrocompactTrigger>,
}

/// `LocalMicrocompactResult<T>`.
#[derive(Debug, Clone, PartialEq)]
pub struct LocalMicrocompactResult<T> {
    /// `decision`.
    pub decision: LocalMicrocompactDecision,
    /// `messages`.
    pub messages: Vec<T>,
    /// `payload`.
    pub payload: Option<LocalMicrocompactBoundaryPayload>,
}

/// `ToolResultCandidate`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ToolResultCandidate {
    index: usize,
    tool_call_id: String,
}

/// `resolveToolResultName(message, index)`: the tool a tool result answers.
pub type ResolveToolResultName<'a, T> = &'a dyn Fn(&T, usize) -> Option<String>;

/// The `input` of `maybeLocalMicrocompactMessages`.
pub struct MaybeLocalMicrocompactMessagesInput<'a, T> {
    /// `config`.
    pub config: Option<&'a LocalMicrocompactPolicyConfig>,
    /// `lastAssistantCompletedAtMs`.
    pub last_assistant_completed_at_ms: Option<i64>,
    /// `messages`.
    pub messages: &'a [T],
    /// `resolveToolResultName(message, index)`.
    pub resolve_tool_result_name: Option<ResolveToolResultName<'a, T>>,
    /// `nowMs`.
    pub now_ms: Option<i64>,
}

/// `buildDefaultMicrocompactThreshold(autoCompactThreshold)`.
pub fn build_default_microcompact_threshold(auto_compact_threshold: i64) -> i64 {
    let ratio_threshold =
        (auto_compact_threshold as f64 * DEFAULT_MICROCOMPACT_THRESHOLD_RATIO).floor() as i64;
    let buffer_threshold = auto_compact_threshold - DEFAULT_MICROCOMPACT_THRESHOLD_BUFFER_TOKENS;
    0.max(ratio_threshold.min(buffer_threshold))
}

fn estimate<T: LocalMicrocompactMessage>(messages: &[T]) -> i64 {
    let compact: Vec<CompactModelMessage> = messages
        .iter()
        .map(LocalMicrocompactMessage::to_compact_model_message)
        .collect();
    estimate_message_tokens(&compact)
}

/// `maybeLocalMicrocompactMessages(input)`.
pub fn maybe_local_microcompact_messages<T: LocalMicrocompactMessage>(
    input: MaybeLocalMicrocompactMessagesInput<'_, T>,
) -> LocalMicrocompactResult<T> {
    let default_config = LocalMicrocompactPolicyConfig::default();
    let config = input.config.unwrap_or(&default_config);
    let mut messages: Vec<T> = input
        .messages
        .iter()
        .map(clone_local_microcompact_message)
        .collect();
    let estimated_token_count = estimate(&messages);
    let threshold_tokens = positive_int(config.threshold_tokens);

    if config.enabled == Some(false) {
        return LocalMicrocompactResult {
            decision: LocalMicrocompactDecision {
                estimated_token_count,
                reason: LocalMicrocompactDecisionReason::Disabled,
                threshold_tokens,
                trigger: None,
            },
            messages,
            payload: None,
        };
    }

    let trigger = resolve_microcompact_trigger(ResolveMicrocompactTriggerInput {
        config,
        estimated_token_count,
        last_assistant_completed_at_ms: input.last_assistant_completed_at_ms,
        now_ms: input.now_ms,
        threshold_tokens,
    });
    let Some(trigger) = trigger else {
        return LocalMicrocompactResult {
            decision: LocalMicrocompactDecision {
                estimated_token_count,
                reason: LocalMicrocompactDecisionReason::NotTriggered,
                threshold_tokens,
                trigger: None,
            },
            messages,
            payload: None,
        };
    };

    let candidate_groups =
        collect_compactable_tool_result_groups(&messages, config, input.resolve_tool_result_name);
    if candidate_groups.is_empty() {
        return LocalMicrocompactResult {
            decision: LocalMicrocompactDecision {
                estimated_token_count,
                reason: LocalMicrocompactDecisionReason::NoCandidates,
                threshold_tokens,
                trigger: Some(trigger),
            },
            messages,
            payload: None,
        };
    }

    let keep_count = positive_int(config.keep_recent_tool_results)
        .unwrap_or(DEFAULT_MICROCOMPACT_KEEP_RECENT_TOOL_RESULTS);
    let bounded_keep_count = 1.max(keep_count);
    let clear_group_count = 0.max(candidate_groups.len() as i64 - bounded_keep_count) as usize;
    if clear_group_count == 0 {
        return LocalMicrocompactResult {
            decision: LocalMicrocompactDecision {
                estimated_token_count,
                reason: LocalMicrocompactDecisionReason::NothingToClear,
                threshold_tokens,
                trigger: Some(trigger),
            },
            messages,
            payload: None,
        };
    }

    let to_clear: Vec<&ToolResultCandidate> = candidate_groups[..clear_group_count]
        .iter()
        .flatten()
        .collect();
    let to_keep: Vec<&ToolResultCandidate> = candidate_groups[clear_group_count..]
        .iter()
        .flatten()
        .collect();
    for candidate in &to_clear {
        let Some(message) = messages.get_mut(candidate.index) else {
            continue;
        };
        message.set_content(build_cleared_tool_result_content());
    }

    let post_token_count = estimate(&messages);
    let tokens_saved = 0.max(estimated_token_count - post_token_count);
    let min_savings =
        positive_int(config.min_token_savings).unwrap_or(DEFAULT_MICROCOMPACT_MIN_TOKEN_SAVINGS);
    if tokens_saved < min_savings {
        return LocalMicrocompactResult {
            decision: LocalMicrocompactDecision {
                estimated_token_count,
                reason: LocalMicrocompactDecisionReason::BelowMinSavings,
                threshold_tokens,
                trigger: Some(trigger),
            },
            messages: input
                .messages
                .iter()
                .map(clone_local_microcompact_message)
                .collect(),
            payload: None,
        };
    }

    LocalMicrocompactResult {
        decision: LocalMicrocompactDecision {
            estimated_token_count,
            reason: LocalMicrocompactDecisionReason::Applied,
            threshold_tokens,
            trigger: Some(trigger),
        },
        messages,
        payload: Some(LocalMicrocompactBoundaryPayload {
            cleared_message_count: to_clear.len() as i64,
            cleared_tool_call_ids: to_clear
                .iter()
                .map(|candidate| candidate.tool_call_id.clone())
                .collect(),
            kept_tool_call_ids: to_keep
                .iter()
                .map(|candidate| candidate.tool_call_id.clone())
                .collect(),
            post_microcompact_token_count: post_token_count,
            pre_microcompact_token_count: estimated_token_count,
            strategy: MicrocompactStrategy::LocalToolResultClear,
            tokens_saved,
            trigger,
        }),
    }
}

/// The `input` of `resolveMicrocompactTrigger`.
struct ResolveMicrocompactTriggerInput<'a> {
    config: &'a LocalMicrocompactPolicyConfig,
    estimated_token_count: i64,
    last_assistant_completed_at_ms: Option<i64>,
    now_ms: Option<i64>,
    threshold_tokens: Option<i64>,
}

fn resolve_microcompact_trigger(
    input: ResolveMicrocompactTriggerInput<'_>,
) -> Option<MicrocompactTrigger> {
    let idle_threshold_minutes = positive_int(input.config.idle_threshold_minutes)
        .unwrap_or(DEFAULT_MICROCOMPACT_IDLE_THRESHOLD_MINUTES);
    if let Some(last_assistant_completed_at_ms) = input.last_assistant_completed_at_ms {
        let elapsed_ms = input.now_ms.unwrap_or_else(now_epoch_ms) - last_assistant_completed_at_ms;
        if elapsed_ms > idle_threshold_minutes * 60_000 {
            return Some(MicrocompactTrigger::TimeBased);
        }
    }

    if let Some(threshold_tokens) = input.threshold_tokens
        && input.estimated_token_count >= threshold_tokens
    {
        return Some(MicrocompactTrigger::TokenPressure);
    }

    None
}

/// `Date.now()`.
fn now_epoch_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

fn collect_compactable_tool_result_groups<T: LocalMicrocompactMessage>(
    messages: &[T],
    config: &LocalMicrocompactPolicyConfig,
    resolve_tool_result_name: Option<ResolveToolResultName<'_, T>>,
) -> Vec<Vec<ToolResultCandidate>> {
    let compactable_tools: std::collections::HashSet<&str> = match &config.compactable_tool_names {
        Some(names) => names.iter().map(String::as_str).collect(),
        None => DEFAULT_MICROCOMPACT_COMPACTABLE_TOOLS.into_iter().collect(),
    };
    let clear_error_results = config.clear_error_results == Some(true);
    let mut groups: Vec<Vec<ToolResultCandidate>> = Vec::new();
    let mut current_group: Option<Vec<ToolResultCandidate>> = None;

    let flush_current_group =
        |groups: &mut Vec<Vec<ToolResultCandidate>>,
         current_group: &mut Option<Vec<ToolResultCandidate>>| {
            if let Some(group) = current_group.take()
                && !group.is_empty()
            {
                groups.push(group);
            }
        };

    for (index, message) in messages.iter().enumerate() {
        if message.role() == "assistant" && message.has_tool_calls() {
            flush_current_group(&mut groups, &mut current_group);
            current_group = Some(Vec::new());
            continue;
        }

        if message.role() != "tool" {
            continue;
        }
        let tool_name = match resolve_tool_result_name {
            Some(resolve) => resolve(message, index),
            None => message.tool_name().map(str::to_string),
        };
        let Some(tool_call_id) = message.tool_call_id().filter(|id| !id.is_empty()) else {
            continue;
        };
        let Some(tool_name) = tool_name.filter(|name| !name.is_empty()) else {
            continue;
        };
        if !compactable_tools.contains(tool_name.as_str()) {
            continue;
        }
        if message.is_error() && !clear_error_results {
            continue;
        }
        if is_microcompact_cleared_tool_result_content(message.content()) {
            continue;
        }
        if has_media_tool_result_content(message.content()) {
            continue;
        }

        let candidate = ToolResultCandidate {
            index,
            tool_call_id: tool_call_id.to_string(),
        };
        match current_group.as_mut() {
            None => groups.push(vec![candidate]),
            Some(group) => group.push(candidate),
        }
    }

    flush_current_group(&mut groups, &mut current_group);
    groups
}

fn build_cleared_tool_result_content() -> ModelMessageContent {
    ModelMessageContent::Text(MICROCOMPACT_CLEARED_TOOL_RESULT_MESSAGE.to_string())
}

fn is_microcompact_cleared_tool_result_content(content: &ModelMessageContent) -> bool {
    model_message_content_to_text(content) == MICROCOMPACT_CLEARED_TOOL_RESULT_MESSAGE
}

fn has_media_tool_result_content(content: &ModelMessageContent) -> bool {
    let ModelMessageContent::Blocks(blocks) = content else {
        return false;
    };
    // Video is protected media like image and file: a Read video result missed here would be
    // cleared by microcompaction.
    blocks.iter().any(|block| {
        matches!(
            block,
            ModelMessageContentBlock::Image(_)
                | ModelMessageContentBlock::Video(_)
                | ModelMessageContentBlock::File(_)
        )
    })
}

fn clone_local_microcompact_message<T: LocalMicrocompactMessage>(message: &T) -> T {
    message.clone()
}

fn positive_int(value: Option<i64>) -> Option<i64> {
    value.filter(|value| *value >= 0)
}

#[cfg(test)]
mod tests {
    //! Expected values pinned by `lanes/t8/step21_probe.ts` against the original.
    use super::*;
    use serde_json::{Value, json};

    const NOW: i64 = 1_000_000_000;

    fn messages() -> Vec<ModelInputMessage> {
        let big = "x".repeat(3000);
        let asst = |id: &str| {
            json!({"role": "assistant", "content": "",
                "toolCalls": [{"id": id, "input": {"p": 1}, "name": "Read"}]})
        };
        let tool = |id: &str, name: &str, content: Value, error: bool| {
            let mut value = json!({"role": "tool", "content": content, "toolCallId": id,
                "toolName": name});
            if error {
                value["isError"] = json!(true);
            }
            value
        };
        let image = json!([{"type": "image", "mediaType": "image/png",
            "dataUrl": "data:image/png;base64,AA"}]);
        let list = vec![
            json!({"role": "user", "content": "hi"}),
            asst("a"),
            tool("a", "Read", json!(big), false),
            asst("b"),
            tool("b", "Read", json!(big), false),
            tool("b2", "Bash", json!(big), false),
            asst("c"),
            tool("c", "Custom", json!(big), false),
            asst("d"),
            tool("d", "Read", json!(big), true),
            asst("e"),
            tool("e", "Read", image, false),
            asst("f"),
            tool(
                "f",
                "Read",
                json!(MICROCOMPACT_CLEARED_TOOL_RESULT_MESSAGE),
                false,
            ),
            asst("g"),
            tool("g", "Read", json!(big), false),
            asst("h"),
            tool("h", "Read", json!(big), false),
            tool("orphan", "Read", json!(big), false),
        ];
        list.into_iter()
            .map(|value| serde_json::from_value(value).expect("message"))
            .collect()
    }

    fn run(
        config: LocalMicrocompactPolicyConfig,
        last: Option<i64>,
        resolve: Option<ResolveToolResultName<'_, ModelInputMessage>>,
    ) -> (Value, Vec<usize>) {
        let list = messages();
        let result = maybe_local_microcompact_messages(MaybeLocalMicrocompactMessagesInput {
            config: Some(&config),
            last_assistant_completed_at_ms: last,
            messages: &list,
            resolve_tool_result_name: resolve,
            now_ms: Some(NOW),
        });
        let cleared = result
            .messages
            .iter()
            .enumerate()
            .filter(|(index, message)| {
                message.content != list[*index].content
                    && message.content
                        == ModelMessageContent::Text(
                            MICROCOMPACT_CLEARED_TOOL_RESULT_MESSAGE.to_string(),
                        )
            })
            .map(|(index, _)| index)
            .collect();
        let mut value = json!({"decision": result.decision});
        if let Some(payload) = result.payload {
            value["payload"] = json!(payload);
        }
        (value, cleared)
    }

    fn decision(reason: &str, threshold: Option<i64>, trigger: Option<&str>) -> Value {
        let mut value = json!({"estimatedTokenCount": 8051, "reason": reason});
        if let Some(threshold) = threshold {
            value["thresholdTokens"] = json!(threshold);
        }
        if let Some(trigger) = trigger {
            value["trigger"] = json!(trigger);
        }
        json!({"decision": value})
    }

    fn config() -> LocalMicrocompactPolicyConfig {
        LocalMicrocompactPolicyConfig::default()
    }

    #[test]
    fn default_threshold_matches_the_original() {
        let got: Vec<i64> = [0, 1000, 2000, 2222, 20000, 200000, 167000]
            .into_iter()
            .map(build_default_microcompact_threshold)
            .collect();
        assert_eq!(got, vec![0, 0, 0, 222, 18000, 180000, 150300]);
    }

    #[test]
    fn decisions_without_clearing_match_the_original() {
        let disabled = LocalMicrocompactPolicyConfig {
            enabled: Some(false),
            threshold_tokens: Some(5),
            ..config()
        };
        assert_eq!(
            run(disabled, None, None),
            (decision("disabled", Some(5), None), vec![])
        );
        assert_eq!(
            run(config(), None, None),
            (decision("not_triggered", None, None), vec![])
        );
        assert_eq!(
            run(config(), Some(NOW - 3_600_000), None),
            (decision("not_triggered", None, None), vec![])
        );
        let pressure = |keep, min, tools: Option<Vec<String>>| LocalMicrocompactPolicyConfig {
            threshold_tokens: Some(10),
            keep_recent_tool_results: keep,
            min_token_savings: min,
            compactable_tool_names: tools,
            ..config()
        };
        assert_eq!(
            run(pressure(Some(50), None, None), None, None),
            (
                decision("nothing_to_clear", Some(10), Some("token_pressure")),
                vec![]
            )
        );
        assert_eq!(
            run(pressure(Some(2), Some(100000), None), None, None),
            (
                decision("below_min_savings", Some(10), Some("token_pressure")),
                vec![]
            )
        );
        assert_eq!(
            run(pressure(None, None, Some(vec!["None".into()])), None, None),
            (
                decision("no_candidates", Some(10), Some("token_pressure")),
                vec![]
            )
        );
    }

    fn applied(
        threshold: Option<i64>,
        trigger: &str,
        cleared: &[&str],
        kept: &[&str],
        post: i64,
    ) -> Value {
        let mut value = decision("applied", threshold, Some(trigger));
        value["payload"] = json!({
            "clearedMessageCount": cleared.len(),
            "clearedToolCallIds": cleared,
            "keptToolCallIds": kept,
            "postMicrocompactTokenCount": post,
            "preMicrocompactTokenCount": 8051,
            "strategy": "local_tool_result_clear",
            "tokensSaved": 8051 - post,
            "trigger": trigger,
        });
        value
    }

    #[test]
    fn applied_clearing_matches_the_original() {
        let keep2 = LocalMicrocompactPolicyConfig {
            keep_recent_tool_results: Some(2),
            ..config()
        };
        assert_eq!(
            run(keep2, Some(NOW - 3_600_001), None),
            (
                applied(
                    None,
                    "time_based",
                    &["a", "b", "b2"],
                    &["g", "h", "orphan"],
                    5084
                ),
                vec![2, 4, 5]
            )
        );
        let keep0 = LocalMicrocompactPolicyConfig {
            threshold_tokens: Some(10),
            keep_recent_tool_results: Some(0),
            clear_error_results: Some(true),
            ..config()
        };
        assert_eq!(
            run(keep0, None, None),
            (
                applied(
                    Some(10),
                    "token_pressure",
                    &["a", "b", "b2", "d", "g"],
                    &["h", "orphan"],
                    3106
                ),
                vec![2, 4, 5, 9, 15]
            )
        );
        let keep1 = LocalMicrocompactPolicyConfig {
            threshold_tokens: Some(10),
            keep_recent_tool_results: Some(1),
            ..config()
        };
        let resolve = |message: &ModelInputMessage, index: usize| match index {
            7 => Some("Read".to_string()),
            2 => None,
            _ => message.tool_name.clone(),
        };
        assert_eq!(
            run(keep1, None, Some(&resolve)),
            (
                applied(
                    Some(10),
                    "token_pressure",
                    &["b", "b2", "c", "g"],
                    &["h", "orphan"],
                    4095
                ),
                vec![4, 5, 7, 15]
            )
        );
    }
}
