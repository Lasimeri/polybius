//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/dynamic-workflow-run.port.ts`: the
//! submit / observe / cancel boundary of dwf engine runs, the run snapshot and detail shapes, and
//! the bounded event payload of `listEvents`.
//!
//! Differences from the TypeScript (lanes/q3/API.md, "dynamic workflow run port"):
//! - The port is synchronous on threads: `options.signal` is a `cancel` parameter, results are
//!   `Result<_, PortError>`, optional methods follow lane o4's rule (an `implements` probe and a
//!   default body returning `PortError::Unsupported` with the TS method name).
//! - Results discriminated by `ok: true | false` are enums that read and write the TS JSON.
//! - `maxConcurrency` of submit and amend requests stays a JS number (`f64`): the port floors it
//!   itself. Read-side counts are `i64`.
//! - `Record<string, ModelSelection>` / `Record<string, string>` are `JsRecord`;
//!   `Record<string, unknown>` is `serde_json::Map` (lane q3 decision C2).
//! - `DynamicWorkflowRunSnapshot = Omit<WorkflowTaskSnapshot, "output"> & {...}` is one struct
//!   with the base fields first; `Detail` and `ListItem` flatten `Summary`.

use std::collections::HashSet;

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use zc_rt::CancelToken;

use super::session_port::PortError;
use super::shared::{JsRecord, SessionId, ToolCallId};
use super::workflow_port::WorkflowTaskStatus;
use crate::events::session_events::DynamicWorkflowRunProgressPayload;
use crate::model::model::ModelSelection;
use crate::tools::contract::True;
use crate::tracing::tracer::TraceContext;

pub use super::dynamic_workflow_run_hole_port::*;
pub use super::dynamic_workflow_run_retune_port::*;
pub use super::dynamic_workflow_run_roster_port::*;
pub use super::dynamic_workflow_run_workspace_port::*;
pub use zc_shared::zcode_protocol_v4::workflow_artifact::serialize_workflow_artifact;

/// One workflow run submission. The script text is the authoritative input (compilation, site
/// table, schema synthesis and lowering derive from it), so only the script and its execution
/// context cross the port; compiling once happens in the implementation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunSubmitRequest {
    /// The script source, stored byte for byte (`dwf_run.script_text`); resume requires its hash.
    pub script_text: String,
    /// The working directory of the run (sandbox cwd, world-read root).
    pub cwd: String,
    /// The display name (`CreateWorkflow` `input.name`); display metadata only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The arguments of a saved workflow (validated, defaults filled). Part of the run identity:
    /// stored in `dwf_run.args_json`, injected as the script's `args`; absent means `{}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
    /// The session that started the run; engine events are projected back into it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<SessionId>,
    /// The `CreateWorkflow` tool call that started it (tool card to detail page key).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<ToolCallId>,
    /// The input id of the launching turn (set only by a direct hub start).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub launch_input_id: Option<String>,
    /// The declared phase names (display metadata, at most 32 x 128).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_names: Option<Vec<String>>,
    /// The run's own concurrency bound; absent means the default. The port floors it to at
    /// least 1, with no upper limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrency: Option<f64>,
    /// The model of the run's subagents; absent inherits the session model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_model: Option<ModelSelection>,
    /// The models the script names: script name to resolved selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_bindings: Option<JsRecord<ModelSelection>>,
    /// The absolute path of the file the script came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_path: Option<String>,
    /// Per phase (aligned with `phase_names`), the indices of the phases still running when it is
    /// entered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_alongside: Option<Vec<Vec<i64>>>,
    /// The trace.
    pub trace: TraceContext,
}

/// The result of `submit`: the run id, which is also the background task id and the
/// `cancelBackgroundWork` work id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunSubmitResult {
    /// Always `true`.
    pub ok: True,
    /// The run.
    pub run_id: String,
}

/// A revision of a run (`amend`): a new run from a new script that imports the finished ask
/// prefix of every named actor and the world nodes of its predecessor, which may still be in
/// flight (it is stopped and settled first).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunAmendRequest {
    /// The new script.
    pub script_text: String,
    /// The working directory.
    pub cwd: String,
    /// The run being revised, in any state.
    pub predecessor_run_id: String,
    /// The new run's name; absent keeps the predecessor's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<SessionId>,
    /// The `AmendWorkflow` tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<ToolCallId>,
    /// The new script's phase names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_names: Option<Vec<String>>,
    /// The new run's concurrency bound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrency: Option<f64>,
    /// The new run's subagent model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_model: Option<ModelSelection>,
    /// The models the new script names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_bindings: Option<JsRecord<ModelSelection>>,
    /// The file the new script came from (never the predecessor's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_path: Option<String>,
    /// The new script's phase-alongside table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_alongside: Option<Vec<Vec<i64>>>,
    /// Reuse the predecessor's stored arguments (only the GUI "configure" path).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inherit_args: Option<True>,
    /// The trace.
    pub trace: TraceContext,
}

/// Why `amend` refused, with no side effect (`DynamicWorkflowRunAmendRefusalReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowRunAmendRefusalReason {
    /// The journal has no such predecessor.
    #[serde(rename = "run_not_found")]
    RunNotFound,
    /// A finished ask of the predecessor lacks its message boundary bookkeeping.
    #[serde(rename = "missing_boundaries")]
    MissingBoundaries,
}

