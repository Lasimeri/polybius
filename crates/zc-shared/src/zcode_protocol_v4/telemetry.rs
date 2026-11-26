//! Port of `packages/shared/src/zcode-protocol-v4/telemetry.ts`: the live conversation facts the
//! CLI sends over `v4/telemetry/event`.
//!
//! Differences from the TypeScript:
//! - The port has no telemetry behaviour (docs/PORTING.md section 7); the schema is kept whole
//!   because the transport carries these facts.
//! - `ConversationTelemetryFact` (ten strict members plus the background turn attribution of
//!   `turn.started`) is [`ConversationTelemetryFact`], the schema-validated JSON object with a
//!   typed `kind`; no consumer of the port reads the member fields.
//! - The private member schemas are private functions; `factBaseFields` is
//!   [`fact_base_fields`], spread at the front of each member like the TypeScript object spread.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_regex::JsRegex;
use zc_schema::{
    IssueSpec, PathSegment, Schema, boolean, discriminated_union, enum_, literal, number, object,
    string,
};

use super::core::timestamp_schema;
use crate::zcode_protocol_legacy_types::zcode_synthetic_user_message_source_schema;

fn regex(source: &str, flags: &str) -> JsRegex {
    JsRegex::new(source, flags).expect("the constant pattern is a valid JavaScript expression")
}

static BRACKETED_HOST: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^\[[0-9a-f:.]+\]$", "iu"));
static FORBIDDEN_HOST_CHARACTERS: LazyLock<JsRegex> = LazyLock::new(|| regex(r"[\s/:?#@]", "u"));
static COMMAND_HASH: LazyLock<JsRegex> = LazyLock::new(|| regex(r"^[a-f0-9]{16}$", "u"));

fn fact_base_fields() -> Vec<(&'static str, Schema)> {
    vec![
        // The App Memory switch adopted when the session was created; not a memory read / write
        // result.
        ("memoryEnabled", boolean().optional()),
        ("version", literal(1)),
        ("eventId", string().min(1)),
        ("eventSeq", number().int().nonnegative()),
        ("occurredAt", timestamp_schema()),
        ("sessionId", string().min(1)),
        ("sourceCommandId", string().min(1).optional()),
        ("turnId", string().min(1).optional()),
    ]
}

fn fact(kind: &'static str, fields: Vec<(&'static str, Schema)>) -> Schema {
    let mut shape = fact_base_fields();
    shape.push(("kind", literal(kind)));
    shape.extend(fields);
    object(shape).strict()
}

fn provider_hostname_schema() -> Schema {
    string().min(1).refine(
        |value| {
            let Some(value) = value.as_str() else {
                return false;
            };
            BRACKETED_HOST.is_match(value)
                || (!FORBIDDEN_HOST_CHARACTERS.is_match(value)
                    && !value.contains('[')
                    && !value.contains(']')
                    && value.trim_matches(zc_json::number::is_js_whitespace) == value)
        },
        "providerHostname must be a hostname without scheme, port, path, query, credentials or fragment",
    )
}

fn non_negative_int() -> Schema {
    number().int().nonnegative()
}

fn tool_performance_fact_schema() -> Schema {
    object([
        ("totalMs", non_negative_int().optional()),
        ("permissionWaitMs", non_negative_int().optional()),
        ("commandRunMs", non_negative_int().optional()),
        ("firstOutputMs", non_negative_int().optional()),
        ("noOutputMs", non_negative_int().optional()),
        ("exitCode", number().int().optional()),
        ("timedOut", boolean().optional()),
        ("outputBytes", non_negative_int().optional()),
        ("commandCategory", string().max(64).optional()),
        ("commandName", string().max(128).optional()),
        ("commandCount", non_negative_int().optional()),
        (
            "commandStatus",
            enum_(&[
                "completed",
                "failed",
                "timed_out",
                "cancelled",
                "spawn_error",
                "backgrounded",
            ])
            .optional(),
        ),
        (
            "commandHash",
            string().regex(COMMAND_HASH.clone()).optional(),
        ),
        ("fsReadMs", non_negative_int().optional()),
        ("fsWriteMs", non_negative_int().optional()),
        ("patchMatchMs", non_negative_int().optional()),
        ("fileCount", non_negative_int().optional()),
        ("totalBytes", non_negative_int().optional()),
        ("maxFileBytes", non_negative_int().optional()),
        ("hunkCount", non_negative_int().optional()),
        ("matchAttempts", non_negative_int().optional()),
        (
            "workspaceKind",
            enum_(&["local", "remote", "unknown"]).optional(),
        ),
    ])
    .strict()
}

