//! Port of `packages/shared/src/zcode-protocol-v4/transport.ts`: the transport shell of protocol
//! v4: connection handshake, subscription, frame envelopes, the v4 RPC methods and the schemas
//! of their parameters and results (row paging, plans, file changes, workflow run queries,
//! usage, the attachment upload/read transactions).
//!
//! The phases are type placeholders (enabled once the channel layer is wired); the data shapes
//! are final per the specification. The logical / physical / candidate schemas of the three
//! topics share one generic transport declaration so they cannot fork across files.
//!
//! Differences from the TypeScript:
//! - Schemas are `fn ..._schema() -> Schema` built once and cached; exported inferred types are
//!   serde types (see the conventions in `zcode_protocol::index`). The frame factory
//!   `createTopicFrameSchema` is [`create_topic_frame_schema`], and the generic `TopicFrame<S, D>`
//!   is a generic struct whose payload is the `kind`-tagged [`TopicFramePayload`].
//! - Frames of a topic flatten the generic frame and add their own fields after it, keeping
//!   the key order of the `.extend` in the TypeScript.
//! - `V4_METHODS` and `V4_NOTIFICATIONS` are an enum plus a constant table, like the method
//!   table of the legacy protocol.
//! - `String.length` comparisons of topic prefixes check that the rest of the topic is not
//!   empty (the same predicate).

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::{
    IssueCode, IssueSpec, PathSegment, RefineCtx, Schema, array, boolean, discriminated_union,
    enum_, literal, number, object, record, string, union,
};

use crate::local_ttft::{LocalTtftFacts, local_ttft_facts_schema};
use crate::usage_stats::{
    APP_USAGE_RANGES, AppUsageRange, AppUsageSnapshot, app_usage_snapshot_schema,
};
use crate::zcode_protocol::index::WireRecord;
use crate::zcode_protocol_legacy_types::{ZCodeWorkspaceRef, zcode_workspace_ref_schema};

use super::core::{
    ConversationRowTarget, PROTOCOL_V4_LIMITS, Timestamp, V4_WIRE_PROTOCOL_VERSION,
    conversation_row_target_schema, timestamp_schema,
};
use super::delta::{ConversationDelta, conversation_delta_schema};
use super::rows::{ConversationRow, ToolCallRow, conversation_row_schema, tool_call_row_schema};
use super::sessions_index::{
    SessionsIndexDelta, SessionsIndexSnapshot, sessions_index_delta_schema,
    sessions_index_snapshot_schema,
};
use super::snapshot::{ConversationSnapshot, conversation_snapshot_schema};
use super::wire::{
    TopicWireFrame, TopicWireFrameCandidate, create_topic_wire_frame_schema,
    topic_wire_frame_candidate_schema,
};
use super::workflow_observation_display::WORKFLOW_RUN_STOP_REASONS;
use super::workspace_config::{
    WorkspaceConfigDelta, WorkspaceConfigSnapshot, workspace_config_delta_schema,
    workspace_config_snapshot_schema,
};

/// Builds a schema once per process and hands out clones.
macro_rules! cached {
    ($build:expr) => {{
        static CELL: OnceLock<Schema> = OnceLock::new();
        CELL.get_or_init(|| $build).clone()
    }};
}

fn key(name: &str) -> Vec<PathSegment> {
    vec![PathSegment::Key(name.to_string())]
}

fn js_regex(source: &str, flags: &str) -> zc_regex::JsRegex {
    zc_regex::JsRegex::new(source, flags)
        .expect("the regular expressions of the transport are valid JavaScript patterns")
}

/// `z.string().trim().min(1)`.
fn trimmed() -> Schema {
    string().trim().min(1)
}

/// `z.enum(["desktop-continuous", "web-remote-replayable"])`.
fn client_mode_schema() -> Schema {
    enum_(V4ClientMode::VALUES)
}

crate::wire_string_enum! {
    /// The client mode of a connection.
    pub enum V4ClientMode {
        /// The desktop, continuous delivery.
        DesktopContinuous = "desktop-continuous",
        /// Web remote control, replayable delivery.
        WebRemoteReplayable = "web-remote-replayable",
    }
}

// Connection and handshake.
/// The schema of the capabilities of a host.
pub fn host_capabilities_schema() -> Schema {
    cached!(object([
        ("nativeDialogs", boolean()),
        ("localTerminal", boolean()),
        // ws binary (probed by the relay link).
        ("binaryFrames", boolean()),
        ("compression", enum_(HostCompression::VALUES)),
        // Wire-compatible: missing on an older Host means false; callers must test === true.
        ("workspaceHookReview", boolean().optional()),
        ("independentPlanState", boolean().optional()),
        // This Host sends the key-level `workflowRun.*` deltas (the two ops of delta.ts), so the
        // actors / nodes of `workflowRuns` may reach 1024 instead of the old bound of 256.
        // Consumers without this bit still get the whole-key `state.updated`, clamped to the old
        // bound first by `clampWorkflowRunsForLegacy`.
        ("workflowRunDeltas", boolean().optional()),
        ("historyFirst", boolean().optional()),
    ]))
}

crate::wire_string_enum! {
    /// The frame compression of a host.
    pub enum HostCompression {
        /// None.
        None = "none",
        /// permessage-deflate.
        PermessageDeflate = "permessage-deflate",
    }
}

/// The type inferred from [`host_capabilities_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostCapabilities {
    /// Native dialogs.
    pub native_dialogs: bool,
    /// A local terminal.
    pub local_terminal: bool,
    /// Binary websocket frames.
    pub binary_frames: bool,
    /// The compression.
    pub compression: HostCompression,
    /// Workspace hook review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_hook_review: Option<bool>,
    /// Independent plan state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub independent_plan_state: Option<bool>,
    /// Key-level workflow run deltas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_run_deltas: Option<bool>,
    /// History first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_first: Option<bool>,
}

/// The schema of the hello message of a host.
pub fn hello_message_schema() -> Schema {
    cached!(
        object([
            ("kind", literal("hello")),
            ("protocolVersion", literal(V4_WIRE_PROTOCOL_VERSION)),
            ("connectionId", string()),
            ("clientMode", client_mode_schema()),
            ("deliveryProfile", enum_(V4DeliveryProfile::VALUES)),
            // The first clock calibration.
            ("serverTime", timestamp_schema()),
            ("capabilities", host_capabilities_schema()),
            // Only a placeholder here.
            ("auth", object([("userId", string().optional())])),
        ])
        .strict()
        .super_refine(|hello, context| {
            let expected =
                if hello.get("clientMode").and_then(Value::as_str) == Some("desktop-continuous") {
                    "continuous"
                } else {
                    "replayable"
                };
            if hello.get("deliveryProfile").and_then(Value::as_str) != Some(expected) {
                context.add_issue(
                    IssueSpec::custom("trusted clientMode and deliveryProfile must match")
                        .path(key("deliveryProfile")),
                );
            }
        })
    )
}

crate::wire_string_enum! {
    /// The delivery profile of a connection.
    pub enum V4DeliveryProfile {
        /// Continuous.
        Continuous = "continuous",
        /// Replayable.
        Replayable = "replayable",
    }
}

/// The authentication slot of a hello message.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HelloAuth {
    /// The user.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
}

/// The `protocolVersion` literal of protocol v4 (always [`V4_WIRE_PROTOCOL_VERSION`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct V4WireProtocolVersion;

impl Serialize for V4WireProtocolVersion {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_i64(V4_WIRE_PROTOCOL_VERSION)
    }
}

impl<'de> Deserialize<'de> for V4WireProtocolVersion {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if f64::deserialize(deserializer)? == V4_WIRE_PROTOCOL_VERSION as f64 {
            Ok(V4WireProtocolVersion)
        } else {
            Err(serde::de::Error::custom("unsupported protocol version"))
        }
    }
}

/// The type inferred from [`hello_message_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename = "hello", rename_all = "camelCase")]
pub struct HelloMessage {
    /// The protocol version.
    pub protocol_version: V4WireProtocolVersion,
    /// The connection.
    pub connection_id: String,
    /// The client mode.
    pub client_mode: V4ClientMode,
    /// The delivery profile.
    pub delivery_profile: V4DeliveryProfile,
    /// The server time.
    pub server_time: Timestamp,
    /// The capabilities.
    pub capabilities: HostCapabilities,
    /// The authentication slot.
    pub auth: HelloAuth,
}

