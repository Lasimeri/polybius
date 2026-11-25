//! Port of `apps/zcode-cli/packages/contracts/src/compact/index.ts`: compact contracts, the
//! boundary payloads and the active-chain helpers.
//!
//! Differences from the TypeScript:
//! - Each `as const` object of strings plus the union of its values is one enum (variant names
//!   from the object keys, wire strings from the values) with `as_str()`.
//! - The `parse*` functions return [`ContractsError`] instead of throwing a `ZodError`.
//! - `isCompactBoundaryItem(unknown)` takes a JSON value. The generic helpers take
//!   `T: Clone`; the default boundary predicate of [`get_items_after_last_compact_boundary`]
//!   serializes the item and applies [`is_compact_boundary_item`], as the TypeScript applies it
//!   to the item object. [`annotate_boundary_with_preserved_segment`] works on any item that
//!   implements [`HasCompactBoundary`] (the `T extends CompactContextItem` bound).
//! - `compactedAt: Date` is epoch milliseconds, an ISO string in JSON (lane o4's convention).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_schema::{Schema, array, boolean, enum_, literal, number, object, string};

use crate::errors::index::{ContractsError, parse_as};
use crate::interfaces::shared::{MessageId, PartId, ToolCallId, TraceId, TurnId};

/// Declares a string enum: one serde rename per variant, `as_str()` and `ALL` in order.
macro_rules! string_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal,)+ }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(
                #[doc = concat!("`\"", $text, "\"`")]
                #[serde(rename = $text)]
                $variant,
            )+
        }

        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The wire string.
            pub fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $text,)+
                }
            }
        }
    };
}

string_enum!(
    /// What started a compaction.
    CompactTrigger {
        Manual = "manual",
        Auto = "auto",
        Partial = "partial",
        Reactive = "reactive",
        SessionMemory = "session_memory",
    }
);

string_enum!(
    /// What started a microcompaction.
    MicrocompactTrigger {
        TimeBased = "time_based",
        TokenPressure = "token_pressure",
    }
);

string_enum!(
    /// How a microcompaction frees context.
    MicrocompactStrategy {
        LocalToolResultClear = "local_tool_result_clear",
    }
);

string_enum!(
    /// Where in a turn a compaction ran.
    CompactPhase {
        StandaloneTurn = "standalone_turn",
        PreRequest = "pre_request",
        MidTurn = "mid_turn",
        Reactive = "reactive",
    }
);

string_enum!(
    /// Why a compaction ran.
    CompactReason {
        UserRequested = "user_requested",
        ContextLimit = "context_limit",
        ModelDownshift = "model_downshift",
        ProviderOverflow = "provider_overflow",
    }
);

string_enum!(
    /// The progress of a compaction.
    CompactStatus {
        Started = "started",
        BoundaryCreated = "boundary_created",
        SummaryCreated = "summary_created",
        Completed = "completed",
        Failed = "failed",
    }
);

string_enum!(
    /// The status a compaction shows on the timeline.
    CompactTimelineStatus {
        Started = "started",
        Retrying = "retrying",
        Skipped = "skipped",
        Completed = "completed",
        Failed = "failed",
        Interrupted = "interrupted",
    }
);

string_enum!(
    /// How a compaction is displayed on the timeline.
    CompactTimelineDisplay {
        Separator = "separator",
    }
);

string_enum!(
    /// Why a compaction failed.
    CompactFailureReason {
        NotEnoughMessages = "not_enough_messages",
        PromptTooLong = "prompt_too_long",
        NoSummary = "no_summary",
        ApiError = "api_error",
        Cancelled = "cancelled",
        HookFailed = "hook_failed",
        RelinkFailed = "relink_failed",
        Unknown = "unknown",
    }
);