fn turn_started_fact_schema() -> Schema {
    fact(
        "turn.started",
        vec![
            ("executionKind", enum_(&["agent", "controlOnly"]).optional()),
            (
                "inputSource",
                zcode_synthetic_user_message_source_schema().optional(),
            ),
            // `workflow`: an independent turn woken by the completion / question notification of a
            // dynamic-workflow run.
            (
                "backgroundSource",
                enum_(&["bash", "subagent", "workflow"]).optional(),
            ),
            ("automationId", string().min(1).optional()),
            ("offPeakTaskId", string().min(1).optional()),
            ("offPeakRunType", enum_(&["init", "resume"]).optional()),
            ("taskTrigger", enum_(&["schedule", "manual"]).optional()),
            ("scheduledAt", timestamp_schema().optional()),
        ],
    )
}

fn model_request_status_fact_schema() -> Schema {
    fact(
        "model.request.status",
        vec![
            ("requestId", string().min(1)),
            (
                "status",
                enum_(&[
                    "model_request_started",
                    "model_request_completed",
                    "model_request_failed",
                    "model_retry_scheduled",
                    "model_stream_stalled",
                ]),
            ),
            ("providerId", string()),
            ("modelId", string()),
            ("providerKind", string().optional()),
            ("providerHostname", provider_hostname_schema().optional()),
            ("transport", string()),
            ("querySource", string().optional()),
            ("queryId", string().min(1).optional()),
            ("attempt", non_negative_int()),
            ("maxAttempts", non_negative_int()),
            ("durationMs", number().nonnegative().optional()),
            ("reason", string().optional()),
            ("retryable", boolean().optional()),
            ("statusCode", number().int().optional()),
            ("delayMs", number().nonnegative().optional()),
            ("nextAttempt", non_negative_int().optional()),
            ("idleMs", number().nonnegative().optional()),
            ("timeoutMs", number().nonnegative().optional()),
        ],
    )
}

fn stream_chunk_fact_schema() -> Schema {
    fact(
        "stream.chunk",
        vec![
            ("channel", enum_(&["thought", "text"])),
            ("chunkLength", non_negative_int()),
            ("firstChunk", boolean()),
            ("assistantMessageId", string().min(1).optional()),
            ("partId", string().min(1).optional()),
            ("parentToolCallId", string().min(1).optional()),
        ],
    )
}

fn tool_lifecycle_fact_schema() -> Schema {
    fact(
        "tool.lifecycle",
        vec![
            (
                "phase",
                enum_(&["scheduled", "started", "progress", "completed", "failed"]),
            ),
            ("toolCallId", string().min(1)),
            ("toolName", string().optional()),
            ("durationMs", number().nonnegative().optional()),
            ("errorCode", string().optional()),
            ("errorMessage", string().optional()),
            ("parentToolCallId", string().min(1).optional()),
            ("childToolCallId", string().min(1).optional()),
            ("agentId", string().min(1).optional()),
            ("agentType", string().optional()),
            ("childSessionId", string().min(1).optional()),
            ("background", boolean().optional()),
            ("skillQualifiedName", string().min(1).optional()),
            ("skillPluginId", string().min(1).optional()),
            (
                "skillSource",
                enum_(&["agents", "zcode", "bundled", "plugin", "remote"]).optional(),
            ),
            ("performance", tool_performance_fact_schema().optional()),
            ("automationId", string().min(1).optional()),
        ],
    )
}

fn permission_lifecycle_fact_schema() -> Schema {
    fact(
        "permission.lifecycle",
        vec![
            ("phase", enum_(&["requested", "resolved", "denied"])),
            ("requestId", string().min(1).optional()),
            ("toolCallId", string().min(1)),
            ("toolName", string().optional()),
            ("childSessionId", string().min(1).optional()),
            ("background", boolean().optional()),
            (
                "decision",
                enum_(&["allow", "deny", "escalate", "modify"]).optional(),
            ),
        ],
    )
}

fn usage_delta_fact_schema() -> Schema {
    fact(
        "usage.delta",
        vec![
            ("requestId", string().min(1).optional()),
            ("providerId", string().optional()),
            ("modelId", string().optional()),
            ("providerKind", string().optional()),
            ("providerHostname", provider_hostname_schema().optional()),
            ("inputTokens", number().nonnegative()),
            ("outputTokens", number().nonnegative()),
            ("totalTokens", number().nonnegative()),
            ("reasoningTokens", number().nonnegative()),
            ("cacheReadTokens", number().nonnegative()),
            ("cacheWriteTokens", number().nonnegative()),
        ],
    )
}