/// The result of `amend`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "OkWire<DynamicWorkflowRunAmendRefusalReason>")]
#[serde(into = "OkWire<DynamicWorkflowRunAmendRefusalReason>")]
pub enum DynamicWorkflowRunAmendResult {
    /// `{ ok: true, runId, supersededRunId? }`.
    Amended {
        /// The new run.
        run_id: String,
        /// The predecessor this amend stopped (absent when it had already settled).
        superseded_run_id: Option<String>,
    },
    /// `{ ok: false, reason }`.
    Refused {
        /// Why.
        reason: DynamicWorkflowRunAmendRefusalReason,
    },
}

/// Who cancels a run (`DynamicWorkflowRunCancelInitiator`): `"user"`, `"model"`, or
/// `{ superseded: newRunId }` from the amend path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DynamicWorkflowRunCancelInitiator {
    /// `"user"`.
    User,
    /// `"model"`.
    Model,
    /// `{ superseded }`: the id of the run replacing it.
    Superseded(String),
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum CancelInitiatorWire {
    Word(String),
    Superseded { superseded: String },
}

impl Serialize for DynamicWorkflowRunCancelInitiator {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            DynamicWorkflowRunCancelInitiator::User => serializer.serialize_str("user"),
            DynamicWorkflowRunCancelInitiator::Model => serializer.serialize_str("model"),
            DynamicWorkflowRunCancelInitiator::Superseded(run_id) => {
                CancelInitiatorWire::Superseded {
                    superseded: run_id.clone(),
                }
                .serialize(serializer)
            }
        }
    }
}

impl<'de> Deserialize<'de> for DynamicWorkflowRunCancelInitiator {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        match CancelInitiatorWire::deserialize(deserializer)? {
            CancelInitiatorWire::Word(word) if word == "user" => Ok(Self::User),
            CancelInitiatorWire::Word(word) if word == "model" => Ok(Self::Model),
            CancelInitiatorWire::Word(word) => Err(serde::de::Error::custom(format!(
                "unknown cancel initiator \"{word}\""
            ))),
            CancelInitiatorWire::Superseded { superseded } => Ok(Self::Superseded(superseded)),
        }
    }
}

/// The report items a terminal snapshot carries at most.
pub const DYNAMIC_WORKFLOW_SNAPSHOT_MAX_REPORTS: usize = 256;

/// The bytes of report items (`result_json` in the journal) a terminal snapshot carries at
/// most: 8 MiB. The first item is always carried.
pub const DYNAMIC_WORKFLOW_SNAPSHOT_MAX_REPORT_BYTES: usize = 8 * 1024 * 1024;

/// The true lifecycle state of a run (`DynamicWorkflowRunLifecycleStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowRunLifecycleStatus {
    /// Completed.
    #[serde(rename = "completed")]
    Completed,
    /// Errored.
    #[serde(rename = "errored")]
    Errored,
    /// Not started yet.
    #[serde(rename = "pending")]
    Pending,
    /// Running.
    #[serde(rename = "running")]
    Running,
    /// Stopped (see the stop reason).
    #[serde(rename = "stopped")]
    Stopped,
}

/// Why a run stopped (`DynamicWorkflowRunStopReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowRunStopReason {
    /// The user stopped it.
    #[serde(rename = "user")]
    User,
    /// The model stopped it.
    #[serde(rename = "model")]
    Model,
    /// A provider failure stopped it.
    #[serde(rename = "provider")]
    Provider,
    /// The process ended under it.
    #[serde(rename = "interrupted")]
    Interrupted,
    /// An amend replaced it.
    #[serde(rename = "superseded")]
    Superseded,
}

/// A run snapshot (`DynamicWorkflowRunSnapshot`): the `WorkflowTaskSnapshot` shape the background
/// task tracker reads, with `output` widened to the script's return value and the run's own
/// fields after it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunSnapshot {
    /// When it finished.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::events::session_events::iso_date_opt"
    )]
    pub completed_at: Option<i64>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The failure message (the message of `failure`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The script's top-level return value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
    /// The run.
    pub run_id: String,
    /// When it started.
    #[serde(with = "crate::events::session_events::iso_date")]
    pub started_at: i64,
    /// The tracker's generic state (`stopped` folds to `cancelled`, `errored` to `failed`).
    pub status: WorkflowTaskStatus,
    /// The task (the run id).
    pub task_id: String,
    /// The true lifecycle state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_status: Option<DynamicWorkflowRunLifecycleStatus>,
    /// Why it stopped (only when `run_status` is `stopped`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<DynamicWorkflowRunStopReason>,
    /// The session that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    /// The run it revises.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_from: Option<String>,
    /// The amend that stopped and replaced it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    /// Its own concurrency bound, only when below the current ceiling.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrency: Option<i64>,
    /// Its subagent model (`providerId/modelId[$reasoningLevel]`), only when set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_model: Option<String>,
    /// The models its script names (name to canonical string), only when any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_bindings: Option<JsRecord<String>>,
    /// Its script file, only when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_path: Option<String>,
    /// The structured failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<DynamicWorkflowRunError>,
    /// The active duration of the run and its lineage in ms (terminal only; absent, never 0,
    /// when the journal cannot tell).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_duration_ms: Option<i64>,
    /// The first report items in report order; absent when none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reports: Option<Vec<Value>>,
    /// The true number of report items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report_count: Option<i64>,
    /// Questions waiting for an answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_questions: Option<Vec<DynamicWorkflowRunPendingQuestion>>,
    /// The holes of the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<DynamicWorkflowRunHole>>,
    /// The artifacts of the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifacts: Option<Vec<DynamicWorkflowRunArtifact>>,
}