// clientMode is registered once per connection and is not part of the command envelope.
/// The schema of the hello message of a client.
pub fn client_hello_schema() -> Schema {
    cached!(
        object([
            ("kind", literal("clientHello")),
            ("protocolVersion", literal(V4_WIRE_PROTOCOL_VERSION)),
            ("clientId", string()),
            ("clientKind", enum_(V4ClientKind::VALUES).optional()),
            ("appVersion", string()),
            // Missing means an older client without the Settings-centered review UI.
            (
                "capabilities",
                object([
                    ("workspaceHookReviewUi", boolean().optional()),
                    // This client understands `workflowRun.*` deltas. The declaration rule is
                    // ONE way: a client may carry this key only after seeing
                    // `workflowRunDeltas === true` in the hello of the Host; this capabilities
                    // object is `.strict()`, and an older Host fails to parse the whole
                    // clientHello on an unknown key, so the handshake never completes.
                    ("workflowRunDeltas", boolean().optional()),
                    ("historyFirst", boolean().optional()),
                ])
                .strict()
                .optional(),
            ),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The kind of client.
    pub enum V4ClientKind {
        /// The desktop app.
        Desktop = "desktop",
        /// The web client.
        Web = "web",
        /// Mobile remote control.
        MobileRemote = "mobileRemote",
        /// The mobile app.
        MobileApp = "mobileApp",
    }
}

/// The capabilities of a client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientCapabilities {
    /// The workspace hook review UI.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_hook_review_ui: Option<bool>,
    /// Key-level workflow run deltas.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_run_deltas: Option<bool>,
    /// History first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_first: Option<bool>,
}

/// The type inferred from [`client_hello_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename = "clientHello", rename_all = "camelCase")]
pub struct ClientHello {
    /// The protocol version.
    pub protocol_version: V4WireProtocolVersion,
    /// The client.
    pub client_id: String,
    /// The kind of client.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_kind: Option<V4ClientKind>,
    /// The app version.
    pub app_version: String,
    /// The capabilities.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<ClientCapabilities>,
}

/// Whether the host supports workspace hook review.
pub fn host_supports_workspace_hook_review(capabilities: &HostCapabilities) -> bool {
    capabilities.workspace_hook_review == Some(true)
}

/// Whether the client has the workspace hook review UI.
pub fn client_supports_workspace_hook_review(client_hello: &ClientHello) -> bool {
    client_hello
        .capabilities
        .is_some_and(|c| c.workspace_hook_review_ui == Some(true))
}

/// Whether the host sends key-level workflow run deltas.
pub fn host_supports_workflow_run_deltas(capabilities: &HostCapabilities) -> bool {
    capabilities.workflow_run_deltas == Some(true)
}

/// Whether the client understands key-level workflow run deltas.
pub fn client_supports_workflow_run_deltas(client_hello: &ClientHello) -> bool {
    client_hello
        .capabilities
        .is_some_and(|c| c.workflow_run_deltas == Some(true))
}

// Section 3.1: subscription.
/// The schema of the parameters of a subscription.
pub fn subscribe_params_schema() -> Schema {
    cached!(
        object([
            // "conversation/<sessionId>" | "sessions-index/<workspaceId>" | ...
            ("topic", string()),
            // The watermark invariant: only allowed when the client really holds the consistent
            // state of that moment.
            (
                "base",
                object([("logEpoch", string()), ("seq", number())]).optional(),
            ),
            // A manual retry consumes only the current failed attempt; an ordinary reconnect
            // does not rerun the hook.
            ("retryInitialization", string().min(1).optional()),
            // A QoS hint: affects scheduling only, never semantics.
            ("visibility", enum_(SubscribeVisibility::VALUES).optional()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The QoS hint of a subscription.
    pub enum SubscribeVisibility {
        /// Shown.
        Foreground = "foreground",
        /// Hidden.
        Background = "background",
    }
}

/// The watermark a subscription resumes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscribeBase {
    /// The log epoch.
    pub log_epoch: String,
    /// The sequence number.
    pub seq: f64,
}

/// The type inferred from [`subscribe_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscribeParams {
    /// The topic.
    pub topic: String,
    /// The watermark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<SubscribeBase>,
    /// The failed initialization attempt to retry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_initialization: Option<String>,
    /// The QoS hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<SubscribeVisibility>,
}

/// The schema of the acknowledgement of a subscription.
pub fn subscribe_ack_schema() -> Schema {
    cached!(object([
        ("subscriptionId", string()),
        // resume = base is valid and deltas continue from base.seq; otherwise snapshot.
        ("mode", enum_(SubscribeMode::VALUES)),
        ("logEpoch", string()),
    ]))
}

crate::wire_string_enum! {
    /// How a subscription starts.
    pub enum SubscribeMode {
        /// From a snapshot.
        Snapshot = "snapshot",
        /// From the base watermark.
        Resume = "resume",
    }
}

/// The type inferred from [`subscribe_ack_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscribeAck {
    /// The subscription.
    pub subscription_id: String,
    /// How it starts.
    pub mode: SubscribeMode,
    /// The log epoch.
    pub log_epoch: String,
}

fn open_timing_ms_schema() -> Schema {
    number().int().nonnegative().optional()
}

fn open_timing_count_schema() -> Schema {
    number().int().nonnegative().optional()
}

/// The low-frequency diagnostic timing of the first open of a desktop session; attached only
/// to the conversation subscribe ACK, never to snapshots, deltas, sessions-index or
/// workspace-config.
pub fn conversation_open_timing_schema() -> Schema {
    cached!(
        object([
            ("version", literal(1)),
            ("hostPrepareMs", open_timing_ms_schema()),
            ("providerRegistrySyncMs", open_timing_ms_schema()),
            ("taskMetaReadMs", open_timing_ms_schema()),
            ("cliRequestMs", open_timing_ms_schema()),
            ("cliBootstrapMs", open_timing_ms_schema()),
            ("cliSessionRestoreMs", open_timing_ms_schema()),
            ("historyReadyMs", open_timing_ms_schema()),
            ("initialFrameEncodeMs", open_timing_ms_schema()),
            ("cliProcessState", enum_(CliProcessState::VALUES).optional()),
            (
                "sessionRuntimeState",
                enum_(SessionRuntimeWarmth::VALUES).optional(),
            ),
            ("snapshotRowCount", open_timing_count_schema()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// Whether the CLI process was started for the open.
    pub enum CliProcessState {
        /// Started.
        Spawned = "spawned",
        /// Reused.
        Reused = "reused",
    }
}

crate::wire_string_enum! {
    /// Whether the session runtime was already loaded.
    pub enum SessionRuntimeWarmth {
        /// Not loaded.
        Cold = "cold",
        /// Loaded.
        Warm = "warm",
    }
}

/// The type inferred from [`conversation_open_timing_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationOpenTiming {
    /// Always 1.
    pub version: crate::zcode_protocol::index::One,
    /// Host preparation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_prepare_ms: Option<u64>,
    /// Provider registry sync.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_registry_sync_ms: Option<u64>,
    /// Task metadata read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_meta_read_ms: Option<u64>,
    /// The CLI request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_request_ms: Option<u64>,
    /// The CLI bootstrap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_bootstrap_ms: Option<u64>,
    /// The CLI session restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_session_restore_ms: Option<u64>,
    /// History ready.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_ready_ms: Option<u64>,
    /// Encoding the initial frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub initial_frame_encode_ms: Option<u64>,
    /// Whether the CLI process was started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cli_process_state: Option<CliProcessState>,
    /// Whether the session runtime was loaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_runtime_state: Option<SessionRuntimeWarmth>,
    /// Rows in the snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_row_count: Option<u64>,
}

fn conversation_subscribe_ack_schema() -> Schema {
    cached!(
        subscribe_ack_schema()
            .extend([("openTiming", conversation_open_timing_schema().optional())])
    )
}

/// The acknowledgement of a conversation subscription (`ConversationSubscribeAck`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSubscribeAck {
    /// The subscription.
    pub subscription_id: String,
    /// How it starts.
    pub mode: SubscribeMode,
    /// The log epoch.
    pub log_epoch: String,
    /// The open timing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_timing: Option<ConversationOpenTiming>,
}

// Frame envelopes (a factory builds the schema of a concrete topic from the generic frame).
/// The frame schema of a topic with the given snapshot and delta schemas.
pub fn create_topic_frame_schema(snapshot_schema: Schema, delta_schema: Schema) -> Schema {
    object([
        ("topic", string()),
        // The generation id, against interleaving of old streams.
        ("subscriptionId", string()),
        // Interval accounting (fromSeq, toSeq]; fromSeq of a snapshot frame is always 0.
        ("fromSeq", number()),
        ("toSeq", number()),
        // The CLI clock, for the clockOffset estimate.
        ("sentAt", timestamp_schema()),
        (
            "payload",
            discriminated_union(
                "kind",
                vec![
                    object([("kind", literal("snapshot")), ("snapshot", snapshot_schema)]),
                    object([("kind", literal("deltas")), ("deltas", array(delta_schema))]),
                ],
            ),
        ),
    ])
}

/// The payload of a topic frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum TopicFramePayload<S, D> {
    /// A snapshot.
    Snapshot {
        /// The snapshot.
        snapshot: S,
    },
    /// Deltas.
    Deltas {
        /// The deltas.
        deltas: Vec<D>,
    },
}

/// A frame of a topic (`TopicFrame<S, D>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TopicFrame<S, D> {
    /// The topic.
    pub topic: String,
    /// The subscription.
    pub subscription_id: String,
    /// The first sequence number (exclusive).
    pub from_seq: f64,
    /// The last sequence number (inclusive).
    pub to_seq: f64,
    /// When it was sent.
    pub sent_at: Timestamp,
    /// The payload.
    pub payload: TopicFramePayload<S, D>,
}

/// Whether `topic` is `<prefix><non-empty id>`.
fn has_topic_id(topic: Option<&Value>, prefix: &str) -> bool {
    topic
        .and_then(Value::as_str)
        .and_then(|topic| topic.strip_prefix(prefix))
        .is_some_and(|rest| !rest.is_empty())
}

/// A super refinement that reports `message` at `topic` unless the topic has `prefix` and an id.
fn topic_check(
    prefix: &'static str,
    message: &'static str,
) -> impl Fn(&Value, &mut RefineCtx) + Send + Sync + 'static {
    move |frame, context| {
        if !has_topic_id(frame.get("topic"), prefix) {
            context.add_issue(IssueSpec::custom(message).path(key("topic")));
        }
    }
}

// The concrete frame schema of the conversation topic (instantiating the five pieces). The
// transport shell and golden tests use it to check frames; the host channel layer reuses it.
/// The schema of a conversation topic frame.
pub fn conversation_topic_frame_schema() -> Schema {
    cached!(
        create_topic_frame_schema(conversation_snapshot_schema(), conversation_delta_schema())
            .extend([
                ("ttft", local_ttft_facts_schema().optional()),
                (
                    "ttftRelated",
                    array(local_ttft_facts_schema()).max(16).optional()
                ),
            ])
            .super_refine(topic_check("conversation/", "invalid conversation topic"))
    )
}

/// The type inferred from [`conversation_topic_frame_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationTopicFrame {
    /// The generic frame.
    #[serde(flatten)]
    pub frame: TopicFrame<ConversationSnapshot, ConversationDelta>,
    /// The local TTFT facts of the frame.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft: Option<LocalTtftFacts>,
    /// Related local TTFT facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ttft_related: Option<Vec<LocalTtftFacts>>,
}

/// The schema of a conversation topic wire frame.
pub fn conversation_topic_wire_frame_schema() -> Schema {
    cached!(
        create_topic_wire_frame_schema(conversation_topic_frame_schema())
            .super_refine(topic_check("conversation/", "invalid conversation topic"))
    )
}

/// The type inferred from [`conversation_topic_wire_frame_schema`].
pub type ConversationTopicWireFrame = TopicWireFrame<ConversationTopicFrame>;

/// The schema of a conversation topic wire candidate.
pub fn conversation_topic_wire_candidate_schema() -> Schema {
    cached!(
        topic_wire_frame_candidate_schema()
            .super_refine(topic_check("conversation/", "invalid conversation topic"))
    )
}

/// The type inferred from [`conversation_topic_wire_candidate_schema`].
pub type ConversationTopicWireCandidate = TopicWireFrameCandidate;

// The concrete frame schema of the sessions-index topic (the live data source of the side bar
// list).
/// The schema of a sessions-index topic frame.
pub fn sessions_index_topic_frame_schema() -> Schema {
    cached!(
        create_topic_frame_schema(
            sessions_index_snapshot_schema(),
            sessions_index_delta_schema()
        )
        .super_refine(topic_check(
            "sessions-index/",
            "invalid sessions-index topic"
        ))
    )
}

/// The type inferred from [`sessions_index_topic_frame_schema`].
pub type SessionsIndexTopicFrame = TopicFrame<SessionsIndexSnapshot, SessionsIndexDelta>;

/// The schema of a sessions-index topic wire frame.
pub fn sessions_index_topic_wire_frame_schema() -> Schema {
    cached!(
        create_topic_wire_frame_schema(sessions_index_topic_frame_schema()).super_refine(
            topic_check("sessions-index/", "invalid sessions-index topic")
        )
    )
}

/// The type inferred from [`sessions_index_topic_wire_frame_schema`].
pub type SessionsIndexTopicWireFrame = TopicWireFrame<SessionsIndexTopicFrame>;

/// The schema of a sessions-index topic wire candidate.
pub fn sessions_index_topic_wire_candidate_schema() -> Schema {
    cached!(
        topic_wire_frame_candidate_schema().super_refine(topic_check(
            "sessions-index/",
            "invalid sessions-index topic"
        ))
    )
}

/// The type inferred from [`sessions_index_topic_wire_candidate_schema`].
pub type SessionsIndexTopicWireCandidate = TopicWireFrameCandidate;

// The concrete frame schema of the workspace-config topic (additive changes; the live data
// source of the configuration catalog).
/// The schema of a workspace-config topic frame.
pub fn workspace_config_topic_frame_schema() -> Schema {
    cached!(
        create_topic_frame_schema(
            workspace_config_snapshot_schema(),
            workspace_config_delta_schema()
        )
        .super_refine(topic_check(
            "workspace-config/",
            "invalid workspace-config topic"
        ))
    )
}

/// The type inferred from [`workspace_config_topic_frame_schema`].
pub type WorkspaceConfigTopicFrame = TopicFrame<WorkspaceConfigSnapshot, WorkspaceConfigDelta>;

/// The schema of a workspace-config topic wire frame.
pub fn workspace_config_topic_wire_frame_schema() -> Schema {
    cached!(
        create_topic_wire_frame_schema(workspace_config_topic_frame_schema()).super_refine(
            topic_check("workspace-config/", "invalid workspace-config topic")
        )
    )
}

/// The type inferred from [`workspace_config_topic_wire_frame_schema`].
pub type WorkspaceConfigTopicWireFrame = TopicWireFrame<WorkspaceConfigTopicFrame>;

/// The schema of a workspace-config topic wire candidate.
pub fn workspace_config_topic_wire_candidate_schema() -> Schema {
    cached!(
        topic_wire_frame_candidate_schema().super_refine(topic_check(
            "workspace-config/",
            "invalid workspace-config topic"
        ))
    )
}

/// The type inferred from [`workspace_config_topic_wire_candidate_schema`].
pub type WorkspaceConfigTopicWireCandidate = TopicWireFrameCandidate;

/// The common logical / physical routing surface of the three production topics.
pub fn routed_topic_frame_schema() -> Schema {
    cached!(union(vec![
        conversation_topic_frame_schema(),
        sessions_index_topic_frame_schema(),
        workspace_config_topic_frame_schema(),
    ]))
}

/// The type inferred from [`routed_topic_frame_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RoutedTopicFrame {
    /// A conversation frame.
    Conversation(Box<ConversationTopicFrame>),
    /// A sessions-index frame.
    SessionsIndex(Box<SessionsIndexTopicFrame>),
    /// A workspace-config frame.
    WorkspaceConfig(Box<WorkspaceConfigTopicFrame>),
}