fn enum_of(values: &[&'static str]) -> Schema {
    enum_(values)
}

fn trigger_schema() -> Schema {
    enum_of(&["manual", "auto", "partial", "reactive", "session_memory"])
}

fn phase_schema() -> Schema {
    enum_of(&["standalone_turn", "pre_request", "mid_turn", "reactive"])
}

fn compact_reason_schema() -> Schema {
    enum_of(&[
        "user_requested",
        "context_limit",
        "model_downshift",
        "provider_overflow",
    ])
}

fn id() -> Schema {
    string().min(1)
}

fn count() -> Schema {
    number().int().nonnegative()
}

fn compact_timeline_payload_input_schema() -> Schema {
    object([
        ("operationId", id()),
        ("messageId", id()),
        ("partId", id().optional()),
        (
            "status",
            enum_of(&[
                "started",
                "retrying",
                "skipped",
                "completed",
                "failed",
                "interrupted",
            ]),
        ),
        ("trigger", trigger_schema()),
        ("phase", phase_schema().optional()),
        ("compactReason", compact_reason_schema().optional()),
        ("display", literal("separator").default_("separator")),
        ("text", id().optional()),
        ("replace", boolean().optional()),
        ("reason", id().optional()),
        ("boundaryId", id().optional()),
        ("summaryMessageId", id().optional()),
        // The last transcript message of the prefix the compaction covers; the live and cold
        // edit checks must take it from the same source.
        ("tailStartMessageId", id().optional()),
        ("sourceCommandId", id().optional()),
        ("preCompactTokenCount", count().optional()),
        ("postCompactTokenCount", count().optional()),
        ("truePostCompactTokenCount", count().optional()),
        ("attempt", number().int().positive().optional()),
        ("maxAttempts", number().int().positive().optional()),
        ("startedAt", count().optional()),
        ("endedAt", count().optional()),
    ])
    .strict()
}

/// The timeline payload of a compaction; the legacy `text` field is accepted and dropped.
pub fn compact_timeline_payload_schema() -> Schema {
    compact_timeline_payload_input_schema().transform(|payload| {
        let mut payload = payload.clone();
        if let Value::Object(map) = &mut payload {
            map.shift_remove("text");
        }
        payload
    })
}

/// The type inferred from [`compact_timeline_payload_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactTimelinePayload {
    pub operation_id: String,
    pub message_id: MessageId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_id: Option<PartId>,
    pub status: CompactTimelineStatus,
    pub trigger: CompactTrigger,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<CompactPhase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_reason: Option<CompactReason>,
    pub display: CompactTimelineDisplay,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replace: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boundary_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_message_id: Option<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail_start_message_id: Option<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_command_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_compact_token_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_compact_token_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub true_post_compact_token_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempt: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_attempts: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
}

/// `parseCompactTimelinePayload(input)`.
pub fn parse_compact_timeline_payload(
    input: &Value,
) -> Result<CompactTimelinePayload, ContractsError> {
    parse_as(&compact_timeline_payload_schema(), input)
}

/// The messages a partial compaction keeps around its summary.
pub fn compact_preserved_segment_schema() -> Schema {
    object([
        ("headMessageId", id()),
        ("anchorMessageId", id()),
        ("tailMessageId", id()),
    ])
    .strict()
}

/// The type inferred from [`compact_preserved_segment_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactPreservedSegment {
    pub head_message_id: MessageId,
    pub anchor_message_id: MessageId,
    pub tail_message_id: MessageId,
}

/// The payload of a compact boundary.
pub fn compact_boundary_payload_schema() -> Schema {
    object([
        ("boundaryId", id()),
        ("trigger", trigger_schema()),
        ("phase", phase_schema().optional()),
        ("compactReason", compact_reason_schema().optional()),
        (
            "summarySource",
            enum_of(&["model", "session_memory"]).optional(),
        ),
        ("preCompactTokenCount", count()),
        ("postCompactTokenCount", count().optional()),
        ("truePostCompactTokenCount", count().optional()),
        ("autoCompactThreshold", count().optional()),
        ("willRetriggerNextTurn", boolean().optional()),
        ("summarizedMessageCount", count()),
        ("keptMessageCount", count().optional()),
        ("lastSummarizedMessageId", id().optional()),
        (
            "preservedSegment",
            compact_preserved_segment_schema().optional(),
        ),
        (
            "summaryMessageIds",
            array(id()).default_(Value::Array(Vec::new())),
        ),
        ("attachmentMessageIds", array(id()).optional()),
        ("hookResultMessageIds", array(id()).optional()),
        ("preCompactDiscoveredTools", array(id()).optional()),
        ("customInstructions", boolean().optional()),
        ("traceId", id()),
        ("turnId", id().optional()),
        ("spanId", id().optional()),
        ("parentSpanId", id().optional()),
    ])
    .strict()
}