/// One version of an artifact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunArtifactVersion {
    /// The version (from 1).
    pub version: i64,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The content type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// The size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<i64>,
    /// Where it can be read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// Where it was written on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// The structured spec (charts, tables, ...).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<Value>,
    /// When it was published, epoch ms.
    pub published_at: i64,
    /// Whether it is the primary artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<True>,
}

/// What an artifact is (`DynamicWorkflowRunArtifactKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowRunArtifactKind {
    /// A file.
    #[serde(rename = "file")]
    File,
    /// Markdown.
    #[serde(rename = "markdown")]
    Markdown,
    /// A chart.
    #[serde(rename = "chart")]
    Chart,
    /// A table.
    #[serde(rename = "table")]
    Table,
    /// Metrics.
    #[serde(rename = "metrics")]
    Metrics,
    /// A board.
    #[serde(rename = "board")]
    Board,
}

/// An artifact with its versions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunArtifact {
    /// The artifact.
    pub id: String,
    /// What it is.
    pub kind: DynamicWorkflowRunArtifactKind,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The content type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Where it was written on disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// The structured spec.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<Value>,
    /// The latest version.
    pub version: i64,
    /// Every version.
    pub versions: Vec<DynamicWorkflowRunArtifactVersion>,
    /// The items appended to it.
    pub item_count: i64,
    /// Whether it is the primary artifact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<True>,
}

/// One item appended to an artifact.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunArtifactItem {
    /// The journal sequence.
    pub sequence: i64,
    /// The site.
    pub site_id: String,
    /// The ordinal at the site.
    pub ordinal: i64,
    /// The whole item.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<Value>,
    /// The projected fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Map<String, Value>>,
}

/// A page request of artifact items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunArtifactItemPage {
    /// Start after this sequence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_sequence: Option<i64>,
    /// The item limit.
    pub limit: i64,
    /// The byte limit.
    pub max_bytes: i64,
    /// Project these fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<String>>,
}

/// A page of artifact items.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunArtifactItemsResult {
    /// The items.
    pub items: Vec<DynamicWorkflowRunArtifactItem>,
    /// Whether more follow.
    pub has_more: bool,
}

/// The bytes of one artifact version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicWorkflowRunArtifactBytes {
    /// The content.
    pub bytes: Vec<u8>,
    /// The content type.
    pub content_type: String,
}

/// A question an actor asked and is waiting on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunPendingQuestion {
    /// The question.
    pub qid: String,
    /// The asking actor.
    pub actor: String,
    /// The actor's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_name: Option<String>,
    /// The question text.
    pub question: String,
    /// Context for the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// When it was asked, epoch ms.
    pub asked_at: i64,
}

/// Why `resolveQuestion` refused (`DynamicWorkflowResolveQuestionRefusalReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowResolveQuestionRefusalReason {
    /// No such question.
    #[serde(rename = "unknown_question")]
    UnknownQuestion,
    /// Already answered.
    #[serde(rename = "already_resolved")]
    AlreadyResolved,
    /// The run is not in flight.
    #[serde(rename = "run_not_in_flight")]
    RunNotInFlight,
}

/// The result of `resolveQuestion`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "OkWire<DynamicWorkflowResolveQuestionRefusalReason>")]
#[serde(into = "OkWire<DynamicWorkflowResolveQuestionRefusalReason>")]
pub enum DynamicWorkflowResolveQuestionResult {
    /// `{ ok: true, qid }`.
    Resolved {
        /// The question.
        qid: String,
    },
    /// `{ ok: false, reason, message }`.
    Refused {
        /// Why.
        reason: DynamicWorkflowResolveQuestionRefusalReason,
        /// The message.
        message: String,
    },
}

/// A page request of run events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunEventPage {
    /// Start after this sequence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_sequence: Option<i64>,
    /// The event limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    /// The byte limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_bytes: Option<i64>,
}

/// A page of run events.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunEventsResult {
    /// The events.
    pub events: Vec<DynamicWorkflowRunEvent>,
    /// Whether more follow.
    pub has_more: bool,
}

/// One engine event of a run, its payload bounded by
/// [`bound_dynamic_workflow_run_event_payload`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunEvent {
    /// The journal sequence.
    pub sequence: i64,
    /// The engine event kind.
    #[serde(rename = "type")]
    pub type_: String,
    /// The bounded payload.
    pub payload: Map<String, Value>,
    /// Whether the payload was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// The bounds of an event payload (`DYNAMIC_WORKFLOW_RUN_EVENT_PAYLOAD_LIMITS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DynamicWorkflowRunEventPayloadLimits {
    /// String length in UTF-16 code units.
    pub max_string_length: usize,
    /// Array items.
    pub max_array_items: usize,
    /// Object keys.
    pub max_keys: usize,
    /// Nesting depth.
    pub max_depth: usize,
}

/// `DYNAMIC_WORKFLOW_RUN_EVENT_PAYLOAD_LIMITS`.
pub const DYNAMIC_WORKFLOW_RUN_EVENT_PAYLOAD_LIMITS: DynamicWorkflowRunEventPayloadLimits =
    DynamicWorkflowRunEventPayloadLimits {
        max_string_length: 2_048,
        max_array_items: 32,
        max_keys: 32,
        max_depth: 6,
    };

/// A bounded payload and whether anything was cut.
#[derive(Debug, Clone, PartialEq)]
pub struct BoundedDynamicWorkflowRunEventPayload {
    /// The bounded payload.
    pub payload: Map<String, Value>,
    /// Whether anything was cut.
    pub truncated: bool,
}

