//! Port of `packages/shared/src/localTtft.ts`: the local time-to-first-token observation
//! protocol and the cross-process clock calibration.
//!
//! Differences from the TypeScript:
//! - The exported stage tuples stay string arrays (the schemas enumerate them); the string unions
//!   of the inferred types are enums.
//! - The literal `version: 1` fields are `i64`; the schemas reject any other number.
//! - Times are `f64` milliseconds (the TypeScript uses `performance` time with fractions).
//!   [`local_ttft_now`] takes the clock it reads (docs/PORTING.md section 5) and returns its wall
//!   time, which has whole-millisecond resolution.

use serde::{Deserialize, Serialize};
use zc_rt::Clock;
use zc_schema::{Schema, array, boolean, enum_, literal, number, object, string};

/// The stages of a local TTFT measurement, in order.
pub const LOCAL_TTFT_STAGES: [&str; 6] = [
    "renderer_prepare",
    "command_admission",
    "execution_wait",
    "request_prepare",
    "model_request",
    "output_return",
];

/// The histogram buckets of a TTFT measurement, in milliseconds.
pub const LOCAL_TTFT_BUCKETS_MS: [i64; 15] = [
    1, 5, 10, 20, 50, 100, 200, 500, 1000, 2000, 5000, 10000, 30000, 60000, 300000,
];

/// The most details one fact set or record carries.
pub const LOCAL_TTFT_MAX_DETAILS: usize = 64;

/// The preparation stages of a request.
pub const LOCAL_TTFT_PREPARATION_STAGES: [&str; 7] = [
    "context",
    "hooks",
    "persistence",
    "compaction",
    "mcp",
    "tools",
    "request_assembly",
];

fn diagnostic_time() -> Schema {
    number().finite().nonnegative()
}

/// One timed detail of a measurement.
pub fn local_ttft_detail_schema() -> Schema {
    let mut stages: Vec<&str> = LOCAL_TTFT_PREPARATION_STAGES.to_vec();
    stages.extend(["attempt", "retry_wait", "user_confirmation"]);
    object([
        ("id", string().min(1).max(128)),
        ("stage", enum_(&stages)),
        ("start", diagnostic_time()),
        ("end", diagnostic_time().optional()),
        (
            "outcome",
            enum_(&["completed", "failed", "cancelled", "first_output"]).optional(),
        ),
        ("requestId", string().min(1).max(128).optional()),
        ("logicalCallId", string().min(1).max(128).optional()),
        ("role", enum_(&["response", "preparation"]).optional()),
        ("source", enum_(&["renderer", "cli"])),
    ])
    .strict()
    .refine(
        |value| match (value["end"].as_f64(), value["start"].as_f64()) {
            (Some(end), Some(start)) => end >= start,
            (None, _) => value.get("end").is_none(),
            (Some(_), None) => false,
        },
        None,
    )
}

/// One of [`LOCAL_TTFT_STAGES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftStage {
    /// `"renderer_prepare"`
    RendererPrepare,
    /// `"command_admission"`
    CommandAdmission,
    /// `"execution_wait"`
    ExecutionWait,
    /// `"request_prepare"`
    RequestPrepare,
    /// `"model_request"`
    ModelRequest,
    /// `"output_return"`
    OutputReturn,
}

/// The `stage` of a [`LocalTtftDetail`]: a preparation stage or one of the attempt stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftDetailStage {
    /// `"context"`
    Context,
    /// `"hooks"`
    Hooks,
    /// `"persistence"`
    Persistence,
    /// `"compaction"`
    Compaction,
    /// `"mcp"`
    Mcp,
    /// `"tools"`
    Tools,
    /// `"request_assembly"`
    RequestAssembly,
    /// `"attempt"`
    Attempt,
    /// `"retry_wait"`
    RetryWait,
    /// `"user_confirmation"`
    UserConfirmation,
}

/// The `outcome` of a [`LocalTtftDetail`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftDetailOutcome {
    /// `"completed"`
    Completed,
    /// `"failed"`
    Failed,
    /// `"cancelled"`
    Cancelled,
    /// `"first_output"`
    FirstOutput,
}