fn subagent_lifecycle_fact_schema() -> Schema {
    fact(
        "subagent.lifecycle",
        vec![
            ("phase", enum_(&["spawned", "stopped"])),
            ("agentId", string().min(1)),
            ("agentType", string().optional()),
            ("childSessionId", string().min(1)),
            ("parentToolCallId", string().min(1).optional()),
            ("background", boolean()),
            ("status", string().optional()),
            ("errorMessage", string().optional()),
        ],
    )
}

/// The ownership fact of dynamic workflow subagents, derived from the workflow run progress
/// events of the parent session:
/// - `actor-spawned`: a subagent session was born. `childSessionId` is the child session id the
///   driver generated, `sourceCommandId` (a base field) is the launch input id of the run; the
///   subagent steps hang under it.
/// - `run-settled`: the settlement of the run is the terminal state of all its subagents (the
///   subagent sessions live until the run is disposed). `status` is the run's terminal state;
///   `stopReason` is present only with `stopped`.
///
/// It carries only ids and states, no script, prompt or result body.
fn workflow_lifecycle_fact_schema() -> Schema {
    fact(
        "workflow.lifecycle",
        vec![
            ("phase", enum_(&["actor-spawned", "run-settled"])),
            ("runId", string().min(1)),
            ("toolCallId", string().min(1).optional()),
            ("agentId", string().min(1).optional()),
            ("childSessionId", string().min(1).optional()),
            (
                "status",
                enum_(&["completed", "errored", "stopped"]).optional(),
            ),
            (
                "stopReason",
                enum_(&["user", "model", "provider", "interrupted", "superseded"]).optional(),
            ),
            ("errorMessage", string().optional()),
        ],
    )
}

fn turn_terminal_fact_schema() -> Schema {
    fact(
        "turn.terminal",
        vec![
            ("status", enum_(&["success", "interrupted", "failed"])),
            ("resultType", string().optional()),
            ("durationMs", number().nonnegative().optional()),
            ("tokenCount", number().nonnegative().optional()),
            ("toolCallCount", non_negative_int().optional()),
            ("errorCode", string().optional()),
            ("errorMessage", string().optional()),
            ("errorRetryable", boolean().optional()),
            ("turnPhase", string().optional()),
            ("backgroundSubagentResultConsumed", boolean().optional()),
            // This turn consumed a notification of a dynamic-workflow run (completion /
            // question); the wf dimension of `agent_composition`.
            ("workflowResultConsumed", boolean().optional()),
        ],
    )
}

fn compaction_terminal_fact_schema() -> Schema {
    fact(
        "compaction.terminal",
        vec![
            ("operationId", string().min(1)),
            ("messageId", string().min(1).optional()),
            ("summaryMessageId", string().min(1).optional()),
            ("status", enum_(&["completed", "failed", "interrupted"])),
            (
                "trigger",
                enum_(&["manual", "auto", "partial", "reactive", "session_memory"]),
            ),
            ("compactReason", string().optional()),
            ("reason", string().optional()),
            ("attempt", number().int().positive().optional()),
            ("maxAttempts", number().int().positive().optional()),
            ("startedAt", timestamp_schema().optional()),
            ("endedAt", timestamp_schema().optional()),
            ("preCompactTokenCount", non_negative_int().optional()),
            ("postCompactTokenCount", non_negative_int().optional()),
            ("truePostCompactTokenCount", non_negative_int().optional()),
            ("modelName", string().optional()),
            ("modelProvider", string().optional()),
        ],
    )
}

fn is_present(fact: &Value, key: &str) -> bool {
    match fact.get(key) {
        None | Some(Value::Null) => false,
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

/// The live session facts the CLI sends over `v4/telemetry/event`, for desktop analytics and the
/// statistics of running sessions. Every member is strict, so a new runtime field cannot carry a
/// prompt, a tool input or a provider URL out by accident.
fn conversation_telemetry_fact_runtime_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            turn_started_fact_schema(),
            model_request_status_fact_schema(),
            stream_chunk_fact_schema(),
            tool_lifecycle_fact_schema(),
            permission_lifecycle_fact_schema(),
            usage_delta_fact_schema(),
            subagent_lifecycle_fact_schema(),
            workflow_lifecycle_fact_schema(),
            turn_terminal_fact_schema(),
            compaction_terminal_fact_schema(),
        ],
    )
    .super_refine(|fact, context| {
        let kind = fact.get("kind").and_then(Value::as_str);
        if kind == Some("turn.started")
            && is_present(fact, "automationId")
            && is_present(fact, "offPeakTaskId")
        {
            context.add_issue(IssueSpec::custom(
                "automationId and offPeakTaskId are mutually exclusive",
            ));
        }
        if kind == Some("turn.started")
            && is_present(fact, "offPeakRunType")
            && !is_present(fact, "offPeakTaskId")
        {
            context.add_issue(
                IssueSpec::custom("offPeakRunType requires offPeakTaskId")
                    .path(vec![PathSegment::Key("offPeakRunType".to_string())]),
            );
        }
        // The members of a discriminatedUnion must be bare ZodObjects, so required-by-phase can
        // only be written here.
        let phase = fact.get("phase").and_then(Value::as_str);
        if kind == Some("workflow.lifecycle")
            && phase == Some("actor-spawned")
            && (!is_present(fact, "agentId") || !is_present(fact, "childSessionId"))
        {
            context.add_issue(IssueSpec::custom(
                "actor-spawned requires agentId and childSessionId",
            ));
        }
        if kind == Some("workflow.lifecycle")
            && phase == Some("run-settled")
            && !is_present(fact, "status")
        {
            context.add_issue(
                IssueSpec::custom("run-settled requires status")
                    .path(vec![PathSegment::Key("status".to_string())]),
            );
        }
    })
}