/// `boundDynamicWorkflowRunEventPayload(payload)`: strings over 2,048 UTF-16 units are cut
/// (never inside a surrogate pair), arrays keep their first 32 items, objects their first 32 keys
/// in JavaScript enumeration order, and values nested 6 deep are dropped (`null` inside arrays).
pub fn bound_dynamic_workflow_run_event_payload(
    payload: &Map<String, Value>,
) -> BoundedDynamicWorkflowRunEventPayload {
    let mut truncated = false;
    let payload = bound_object(payload, 0, &mut truncated);
    BoundedDynamicWorkflowRunEventPayload { payload, truncated }
}

/// `boundJsonValue`: `None` is the TS `undefined`.
fn bound_json_value(value: &Value, depth: usize, truncated: &mut bool) -> Option<Value> {
    let limits = DYNAMIC_WORKFLOW_RUN_EVENT_PAYLOAD_LIMITS;
    match value {
        Value::Null | Value::Bool(_) | Value::Number(_) => Some(value.clone()),
        Value::String(text) => Some(Value::String(truncate_utf16(
            text,
            limits.max_string_length,
            truncated,
        ))),
        Value::Array(_) | Value::Object(_) if depth >= limits.max_depth => {
            *truncated = true;
            None
        }
        Value::Array(items) => {
            if items.len() > limits.max_array_items {
                *truncated = true;
            }
            Some(Value::Array(
                items
                    .iter()
                    .take(limits.max_array_items)
                    .map(|item| bound_json_value(item, depth + 1, truncated).unwrap_or(Value::Null))
                    .collect(),
            ))
        }
        Value::Object(map) => Some(Value::Object(bound_object(map, depth, truncated))),
    }
}

/// The object branch of `boundJsonValue` at `depth` (already checked against the depth bound).
fn bound_object(
    map: &Map<String, Value>,
    depth: usize,
    truncated: &mut bool,
) -> Map<String, Value> {
    let limits = DYNAMIC_WORKFLOW_RUN_EVENT_PAYLOAD_LIMITS;
    let entries = js_entries(map);
    if entries.len() > limits.max_keys {
        *truncated = true;
    }
    let mut out = Map::new();
    for (key, item) in entries.into_iter().take(limits.max_keys) {
        if let Some(bounded) = bound_json_value(item, depth + 1, truncated) {
            out.insert(key.clone(), bounded);
        }
    }
    out
}

/// `Object.entries(map)`: canonical array-index keys first in numeric order, then the others in
/// insertion order.
fn js_entries(map: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut indexed: Vec<(u32, (&String, &Value))> = Vec::new();
    let mut named: Vec<(&String, &Value)> = Vec::new();
    for entry in map.iter() {
        match array_index(entry.0) {
            Some(index) => indexed.push((index, entry)),
            None => named.push(entry),
        }
    }
    indexed.sort_by_key(|(index, _)| *index);
    indexed
        .into_iter()
        .map(|(_, entry)| entry)
        .chain(named)
        .collect()
}

/// The value of a canonical array index (`"0"`, `"17"`; not `"01"`, not 2^32 - 1).
fn array_index(key: &str) -> Option<u32> {
    let canonical = match key.as_bytes() {
        [b'0'] => true,
        [first, rest @ ..] => (b'1'..=b'9').contains(first) && rest.iter().all(u8::is_ascii_digit),
        [] => false,
    };
    if !canonical {
        return None;
    }
    key.parse::<u32>().ok().filter(|index| *index != u32::MAX)
}

/// `truncateSurrogateSafe` behind the length test: the first `max_units` UTF-16 units, minus a
/// trailing high surrogate, which is the longest prefix of whole characters within the bound.
fn truncate_utf16(text: &str, max_units: usize, truncated: &mut bool) -> String {
    let mut units = 0usize;
    let mut cut = text.len();
    for (offset, ch) in text.char_indices() {
        let next = units + ch.len_utf16();
        if next > max_units {
            cut = offset;
            break;
        }
        units = next;
    }
    if cut == text.len() {
        return text.to_string();
    }
    *truncated = true;
    text[..cut].to_string()
}

/// The optional methods of [`DynamicWorkflowRunPort`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DynamicWorkflowRunOptionalMethod {
    /// `amend`.
    Amend,
    /// `defaultConcurrency`.
    DefaultConcurrency,
    /// `retuneConcurrency`.
    RetuneConcurrency,
    /// `listRuns`.
    ListRuns,
    /// `getRunDetail`.
    GetRunDetail,
    /// `getScript`.
    GetScript,
    /// `resume`.
    Resume,
    /// `listRunsForSession`.
    ListRunsForSession,
    /// `replayProgressForSession`.
    ReplayProgressForSession,
    /// `resolveQuestion`.
    ResolveQuestion,
    /// `fillHole`.
    FillHole,
    /// `listArtifacts`.
    ListArtifacts,
    /// `listArtifactItems`.
    ListArtifactItems,
    /// `readArtifact`.
    ReadArtifact,
    /// `listWorkspaceNodes`.
    ListWorkspaceNodes,
    /// `readWorkspaceNodeResult`.
    ReadWorkspaceNodeResult,
}

/// The dwf run boundary (`DynamicWorkflowRunPort`).
pub trait DynamicWorkflowRunPort: Send + Sync {
    /// Whether the implementation provides an optional method.
    fn implements(&self, method: DynamicWorkflowRunOptionalMethod) -> bool {
        let _ = method;
        false
    }