/// The `role` of a [`LocalTtftDetail`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftDetailRole {
    /// `"response"`
    Response,
    /// `"preparation"`
    Preparation,
}

/// Which process measured a detail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftDetailSource {
    /// `"renderer"`
    Renderer,
    /// `"cli"`
    Cli,
}

/// The type inferred from [`local_ttft_detail_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTtftDetail {
    /// The detail id.
    pub id: String,
    /// The stage.
    pub stage: LocalTtftDetailStage,
    /// The start time.
    pub start: f64,
    /// The end time, not before the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
    /// How the stage ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<LocalTtftDetailOutcome>,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The logical call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_call_id: Option<String>,
    /// Response or preparation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<LocalTtftDetailRole>,
    /// Which process measured it.
    pub source: LocalTtftDetailSource,
}

/// The most pending observations.
pub const LOCAL_TTFT_MAX_PENDING: usize = 128;
/// How long an observation stays pending.
pub const LOCAL_TTFT_TTL_MS: i64 = 300_000;
/// The largest clock error a calibration may have.
pub const LOCAL_TTFT_CLOCK_MAX_ERROR_MS: f64 = 10.0;
/// How long a clock calibration stays valid.
pub const LOCAL_TTFT_CLOCK_TTL_MS: i64 = 60_000;

fn time() -> Schema {
    number().finite().nonnegative()
}

fn identifier() -> Schema {
    string().min(1).max(128)
}

/// The observation context a command carries: bounded and without body text.
pub fn local_ttft_context_schema() -> Schema {
    object([("version", literal(1)), ("observationId", string().uuid())]).strict()
}

/// The type inferred from [`local_ttft_context_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTtftContext {
    /// Always 1.
    pub version: i64,
    /// The observation id (a UUID).
    pub observation_id: String,
}

/// The clock probe answer of a process.
pub fn local_ttft_clock_schema() -> Schema {
    object([
        ("instanceId", identifier()),
        ("receivedAt", time()),
        ("sentAt", time()),
    ])
    .strict()
}

/// The type inferred from [`local_ttft_clock_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTtftClock {
    /// The answering process instance.
    pub instance_id: String,
    /// When the probe arrived, in the answering process's clock.
    pub received_at: f64,
    /// When the answer left, in the answering process's clock.
    pub sent_at: f64,
}

/// The offset of a remote clock and its error bound.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTtftCalibration {
    /// The remote process instance.
    pub instance_id: String,
    /// The local clock minus the remote clock: `(start + end - receivedAt - sentAt) / 2`.
    pub offset_ms: f64,
    /// Half the network round trip.
    pub error_ms: f64,
    /// When the calibration was measured (local time).
    pub measured_at: f64,
}

/// The round trip minus the server processing gives the offset and the measured error bound;
/// `None` when the inputs are inconsistent or the error exceeds
/// [`LOCAL_TTFT_CLOCK_MAX_ERROR_MS`].
pub fn calibrate_local_ttft_clock(
    start: f64,
    end: f64,
    clock: &LocalTtftClock,
) -> Option<LocalTtftCalibration> {
    let network_ms = end - start - (clock.sent_at - clock.received_at);
    if ![start, end, clock.received_at, clock.sent_at]
        .iter()
        .all(|value| value.is_finite())
        || end < start
        || clock.sent_at < clock.received_at
        || network_ms < 0.0
        || network_ms / 2.0 > LOCAL_TTFT_CLOCK_MAX_ERROR_MS
    {
        return None;
    }
    Some(LocalTtftCalibration {
        instance_id: clock.instance_id.clone(),
        offset_ms: (start + end - clock.received_at - clock.sent_at) / 2.0,
        error_ms: network_ms / 2.0,
        measured_at: end,
    })
}

/// The kind of the first output.
pub fn local_ttft_output_kind_schema() -> Schema {
    enum_(&["text", "reasoning", "tool"])
}