/// `"model" | "session_memory"`: where a compaction summary came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompactSummarySource {
    /// `"model"`
    #[serde(rename = "model")]
    Model,
    /// `"session_memory"`
    #[serde(rename = "session_memory")]
    SessionMemory,
}

/// The type inferred from [`compact_boundary_payload_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactBoundaryPayload {
    pub boundary_id: String,
    pub trigger: CompactTrigger,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<CompactPhase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_reason: Option<CompactReason>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_source: Option<CompactSummarySource>,
    pub pre_compact_token_count: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_compact_token_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub true_post_compact_token_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_compact_threshold: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub will_retrigger_next_turn: Option<bool>,
    pub summarized_message_count: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_message_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_summarized_message_id: Option<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preserved_segment: Option<CompactPreservedSegment>,
    #[serde(default)]
    pub summary_message_ids: Vec<MessageId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_message_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_result_message_ids: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_compact_discovered_tools: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_instructions: Option<bool>,
    pub trace_id: TraceId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_span_id: Option<String>,
}

/// The payload of a microcompact boundary.
pub fn microcompact_boundary_payload_schema() -> Schema {
    object([
        ("trigger", enum_of(&["time_based", "token_pressure"])),
        ("strategy", enum_of(&["local_tool_result_clear"])),
        ("preMicrocompactTokenCount", count()),
        ("postMicrocompactTokenCount", count()),
        ("tokensSaved", count()),
        ("clearedToolCallIds", array(id())),
        ("keptToolCallIds", array(id())),
        ("clearedMessageCount", count()),
        ("traceId", id()),
        ("turnId", id().optional()),
    ])
    .strict()
}

/// The type inferred from [`microcompact_boundary_payload_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrocompactBoundaryPayload {
    pub trigger: MicrocompactTrigger,
    pub strategy: MicrocompactStrategy,
    pub pre_microcompact_token_count: i64,
    pub post_microcompact_token_count: i64,
    pub tokens_saved: i64,
    pub cleared_tool_call_ids: Vec<ToolCallId>,
    pub kept_tool_call_ids: Vec<ToolCallId>,
    pub cleared_message_count: i64,
    pub trace_id: TraceId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<TurnId>,
}

/// The summary a compaction produced.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactSummaryPayload {
    pub boundary_id: String,
    pub summary: String,
    pub summary_message_id: MessageId,
    pub source: CompactSummarySource,
}

/// What a session projection records about the last compaction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactProjectionInfo {
    pub boundary_id: String,
    pub trigger: CompactTrigger,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<CompactPhase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_reason: Option<CompactReason>,
    /// Epoch milliseconds.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub compacted_at: i64,
    pub pre_compact_token_count: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_compact_token_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub true_post_compact_token_count: Option<i64>,
    pub summarized_message_count: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kept_message_count: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub will_retrigger_next_turn: Option<bool>,
}

/// An item of the context chain, as far as compaction cares.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactContextItem {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_boundary: Option<CompactBoundaryPayload>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_compact_summary: Option<bool>,
}

/// The `T extends CompactContextItem` bound of [`annotate_boundary_with_preserved_segment`].
pub trait HasCompactBoundary {
    /// The item's compact boundary payload, if any.
    fn compact_boundary_mut(&mut self) -> Option<&mut CompactBoundaryPayload>;
}

impl HasCompactBoundary for CompactContextItem {
    fn compact_boundary_mut(&mut self) -> Option<&mut CompactBoundaryPayload> {
        self.compact_boundary.as_mut()
    }
}