    /// Submits a new run.
    fn submit(
        &self,
        request: &DynamicWorkflowRunSubmitRequest,
        cancel: &CancelToken,
    ) -> Result<DynamicWorkflowRunSubmitResult, PortError>;

    /// Revises a run (supersede).
    fn amend(
        &self,
        request: &DynamicWorkflowRunAmendRequest,
        cancel: &CancelToken,
    ) -> Result<DynamicWorkflowRunAmendResult, PortError> {
        let _ = (request, cancel);
        Err(PortError::Unsupported { method: "amend" })
    }

    /// The default concurrency of a run on this machine.
    fn default_concurrency(&self) -> Result<i64, PortError> {
        Err(PortError::Unsupported {
            method: "defaultConcurrency",
        })
    }

    /// Changes the concurrency bound of a live run.
    fn retune_concurrency(
        &self,
        request: &DynamicWorkflowRunRetuneRequest,
    ) -> Result<DynamicWorkflowRunRetuneResult, PortError> {
        let _ = request;
        Err(PortError::Unsupported {
            method: "retuneConcurrency",
        })
    }

    /// The snapshot of a run, if known.
    fn get_task(&self, task_id: &str) -> Result<Option<DynamicWorkflowRunSnapshot>, PortError>;

    /// Waits until the run settles and returns its snapshot.
    fn wait_for_task(
        &self,
        task_id: &str,
        cancel: &CancelToken,
    ) -> Result<Option<DynamicWorkflowRunSnapshot>, PortError>;

    /// Cancels a run; true when it was in flight.
    fn cancel(
        &self,
        run_id: &str,
        initiator: Option<&DynamicWorkflowRunCancelInitiator>,
    ) -> Result<bool, PortError>;

    /// A page of a run's events.
    fn list_events(
        &self,
        run_id: &str,
        options: &DynamicWorkflowRunEventPage,
    ) -> Result<DynamicWorkflowRunEventsResult, PortError>;

    /// The runs of a working directory.
    fn list_runs(
        &self,
        query: &DynamicWorkflowRunListQuery,
    ) -> Result<DynamicWorkflowRunListResult, PortError> {
        let _ = query;
        Err(PortError::Unsupported { method: "listRuns" })
    }

    /// The detail of a run, if known.
    fn get_run_detail(&self, run_id: &str) -> Result<Option<DynamicWorkflowRunDetail>, PortError> {
        let _ = run_id;
        Err(PortError::Unsupported {
            method: "getRunDetail",
        })
    }

    /// The script of a run, if known.
    fn get_script(&self, run_id: &str) -> Result<Option<String>, PortError> {
        let _ = run_id;
        Err(PortError::Unsupported {
            method: "getScript",
        })
    }

    /// Resumes an interrupted run.
    fn resume(&self, run_id: &str) -> Result<DynamicWorkflowRunResumeResult, PortError> {
        let _ = run_id;
        Err(PortError::Unsupported { method: "resume" })
    }

    /// The runs of this session, newest first.
    fn list_runs_for_session(
        &self,
        limit: Option<i64>,
    ) -> Result<Vec<DynamicWorkflowRunSessionSummary>, PortError> {
        let _ = limit;
        Err(PortError::Unsupported {
            method: "listRunsForSession",
        })
    }

    /// The progress payloads to replay into this session, without `exclude_run_ids`.
    fn replay_progress_for_session(
        &self,
        exclude_run_ids: &HashSet<String>,
    ) -> Result<Vec<DynamicWorkflowRunProgressPayload>, PortError> {
        let _ = exclude_run_ids;
        Err(PortError::Unsupported {
            method: "replayProgressForSession",
        })
    }

    /// Answers a pending question.
    fn resolve_question(
        &self,
        qid: &str,
        answer: &str,
    ) -> Result<DynamicWorkflowResolveQuestionResult, PortError> {
        let _ = (qid, answer);
        Err(PortError::Unsupported {
            method: "resolveQuestion",
        })
    }

    /// Fills a hole of a run.
    fn fill_hole(
        &self,
        request: &DynamicWorkflowRunFillHoleRequest,
    ) -> Result<FillWorkflowHoleResult, PortError> {
        let _ = request;
        Err(PortError::Unsupported { method: "fillHole" })
    }

    /// The artifacts of a run, if known.
    fn list_artifacts(
        &self,
        run_id: &str,
    ) -> Result<Option<Vec<DynamicWorkflowRunArtifact>>, PortError> {
        let _ = run_id;
        Err(PortError::Unsupported {
            method: "listArtifacts",
        })
    }

    /// A page of an artifact's items.
    fn list_artifact_items(
        &self,
        run_id: &str,
        artifact_id: &str,
        page: &DynamicWorkflowRunArtifactItemPage,
    ) -> Result<DynamicWorkflowRunArtifactItemsResult, PortError> {
        let _ = (run_id, artifact_id, page);
        Err(PortError::Unsupported {
            method: "listArtifactItems",
        })
    }

    /// The bytes of an artifact version, if known.
    fn read_artifact(
        &self,
        run_id: &str,
        artifact_id: &str,
        version: i64,
    ) -> Result<Option<DynamicWorkflowRunArtifactBytes>, PortError> {
        let _ = (run_id, artifact_id, version);
        Err(PortError::Unsupported {
            method: "readArtifact",
        })
    }