/// `conversationTelemetryFactSchema`.
pub fn conversation_telemetry_fact_schema() -> Schema {
    conversation_telemetry_fact_runtime_schema().transform(Value::clone)
}

crate::wire_string_enum! {
    /// The kind of a conversation telemetry fact.
    pub enum ConversationTelemetryFactKind {
        /// `"turn.started"`
        TurnStarted = "turn.started",
        /// `"model.request.status"`
        ModelRequestStatus = "model.request.status",
        /// `"stream.chunk"`
        StreamChunk = "stream.chunk",
        /// `"tool.lifecycle"`
        ToolLifecycle = "tool.lifecycle",
        /// `"permission.lifecycle"`
        PermissionLifecycle = "permission.lifecycle",
        /// `"usage.delta"`
        UsageDelta = "usage.delta",
        /// `"subagent.lifecycle"`
        SubagentLifecycle = "subagent.lifecycle",
        /// `"workflow.lifecycle"`
        WorkflowLifecycle = "workflow.lifecycle",
        /// `"turn.terminal"`
        TurnTerminal = "turn.terminal",
        /// `"compaction.terminal"`
        CompactionTerminal = "compaction.terminal",
    }
}

/// The type of [`conversation_telemetry_fact_schema`]: a validated fact object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationTelemetryFact {
    /// The kind.
    pub kind: ConversationTelemetryFactKind,
    /// The other fields, in wire order.
    #[serde(flatten)]
    pub fields: Map<String, Value>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn base(kind: &str) -> Value {
        json!({"version": 1, "eventId": "e", "eventSeq": 0, "occurredAt": 1,
            "sessionId": "s", "kind": kind})
    }

    #[test]
    fn facts_are_strict_and_refined() {
        let mut usage = base("usage.delta");
        for key in [
            "inputTokens",
            "outputTokens",
            "totalTokens",
            "reasoningTokens",
            "cacheReadTokens",
            "cacheWriteTokens",
        ] {
            usage[key] = json!(1);
        }
        usage["providerHostname"] = json!("api.example.com");
        assert!(
            conversation_telemetry_fact_schema()
                .safe_parse(&usage)
                .success
        );
        usage["providerHostname"] = json!("https://api.example.com");
        assert!(
            !conversation_telemetry_fact_schema()
                .safe_parse(&usage)
                .success
        );
        usage["providerHostname"] = json!("[::1]");
        let parsed = conversation_telemetry_fact_schema()
            .parse(&usage)
            .expect("bracketed host");
        let typed: ConversationTelemetryFact = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(typed.kind, ConversationTelemetryFactKind::UsageDelta);

        let mut started = base("turn.started");
        started["offPeakRunType"] = json!("init");
        let error = conversation_telemetry_fact_schema()
            .parse(&started)
            .expect_err("needs offPeakTaskId");
        assert!(
            error
                .to_string()
                .contains("offPeakRunType requires offPeakTaskId")
        );
        let mut settled = base("workflow.lifecycle");
        settled["phase"] = json!("run-settled");
        settled["runId"] = json!("r");
        assert!(
            !conversation_telemetry_fact_schema()
                .safe_parse(&settled)
                .success
        );
        let mut extra = base("stream.chunk");
        extra["channel"] = json!("text");
        extra["chunkLength"] = json!(1);
        extra["firstChunk"] = json!(true);
        assert!(
            conversation_telemetry_fact_schema()
                .safe_parse(&extra)
                .success
        );
        extra["prompt"] = json!("leak");
        assert!(
            !conversation_telemetry_fact_schema()
                .safe_parse(&extra)
                .success
        );
    }
}