/// The parts the chain is rebuilt from after a compaction.
#[derive(Debug, Clone, PartialEq)]
pub struct CompactPostContext<T> {
    pub boundary_marker: T,
    pub summary_messages: Vec<T>,
    pub messages_to_keep: Option<Vec<T>>,
    pub attachments: Option<Vec<T>>,
    pub hook_results: Option<Vec<T>>,
}

/// `parseCompactBoundaryPayload(input)`.
pub fn parse_compact_boundary_payload(
    input: &Value,
) -> Result<CompactBoundaryPayload, ContractsError> {
    parse_as(&compact_boundary_payload_schema(), input)
}

/// `parseMicrocompactBoundaryPayload(input)`.
pub fn parse_microcompact_boundary_payload(
    input: &Value,
) -> Result<MicrocompactBoundaryPayload, ContractsError> {
    parse_as(&microcompact_boundary_payload_schema(), input)
}

/// `isCompactBoundaryItem(item)`: an object with a `compactBoundary` key whose value passes the
/// boundary payload schema.
pub fn is_compact_boundary_item(item: &Value) -> bool {
    let Some(boundary) = item.as_object().and_then(|map| map.get("compactBoundary")) else {
        return false;
    };
    zc_schema::zod3::safe_parse(&compact_boundary_payload_schema(), boundary).success
}

/// `buildPostCompactItems(postContext)`: boundary, summaries, kept messages, attachments, hook
/// results, in that fixed restore order.
pub fn build_post_compact_items<T: Clone>(post_context: &CompactPostContext<T>) -> Vec<T> {
    let mut items = vec![post_context.boundary_marker.clone()];
    items.extend(post_context.summary_messages.iter().cloned());
    for group in [
        &post_context.messages_to_keep,
        &post_context.attachments,
        &post_context.hook_results,
    ]
    .into_iter()
    .flatten()
    {
        items.extend(group.iter().cloned());
    }
    items
}

/// `getItemsAfterLastCompactBoundary(items, isBoundary?)`: the items from the last boundary on,
/// inclusive; all of them when there is no boundary. Without a predicate an item is a boundary
/// when its JSON form passes [`is_compact_boundary_item`].
pub fn get_items_after_last_compact_boundary<T: Clone + Serialize>(
    items: &[T],
    is_boundary: Option<&dyn Fn(&T) -> bool>,
) -> Vec<T> {
    let default_is_boundary =
        |item: &T| serde_json::to_value(item).is_ok_and(|value| is_compact_boundary_item(&value));
    let boundary_index = items.iter().rposition(|item| match is_boundary {
        Some(is_boundary) => is_boundary(item),
        None => default_is_boundary(item),
    });
    match boundary_index {
        None => items.to_vec(),
        Some(index) => items[index..].to_vec(),
    }
}