    /// The workspace nodes of a run, if known.
    fn list_workspace_nodes(
        &self,
        run_id: &str,
    ) -> Result<Option<Vec<DynamicWorkflowRunWorkspaceNode>>, PortError> {
        let _ = run_id;
        Err(PortError::Unsupported {
            method: "listWorkspaceNodes",
        })
    }

    /// The result of one workspace node, if known.
    fn read_workspace_node_result(
        &self,
        run_id: &str,
        site_id: &str,
        ordinal: i64,
        query: &DynamicWorkflowRunWorkspaceNodeResultQuery,
    ) -> Result<Option<DynamicWorkflowRunWorkspaceNodeResult>, PortError> {
        let _ = (run_id, site_id, ordinal, query);
        Err(PortError::Unsupported {
            method: "readWorkspaceNodeResult",
        })
    }
}

/// A query of `listRuns`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunListQuery {
    /// The working directory.
    pub cwd: String,
    /// The run limit.
    pub limit: i64,
    /// Only these states.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statuses: Option<Vec<DynamicWorkflowRunLifecycleStatus>>,
}

/// Where a run label came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowRunLabelSource {
    /// The run name.
    #[serde(rename = "name")]
    Name,
    /// The script's first line.
    #[serde(rename = "script")]
    Script,
}

/// A run in a listing (`DynamicWorkflowRunSummary`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunSummary {
    /// The run.
    pub run_id: String,
    /// The label.
    pub label: String,
    /// Where the label came from.
    pub label_source: DynamicWorkflowRunLabelSource,
    /// The lifecycle state.
    pub status: DynamicWorkflowRunLifecycleStatus,
    /// Why it stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<DynamicWorkflowRunStopReason>,
    /// The run it revises.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_from: Option<String>,
    /// The amend that replaced it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    /// Whether this session owns it.
    pub owned_by_this_session: bool,
    /// Whether it may have been interrupted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub possibly_interrupted: Option<bool>,
    /// Creation time, epoch ms.
    pub created_at: i64,
    /// Last change, epoch ms.
    pub updated_at: i64,
}

/// A listed run with its spend (`DynamicWorkflowRunListItem extends DynamicWorkflowRunSummary`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunListItem {
    /// The summary fields.
    #[serde(flatten)]
    pub summary: DynamicWorkflowRunSummary,
    /// Tokens spent.
    pub spent_tokens: i64,
}

/// The result of `listRuns`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunListResult {
    /// The runs.
    pub runs: Vec<DynamicWorkflowRunListItem>,
    /// Whether the list was cut at the limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// The usage of a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunUsage {
    /// Tokens spent.
    pub spent_tokens: i64,
    /// Nodes seen.
    pub nodes_observed: i64,
    /// Nodes running.
    pub nodes_running: i64,
    /// Nodes completed.
    pub nodes_completed: i64,
    /// Nodes failed.
    pub nodes_failed: i64,
}

/// An actor of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunActor {
    /// The site.
    pub site_id: String,
    /// The ordinal at the site.
    pub ordinal: i64,
    /// The actor's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// One log line of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunLogEntry {
    /// The journal sequence.
    pub sequence: i64,
    /// The message.
    pub message: String,
    /// When, epoch ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<i64>,
}

/// The structured failure of a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunError {
    /// The error code.
    pub code: String,
    /// The message.
    pub message: String,
    /// The provider stop behind it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_stop: Option<DynamicWorkflowRunProviderStop>,
}

/// What kind of provider failure stopped a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowRunProviderStopKind {
    /// Authentication.
    #[serde(rename = "auth")]
    Auth,
    /// Not configured.
    #[serde(rename = "not_configured")]
    NotConfigured,
    /// The model is unavailable.
    #[serde(rename = "model_unavailable")]
    ModelUnavailable,
    /// The request was invalid.
    #[serde(rename = "invalid_request")]
    InvalidRequest,
    /// Quota.
    #[serde(rename = "quota")]
    Quota,
    /// Anything else.
    #[serde(rename = "other")]
    Other,
}

/// The provider failure that stopped a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunProviderStop {
    /// What kind.
    pub kind: DynamicWorkflowRunProviderStopKind,
    /// Why.
    pub reason: String,
    /// The provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    /// The provider's label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_label: Option<String>,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    /// The provider's error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<String>,
    /// The subagent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent: Option<String>,
    /// The subagent's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_name: Option<String>,
    /// The phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// The raw provider message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_message: Option<String>,
    /// When the quota resets, epoch ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_at: Option<i64>,
}

/// The detail of a run (`DynamicWorkflowRunDetail extends DynamicWorkflowRunSummary`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunDetail {
    /// The summary fields.
    #[serde(flatten)]
    pub summary: DynamicWorkflowRunSummary,
    /// The usage.
    pub usage: DynamicWorkflowRunUsage,
    /// Its own concurrency bound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrency: Option<i64>,
    /// Its subagent model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_model: Option<String>,
    /// The models its script names.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_bindings: Option<JsRecord<String>>,
    /// Its script file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_path: Option<String>,
    /// The actors.
    pub actors: Vec<DynamicWorkflowRunActor>,
    /// The last log lines.
    pub log_tail: Vec<DynamicWorkflowRunLogEntry>,
    /// The phases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<DynamicWorkflowRunPhaseView>>,
    /// The subagents.
    pub subagents: Vec<DynamicWorkflowRunSubagentView>,
    /// The health.
    pub health: DynamicWorkflowRunHealth,
    /// The script's return value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// The structured failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<DynamicWorkflowRunError>,
    /// Questions waiting for an answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_questions: Option<Vec<DynamicWorkflowRunPendingQuestion>>,
    /// The holes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<DynamicWorkflowRunHole>>,
    /// The artifacts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifacts: Option<Vec<DynamicWorkflowRunArtifact>>,
}