/// The type inferred from [`local_ttft_output_kind_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftOutputKind {
    /// `"text"`
    Text,
    /// `"reasoning"`
    Reasoning,
    /// `"tool"`
    Tool,
}

/// How the message was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftSendMode {
    /// `"idle"`
    Idle,
    /// `"queued"`
    Queued,
    /// `"guided"`
    Guided,
}

/// How the observed command ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftTerminal {
    /// `"completed"`
    Completed,
    /// `"failed"`
    Failed,
    /// `"cancelled"`
    Cancelled,
    /// `"rejected"`
    Rejected,
    /// `"interrupted"`
    Interrupted,
}

/// Why the observation is excluded from the statistics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftExclusion {
    /// `"busy"`
    Busy,
    /// `"retry"`
    Retry,
    /// `"unsupported"`
    Unsupported,
    /// `"failed"`
    Failed,
    /// `"capacity"`
    Capacity,
}

/// The facts the CLI reports for one observation.
pub fn local_ttft_facts_schema() -> Schema {
    let send_mode = enum_(&["idle", "queued", "guided"]);
    let context = local_ttft_context_schema();
    let mut fields: Vec<(String, Schema)> = context
        .shape()
        .expect("the context schema is an object")
        .to_vec();
    let rest = [
        ("instanceId", identifier()),
        ("commandId", identifier()),
        ("sessionId", identifier().optional()),
        ("turnId", identifier().optional()),
        ("productTurnId", identifier().optional()),
        ("queryId", identifier().optional()),
        ("requestId", identifier().optional()),
        ("logicalCallId", identifier().optional()),
        ("cliVersion", identifier().optional()),
        ("provider", identifier().optional()),
        ("model", identifier().optional()),
        (
            "details",
            array(local_ttft_detail_schema())
                .max(LOCAL_TTFT_MAX_DETAILS)
                .optional(),
        ),
        ("truncated", boolean().optional()),
        ("revision", number().int().nonnegative().optional()),
        ("sendMode", send_mode.optional()),
        ("clockInvalid", boolean().optional()),
        ("receivedAt", time()),
        ("admittedAt", time().optional()),
        ("executionAt", time().optional()),
        ("requestAt", time().optional()),
        ("outputAt", time().optional()),
        ("outputKind", local_ttft_output_kind_schema().optional()),
        (
            "terminal",
            enum_(&[
                "completed",
                "failed",
                "cancelled",
                "rejected",
                "interrupted",
            ])
            .optional(),
        ),
        (
            "excluded",
            enum_(&["busy", "retry", "unsupported", "failed", "capacity"]).optional(),
        ),
    ];
    fields.extend(
        rest.into_iter()
            .map(|(name, schema)| (name.to_owned(), schema)),
    );
    object(fields).strict()
}

/// The type inferred from [`local_ttft_facts_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTtftFacts {
    /// Always 1.
    pub version: i64,
    /// The observation id (a UUID).
    pub observation_id: String,
    /// The CLI instance.
    pub instance_id: String,
    /// The command.
    pub command_id: String,
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The product turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_turn_id: Option<String>,
    /// The query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<String>,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The logical call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_call_id: Option<String>,
    /// The CLI version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_version: Option<String>,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The timed details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Vec<LocalTtftDetail>>,
    /// Whether details were dropped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// The revision of the facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
    /// How the message was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_mode: Option<LocalTtftSendMode>,
    /// Whether the clock was invalid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_invalid: Option<bool>,
    /// When the CLI received the command.
    pub received_at: f64,
    /// When the command was admitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admitted_at: Option<f64>,
    /// When execution started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_at: Option<f64>,
    /// When the model request left.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_at: Option<f64>,
    /// When the first output arrived.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_at: Option<f64>,
    /// The kind of the first output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_kind: Option<LocalTtftOutputKind>,
    /// How the command ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal: Option<LocalTtftTerminal>,
    /// Why the observation is excluded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub excluded: Option<LocalTtftExclusion>,
}