/// The schema of a routed topic wire frame.
pub fn routed_topic_wire_frame_schema() -> Schema {
    cached!(union(vec![
        conversation_topic_wire_frame_schema(),
        sessions_index_topic_wire_frame_schema(),
        workspace_config_topic_wire_frame_schema(),
    ]))
}

/// The type inferred from [`routed_topic_wire_frame_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RoutedTopicWireFrame {
    /// A conversation wire frame.
    Conversation(Box<ConversationTopicWireFrame>),
    /// A sessions-index wire frame.
    SessionsIndex(Box<SessionsIndexTopicWireFrame>),
    /// A workspace-config wire frame.
    WorkspaceConfig(Box<WorkspaceConfigTopicWireFrame>),
}

/// The schema of a routed topic wire candidate.
pub fn routed_topic_wire_candidate_schema() -> Schema {
    cached!(union(vec![
        conversation_topic_wire_candidate_schema(),
        sessions_index_topic_wire_candidate_schema(),
        workspace_config_topic_wire_candidate_schema(),
    ]))
}

/// The type inferred from [`routed_topic_wire_candidate_schema`] (the three candidates share
/// one shape).
pub type RoutedTopicWireCandidate = TopicWireFrameCandidate;

/// Declares a method table once: the enum of its names, the struct of its TypeScript keys and
/// the constant that fills it.
macro_rules! method_table {
    (
        $(#[$emeta:meta])* enum $enum_name:ident;
        $(#[$smeta:meta])* struct $struct_name:ident;
        $(#[$cmeta:meta])* const $const_name:ident;
        $($(#[$meta:meta])* $field:ident: $variant:ident = $name:literal,)+
    ) => {
        crate::wire_string_enum! {
            $(#[$emeta])*
            pub enum $enum_name {
                $($(#[$meta])* $variant = $name,)+
            }
        }

        $(#[$smeta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct $struct_name {
            $($(#[$meta])* pub $field: $enum_name,)+
        }

        $(#[$cmeta])*
        pub const $const_name: $struct_name = $struct_name {
            $($field: $enum_name::$variant,)+
        };
    };
}

// The v4 RPC entries (host channel layer). The carrier reuses the existing JSON-RPC (stdio
// NDJSON / socket); method names carry the v4/ prefix and coexist with the old protocol. Once
// the old session/* methods are deleted this is the only protocol surface.
method_table! {
    /// A v4 RPC method (`V4Method`, the values of `V4_METHODS`).
    enum V4Method;
    /// The v4 method table (`V4_METHODS`), keyed like the TypeScript object.
    struct V4Methods;
    /// The v4 method table.
    const V4_METHODS;
    /// Connection flow control.
    connection_flow: ConnectionFlow = "v4/connection/flow",
    /// Subscribe to the controller.
    controller_subscribe: ControllerSubscribe = "v4/controller/subscribe",
    /// Resync the controller.
    controller_resync: ControllerResync = "v4/controller/resync",
    /// Unsubscribe from the controller.
    controller_unsubscribe: ControllerUnsubscribe = "v4/controller/unsubscribe",
    /// Subscribe to a conversation.
    conversation_subscribe: ConversationSubscribe = "v4/conversation/subscribe",
    /// Reconcile the sessions index.
    sessions_index_reconcile: SessionsIndexReconcile = "v4/sessionsIndex/reconcile",
    /// Resync a conversation.
    conversation_resync: ConversationResync = "v4/conversation/resync",
    /// Unsubscribe from a conversation.
    conversation_unsubscribe: ConversationUnsubscribe = "v4/conversation/unsubscribe",
    /// The row paging query (rows/range): read-only, stateless, safe to resend on timeout.
    conversation_rows_range: ConversationRowsRange = "v4/conversation/rowsRange",
    /// The catalog of final ExitPlanMode of the current effective branch; read-only, stateless,
    /// safe to resend on timeout.
    conversation_plans: ConversationPlans = "v4/conversation/plans",
    /// The file changes of a row.
    conversation_file_changes: ConversationFileChanges = "v4/conversation/fileChanges",
    /// The output of a background Bash job.
    background_bash_output: BackgroundBashOutput = "v4/conversation/backgroundBashOutput",
    /// Off-Peak control.
    off_peak_control: OffPeakControl = "v4/conversation/offPeakControl",
    /// The preview of a file rewind.
    conversation_file_rewind_preview: ConversationFileRewindPreview =
        "v4/conversation/fileRewindPreview",
    /// The event log paging of a workflow run (the audit surface of the detail page):
    /// read-only, stateless, safe to resend on timeout. A new method is naturally skew safe: an
    /// old desktop never calls it.
    conversation_workflow_run_events: ConversationWorkflowRunEvents =
        "v4/conversation/workflowRunEvents",
    /// The workflow runs of a conversation.
    conversation_workflow_runs: ConversationWorkflowRuns = "v4/conversation/workflowRuns",
    /// The user-facing artifacts of a workflow run. Three of one family: read-only, stateless,
    /// safe to resend on timeout; the schemas are in workflow-artifacts.ts (with the
    /// terminology disambiguation). Artifacts: the artifact list (the durable read of cold
    /// resume and the hub detail); ArtifactData: entry paging of a preset board (cursor =
    /// journal sequence); ArtifactRead: the bytes of a content artifact, at most 512 KiB a
    /// chunk, shaped word for word like attachmentRead.
    conversation_workflow_run_artifacts: ConversationWorkflowRunArtifacts =
        "v4/conversation/workflowRunArtifacts",
    /// Entry paging of a preset board artifact.
    conversation_workflow_run_artifact_data: ConversationWorkflowRunArtifactData =
        "v4/conversation/workflowRunArtifactData",
    /// The bytes of a content artifact.
    conversation_workflow_run_artifact_read: ConversationWorkflowRunArtifactRead =
        "v4/conversation/workflowRunArtifactRead",
    /// The workspace transcript of a workflow run. Two of one family, split like artifacts
    /// one and three: Workspace is the light row list (no body), NodeResult the bounded body of
    /// one node.
    conversation_workflow_run_workspace: ConversationWorkflowRunWorkspace =
        "v4/conversation/workflowRunWorkspace",
    /// The bounded result body of one workflow node.
    conversation_workflow_run_node_result: ConversationWorkflowRunNodeResult =
        "v4/conversation/workflowRunNodeResult",
    /// The usage query (same pattern as rows/range: read-only, stateless, safe to resend on
    /// timeout). The usage facts live in the session database of the CLI (model_usage /
    /// turn_usage aggregation) and the host has no copy, so it became a v4 query instead of a
    /// direct host read; the old words usage/stats and session/usage have no consumer left.
    usage_stats: UsageStats = "v4/usage/stats",
    /// The token usage of a conversation.
    conversation_usage: ConversationUsage = "v4/conversation/usage",
    /// The attachment transaction: full-data RPC is forbidden. The decoded bytes of every chunk
    /// are at most 512 KiB, and both the renderer->host Channel and the host->CLI NDJSON must
    /// prove at most 1 MiB per request.
    attachment_begin: AttachmentBegin = "v4/attachment/begin",
    /// Upload one attachment chunk.
    attachment_chunk: AttachmentChunk = "v4/attachment/chunk",
    /// Commit an attachment upload.
    attachment_commit: AttachmentCommit = "v4/attachment/commit",
    /// Abort an attachment upload.
    attachment_abort: AttachmentAbort = "v4/attachment/abort",
    /// The preview of a sent image: read-only, authorized per session row, responses still
    /// chunked at 512 KiB.
    attachment_read: AttachmentRead = "v4/attachment/read",
    /// Share reads userInput attachments: allows non-media types such as text/plain, still
    /// authorized per row/index and returned in chunks.
    conversation_attachment_read: ConversationAttachmentRead = "v4/conversation/attachmentRead",
    /// Share prechecks userInput attachment metadata: only row/index authorization and stat,
    /// the full file is never read.
    conversation_attachment_stat: ConversationAttachmentStat = "v4/conversation/attachmentStat",
    /// A sent video on the local desktop: returns only the local playback source authorized by
    /// the same row/index.
    attachment_preview_source: AttachmentPreviewSource = "v4/attachment/previewSource",
    /// Query commands.
    commands_query: CommandsQuery = "v4/commands/query",
    /// A command.
    command: Command = "v4/command",
}

/// A bounded output query authorized per task; no arbitrary path and no read budget widened by
/// the caller.
pub fn v4_background_bash_output_params_schema() -> Schema {
    cached!(zc_schema::strict_object([
        ("sessionId", string().min(1)),
        ("workId", string().min(1)),
    ]))
}

/// The type inferred from [`v4_background_bash_output_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4BackgroundBashOutputParams {
    /// The session.
    pub session_id: String,
    /// The background work.
    pub work_id: String,
}

/// The schema of the flow state of a connection.
pub fn v4_connection_flow_state_schema() -> Schema {
    cached!(enum_(V4ConnectionFlowState::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`v4_connection_flow_state_schema`].
    pub enum V4ConnectionFlowState {
        /// The connection is saturated.
        Saturated = "saturated",
        /// The connection drained.
        Drained = "drained",
        /// The connection closed.
        Closed = "closed",
    }
}

/// The schema of the parameters of a flow control message.
pub fn v4_connection_flow_params_schema() -> Schema {
    cached!(
        object([
            ("connectionId", string().min(1)),
            ("state", v4_connection_flow_state_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_connection_flow_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConnectionFlowParams {
    /// The connection.
    pub connection_id: String,
    /// The flow state.
    pub state: V4ConnectionFlowState,
}

/// The schema of the result of a flow control message.
pub fn v4_connection_flow_result_schema() -> Schema {
    cached!(object(Vec::<(&str, Schema)>::new()).strict())
}

method_table! {
    /// A v4 notification method.
    enum V4Notification;
    /// The v4 notification table (`V4_NOTIFICATIONS`), keyed like the TypeScript object.
    struct V4Notifications;
    /// The v4 notification table.
    const V4_NOTIFICATIONS;
    /// The Off-Peak life cycle.
    off_peak_lifecycle: OffPeakLifecycle = "v4/offPeak/lifecycle",
    /// Downstream frames (snapshot / deltas); params = ConversationTopicFrame.
    conversation_frame: ConversationFrame = "v4/conversation/frame",
    /// Facts without body from live ingest only; never in topic snapshots or recovery.
    conversation_telemetry_fact: ConversationTelemetryFact = "v4/telemetry/event",
    /// Produced only by live ToolCallResults of the current process; history and replayable
    /// links must not make them up.
    cua_permission_observation: CuaPermissionObservation = "v4/cua/permission-observation",
    /// The result of a plugin UI tool.
    plugin_ui_tool_result: PluginUiToolResult = "v4/plugin-ui/tool-result",
}

/// 3.3.6: the ownership proof of SSH history tasks and the cold seed of sessions-index share
/// one bounded window.
pub const MAX_LEGACY_TASK_IDS_PER_SUBSCRIBE: u64 = 200;

// A subscribe request = the generic SubscribeParams + connectionId (resubscription replaces by
// (connectionId, topic); in the single stdio pipe case the host assigns one per downstream
// client).
/// The schema of the parameters of a v4 conversation subscription.
pub fn v4_conversation_subscribe_params_schema() -> Schema {
    cached!(
        subscribe_params_schema().extend([
            (
                "additionalDirectories",
                array(trimmed()).max(256).optional(),
            ),
            ("connectionId", string()),
            ("clientMode", client_mode_schema()),
            // The workspace of the current trusted attachment; cold resume prefers it to restore
            // the identity, live does not consume it.
            ("workspace", zcode_workspace_ref_schema().optional()),
            // The allow list of old task ownership the host read exactly from the tasks-index of
            // the current remote workspace.
            (
                "legacyTaskIds",
                array(string().min(1))
                    .max(MAX_LEGACY_TASK_IDS_PER_SUBSCRIBE)
                    .optional(),
            ),
            // Only for the host->CLI cold resume; a live conversation does not consume this hint.
            ("resumeThoughtLevel", trimmed().optional()),
            // Whether this subscription receives the key-level `workflowRun.*` deltas. Of the
            // same family as `clientMode`: injected by the TRUSTED host from the clientHello of the
            // connection, the UI-facing subscribe cannot choose it; whether a client understands
            // deltas is a fact of the connection, not a taste one subscription may pick. Absent =
            // treated as an old consumer (whole-key patch + old bound clamp).
            ("workflowRunDeltas", boolean().optional()),
            ("historyFirst", boolean().optional()),
        ])
    )
}

/// The type inferred from [`v4_conversation_subscribe_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationSubscribeParams {
    /// The topic.
    pub topic: String,
    /// The watermark.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<SubscribeBase>,
    /// The failed initialization attempt to retry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_initialization: Option<String>,
    /// The QoS hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visibility: Option<SubscribeVisibility>,
    /// Extra directories of the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_directories: Option<Vec<String>>,
    /// The connection.
    pub connection_id: String,
    /// The client mode.
    pub client_mode: V4ClientMode,
    /// The workspace of the trusted attachment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<ZCodeWorkspaceRef>,
    /// The allow list of old task ownership.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_task_ids: Option<Vec<String>>,
    /// The reasoning level hint of a cold resume.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_thought_level: Option<String>,
    /// Whether key-level workflow run deltas are sent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_run_deltas: Option<bool>,
    /// History first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_first: Option<bool>,
}

// The public subscribe response contains strictly the ACK. The initial snapshot/resume is sent
// by the request-scoped post-response outbox of the server as an owned notification after the
// response line.
/// The schema of the result of a v4 conversation subscription.
pub fn v4_conversation_subscribe_result_schema() -> Schema {
    cached!(object([("ack", conversation_subscribe_ack_schema())]).strict())
}

/// The type inferred from [`v4_conversation_subscribe_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V4ConversationSubscribeResult {
    /// The acknowledgement.
    pub ack: ConversationSubscribeAck,
}

/// An ACK-only result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V4SubscribeAckResult {
    /// The acknowledgement.
    pub ack: SubscribeAck,
}

// sessions-index shares the subscribe RPC with conversation; the public response is ACK-only
// as well.
/// The schema of the result of a v4 sessions-index subscription.
pub fn v4_sessions_index_subscribe_result_schema() -> Schema {
    cached!(object([("ack", subscribe_ack_schema())]).strict())
}

/// The type inferred from [`v4_sessions_index_subscribe_result_schema`].
pub type V4SessionsIndexSubscribeResult = V4SubscribeAckResult;

// workspace-config also answers only the ACK; the initial frame follows the same post-response
// notification timing.
/// The schema of the result of a v4 workspace-config subscription.
pub fn v4_workspace_config_subscribe_result_schema() -> Schema {
    cached!(object([("ack", subscribe_ack_schema())]).strict())
}

/// The type inferred from [`v4_workspace_config_subscribe_result_schema`].
pub type V4WorkspaceConfigSubscribeResult = V4SubscribeAckResult;

// Same-subscription recovery of an active subscription. topic/connection/profile must be looked
// up in the registry the host owns; the client may only declare the watermark it confirmed and
// whether to force a snapshot.
/// The schema of the parameters of a conversation resync.
pub fn conversation_resync_params_schema() -> Schema {
    cached!(
        object([
            ("subscriptionId", trimmed().max(1024)),
            (
                "base",
                object([
                    ("logEpoch", trimmed().max(1024)),
                    ("seq", number().int().nonnegative()),
                ])
                .strict()
                .nullable(),
            ),
            ("forceSnapshot", boolean().optional()),
        ])
        .strict()
    )
}

/// The confirmed watermark of a resync.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationResyncBase {
    /// The log epoch.
    pub log_epoch: String,
    /// The sequence number.
    pub seq: u64,
}

/// The type inferred from [`conversation_resync_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationResyncParams {
    /// The subscription.
    pub subscription_id: String,
    /// The confirmed watermark; `null` when none.
    pub base: Option<ConversationResyncBase>,
    /// Whether a snapshot is forced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_snapshot: Option<bool>,
}

// The CLI-facing shape: topic/connectionId can only be injected by the connection facade from
// the owned registry.
/// The schema of the parameters of a v4 conversation resync.
pub fn v4_conversation_resync_params_schema() -> Schema {
    cached!(
        conversation_resync_params_schema()
            .extend([
                ("topic", trimmed().max(2048)),
                ("connectionId", trimmed().max(1024)),
            ])
            .strict()
    )
}

/// The type inferred from [`v4_conversation_resync_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationResyncParams {
    /// The subscription.
    pub subscription_id: String,
    /// The confirmed watermark; `null` when none.
    pub base: Option<ConversationResyncBase>,
    /// Whether a snapshot is forced.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force_snapshot: Option<bool>,
    /// The topic.
    pub topic: String,
    /// The connection.
    pub connection_id: String,
}

/// The schema of the result of a v4 conversation resync.
pub fn v4_conversation_resync_result_schema() -> Schema {
    cached!(object([("ack", subscribe_ack_schema())]).strict())
}

/// The type inferred from [`v4_conversation_resync_result_schema`].
pub type V4ConversationResyncResult = V4SubscribeAckResult;

/// The schema of the parameters of a v4 conversation unsubscription.
pub fn v4_conversation_unsubscribe_params_schema() -> Schema {
    cached!(
        object([
            ("topic", trimmed().max(2048)),
            ("subscriptionId", trimmed().max(1024)),
            ("connectionId", trimmed().max(1024)),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_conversation_unsubscribe_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationUnsubscribeParams {
    /// The topic.
    pub topic: String,
    /// The subscription.
    pub subscription_id: String,
    /// The connection.
    pub connection_id: String,
}

// rows/range (cursor row paging, loadOlder): no index semantics; the total order is rowId
// ascending and the client merges keyed by rowId.
/// The schema of the parameters of the row paging query.
pub fn v4_conversation_rows_range_params_schema() -> Schema {
    cached!(object([
        ("sessionId", string()),
        // The Host attachment injects this trusted value; renderer callers omit it.
        ("clientMode", client_mode_schema().optional()),
        // Rows with rowId < beforeRowId; absent = backwards from the current tail.
        ("beforeRowId", number().optional()),
        (
            "limit",
            number().min(1).max(PROTOCOL_V4_LIMITS.rows_range_max_limit),
        ),
    ]))
}

/// The type inferred from [`v4_conversation_rows_range_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationRowsRangeParams {
    /// The session.
    pub session_id: String,
    /// The trusted client mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_mode: Option<V4ClientMode>,
    /// Rows before this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_row_id: Option<f64>,
    /// The most rows.
    pub limit: f64,
}

/// The schema of the result of the row paging query.
pub fn v4_conversation_rows_range_result_schema() -> Schema {
    cached!(object([
        // rowId ascending.
        ("rows", array(conversation_row_schema())),
        // The watermark / epoch when the server read; shared by the read-only queries such as
        // fileChanges, so published data is never stitched across revisions.
        ("atSeq", number()),
        ("atRevision", number().int().nonnegative()),
        ("atLogEpoch", string()),
        // Whether older rows exist in the beforeRowId direction.
        ("hasMore", boolean()),
    ]))
}

/// The type inferred from [`v4_conversation_rows_range_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationRowsRangeResult {
    /// The rows, rowId ascending.
    pub rows: Vec<ConversationRow>,
    /// The watermark of the read.
    pub at_seq: f64,
    /// The revision of the read.
    pub at_revision: u64,
    /// The log epoch of the read.
    pub at_log_epoch: String,
    /// Whether older rows exist.
    pub has_more: bool,
}

// The conversation plans directory: comes from the complete effective projection of the CLI,
// never derived from the bounded tail window of the renderer.
/// The schema of the parameters of the plans directory.
pub fn v4_conversation_plans_params_schema() -> Schema {
    cached!(object([("sessionId", string().min(1))]).strict())
}

/// The type inferred from [`v4_conversation_plans_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationPlansParams {
    /// The session.
    pub session_id: String,
}

/// The schema of the plans directory.
pub fn v4_conversation_plans_result_schema() -> Schema {
    cached!(
        object([
            // The final ExitPlanMode of the current effective branch, rowId descending (newest
            // first).
            ("plans", array(tool_call_row_schema())),
            ("atSeq", number().int().nonnegative()),
            ("atLogEpoch", string().min(1)),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_conversation_plans_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationPlansResult {
    /// The plans, newest first.
    pub plans: Vec<ToolCallRow>,
    /// The watermark of the read.
    pub at_seq: u64,
    /// The log epoch of the read.
    pub at_log_epoch: String,
}

fn readonly_diff_hunk_schema() -> Schema {
    cached!(
        object([
            ("oldStart", number()),
            ("oldLines", number()),
            ("newStart", number()),
            ("newLines", number()),
            ("lines", array(string())),
        ])
        .strict()
    )
}

/// A read-only diff hunk.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadonlyDiffHunk {
    /// The first old line.
    pub old_start: f64,
    /// Old lines.
    pub old_lines: f64,
    /// The first new line.
    pub new_start: f64,
    /// New lines.
    pub new_lines: f64,
    /// The lines.
    pub lines: Vec<String>,
}

/// The schema of the parameters of the file changes query.
pub fn v4_conversation_file_changes_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", string().min(1)),
            ("target", conversation_row_target_schema()),
            ("baseRevision", number().int().nonnegative()),
            ("baseLogEpoch", trimmed()),
        ])
        .strict()
    )
}

/// The parameters of a query about one row at a base revision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationRowQueryParams {
    /// The session.
    pub session_id: String,
    /// The row.
    pub target: ConversationRowTarget,
    /// The base revision.
    pub base_revision: u64,
    /// The base log epoch.
    pub base_log_epoch: String,
}

/// The type inferred from [`v4_conversation_file_changes_params_schema`].
pub type V4ConversationFileChangesParams = V4ConversationRowQueryParams;

/// The schema of the file changes of a row.
pub fn v4_conversation_file_changes_result_schema() -> Schema {
    let count = || number().int().nonnegative();
    cached!(
        object([
            ("files", count()),
            ("additions", count()),
            ("deletions", count()),
            ("state", enum_(V4FileChangesState::VALUES).optional()),
            (
                "items",
                array(
                    object([
                        ("path", string().min(1)),
                        ("additions", count()),
                        ("deletions", count()),
                        ("writeCount", count()),
                        ("toolNames", array(string())),
                        ("patches", array(readonly_diff_hunk_schema())),
                    ])
                    .strict(),
                ),
            ),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// Whether the file changes of a row still apply.
    pub enum V4FileChangesState {
        /// They apply.
        Active = "active",
        /// They were reverted.
        Reverted = "reverted",
    }
}

/// The changes of one file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4FileChangeItem {
    /// The file.
    pub path: String,
    /// Added lines.
    pub additions: u64,
    /// Deleted lines.
    pub deletions: u64,
    /// Writes.
    pub write_count: u64,
    /// The tools that wrote.
    pub tool_names: Vec<String>,
    /// The hunks.
    pub patches: Vec<ReadonlyDiffHunk>,
}

/// The type inferred from [`v4_conversation_file_changes_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct V4ConversationFileChangesResult {
    /// Files changed.
    pub files: u64,
    /// Added lines.
    pub additions: u64,
    /// Deleted lines.
    pub deletions: u64,
    /// Whether the changes still apply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<V4FileChangesState>,
    /// The files.
    pub items: Vec<V4FileChangeItem>,
}

// The event log of a workflow run: the same family as rows/range and plans: read-only,
// stateless, safe to resend on timeout. cursor = journal sequence (assigned monotonically by
// `appendEvent`), fetched again when workflowRuns[].lastEventSequence rises. Deliberately NOT a
// v4 command: the ACK result of a command is the closed "mutation result" union of
// commandResultSchema; putting a page of read-only events there would put a read into the
// vocabulary of writes and carry the baseRevision/idempotency machinery for nothing.

/// The two bounds of one event log page (`WORKFLOW_RUN_EVENTS_PAGE_LIMITS`), applied by the
/// gateway when fetching (apps/zcode-cli/packages/dynamic-workflow/docs/execution-engine.md
/// "Reading the journal"). Bytes count the serialized bytes in storage and take a quarter of
/// the single frame limit of the protocol: the count alone cannot bound bytes, 500 events with
/// large report items reach the frame limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkflowRunEventsPageLimits {
    /// The most events.
    pub max_events: u64,
    /// The most bytes.
    pub max_bytes: u64,
}

/// The bounds of one event log page.
pub const WORKFLOW_RUN_EVENTS_PAGE_LIMITS: WorkflowRunEventsPageLimits =
    WorkflowRunEventsPageLimits {
        max_events: 500,
        max_bytes: PROTOCOL_V4_LIMITS.logical_frame_assembly_max_bytes / 4,
    };

/// The schema of the parameters of the event log query of a workflow run.
pub fn v4_conversation_workflow_run_events_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", string().min(1)),
            ("runId", string().min(1)),
            // Only events with a sequence strictly greater than this; absent means from the
            // start.
            ("afterSequence", number().int().nonnegative().optional()),
            (
                "limit",
                number()
                    .int()
                    .positive()
                    .max(WORKFLOW_RUN_EVENTS_PAGE_LIMITS.max_events)
                    .optional(),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_conversation_workflow_run_events_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationWorkflowRunEventsParams {
    /// The session.
    pub session_id: String,
    /// The run.
    pub run_id: String,
    /// Only events after this sequence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_sequence: Option<u64>,
    /// The most events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// The schema of one page of the event log of a workflow run.
pub fn v4_conversation_workflow_run_events_result_schema() -> Schema {
    cached!(
        object([
            (
                "events",
                array(
                    object([
                        ("sequence", number().int().nonnegative()),
                        ("type", string().min(1).max(64)),
                        // The payload was already bounded on the CLI side by
                        // boundDynamicWorkflowRunEventPayload (the same serialization also feeds
                        // the workflowRuns projection). The event shapes of the engine are not
                        // repeated here: the reader interprets them by kind.
                        ("payload", record(string(), zc_schema::unknown())),
                        ("truncated", boolean().optional()),
                    ])
                    .strict(),
                ),
            ),
            // More events exist after this page (a page may end early on the count or byte
            // bound).
            ("hasMore", boolean()),
        ])
        .strict()
    )
}

/// One event of the event log of a workflow run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct V4WorkflowRunEvent {
    /// The journal sequence.
    pub sequence: u64,
    /// The event type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The bounded payload.
    pub payload: Map<String, Value>,
    /// Whether the payload was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

// Deliberately WITHOUT `atSeq` / `atLogEpoch`, although rows/range and plans of the same family
// carry them. Within the family those two fields guard against stale reads: they read the
// conversation projection, whose `rowId` is only meaningful within one log epoch (rebuild /
// fork / rewind renumber), so the reader contract is "atLogEpoch != current epoch of the store
// -> drop the whole result". This query reads the JOURNAL (`dwf_event`), unrelated to the
// conversation log, and its cursor never goes stale: the JournalStorePort contract requires
// sequences to be append-only, continued from the existing maximum across resume, never reset
// or reused, and existing entries keep their numbers. A `(runId, sequence)` cursor is valid
// forever; there is nothing stale to guard against. More importantly, carrying `atLogEpoch` is
// not a harmless symmetry: under the reader contract of the family, a session rewind unrelated
// to the run (an epoch change) would make the detail page drop a LEGAL journal page. Better one
// field less than a field whose correct meaning cannot be defined here.
/// The type inferred from [`v4_conversation_workflow_run_events_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationWorkflowRunEventsResult {
    /// The events.
    pub events: Vec<V4WorkflowRunEvent>,
    /// Whether more events exist.
    pub has_more: bool,
}

// The dwf run enumeration: the journal-backed discovery surface after a restart. The
// `workflowRuns` projection is memory-only (cold merge classification) and empty after a
// restart; the tool card join and the availability of the Resume button can only be restored
// from dwf_run rows. Same family as workflowRunEvents (read-only, stateless, safe to resend on
// timeout), deliberately not a v4 command either, and without atSeq/atLogEpoch too (reads the
// journal, unrelated to the conversation log; see the argument of the previous query). A new
// method is naturally skew safe: an old desktop never calls it.
/// The schema of the parameters of the workflow run enumeration.
pub fn v4_conversation_workflow_runs_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", string().min(1)),
            // The most entries returned; the default and clamp live in the CLI (the
            // enumeration is bounded, never an unbounded database scan).
            ("limit", number().int().positive().max(64).optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_conversation_workflow_runs_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationWorkflowRunsParams {
    /// The session.
    pub session_id: String,
    /// The most entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// The schema of the summary of one workflow run.
pub fn v4_conversation_workflow_run_summary_schema() -> Schema {
    cached!(
        object([
            ("runId", string().min(1)),
            // The CreateWorkflow tool call that started the run (the join key from the tool card
            // to the detail page / Resume); absent on old runs.
            ("toolCallId", string().min(1).optional()),
            // The display label, derived by the server on read (`name` -> first script line ->
            // runId). Optional for skew safety: an old CLI does not send the key and the reader
            // falls back to runId; a missing label is a degradation, not an error. The bound is
            // the 80 characters of the derivation with double headroom (a `name` given by the
            // user is not bound by the derivation limit).
            ("label", string().min(1).max(160).optional()),
            // The last update (epoch milliseconds, `dwf_run.time_updated` of the journal).
            // Absent means no time is shown.
            ("updatedAt", number().int().nonnegative().optional()),
            // The same five-value vocabulary as the workflowRuns projection; this query uses its
            // own schema, so a new query state does not change the state key of the projection.
            ("status", enum_(V4WorkflowRunSummaryStatus::VALUES)),
            // Present only when `status === "stopped"`. The vocabulary is shared with the
            // observation surface; each once kept its own copy, and when the engine gained
            // `superseded` this strict schema rejected the whole run directory page (the
            // desktop showed "failed to read run summaries", and the task list count and the
            // directory page went blank together).
            ("stopReason", enum_(&WORKFLOW_RUN_STOP_REASONS).optional()),
            // Lineage: a revised run carries its predecessor, a replaced run its successor (only
            // with `stopReason: "superseded"`). Both optional: an old CLI does not send them.
            ("resumedFrom", string().min(1).optional()),
            ("supersededBy", string().min(1).optional()),
            // The structured failure code of errored / stopped(provider|interrupted)
            // (`ProviderStop` / `Interrupted` ...).
            ("failureCode", string().min(1).max(64).optional()),
            ("failureMessage", string().max(2048).optional()),
            // Whether the run can be resumed. The CLI computes it with the same predicate as the
            // resume gate; the UI never derives it itself (two predicates would drift).
            ("resumable", boolean()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The state of a workflow run summary.
    pub enum V4WorkflowRunSummaryStatus {
        /// Completed.
        Completed = "completed",
        /// The script failed.
        Errored = "errored",
        /// Waiting.
        Pending = "pending",
        /// Running.
        Running = "running",
        /// Stopped.
        Stopped = "stopped",
    }
}

/// The type inferred from [`v4_conversation_workflow_run_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationWorkflowRunSummary {
    /// The run.
    pub run_id: String,
    /// The CreateWorkflow tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The display label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The last update (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
    /// The state.
    pub status: V4WorkflowRunSummaryStatus,
    /// Why it stopped (one of `WORKFLOW_RUN_STOP_REASONS`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<String>,
    /// The predecessor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_from: Option<String>,
    /// The successor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    /// The structured failure code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_code: Option<String>,
    /// The failure message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_message: Option<String>,
    /// Whether it can be resumed.
    pub resumable: bool,
}

/// The schema of the workflow run enumeration.
pub fn v4_conversation_workflow_runs_result_schema() -> Schema {
    cached!(
        object([
            // Most recently updated first (sorted in the storage layer).
            ("runs", array(v4_conversation_workflow_run_summary_schema())),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_conversation_workflow_runs_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V4ConversationWorkflowRunsResult {
    /// The runs, most recently updated first.
    pub runs: Vec<V4ConversationWorkflowRunSummary>,
}

/// The schema of the parameters of a file rewind preview.
pub fn v4_conversation_file_rewind_preview_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", string().min(1)),
            ("target", conversation_row_target_schema()),
            ("baseRevision", number().int().nonnegative()),
            ("baseLogEpoch", trimmed()),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_conversation_file_rewind_preview_params_schema`].
pub type V4ConversationFileRewindPreviewParams = V4ConversationRowQueryParams;

fn v4_workspace_file_rewind_safe_file_schema() -> Schema {
    cached!(
        object([
            ("action", enum_(V4FileRewindAction::VALUES)),
            ("operationCount", number().int().nonnegative()),
            ("path", string().min(1)),
            ("toolNames", array(string())),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// What a file rewind does to a file.
    pub enum V4FileRewindAction {
        /// Restore it.
        Restore = "restore",
        /// Delete it.
        Delete = "delete",
    }
}

/// A file a rewind can safely apply to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4WorkspaceFileRewindSafeFile {
    /// What the rewind does.
    pub action: V4FileRewindAction,
    /// Operations on the file.
    pub operation_count: u64,
    /// The file.
    pub path: String,
    /// The tools that wrote.
    pub tool_names: Vec<String>,
}

fn v4_workspace_file_rewind_unsafe_file_schema() -> Schema {
    cached!(
        object([
            ("currentHash", string().optional()),
            ("expectedHash", string().optional()),
            ("message", string().optional()),
            ("operationCount", number().int().nonnegative()),
            ("path", string().min(1)),
            ("reason", enum_(V4FileRewindUnsafeReason::VALUES)),
            ("toolNames", array(string())),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// Why a rewind cannot safely apply to a file.
    pub enum V4FileRewindUnsafeReason {
        /// The checkpoint is missing.
        CheckpointMissing = "checkpoint_missing",
        /// The checkpoint cannot be read.
        CheckpointUnreadable = "checkpoint_unreadable",
        /// The file was changed outside.
        ExternalModified = "external_modified",
        /// Reading the file failed.
        FileReadFailed = "file_read_failed",
        /// The checkpoint is not supported.
        UnsupportedCheckpoint = "unsupported_checkpoint",
    }
}

/// A file a rewind cannot safely apply to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4WorkspaceFileRewindUnsafeFile {
    /// The current hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_hash: Option<String>,
    /// The expected hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_hash: Option<String>,
    /// A message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Operations on the file.
    pub operation_count: u64,
    /// The file.
    pub path: String,
    /// Why.
    pub reason: V4FileRewindUnsafeReason,
    /// The tools that wrote.
    pub tool_names: Vec<String>,
}

fn v4_workspace_file_rewind_ignored_file_schema() -> Schema {
    cached!(
        object([
            ("operationCount", number().int().nonnegative()),
            ("path", string().min(1)),
            ("reason", literal("bash_ignored")),
            ("toolNames", array(string())),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// Why a rewind ignores a file (always `bash_ignored`).
    pub enum V4FileRewindIgnoredReason {
        /// Changes made by Bash are ignored.
        BashIgnored = "bash_ignored",
    }
}

/// A file a rewind ignores.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4WorkspaceFileRewindIgnoredFile {
    /// Operations on the file.
    pub operation_count: u64,
    /// The file.
    pub path: String,
    /// Always `bash_ignored`.
    pub reason: V4FileRewindIgnoredReason,
    /// The tools that wrote.
    pub tool_names: Vec<String>,
}

/// The schema of the preview of a file rewind.
pub fn v4_conversation_file_rewind_preview_result_schema() -> Schema {
    cached!(
        object([
            ("canApply", boolean()),
            (
                "ignoredFiles",
                array(v4_workspace_file_rewind_ignored_file_schema()),
            ),
            (
                "safeFiles",
                array(v4_workspace_file_rewind_safe_file_schema())
            ),
            (
                "unsafeFiles",
                array(v4_workspace_file_rewind_unsafe_file_schema()),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_conversation_file_rewind_preview_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationFileRewindPreviewResult {
    /// Whether the rewind can be applied.
    pub can_apply: bool,
    /// The ignored files.
    pub ignored_files: Vec<V4WorkspaceFileRewindIgnoredFile>,
    /// The safe files.
    pub safe_files: Vec<V4WorkspaceFileRewindSafeFile>,
    /// The unsafe files.
    pub unsafe_files: Vec<V4WorkspaceFileRewindUnsafeFile>,
}

// The usage query: app-level usage aggregation; the range/timeZone parameters have the shape of
// the old usage/stats (consumer semantics unchanged), the result = AppUsageSnapshot (the shape
// belongs to the neutral module usage-stats.ts, not coupled to the old vocabulary file).
/// The schema of the parameters of the usage statistics.
pub fn v4_usage_stats_params_schema() -> Schema {
    cached!(
        object([
            ("range", enum_(&APP_USAGE_RANGES.map(AppUsageRange::as_str))),
            ("timeZone", string().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_usage_stats_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4UsageStatsParams {
    /// The range.
    pub range: AppUsageRange,
    /// The time zone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
}

/// The schema of the usage statistics.
pub fn v4_usage_stats_result_schema() -> Schema {
    app_usage_snapshot_schema()
}

/// The type inferred from [`v4_usage_stats_result_schema`].
pub type V4UsageStatsResult = AppUsageSnapshot;

// The token usage of a session (where the old session/usage lands in the v4 name space: the
// session is a first-class protocol concept, the task is a UI projection concept and stays out
// of the protocol vocabulary). The fields have the shape of the old result; the old schema dies
// with the word.
/// The schema of the parameters of the token usage of a conversation.
pub fn v4_conversation_usage_params_schema() -> Schema {
    cached!(object([("sessionId", string().min(1))]).strict())
}

/// The type inferred from [`v4_conversation_usage_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationUsageParams {
    /// The session.
    pub session_id: String,
}

/// The schema of the token usage of a conversation.
pub fn v4_conversation_usage_result_schema() -> Schema {
    let count = || number().int().nonnegative();
    cached!(
        object([
            ("sessionId", string().min(1)),
            ("totalTokens", count()),
            ("inputTokens", count()),
            ("outputTokens", count()),
            ("reasoningTokens", count()),
            ("cacheCreationTokens", count()),
            ("cacheReadTokens", count()),
            ("modelRequestCount", count()),
            ("modelErrorCount", count()),
            ("inputBaselineBySource", record(string(), count())),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_conversation_usage_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationUsageResult {
    /// The session.
    pub session_id: String,
    /// Total tokens.
    pub total_tokens: u64,
    /// Input tokens.
    pub input_tokens: u64,
    /// Output tokens.
    pub output_tokens: u64,
    /// Reasoning tokens.
    pub reasoning_tokens: u64,
    /// Cache creation tokens.
    pub cache_creation_tokens: u64,
    /// Cache read tokens.
    pub cache_read_tokens: u64,
    /// Model requests.
    pub model_request_count: u64,
    /// Failed model requests.
    pub model_error_count: u64,
    /// The input baseline per source.
    pub input_baseline_by_source: WireRecord<u64>,
}

// The upstream attachment transaction: the UI high level still uses put(input)->ref; this
// full-data schema only describes the internal renderer call and is never a production RPC
// method. The wire can only use begin/chunk/commit/abort.
/// The schema of the parameters of the internal attachment put.
pub fn v4_attachment_put_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", string().min(1)),
            ("fileName", string().min(1)),
            ("mime", string().min(1)),
            // base64 (without a data: prefix); decoded size <= attachmentMaxBytes.
            ("dataBase64", string().min(1)),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_attachment_put_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4AttachmentPutParams {
    /// The session.
    pub session_id: String,
    /// The file name.
    pub file_name: String,
    /// The MIME type.
    pub mime: String,
    /// The content in base64.
    pub data_base64: String,
}

/// The schema of the result of the internal attachment put.
pub fn v4_attachment_put_result_schema() -> Schema {
    cached!(object([("ref", string().min(1))]))
}

/// The type inferred from [`v4_attachment_put_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct V4AttachmentPutResult {
    /// The reference of the stored attachment.
    #[serde(rename = "ref")]
    pub ref_: String,
}

fn v4_attachment_upload_id_schema() -> Schema {
    string()
        .min(1)
        .max(128)
        .regex(js_regex("^[A-Za-z0-9][A-Za-z0-9._:-]*$", ""))
}

fn v4_attachment_checksum_schema() -> Schema {
    string().regex(js_regex("^sha256:[0-9a-f]{64}$", ""))
}

/// The schema of the parameters that begin an attachment upload.
pub fn v4_attachment_begin_params_schema() -> Schema {
    cached!(
        object([
            ("connectionId", string().min(1)),
            ("uploadId", v4_attachment_upload_id_schema()),
            ("sessionId", string().min(1)),
            (
                "fileName",
                string()
                    .min(1)
                    .max(255)
                    .regex(js_regex("^[^\\0\\r\\n]+$", "")),
            ),
            (
                "mime",
                string().min(3).max(255).regex(js_regex(
                    "^[A-Za-z0-9][A-Za-z0-9!#$&^_.+-]*\\/[A-Za-z0-9][A-Za-z0-9!#$&^_.+-]*$",
                    "",
                )),
            ),
            (
                "totalBytes",
                number()
                    .int()
                    .min(0)
                    .max(PROTOCOL_V4_LIMITS.attachment_max_bytes),
            ),
            (
                "totalChunks",
                number()
                    .int()
                    .min(0)
                    .max(PROTOCOL_V4_LIMITS.attachment_upload_max_chunks),
            ),
            ("checksum", v4_attachment_checksum_schema()),
        ])
        .strict()
        .super_refine(|value, context| {
            let zero = |name: &str| value.get(name).and_then(Value::as_f64) == Some(0.0);
            if zero("totalBytes") != zero("totalChunks") {
                context.add_issue(
                    IssueSpec::custom("zero-byte upload must declare zero chunks")
                        .path(key("totalChunks")),
                );
            }
        })
    )
}

/// The type inferred from [`v4_attachment_begin_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4AttachmentBeginParams {
    /// The connection.
    pub connection_id: String,
    /// The upload.
    pub upload_id: String,
    /// The session.
    pub session_id: String,
    /// The file name.
    pub file_name: String,
    /// The MIME type.
    pub mime: String,
    /// The size in bytes.
    pub total_bytes: u64,
    /// The number of chunks.
    pub total_chunks: u64,
    /// The `sha256:` checksum.
    pub checksum: String,
}

/// The schema of the result of beginning an attachment upload.
pub fn v4_attachment_begin_result_schema() -> Schema {
    cached!(discriminated_union(
        "state",
        vec![
            object([
                ("uploadId", v4_attachment_upload_id_schema()),
                ("state", literal("staging")),
                ("nextChunkIndex", number().int().nonnegative()),
            ])
            .strict(),
            object([
                ("uploadId", v4_attachment_upload_id_schema()),
                ("state", literal("committed")),
                ("nextChunkIndex", number().int().nonnegative()),
                ("ref", string().min(1)),
            ])
            .strict(),
        ],
    ))
}

crate::wire_string_enum! {
    /// The `staging` state of an upload.
    pub enum V4AttachmentStagingState {
        /// Chunks are being staged.
        Staging = "staging",
    }
}

crate::wire_string_enum! {
    /// The `committed` state of an upload.
    pub enum V4AttachmentCommittedState {
        /// The upload is committed.
        Committed = "committed",
    }
}

/// An upload still staging chunks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4AttachmentStaging {
    /// The upload.
    pub upload_id: String,
    /// Always `staging`.
    pub state: V4AttachmentStagingState,
    /// The next chunk to send.
    pub next_chunk_index: u64,
}

/// An upload already committed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4AttachmentCommitted {
    /// The upload.
    pub upload_id: String,
    /// Always `committed`.
    pub state: V4AttachmentCommittedState,
    /// The next chunk index.
    pub next_chunk_index: u64,
    /// The reference of the stored attachment.
    #[serde(rename = "ref")]
    pub ref_: String,
}

/// The type inferred from [`v4_attachment_begin_result_schema`] (discriminated by `state`, the
/// second key).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum V4AttachmentBeginResult {
    /// Staging.
    Staging(V4AttachmentStaging),
    /// Committed.
    Committed(V4AttachmentCommitted),
}

/// The decoded size of a padded standard base64 string, or `None` when it is not valid base64.
fn decoded_base64_byte_length(value: &str) -> Option<u64> {
    let bytes = value.as_bytes();
    if bytes.is_empty() {
        return Some(0);
    }
    // JavaScript measures UTF-16 units; any non-ASCII text is invalid base64 either way.
    if !value.is_ascii() || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let padding = if value.ends_with("==") {
        2
    } else if value.ends_with('=') {
        1
    } else {
        0
    };
    let content_length = bytes.len() - padding;
    let valid = bytes[..content_length]
        .iter()
        .all(|&code| code.is_ascii_alphanumeric() || code == b'+' || code == b'/');
    if !valid || bytes[content_length..].iter().any(|&code| code != b'=') {
        return None;
    }
    Some((bytes.len() / 4 * 3 - padding) as u64)
}

/// Reports an invalid or oversized base64 chunk at `dataBase64`; true when the chunk is valid.
fn check_base64_chunk(value: &Value, context: &mut RefineCtx, too_big_message: &str) -> bool {
    let data = value
        .get("dataBase64")
        .and_then(Value::as_str)
        .unwrap_or("");
    let Some(decoded_bytes) = decoded_base64_byte_length(data) else {
        context.add_issue(IssueSpec::custom("invalid base64").path(key("dataBase64")));
        return false;
    };
    if decoded_bytes > PROTOCOL_V4_LIMITS.attachment_chunk_max_bytes {
        context.add_issue(
            IssueSpec::new(IssueCode::TooBig)
                .with("maximum", PROTOCOL_V4_LIMITS.attachment_chunk_max_bytes)
                .with("origin", "string")
                .with("inclusive", true)
                .message(too_big_message)
                .path(key("dataBase64")),
        );
    }
    true
}

/// The schema of the parameters of one attachment chunk.
pub fn v4_attachment_chunk_params_schema() -> Schema {
    cached!(
        object([
            ("connectionId", string().min(1)),
            ("uploadId", v4_attachment_upload_id_schema()),
            ("sessionId", string().min(1)),
            ("chunkIndex", number().int().nonnegative()),
            ("dataBase64", string()),
        ])
        .strict()
        .super_refine(|value, context| {
            check_base64_chunk(
                value,
                context,
                "attachment chunk exceeds decoded byte limit",
            );
        })
    )
}

/// The type inferred from [`v4_attachment_chunk_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4AttachmentChunkParams {
    /// The connection.
    pub connection_id: String,
    /// The upload.
    pub upload_id: String,
    /// The session.
    pub session_id: String,
    /// The chunk index.
    pub chunk_index: u64,
    /// The chunk in base64.
    pub data_base64: String,
}

/// The schema of the result of one attachment chunk.
pub fn v4_attachment_chunk_result_schema() -> Schema {
    cached!(
        object([
            ("uploadId", v4_attachment_upload_id_schema()),
            ("nextChunkIndex", number().int().nonnegative()),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_attachment_chunk_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4AttachmentChunkResult {
    /// The upload.
    pub upload_id: String,
    /// The next chunk to send.
    pub next_chunk_index: u64,
}

fn v4_attachment_terminal_params_schema() -> Schema {
    cached!(
        object([
            ("connectionId", string().min(1)),
            ("uploadId", v4_attachment_upload_id_schema()),
            ("sessionId", string().min(1)),
        ])
        .strict()
    )
}

/// The parameters that end an attachment upload (commit or abort).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4AttachmentTerminalParams {
    /// The connection.
    pub connection_id: String,
    /// The upload.
    pub upload_id: String,
    /// The session.
    pub session_id: String,
}

/// The schema of the parameters that commit an attachment upload.
pub fn v4_attachment_commit_params_schema() -> Schema {
    v4_attachment_terminal_params_schema()
}

/// The type inferred from [`v4_attachment_commit_params_schema`].
pub type V4AttachmentCommitParams = V4AttachmentTerminalParams;

/// The schema of the result of committing an attachment upload.
pub fn v4_attachment_commit_result_schema() -> Schema {
    cached!(v4_attachment_put_result_schema().strict())
}

/// The type inferred from [`v4_attachment_commit_result_schema`].
pub type V4AttachmentCommitResult = V4AttachmentPutResult;

/// The schema of the parameters that abort an attachment upload.
pub fn v4_attachment_abort_params_schema() -> Schema {
    v4_attachment_terminal_params_schema()
}

/// The type inferred from [`v4_attachment_abort_params_schema`].
pub type V4AttachmentAbortParams = V4AttachmentTerminalParams;

/// The schema of the result of aborting an attachment upload.
pub fn v4_attachment_abort_result_schema() -> Schema {
    cached!(object(Vec::<(&str, Schema)>::new()).strict())
}

/// Reports `target` / `attachmentIndex` given without the other.
fn check_target_pair(value: &Value, context: &mut RefineCtx) {
    let has_target = value.get("target").is_some();
    if has_target == value.get("attachmentIndex").is_some() {
        return;
    }
    context.add_issue(
        IssueSpec::custom("target and attachmentIndex must be provided together").path(key(
            if has_target {
                "attachmentIndex"
            } else {
                "target"
            },
        )),
    );
}

/// The preview query of a sent image/video/PDF; the ref must be authorized again by the CLI
/// against the current session projection.
pub fn v4_attachment_read_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", string().min(1)),
            ("ref", string().min(1)),
            // A new renderer removes the ambiguity of the same path across turns with the stable
            // row identity + attachment index; both must appear together.
            ("target", conversation_row_target_schema().optional()),
            ("attachmentIndex", number().int().nonnegative().optional()),
            ("offset", number().int().nonnegative()),
            (
                "limit",
                number()
                    .int()
                    .positive()
                    .max(PROTOCOL_V4_LIMITS.attachment_chunk_max_bytes),
            ),
        ])
        .strict()
        .super_refine(check_target_pair)
    )
}

/// The type inferred from [`v4_attachment_read_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4AttachmentReadParams {
    /// The session.
    pub session_id: String,
    /// The reference.
    #[serde(rename = "ref")]
    pub ref_: String,
    /// The row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ConversationRowTarget>,
    /// The attachment index in the row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_index: Option<u64>,
    /// The byte offset.
    pub offset: u64,
    /// The most bytes.
    pub limit: u64,
}

/// The source query of a sent video on the local desktop; remote and Web must answer chunked.
/// PDFs are always chunked.
pub fn v4_attachment_preview_source_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", string().min(1)),
            ("ref", string().min(1)),
            ("target", conversation_row_target_schema().optional()),
            ("attachmentIndex", number().int().nonnegative().optional()),
            ("clientMode", client_mode_schema()),
        ])
        .strict()
        .super_refine(check_target_pair)
    )
}

/// The type inferred from [`v4_attachment_preview_source_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4AttachmentPreviewSourceParams {
    /// The session.
    pub session_id: String,
    /// The reference.
    #[serde(rename = "ref")]
    pub ref_: String,
    /// The row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ConversationRowTarget>,
    /// The attachment index in the row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment_index: Option<u64>,
    /// The client mode.
    pub client_mode: V4ClientMode,
}

/// The schema of the preview source of an attachment.
pub fn v4_attachment_preview_source_result_schema() -> Schema {
    cached!(union(vec![
        object([
            ("kind", literal("local_path")),
            ("path", string().min(1)),
            (
                "mediaType",
                string().refine(
                    |value| value.as_str().is_some_and(|v| v.starts_with("video/")),
                    "local attachment preview only supports video media types",
                ),
            ),
        ])
        .strict(),
        object([("kind", literal("chunked"))]).strict(),
    ]))
}

/// The type inferred from [`v4_attachment_preview_source_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum V4AttachmentPreviewSourceResult {
    /// A local file to play.
    #[serde(rename = "local_path")]
    LocalPath {
        /// The file.
        path: String,
        /// The video media type.
        media_type: String,
    },
    /// Read through chunked reads.
    #[serde(rename = "chunked")]
    Chunked,
}

/// `value.split(";", 1)[0]?.trim().toLowerCase()`.
fn media_essence(value: &str) -> String {
    value
        .split(';')
        .next()
        .unwrap_or("")
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_lowercase()
}

/// Reports a `nextOffset` beyond `totalBytes`.
fn check_next_offset(value: &Value, context: &mut RefineCtx) {
    let next = value.get("nextOffset").and_then(Value::as_f64);
    let total = value
        .get("totalBytes")
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    if next.is_some_and(|next| next > total) {
        context
            .add_issue(IssueSpec::custom("nextOffset exceeds totalBytes").path(key("nextOffset")));
    }
}

/// The schema of one chunk of an attachment preview.
pub fn v4_attachment_read_result_schema() -> Schema {
    cached!(
        object([
            ("dataBase64", string()),
            (
                "mediaType",
                string().refine(
                    |value| {
                        let value = value.as_str().unwrap_or("");
                        value.starts_with("image/")
                            || value.starts_with("video/")
                            || media_essence(value) == "application/pdf"
                            || media_essence(value) == "text/plain"
                    },
                    "attachment preview only supports image/video/pdf/plain text types",
                ),
            ),
            (
                "totalBytes",
                number()
                    .int()
                    .nonnegative()
                    .max(PROTOCOL_V4_LIMITS.attachment_preview_max_bytes),
            ),
            ("nextOffset", number().int().positive().nullable()),
        ])
        .strict()
        .super_refine(|value, context| {
            let media_type = value.get("mediaType").and_then(Value::as_str).unwrap_or("");
            let total = value
                .get("totalBytes")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            // Root cause: the runtime already supported material text while the response schema
            // still accepted only media, so cross-process previews failed.
            if (media_type.starts_with("image/") || media_essence(media_type) == "text/plain")
                && total > PROTOCOL_V4_LIMITS.attachment_max_bytes as f64
            {
                context.add_issue(
                    IssueSpec::new(IssueCode::TooBig)
                        .with("maximum", PROTOCOL_V4_LIMITS.attachment_max_bytes)
                        .with("origin", "number")
                        .with("inclusive", true)
                        .message("image/text preview exceeds total byte limit")
                        .path(key("totalBytes")),
                );
            }
            if !check_base64_chunk(
                value,
                context,
                "attachment read chunk exceeds decoded byte limit",
            ) {
                return;
            }
            check_next_offset(value, context);
        })
    )
}

/// One chunk of an attachment read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4AttachmentChunk {
    /// The chunk in base64.
    pub data_base64: String,
    /// The media type.
    pub media_type: String,
    /// The size of the whole attachment.
    pub total_bytes: u64,
    /// The offset of the next chunk; `null` at the end.
    pub next_offset: Option<u64>,
}

/// The type inferred from [`v4_attachment_read_result_schema`].
pub type V4AttachmentReadResult = V4AttachmentChunk;

/// Share reads user input attachments: any authorized MIME type, without changing the meaning
/// of the media preview read.
pub fn v4_conversation_attachment_read_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", string().min(1)),
            ("ref", string().min(1)),
            ("target", conversation_row_target_schema()),
            ("attachmentIndex", number().int().nonnegative()),
            ("offset", number().int().nonnegative()),
            (
                "limit",
                number()
                    .int()
                    .positive()
                    .max(PROTOCOL_V4_LIMITS.attachment_chunk_max_bytes),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_conversation_attachment_read_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationAttachmentReadParams {
    /// The session.
    pub session_id: String,
    /// The reference.
    #[serde(rename = "ref")]
    pub ref_: String,
    /// The row.
    pub target: ConversationRowTarget,
    /// The attachment index in the row.
    pub attachment_index: u64,
    /// The byte offset.
    pub offset: u64,
    /// The most bytes.
    pub limit: u64,
}

/// The schema of one chunk of a user input attachment read.
pub fn v4_conversation_attachment_read_result_schema() -> Schema {
    cached!(
        object([
            ("dataBase64", string()),
            ("mediaType", string().min(1)),
            (
                "totalBytes",
                number()
                    .int()
                    .nonnegative()
                    .max(PROTOCOL_V4_LIMITS.attachment_preview_max_bytes),
            ),
            ("nextOffset", number().int().positive().nullable()),
        ])
        .strict()
        .super_refine(|value, context| {
            if !check_base64_chunk(
                value,
                context,
                "attachment read chunk exceeds decoded byte limit",
            ) {
                return;
            }
            check_next_offset(value, context);
        })
    )
}

/// The type inferred from [`v4_conversation_attachment_read_result_schema`].
pub type V4ConversationAttachmentReadResult = V4AttachmentChunk;

/// The metadata-only attachment check of the Share selection phase.
pub fn v4_conversation_attachment_stat_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", string().min(1)),
            ("ref", string().min(1)),
            ("target", conversation_row_target_schema()),
            ("attachmentIndex", number().int().nonnegative()),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_conversation_attachment_stat_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationAttachmentStatParams {
    /// The session.
    pub session_id: String,
    /// The reference.
    #[serde(rename = "ref")]
    pub ref_: String,
    /// The row.
    pub target: ConversationRowTarget,
    /// The attachment index in the row.
    pub attachment_index: u64,
}

/// The schema of the metadata of a user input attachment.
pub fn v4_conversation_attachment_stat_result_schema() -> Schema {
    cached!(
        object([
            ("mediaType", string().min(1)),
            // stat is a metadata-only probe and must be able to express real sizes beyond the
            // transport limit, otherwise "known to exceed the capacity" cannot be shown as a
            // blocker in the selection phase (see the note on attachmentStatMaxBytes).
            (
                "totalBytes",
                number()
                    .int()
                    .nonnegative()
                    .max(PROTOCOL_V4_LIMITS.attachment_stat_max_bytes),
            ),
            ("mtimeMs", number().finite().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`v4_conversation_attachment_stat_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationAttachmentStatResult {
    /// The media type.
    pub media_type: String,
    /// The size in bytes.
    pub total_bytes: u64,
    /// The modification time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mtime_ms: Option<f64>,
}

/// The conversation topic key (the dual of [`parse_conversation_topic`]).
pub fn conversation_topic(session_id: &str) -> String {
    format!("conversation/{session_id}")
}

/// The session id of a conversation topic key (`"conversation/<sessionId>"`).
pub fn parse_conversation_topic(topic: &str) -> Option<&str> {
    topic
        .strip_prefix("conversation/")
        .filter(|session_id| !session_id.is_empty())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn topics_round_trip() {
        assert_eq!(conversation_topic("s1"), "conversation/s1");
        assert_eq!(parse_conversation_topic("conversation/s1"), Some("s1"));
        assert_eq!(parse_conversation_topic("conversation/"), None);
        assert_eq!(parse_conversation_topic("sessions-index/w"), None);
    }

    #[test]
    fn base64_lengths_follow_the_reference() {
        assert_eq!(decoded_base64_byte_length(""), Some(0));
        assert_eq!(decoded_base64_byte_length("QQ=="), Some(1));
        assert_eq!(decoded_base64_byte_length("QUI="), Some(2));
        assert_eq!(decoded_base64_byte_length("QUJD"), Some(3));
        assert_eq!(decoded_base64_byte_length("QUJ"), None);
        assert_eq!(decoded_base64_byte_length("Q=JD"), None);
        assert_eq!(decoded_base64_byte_length("QU-D"), None);
    }

    #[test]
    fn hello_requires_a_matching_profile() {
        let hello = json!({
            "kind": "hello", "protocolVersion": 3, "connectionId": "c",
            "clientMode": "desktop-continuous", "deliveryProfile": "replayable", "serverTime": 1,
            "capabilities": {
                "nativeDialogs": true, "localTerminal": true, "binaryFrames": false,
                "compression": "none"
            },
            "auth": {}
        });
        let error = hello_message_schema().parse(&hello).expect_err("mismatch");
        assert_eq!(
            zc_json::stringify::to_string(&error.issues_json()),
            r#"[{"code":"custom","message":"trusted clientMode and deliveryProfile must match","path":["deliveryProfile"]}]"#
        );
        let mut ok = hello;
        ok["deliveryProfile"] = json!("continuous");
        let typed: HelloMessage =
            zc_schema::typed::parse_as(&hello_message_schema(), &ok).expect("valid hello");
        assert!(!host_supports_workspace_hook_review(&typed.capabilities));
        assert_eq!(
            serde_json::to_value(&typed).expect("serialises")["kind"],
            json!("hello")
        );
    }

    #[test]
    fn attachment_refinements_report_like_the_reference() {
        let begin = json!({
            "connectionId": "c", "uploadId": "u1", "sessionId": "s", "fileName": "a.png",
            "mime": "image/png", "totalBytes": 0, "totalChunks": 1,
            "checksum": format!("sha256:{}", "0".repeat(64))
        });
        let error = v4_attachment_begin_params_schema()
            .parse(&begin)
            .expect_err("zero bytes with one chunk");
        assert_eq!(
            zc_json::stringify::to_string(&error.issues_json()),
            r#"[{"code":"custom","message":"zero-byte upload must declare zero chunks","path":["totalChunks"]}]"#
        );
        let read =
            json!({"sessionId": "s", "ref": "r", "offset": 0, "limit": 1, "attachmentIndex": 0});
        let error = v4_attachment_read_params_schema()
            .parse(&read)
            .expect_err("index without target");
        assert_eq!(
            zc_json::stringify::to_string(&error.issues_json()),
            r#"[{"code":"custom","message":"target and attachmentIndex must be provided together","path":["target"]}]"#
        );
        let chunk = json!({
            "connectionId": "c", "uploadId": "u1", "sessionId": "s", "chunkIndex": 0,
            "dataBase64": "@@@@"
        });
        let error = v4_attachment_chunk_params_schema()
            .parse(&chunk)
            .expect_err("invalid base64");
        assert_eq!(
            zc_json::stringify::to_string(&error.issues_json()),
            r#"[{"code":"custom","message":"invalid base64","path":["dataBase64"]}]"#
        );
        let mut big = chunk;
        big["dataBase64"] = json!("QUJD".repeat(174_763));
        let error = v4_attachment_chunk_params_schema()
            .parse(&big)
            .expect_err("chunk too big");
        assert_eq!(
            zc_json::stringify::to_string(&error.issues_json()),
            r#"[{"code":"too_big","maximum":524288,"origin":"string","inclusive":true,"message":"attachment chunk exceeds decoded byte limit","path":["dataBase64"]}]"#
        );
    }

    #[test]
    fn method_tables_have_the_reference_sizes() {
        assert_eq!(V4Method::ALL.len(), 33);
        assert_eq!(V4_METHODS.command.as_str(), "v4/command");
        assert_eq!(V4Notification::ALL.len(), 5);
        assert_eq!(WORKFLOW_RUN_EVENTS_PAGE_LIMITS.max_bytes, 4 * 1024 * 1024);
    }
}