/// Why `resume` refused (`DynamicWorkflowRunResumeErrorReason`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DynamicWorkflowRunResumeErrorReason {
    /// No such run.
    #[serde(rename = "not_found")]
    NotFound,
    /// The run cannot be resumed.
    #[serde(rename = "not_resumable")]
    NotResumable,
    /// An amend replaced it.
    #[serde(rename = "superseded")]
    Superseded,
    /// It is running.
    #[serde(rename = "already_running")]
    AlreadyRunning,
    /// Its script is gone.
    #[serde(rename = "script_missing")]
    ScriptMissing,
    /// Its script changed.
    #[serde(rename = "script_mismatch")]
    ScriptMismatch,
    /// Its script does not compile.
    #[serde(rename = "compile_failed")]
    CompileFailed,
}

/// The result of `resume`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "OkWire<DynamicWorkflowRunResumeErrorReason>")]
#[serde(into = "OkWire<DynamicWorkflowRunResumeErrorReason>")]
pub enum DynamicWorkflowRunResumeResult {
    /// `{ ok: true, runId, toolCallId? }`.
    Resumed {
        /// The run.
        run_id: String,
        /// The tool call that started it.
        tool_call_id: Option<String>,
    },
    /// `{ ok: false, reason, message? }`.
    Refused {
        /// Why.
        reason: DynamicWorkflowRunResumeErrorReason,
        /// The message.
        message: Option<String>,
    },
}

/// A run of this session (`DynamicWorkflowRunSessionSummary`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DynamicWorkflowRunSessionSummary {
    /// The run.
    pub run_id: String,
    /// The tool call that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Last change, epoch ms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
    /// The lifecycle state.
    pub status: DynamicWorkflowRunLifecycleStatus,
    /// Why it stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<DynamicWorkflowRunStopReason>,
    /// The run it revises.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_from: Option<String>,
    /// The amend that replaced it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    /// The failure code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_code: Option<String>,
    /// The failure message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_message: Option<String>,
    /// Whether it can be resumed.
    pub resumable: bool,
}

/// The JSON of the `ok`-discriminated results: every field of both branches, optional.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(bound(serialize = "R: Serialize", deserialize = "R: Deserialize<'de>"))]
struct OkWire<R> {
    ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    qid: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    superseded_run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reason: Option<R>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    message: Option<String>,
}

impl<R> OkWire<R> {
    fn new(ok: bool) -> Self {
        OkWire {
            ok,
            run_id: None,
            qid: None,
            superseded_run_id: None,
            tool_call_id: None,
            reason: None,
            message: None,
        }
    }
}

/// The error of a malformed `ok`-discriminated result.
fn missing(field: &str, ok: bool) -> String {
    format!("`{field}` is required when `ok` is {ok}")
}

impl From<DynamicWorkflowRunAmendResult> for OkWire<DynamicWorkflowRunAmendRefusalReason> {
    fn from(result: DynamicWorkflowRunAmendResult) -> Self {
        match result {
            DynamicWorkflowRunAmendResult::Amended {
                run_id,
                superseded_run_id,
            } => OkWire {
                run_id: Some(run_id),
                superseded_run_id,
                ..OkWire::new(true)
            },
            DynamicWorkflowRunAmendResult::Refused { reason } => OkWire {
                reason: Some(reason),
                ..OkWire::new(false)
            },
        }
    }
}

impl TryFrom<OkWire<DynamicWorkflowRunAmendRefusalReason>> for DynamicWorkflowRunAmendResult {
    type Error = String;

    fn try_from(wire: OkWire<DynamicWorkflowRunAmendRefusalReason>) -> Result<Self, String> {
        if wire.ok {
            Ok(DynamicWorkflowRunAmendResult::Amended {
                run_id: wire.run_id.ok_or_else(|| missing("runId", true))?,
                superseded_run_id: wire.superseded_run_id,
            })
        } else {
            Ok(DynamicWorkflowRunAmendResult::Refused {
                reason: wire.reason.ok_or_else(|| missing("reason", false))?,
            })
        }
    }
}

impl From<DynamicWorkflowResolveQuestionResult>
    for OkWire<DynamicWorkflowResolveQuestionRefusalReason>
{
    fn from(result: DynamicWorkflowResolveQuestionResult) -> Self {
        match result {
            DynamicWorkflowResolveQuestionResult::Resolved { qid } => OkWire {
                qid: Some(qid),
                ..OkWire::new(true)
            },
            DynamicWorkflowResolveQuestionResult::Refused { reason, message } => OkWire {
                reason: Some(reason),
                message: Some(message),
                ..OkWire::new(false)
            },
        }
    }
}

impl TryFrom<OkWire<DynamicWorkflowResolveQuestionRefusalReason>>
    for DynamicWorkflowResolveQuestionResult
{
    type Error = String;

    fn try_from(wire: OkWire<DynamicWorkflowResolveQuestionRefusalReason>) -> Result<Self, String> {
        if wire.ok {
            Ok(DynamicWorkflowResolveQuestionResult::Resolved {
                qid: wire.qid.ok_or_else(|| missing("qid", true))?,
            })
        } else {
            Ok(DynamicWorkflowResolveQuestionResult::Refused {
                reason: wire.reason.ok_or_else(|| missing("reason", false))?,
                message: wire.message.ok_or_else(|| missing("message", false))?,
            })
        }
    }
}