/// One measured interval of a record.
pub fn local_ttft_interval_schema() -> Schema {
    object([
        ("stage", enum_(&LOCAL_TTFT_STAGES)),
        ("start", time()),
        ("end", time()),
        ("source", enum_(&["renderer", "cli", "aligned"])),
    ])
    .strict()
    .refine(
        |interval| {
            interval["end"].as_f64().unwrap_or(f64::NAN)
                >= interval["start"].as_f64().unwrap_or(f64::NAN)
        },
        None,
    )
}

/// Which clock an interval is measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftIntervalSource {
    /// `"renderer"`
    Renderer,
    /// `"cli"`
    Cli,
    /// `"aligned"`: CLI time aligned to the renderer clock.
    Aligned,
}

/// The type inferred from [`local_ttft_interval_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalTtftInterval {
    /// The stage.
    pub stage: LocalTtftStage,
    /// The start time.
    pub start: f64,
    /// The end time, not before the start.
    pub end: f64,
    /// Which clock.
    pub source: LocalTtftIntervalSource,
}

/// The kind of a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftRecordKind {
    /// `"start"`
    Start,
    /// `"first_output"`
    FirstOutput,
    /// `"first_text"`
    FirstText,
    /// `"no_text"`
    NoText,
    /// `"excluded"`
    Excluded,
    /// `"checkpoint"`
    Checkpoint,
}

/// The outcome of a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftRecordOutcome {
    /// `"success"`
    Success,
    /// `"busy"`
    Busy,
    /// `"retry"`
    Retry,
    /// `"unsupported"`
    Unsupported,
    /// `"failed"`
    Failed,
    /// `"cancelled"`
    Cancelled,
    /// `"background"`
    Background,
    /// `"expired"`
    Expired,
    /// `"capacity"`
    Capacity,
    /// `"recovery"`
    Recovery,
    /// `"resync"`: the online snapshot after a desktop continuous buffer overflow or projection
    /// rebuild; not the replayable recovery of the phone.
    Resync,
    /// `"clock_invalid"`
    ClockInvalid,
    /// `"rejected"`
    Rejected,
    /// `"interrupted"`
    Interrupted,
    /// `"guided"`
    Guided,
    /// `"unclosed"`
    Unclosed,
}

/// The quality of a record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftQuality {
    /// `"complete"`
    Complete,
    /// `"missing"`
    Missing,
    /// `"clock_invalid"`
    ClockInvalid,
}

/// Whether the window was visible during the measurement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalTtftVisibility {
    /// `"foreground"`
    Foreground,
    /// `"background"`
    Background,
    /// `"background_returned"`
    BackgroundReturned,
}

/// One visibility change during a measurement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LocalTtftVisibilityChange {
    /// When it changed.
    pub at: f64,
    /// Whether the window became visible.
    pub foreground: bool,
}