/// `annotateBoundaryWithPreservedSegment(boundary, preservedSegment)`: a copy of the boundary
/// item whose payload carries the preserved segment; the original is left unchanged.
pub fn annotate_boundary_with_preserved_segment<T: HasCompactBoundary + Clone>(
    boundary: &T,
    preserved_segment: CompactPreservedSegment,
) -> Result<T, ContractsError> {
    let mut annotated = boundary.clone();
    let Some(payload) = annotated.compact_boundary_mut() else {
        return Err(ContractsError::Failed(
            "Cannot annotate a compact boundary on an item without compactBoundary".to_string(),
        ));
    };
    payload.preserved_segment = Some(preserved_segment);
    Ok(annotated)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn boundary_payload() -> Value {
        json!({
            "boundaryId": "compact_1",
            "trigger": "manual",
            "phase": "standalone_turn",
            "compactReason": "user_requested",
            "summarySource": "model",
            "preCompactTokenCount": 120000,
            "postCompactTokenCount": 18000,
            "truePostCompactTokenCount": 22000,
            "summarizedMessageCount": 8,
            "keptMessageCount": 2,
            "summaryMessageIds": ["msg_summary"],
            "traceId": "trace_1"
        })
    }

    fn typed_boundary() -> CompactBoundaryPayload {
        parse_compact_boundary_payload(&boundary_payload()).expect("valid")
    }

    fn item(id: &str, compact_boundary: Option<CompactBoundaryPayload>) -> CompactContextItem {
        CompactContextItem {
            id: id.to_string(),
            compact_boundary,
            is_compact_summary: None,
        }
    }

    #[test]
    fn validates_compact_boundary_payloads_at_runtime() {
        let parsed = typed_boundary();
        assert_eq!(parsed.boundary_id, "compact_1");
        assert_eq!(parsed.compact_reason, Some(CompactReason::UserRequested));
        assert_eq!(parsed.phase, Some(CompactPhase::StandaloneTurn));
        assert_eq!(parsed.trigger, CompactTrigger::Manual);
        assert_eq!(parsed.summary_message_ids, ["msg_summary"]);

        let mut unsupported = boundary_payload();
        unsupported["trigger"] = json!("unsupported");
        assert!(matches!(
            parse_compact_boundary_payload(&unsupported),
            Err(ContractsError::Schema(_))
        ));
    }

    #[test]
    fn validates_compact_timeline_payloads_at_runtime() {
        let payload = zc_schema::zod3::parse(
            &compact_timeline_payload_schema(),
            &json!({
                "operationId": "cmp_1",
                "messageId": "msg_compact",
                "status": "started",
                "trigger": "auto",
                "phase": "pre_request",
                "compactReason": "context_limit",
                "text": "\u{6b63}\u{5728}\u{81ea}\u{52a8}\u{538b}\u{7f29}\u{4e0a}\u{4e0b}\u{6587}"
            }),
        )
        .expect("valid");
        assert_eq!(
            serde_json::to_string(&payload).expect("serializes"),
            r#"{"operationId":"cmp_1","messageId":"msg_compact","status":"started","trigger":"auto","phase":"pre_request","compactReason":"context_limit","display":"separator"}"#
        );

        let skipped = parse_compact_timeline_payload(&json!({
            "operationId": "cmp_skipped",
            "messageId": "msg_compact_skipped",
            "status": "skipped",
            "trigger": "manual"
        }))
        .expect("valid");
        assert_eq!(skipped.display, CompactTimelineDisplay::Separator);
        assert_eq!(skipped.status, CompactTimelineStatus::Skipped);
        assert_eq!(skipped.trigger, CompactTrigger::Manual);
    }

    #[test]
    fn validates_microcompact_boundary_payloads_at_runtime() {
        let payload = json!({
            "clearedMessageCount": 2,
            "clearedToolCallIds": ["tool_old_1", "tool_old_2"],
            "keptToolCallIds": ["tool_latest"],
            "postMicrocompactTokenCount": 4000,
            "preMicrocompactTokenCount": 8000,
            "strategy": "local_tool_result_clear",
            "tokensSaved": 4000,
            "traceId": "trace_1",
            "trigger": "token_pressure",
            "turnId": "turn_1"
        });
        let parsed = parse_microcompact_boundary_payload(&payload).expect("valid");
        assert_eq!(parsed.cleared_message_count, 2);
        assert_eq!(parsed.strategy, MicrocompactStrategy::LocalToolResultClear);
        assert_eq!(parsed.tokens_saved, 4000);
        assert_eq!(parsed.trigger, MicrocompactTrigger::TokenPressure);

        let mut other = payload;
        other["strategy"] = json!("provider_cache_edit");
        assert!(parse_microcompact_boundary_payload(&other).is_err());
    }

    #[test]
    fn accepts_legacy_compact_payloads_without_phase_metadata() {
        let mut legacy = boundary_payload();
        let map = legacy.as_object_mut().expect("object");
        map.shift_remove("compactReason");
        map.shift_remove("phase");
        let parsed = parse_compact_boundary_payload(&legacy).expect("valid");
        assert_eq!(parsed.boundary_id, "compact_1");
        assert_eq!(parsed.trigger, CompactTrigger::Manual);
    }

    #[test]
    fn summary_message_ids_default_to_an_empty_list() {
        let mut without = boundary_payload();
        without
            .as_object_mut()
            .expect("object")
            .shift_remove("summaryMessageIds");
        let parsed =
            zc_schema::zod3::parse(&compact_boundary_payload_schema(), &without).expect("valid");
        assert_eq!(parsed["summaryMessageIds"], json!([]));
    }

    #[test]
    fn builds_post_compact_context_in_the_fixed_restore_order() {
        let post = CompactPostContext {
            boundary_marker: item("boundary", Some(typed_boundary())),
            summary_messages: vec![item("summary", None)],
            messages_to_keep: Some(vec![item("kept", None)]),
            attachments: Some(vec![item("attachment", None)]),
            hook_results: Some(vec![item("hook", None)]),
        };
        let ids: Vec<String> = build_post_compact_items(&post)
            .into_iter()
            .map(|message| message.id)
            .collect();
        assert_eq!(ids, ["boundary", "summary", "kept", "attachment", "hook"]);
    }

    #[test]
    fn returns_items_from_the_last_compact_boundary_inclusive() {
        let mut second = typed_boundary();
        second.boundary_id = "compact_2".to_string();
        let items = [
            item("old", None),
            item("boundary-1", Some(typed_boundary())),
            item("summary-1", None),
            item("boundary-2", Some(second)),
            item("summary-2", None),
        ];
        let ids: Vec<String> = get_items_after_last_compact_boundary(&items, None)
            .into_iter()
            .map(|message| message.id)
            .collect();
        assert_eq!(ids, ["boundary-2", "summary-2"]);
        let by_id = |item: &CompactContextItem| item.id == "summary-1";
        assert_eq!(
            get_items_after_last_compact_boundary(&items, Some(&by_id)).len(),
            3
        );
    }

    #[test]
    fn leaves_the_full_chain_intact_when_no_compact_boundary_exists() {
        let items = [item("one", None), item("two", None)];
        assert_eq!(get_items_after_last_compact_boundary(&items, None), items);
    }

    #[test]
    fn annotates_preserved_segment_metadata_without_mutating_the_original_boundary() {
        let boundary = item("boundary", Some(typed_boundary()));
        let segment = CompactPreservedSegment {
            head_message_id: "msg_keep_head".to_string(),
            anchor_message_id: "msg_summary".to_string(),
            tail_message_id: "msg_keep_tail".to_string(),
        };
        let annotated =
            annotate_boundary_with_preserved_segment(&boundary, segment.clone()).expect("ok");
        assert_eq!(
            annotated.compact_boundary.and_then(|b| b.preserved_segment),
            Some(segment.clone())
        );
        assert_eq!(
            boundary.compact_boundary.and_then(|b| b.preserved_segment),
            None
        );
        let error = annotate_boundary_with_preserved_segment(&item("plain", None), segment)
            .expect_err("no boundary");
        assert_eq!(
            error.to_string(),
            "Cannot annotate a compact boundary on an item without compactBoundary"
        );
    }

    #[test]
    fn recognizes_only_schema_valid_compact_boundary_items() {
        assert!(is_compact_boundary_item(
            &json!({ "id": "boundary", "compactBoundary": boundary_payload() })
        ));
        assert!(!is_compact_boundary_item(
            &json!({ "id": "broken", "compactBoundary": {} })
        ));
        assert!(!is_compact_boundary_item(&json!({ "id": "plain" })));
        assert!(!is_compact_boundary_item(&json!(null)));
    }

    #[test]
    fn enums_list_their_wire_strings() {
        let triggers: Vec<&str> = CompactTrigger::ALL.iter().map(|t| t.as_str()).collect();
        assert_eq!(
            triggers,
            ["manual", "auto", "partial", "reactive", "session_memory"]
        );
        assert_eq!(CompactFailureReason::RelinkFailed.as_str(), "relink_failed");
        assert_eq!(CompactStatus::ALL.len(), 5);
    }
}