impl From<DynamicWorkflowRunResumeResult> for OkWire<DynamicWorkflowRunResumeErrorReason> {
    fn from(result: DynamicWorkflowRunResumeResult) -> Self {
        match result {
            DynamicWorkflowRunResumeResult::Resumed {
                run_id,
                tool_call_id,
            } => OkWire {
                run_id: Some(run_id),
                tool_call_id,
                ..OkWire::new(true)
            },
            DynamicWorkflowRunResumeResult::Refused { reason, message } => OkWire {
                reason: Some(reason),
                message,
                ..OkWire::new(false)
            },
        }
    }
}

impl TryFrom<OkWire<DynamicWorkflowRunResumeErrorReason>> for DynamicWorkflowRunResumeResult {
    type Error = String;

    fn try_from(wire: OkWire<DynamicWorkflowRunResumeErrorReason>) -> Result<Self, String> {
        if wire.ok {
            Ok(DynamicWorkflowRunResumeResult::Resumed {
                run_id: wire.run_id.ok_or_else(|| missing("runId", true))?,
                tool_call_id: wire.tool_call_id,
            })
        } else {
            Ok(DynamicWorkflowRunResumeResult::Refused {
                reason: wire.reason.ok_or_else(|| missing("reason", false))?,
                message: wire.message,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn bound(value: Value) -> (Value, bool) {
        let map = value.as_object().cloned().expect("object payload");
        let bounded = bound_dynamic_workflow_run_event_payload(&map);
        (Value::Object(bounded.payload), bounded.truncated)
    }

    #[test]
    fn small_payload_is_unchanged() {
        let payload = json!({"a": 1, "b": [true, null, "x"], "c": {"d": 2.5}});
        assert_eq!(bound(payload.clone()), (payload, false));
    }

    #[test]
    fn strings_cut_at_2048_units_without_splitting_a_pair() {
        let long = format!("{}\u{1F600}tail", "a".repeat(2047));
        let (bounded, truncated) = bound(json!({ "s": long }));
        assert!(truncated);
        assert_eq!(bounded["s"].as_str().map(str::len), Some(2047));
        let exact = "b".repeat(2048);
        assert_eq!(
            bound(json!({ "s": exact.clone() })),
            (json!({ "s": exact }), false)
        );
    }

    #[test]
    fn arrays_keys_and_depth_are_bounded() {
        let items: Vec<Value> = (0..40).map(Value::from).collect();
        let (bounded, truncated) = bound(json!({ "items": items }));
        assert!(truncated);
        assert_eq!(bounded["items"].as_array().map(Vec::len), Some(32));

        let mut map = Map::new();
        for i in 0..34 {
            map.insert(format!("k{i}"), Value::from(i));
        }
        map.insert("7".to_string(), json!("index"));
        let (bounded, truncated) = bound(Value::Object(map));
        assert!(truncated);
        let keys: Vec<&String> = bounded
            .as_object()
            .map(|m| m.keys().collect())
            .unwrap_or_default();
        assert_eq!(keys.len(), 32);
        assert_eq!(keys[0], "7");
        assert_eq!(keys[31], "k30");

        let deep = json!({"a": {"b": {"c": {"d": {"e": {"f": {"g": 1}}, "list": [[[1]]]}}}}});
        let (bounded, truncated) = bound(deep);
        assert!(truncated);
        assert_eq!(
            bounded,
            json!({"a": {"b": {"c": {"d": {"e": {}, "list": [null]}}}}})
        );
    }

    #[test]
    fn ok_results_read_and_write_the_ts_json() {
        let amended = DynamicWorkflowRunAmendResult::Amended {
            run_id: "r2".to_string(),
            superseded_run_id: Some("r1".to_string()),
        };
        let value = serde_json::to_value(&amended).expect("serialize");
        assert_eq!(
            value,
            json!({"ok": true, "runId": "r2", "supersededRunId": "r1"})
        );
        assert_eq!(
            serde_json::from_value::<DynamicWorkflowRunAmendResult>(value).ok(),
            Some(amended)
        );
        let refused: DynamicWorkflowRunResumeResult =
            serde_json::from_value(json!({"ok": false, "reason": "script_mismatch"}))
                .expect("deserialize");
        assert_eq!(
            refused,
            DynamicWorkflowRunResumeResult::Refused {
                reason: DynamicWorkflowRunResumeErrorReason::ScriptMismatch,
                message: None,
            }
        );
        assert!(
            serde_json::from_value::<DynamicWorkflowResolveQuestionResult>(
                json!({"ok": false, "reason": "unknown_question"})
            )
            .is_err()
        );
    }

    #[test]
    fn cancel_initiator_wire_forms() {
        for (initiator, value) in [
            (DynamicWorkflowRunCancelInitiator::User, json!("user")),
            (DynamicWorkflowRunCancelInitiator::Model, json!("model")),
            (
                DynamicWorkflowRunCancelInitiator::Superseded("r9".to_string()),
                json!({"superseded": "r9"}),
            ),
        ] {
            assert_eq!(serde_json::to_value(&initiator).ok(), Some(value.clone()));
            assert_eq!(
                serde_json::from_value::<DynamicWorkflowRunCancelInitiator>(value).ok(),
                Some(initiator)
            );
        }
        assert!(serde_json::from_value::<DynamicWorkflowRunCancelInitiator>(json!("x")).is_err());
    }
}