/// One TTFT record of the renderer.
pub fn local_ttft_record_schema() -> Schema {
    object([
        ("version", literal(1)),
        ("observationId", string().uuid()),
        ("commandId", identifier().optional()),
        ("sessionId", identifier().optional()),
        ("turnId", identifier().optional()),
        ("productTurnId", identifier().optional()),
        ("queryId", identifier().optional()),
        ("requestId", identifier().optional()),
        ("logicalCallId", identifier().optional()),
        ("cliVersion", identifier().optional()),
        ("cliInstanceId", identifier().optional()),
        (
            "kind",
            enum_(&[
                "start",
                "first_output",
                "first_text",
                "no_text",
                "excluded",
                "checkpoint",
            ]),
        ),
        (
            "outcome",
            enum_(&[
                "success",
                "busy",
                "retry",
                "unsupported",
                "failed",
                "cancelled",
                "background",
                "expired",
                "capacity",
                "recovery",
                // The online snapshot after a desktop continuous buffer overflow or projection
                // rebuild; not the replayable recovery of the phone.
                "resync",
                "clock_invalid",
                "rejected",
                "interrupted",
                "guided",
                "unclosed",
            ]),
        ),
        ("start", time()),
        ("end", time()),
        (
            "firstOutputKind",
            local_ttft_output_kind_schema().optional(),
        ),
        ("quality", enum_(&["complete", "missing", "clock_invalid"])),
        ("clockErrorMs", time().optional()),
        ("intervals", array(local_ttft_interval_schema()).max(6)),
        ("checkpointId", identifier().optional()),
        (
            "details",
            array(local_ttft_detail_schema())
                .max(LOCAL_TTFT_MAX_DETAILS)
                .optional(),
        ),
        ("truncated", boolean().optional()),
        ("sendMode", enum_(&["idle", "queued", "guided"]).optional()),
        (
            "visibility",
            enum_(&["foreground", "background", "background_returned"]).optional(),
        ),
        (
            "visibilityChanges",
            array(object([("at", time()), ("foreground", boolean())]).strict())
                .max(32)
                .optional(),
        ),
        ("userWaitMs", time().optional()),
        ("executionMs", time().optional()),
        ("timingReliable", boolean().optional()),
        ("cliTimingReliable", boolean().optional()),
        ("provider", identifier().optional()),
        ("model", identifier().optional()),
    ])
    .strict()
    .refine(
        |record| {
            record["end"].as_f64().unwrap_or(f64::NAN)
                >= record["start"].as_f64().unwrap_or(f64::NAN)
        },
        None,
    )
}

/// The type inferred from [`local_ttft_record_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTtftRecord {
    /// Always 1.
    pub version: i64,
    /// The observation id (a UUID).
    pub observation_id: String,
    /// The command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command_id: Option<String>,
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The product turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product_turn_id: Option<String>,
    /// The query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query_id: Option<String>,
    /// The request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// The logical call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logical_call_id: Option<String>,
    /// The CLI version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_version: Option<String>,
    /// The CLI instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_instance_id: Option<String>,
    /// The record kind.
    pub kind: LocalTtftRecordKind,
    /// The outcome.
    pub outcome: LocalTtftRecordOutcome,
    /// The start time.
    pub start: f64,
    /// The end time, not before the start.
    pub end: f64,
    /// The kind of the first output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_output_kind: Option<LocalTtftOutputKind>,
    /// The quality.
    pub quality: LocalTtftQuality,
    /// The clock error bound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clock_error_ms: Option<f64>,
    /// The measured intervals (at most six).
    pub intervals: Vec<LocalTtftInterval>,
    /// The checkpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint_id: Option<String>,
    /// The timed details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Vec<LocalTtftDetail>>,
    /// Whether details were dropped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// How the message was sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub send_mode: Option<LocalTtftSendMode>,
    /// The visibility during the measurement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<LocalTtftVisibility>,
    /// The visibility changes (at most 32).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility_changes: Option<Vec<LocalTtftVisibilityChange>>,
    /// How long the user waited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_wait_ms: Option<f64>,
    /// How long execution took.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution_ms: Option<f64>,
    /// Whether the timing is reliable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timing_reliable: Option<bool>,
    /// Whether the CLI timing is reliable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_timing_reliable: Option<bool>,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// A batch of records the renderer sends.
pub fn local_ttft_batch_schema() -> Schema {
    object([
        ("version", literal(1)),
        ("rendererInstanceId", identifier()),
        ("sequence", number().int().nonnegative()),
        ("records", array(local_ttft_record_schema()).max(32)),
        ("dropped", number().int().nonnegative()),
    ])
    .strict()
}

/// The type inferred from [`local_ttft_batch_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTtftBatch {
    /// Always 1.
    pub version: i64,
    /// The renderer instance.
    pub renderer_instance_id: String,
    /// The batch sequence number.
    pub sequence: u64,
    /// The records (at most 32).
    pub records: Vec<LocalTtftRecord>,
    /// How many records were dropped.
    pub dropped: u64,
}

/// The current time on the TTFT time line (`performance.timeOrigin + performance.now()`).
pub fn local_ttft_now(clock: &dyn Clock) -> f64 {
    clock.wall_ms() as f64
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const OBSERVATION: &str = "e0b15fc2-3a50-4d73-854d-61fa148cbfd0";

    // From test/localTtft.test.ts (the commands query case belongs to command.rs).
    #[test]
    fn accepts_only_a_bounded_context_without_body_text() {
        let context = json!({"version": 1, "observationId": OBSERVATION});
        assert!(local_ttft_context_schema().safe_parse(&context).success);
        assert!(
            !local_ttft_context_schema()
                .safe_parse(
                    &json!({"version": 1, "observationId": OBSERVATION, "prompt": "private"})
                )
                .success
        );
        let stages: Vec<i64> = vec![0; 100];
        assert!(
            !local_ttft_facts_schema()
                .safe_parse(&json!({"version": 1, "observationId": OBSERVATION, "stages": stages}))
                .success
        );
    }

    #[test]
    fn calibration_subtracts_server_processing() {
        let clock = |received_at, sent_at| LocalTtftClock {
            instance_id: "cli".to_owned(),
            received_at,
            sent_at,
        };
        assert_eq!(
            calibrate_local_ttft_clock(1000.0, 1014.0, &clock(1202.0, 1212.0)),
            Some(LocalTtftCalibration {
                instance_id: "cli".to_owned(),
                offset_ms: -200.0,
                error_ms: 2.0,
                measured_at: 1014.0,
            })
        );
        assert_eq!(
            calibrate_local_ttft_clock(1000.0, 1050.0, &clock(1202.0, 1203.0)),
            None
        );
        assert_eq!(
            calibrate_local_ttft_clock(1000.0, 1001.0, &clock(1202.0, 1212.0)),
            None
        );
        assert_eq!(
            calibrate_local_ttft_clock(f64::NAN, 1001.0, &clock(1.0, 1.0)),
            None
        );
    }

    #[test]
    fn details_need_end_not_before_start() {
        let detail = |end: serde_json::Value| {
            let mut value = json!({"id": "d", "stage": "retry_wait", "start": 5, "source": "cli"});
            if !end.is_null() {
                value["end"] = end;
            }
            local_ttft_detail_schema().safe_parse(&value).success
        };
        assert!(detail(serde_json::Value::Null));
        assert!(detail(json!(5)));
        assert!(!detail(json!(4)));
    }

    #[test]
    fn facts_and_batches_round_trip() {
        let facts = json!({
            "version": 1,
            "observationId": OBSERVATION,
            "instanceId": "cli-1",
            "commandId": "c",
            "details": [{"id": "d", "stage": "mcp", "start": 1, "end": 2.5, "source": "cli"}],
            "sendMode": "queued",
            "receivedAt": 10,
            "outputKind": "tool",
            "excluded": "capacity"
        });
        let parsed = local_ttft_facts_schema()
            .parse(&facts)
            .expect("valid facts");
        let typed: LocalTtftFacts = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
        let batch = json!({
            "version": 1,
            "rendererInstanceId": "r",
            "sequence": 3,
            "records": [{
                "version": 1,
                "observationId": OBSERVATION,
                "kind": "first_text",
                "outcome": "resync",
                "start": 1,
                "end": 9,
                "quality": "clock_invalid",
                "intervals": [{"stage": "model_request", "start": 2, "end": 8, "source": "aligned"}],
                "visibility": "background_returned",
                "visibilityChanges": [{"at": 3, "foreground": false}]
            }],
            "dropped": 0
        });
        let parsed = local_ttft_batch_schema()
            .parse(&batch)
            .expect("valid batch");
        let typed: LocalTtftBatch = zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
        let mut bad = batch.clone();
        bad["records"][0]["end"] = json!(0);
        assert!(!local_ttft_batch_schema().safe_parse(&bad).success);
    }

    #[test]
    fn now_reads_the_given_clock() {
        let clock = zc_rt::FakeClock::new(1_700_000_000_000);
        assert_eq!(local_ttft_now(&clock), 1_700_000_000_000.0);
    }
}
