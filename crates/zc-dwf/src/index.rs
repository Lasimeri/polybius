//! Port of `apps/zcode-cli/packages/dynamic-workflow/src/index.ts`: the root barrel of
//! `@zcode/dynamic-workflow`.
//!
//! Differences from the TypeScript:
//! - The package is the dynamic workflow analyzer, compiler, lowering and engine. They stay
//!   JavaScript and run under bun (docs/PORTING.md section 7), so this file does not re-export
//!   them. It holds the journal and run vocabulary that the Rust host needs (the SQLite journal
//!   store of `zc-adapters` implements [`JournalStorePort`] for the engine): the items of
//!   `engine/types.ts`, `engine/journal-read-types.ts`, `engine/ask-observation-types.ts`,
//!   `engine/errors.ts` (`WorkflowErrorJson` and its parts), `engine/run-terminal.ts`
//!   (`ProviderStopDetails`) and `schema/types.ts` (`Violation`) that the journal records and
//!   the journal port name, in the order those files declare them.
//! - `RunEvent` is the engine's discriminated union. The engine produces it and the journal
//!   stores it verbatim (`dwf_event.payload_json`); the host never builds one. It is therefore a
//!   JSON object newtype ([`RunEvent`]) that keeps every key in the producer's order, with a
//!   typed accessor for the `type` discriminator, instead of a Rust enum that would re-order
//!   keys on a round trip.
//! - JSON the TypeScript journal casts without validation (`WorkflowErrorJson`, `AskStats`,
//!   `PersonaSpec`, `WorldReadInput`) decodes here without failing on keys or codes the type
//!   does not name: those keys survive in `extra`, an unknown error code in
//!   [`WorkflowErrorCode::Other`].
//! - The journal port methods throw in TypeScript; here they return
//!   `Result<_, JournalStoreError>` (the JavaScript error class name and message).

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

// ---------------------------------------------------------------------------------------------
// Identity (engine/types.ts)
// ---------------------------------------------------------------------------------------------

/// The identity of one ask instance: site id x per-site execution ordinal. The n-th
/// `ask("ask#3", ...)` call is instance `ask#3@n` (ordinals start at 1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceRef {
    pub site_id: String,
    pub ordinal: i64,
}

/// Actor identity: creating site x ordinal (same shape as [`InstanceRef`], but it names an
/// actor, not an ask).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActorRef {
    pub site_id: String,
    pub ordinal: i64,
}

/// The opaque actor handle given to the script. The engine maps it back to an [`ActorRef`]; its
/// format is invisible to the script but stable and parseable.
pub type ActorId = String;

/// Renders an instance or actor reference as the stable string `site@ordinal`, used in logs and
/// handles.
pub fn ref_to_string(site_id: &str, ordinal: i64) -> String {
    format!("{site_id}@{ordinal}")
}

// ---------------------------------------------------------------------------------------------
// Persona (engine/types.ts)
// ---------------------------------------------------------------------------------------------

/// The frozen actor persona handed to the driver's `createActorSession`.
///
/// The persona carries identity only (name and system prompt). Model and tool tiers are gone:
/// subagents run on the parent session's current model with the full working tool set minus the
/// interactive tools that would hang or overreach. Whether `submit_result` is registered is
/// decided by the driver from the site graph, not here.
///
/// A persona may name a concrete model (`model`): the name the script wrote, resolved against
/// the host's model catalogue at launch (the `modelBindings` of `run-launched`). The engine only
/// records the name and never interprets it; it is not part of the cache identity.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonaSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
    /// The model name the script wrote (lowering erased a `ModelRef` to its name); absent = the
    /// run's subagent model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Keys the type does not name (the journal decodes `persona_json` without validation).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

// ---------------------------------------------------------------------------------------------
// Validation (schema/types.ts)
// ---------------------------------------------------------------------------------------------

/// One validation violation, readable by the model in a repair `tool_result`: JSON path,
/// expectation, actual value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Violation {
    /// The JSON path of the violation, such as `$`, `$.foo`, `$.items[0]`.
    pub path: String,
    /// A short description of the expected shape or value.
    pub expected: String,
    /// A short description of the value actually found.
    pub got: String,
}

// ---------------------------------------------------------------------------------------------
// Caps (engine/types.ts)
// ---------------------------------------------------------------------------------------------

/// The run-level capacity bound, fixed at submit and stored in `dwf_run`. Only the concurrency
/// bound remains (token budgets and node caps were removed; cancellation is the control plane).
///
/// The value can change more than once while the run lives: an amendment that only changes
/// `max_concurrency` applies to the live run. The engine therefore replaces its caps as a whole
/// instead of mutating a field: the copies already recorded in `run-started` /
/// `run-caps-changed` events must stay as they were recorded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Caps {
    pub max_concurrency: i64,
}

// ---------------------------------------------------------------------------------------------
// Terminal details (engine/run-terminal.ts)
// ---------------------------------------------------------------------------------------------

/// The policy-table key of a `ProviderStop`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProviderStopKind {
    #[serde(rename = "auth")]
    Auth,
    #[serde(rename = "not_configured")]
    NotConfigured,
    #[serde(rename = "model_unavailable")]
    ModelUnavailable,
    #[serde(rename = "invalid_request")]
    InvalidRequest,
    #[serde(rename = "quota")]
    Quota,
    #[serde(rename = "other")]
    Other,
}

/// The structured details of a `ProviderStop`: notifications and GetWorkflowRun pick their text
/// from them and never parse the message. `reason` is a contracts `ModelFailureReason` value
/// (`auth_failed`, `invalid_request`, `rate_limited`, ...), a string because the pure package does
/// not import contracts; `kind` is the policy-table key (auth / not configured / model
/// unavailable / invalid request / quota / fallback) and is what the text table reads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderStopDetails {
    pub kind: ProviderStopKind,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_code: Option<String>,
    /// The subagent that triggered the stop (`refToString(instance)`) and its name / birth phase
    /// (when known).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// The provider's original text, verbatim (bounded, truncated by the driver).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_message: Option<String>,
    /// Quota kinds: the reset time the provider gave (epoch ms), present only when parseable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reset_at: Option<i64>,
}

// ---------------------------------------------------------------------------------------------
// Errors (engine/errors.ts)
// ---------------------------------------------------------------------------------------------

/// Stable error codes. Node level (rejects one ask's promise): `ValidationFailed`,
/// `ResultNotSubmitted`, `DriverError`, `Cancelled`, `ContextLimit`, `WorldReadCapExceeded`.
/// Run level (fails the whole run): `InputHashMismatch`, `UnknownActor`, `MissingAskSpec`,
/// `DuplicateActorName`, `ReportCapExceeded`. Construction time: `ScriptHashMismatch`. Host level
/// (never produced by the engine): `Interrupted` (the owning process died before settlement),
/// `ProviderStop` (a deterministic model-side error stopped the run). The `Artifact*` codes
/// belong to user-facing artifacts. Flow decisions always use these codes, never error text.
///
/// [`WorkflowErrorCode::Other`] keeps a code this list does not know (journal rows are decoded
/// without validation).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkflowErrorCode {
    ValidationFailed,
    ResultNotSubmitted,
    DriverError,
    WorldReadCapExceeded,
    Cancelled,
    ContextLimit,
    ReportCapExceeded,
    InputHashMismatch,
    UnknownActor,
    MissingAskSpec,
    DuplicateActorName,
    ScriptHashMismatch,
    Interrupted,
    ProviderStop,
    ArtifactSourceMissing,
    ArtifactPathOutsideWorkspace,
    ArtifactTooLarge,
    ArtifactStoreUnavailable,
    ArtifactVersionCapExceeded,
    ArtifactKindMismatch,
    ArtifactCapExceeded,
    ArtifactSpecInvalid,
    ArtifactRedeclared,
    ArtifactUndeclared,
    ArtifactPrimaryConflict,
    /// A code outside the known list, kept verbatim.
    Other(String),
}

const WORKFLOW_ERROR_CODES: [(&str, WorkflowErrorCode); 25] = [
    ("ValidationFailed", WorkflowErrorCode::ValidationFailed),
    ("ResultNotSubmitted", WorkflowErrorCode::ResultNotSubmitted),
    ("DriverError", WorkflowErrorCode::DriverError),
    (
        "WorldReadCapExceeded",
        WorkflowErrorCode::WorldReadCapExceeded,
    ),
    ("Cancelled", WorkflowErrorCode::Cancelled),
    ("ContextLimit", WorkflowErrorCode::ContextLimit),
    ("ReportCapExceeded", WorkflowErrorCode::ReportCapExceeded),
    ("InputHashMismatch", WorkflowErrorCode::InputHashMismatch),
    ("UnknownActor", WorkflowErrorCode::UnknownActor),
    ("MissingAskSpec", WorkflowErrorCode::MissingAskSpec),
    ("DuplicateActorName", WorkflowErrorCode::DuplicateActorName),
    ("ScriptHashMismatch", WorkflowErrorCode::ScriptHashMismatch),
    ("Interrupted", WorkflowErrorCode::Interrupted),
    ("ProviderStop", WorkflowErrorCode::ProviderStop),
    (
        "ArtifactSourceMissing",
        WorkflowErrorCode::ArtifactSourceMissing,
    ),
    (
        "ArtifactPathOutsideWorkspace",
        WorkflowErrorCode::ArtifactPathOutsideWorkspace,
    ),
    ("ArtifactTooLarge", WorkflowErrorCode::ArtifactTooLarge),
    (
        "ArtifactStoreUnavailable",
        WorkflowErrorCode::ArtifactStoreUnavailable,
    ),
    (
        "ArtifactVersionCapExceeded",
        WorkflowErrorCode::ArtifactVersionCapExceeded,
    ),
    (
        "ArtifactKindMismatch",
        WorkflowErrorCode::ArtifactKindMismatch,
    ),
    (
        "ArtifactCapExceeded",
        WorkflowErrorCode::ArtifactCapExceeded,
    ),
    (
        "ArtifactSpecInvalid",
        WorkflowErrorCode::ArtifactSpecInvalid,
    ),
    ("ArtifactRedeclared", WorkflowErrorCode::ArtifactRedeclared),
    ("ArtifactUndeclared", WorkflowErrorCode::ArtifactUndeclared),
    (
        "ArtifactPrimaryConflict",
        WorkflowErrorCode::ArtifactPrimaryConflict,
    ),
];

impl WorkflowErrorCode {
    /// The code as written in JSON.
    pub fn as_str(&self) -> &str {
        if let WorkflowErrorCode::Other(code) = self {
            return code;
        }
        WORKFLOW_ERROR_CODES
            .iter()
            .find(|(_, code)| code == self)
            .map(|(name, _)| *name)
            .expect("every known WorkflowErrorCode variant has a row in WORKFLOW_ERROR_CODES")
    }

    /// Parses a code; unknown text becomes [`WorkflowErrorCode::Other`].
    pub fn parse(text: &str) -> WorkflowErrorCode {
        WORKFLOW_ERROR_CODES
            .iter()
            .find(|(name, _)| *name == text)
            .map(|(_, code)| code.clone())
            .unwrap_or_else(|| WorkflowErrorCode::Other(text.to_string()))
    }
}

impl Serialize for WorkflowErrorCode {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for WorkflowErrorCode {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(WorkflowErrorCode::parse(&text))
    }
}

/// A structured value comparison (which side changed). The recorded value is `expected`, the
/// value passed this time is `got`. Whoever investigates a refused resume needs these two values
/// rather than a regex over the message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowErrorMismatch {
    pub expected: String,
    pub got: String,
}

/// The serializable form of an error, written to the journal (`dwf_node.error_json` /
/// `dwf_run.failure_json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowErrorJson {
    pub code: WorkflowErrorCode,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub violations: Option<Vec<Violation>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub final_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mismatch: Option<WorkflowErrorMismatch>,
    /// Present only when `code === "ProviderStop"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_stop: Option<ProviderStopDetails>,
    /// Keys the type does not name (journal rows are decoded without validation).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl WorkflowErrorJson {
    /// An error with only a code and a message (`{ code, message }`).
    pub fn new(code: WorkflowErrorCode, message: impl Into<String>) -> WorkflowErrorJson {
        WorkflowErrorJson {
            code,
            message: message.into(),
            violations: None,
            final_text: None,
            mismatch: None,
            provider_stop: None,
            extra: Map::new(),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Ask observations (engine/ask-observation-types.ts)
// ---------------------------------------------------------------------------------------------

/// The usage statistics the driver reports after each completed ask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskStats {
    pub tokens: i64,
    pub tool_calls: i64,
    pub turns: i64,
    /// How many of the calls looked at or touched the outside world: reading files, running
    /// commands, network access. Protocol tools that only hand a result or a question back to
    /// the engine (`submit_result`, `escalate`) do not count, so a typed ask that only answers
    /// has 0 here: such an ask is pure and can still settle from the cache after the import
    /// cache closed. Old journal rows lack the key and count as "touched" (conservative).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub world_tool_calls: Option<i64>,
    /// Keys the type does not name (journal rows are decoded without validation).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The character limit of `instructionsHead` on `node-queued` (240).
pub const INSTRUCTIONS_HEAD_MAX_CHARS: usize = 240;

/// The character limit of `lastTool.name` on `node-progress` (64): a tool name, not a
/// description.
pub const LAST_TOOL_NAME_MAX_CHARS: usize = 64;

/// The character limit of `lastTool.target` on `node-progress` (120): a hint for people (a file
/// path, a command head), not the input itself.
pub const LAST_TOOL_TARGET_MAX_CHARS: usize = 120;

/// The most recently observed tool call (`lastTool` of [`AskProgress`]). `target` is a hint, not
/// the input: file tools give the path, Bash the command head; absent when unknown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskLastTool {
    /// Tool name, at most [`LAST_TOOL_NAME_MAX_CHARS`].
    pub name: String,
    /// Short target, at most [`LAST_TOOL_TARGET_MAX_CHARS`]; absent when it cannot be told (no
    /// synthesized placeholder).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

/// The progress of an ask at the moment a turn resolves; the other half of the same driver report
/// as [`AskStats`] (stats are the bill, progress says "still moving").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskProgress {
    /// Turns resolved within this ask, from 1 (nudge rounds count; repair rounds do not, they do
    /// not end a turn).
    pub turn: i64,
    /// Tool calls accumulated within this ask, the same counter as `AskStats.toolCalls`.
    pub tool_calls: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_tool: Option<AskLastTool>,
}

// ---------------------------------------------------------------------------------------------
// Run events (engine/types.ts, Boundary C)
// ---------------------------------------------------------------------------------------------

/// Node kind: ask, world-read, world-run, report or artifact (all but ask have no actor and no
/// actorSeq). `world-run` is the journaled command execution of `world.run`, kept apart from
/// world-read so the audit surface is honest. `report` has a journal row but is a node in neither
/// graph (it carries progress, not order). `artifact` is one publication or declaration of a
/// user-facing artifact, likewise a row without a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NodeKind {
    #[serde(rename = "ask")]
    Ask,
    #[serde(rename = "world-read")]
    WorldRead,
    #[serde(rename = "world-run")]
    WorldRun,
    #[serde(rename = "report")]
    Report,
    #[serde(rename = "artifact")]
    Artifact,
}

impl NodeKind {
    /// The kind as written in JSON and in `dwf_node.kind`.
    pub fn as_str(self) -> &'static str {
        match self {
            NodeKind::Ask => "ask",
            NodeKind::WorldRead => "world-read",
            NodeKind::WorldRun => "world-run",
            NodeKind::Report => "report",
            NodeKind::Artifact => "artifact",
        }
    }

    /// Parses the column text; `None` for text outside the vocabulary.
    pub fn parse(text: &str) -> Option<NodeKind> {
        NODE_KINDS
            .iter()
            .copied()
            .find(|kind| kind.as_str() == text)
    }
}

/// The bounded input of a world-read / world-run node (`dwf_node.input_json`). `args` keeps the
/// positional arguments as they were, but when the serialization exceeds
/// [`WORLD_READ_INPUT_MAX_BYTES`] each argument is cut to a string preview and `truncated` is set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldReadInput {
    pub op: String,
    pub args: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// Keys the type does not name (journal rows are decoded without validation).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The byte limit of a serialized [`WorldReadInput`] (4 KB).
pub const WORLD_READ_INPUT_MAX_BYTES: usize = 4096;

/// The semantic result of a node settlement. A replay hit is told apart by the `cached` flag on
/// the event, not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeOutcome {
    #[serde(rename = "ok")]
    Ok,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "cancelled")]
    Cancelled,
}

/// Run lifecycle state. Three terminal states: `completed` (the script returned), `errored` (the
/// script's fault: it threw or broke an engine contract; not resumable, only a `resume_from`
/// amendment), `stopped` (the run was stopped, see [`RunStopReason`]; always resumable).
///
/// The physical column `dwf_run.status` keeps the old five values (`failed` / `cancelled`) and is
/// not migrated: this is the logical vocabulary, mapped only in the SQLite repository codecs
/// (adapters `dwf-journal-codecs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RunStatus {
    #[serde(rename = "pending")]
    Pending,
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "errored")]
    Errored,
    #[serde(rename = "stopped")]
    Stopped,
}

impl RunStatus {
    /// The status as written in JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            RunStatus::Pending => "pending",
            RunStatus::Running => "running",
            RunStatus::Completed => "completed",
            RunStatus::Errored => "errored",
            RunStatus::Stopped => "stopped",
        }
    }
}

/// Why a run stopped: `user` (cancelled by the user), `model` (the main agent's TaskStop),
/// `provider` (a deterministic model-side error, see `ProviderStop`), `interrupted` (the owning
/// process died, the sandbox crashed / timed out / broke the protocol: host side, a rerun will
/// likely work), `superseded` (stopped and replaced by an AmendWorkflow, the successor id is in
/// `supersededBy`; not resumable, the successor lives).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RunStopReason {
    #[serde(rename = "user")]
    User,
    #[serde(rename = "model")]
    Model,
    #[serde(rename = "provider")]
    Provider,
    #[serde(rename = "interrupted")]
    Interrupted,
    #[serde(rename = "superseded")]
    Superseded,
}

impl RunStopReason {
    /// The reason as written in JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            RunStopReason::User => "user",
            RunStopReason::Model => "model",
            RunStopReason::Provider => "provider",
            RunStopReason::Interrupted => "interrupted",
            RunStopReason::Superseded => "superseded",
        }
    }

    /// Parses the reason text; `None` outside the vocabulary.
    pub fn parse(text: &str) -> Option<RunStopReason> {
        [
            RunStopReason::User,
            RunStopReason::Model,
            RunStopReason::Provider,
            RunStopReason::Interrupted,
            RunStopReason::Superseded,
        ]
        .into_iter()
        .find(|reason| reason.as_str() == text)
    }
}

/// The run event vocabulary (Boundary C): every observable state transition emits one event
/// (`run-started`, `run-launched`, `actor-created`, `node-queued`, `node-dispatched`,
/// `node-repairing`, `node-nudged`, `node-waiting`, `node-executing`, `concurrency-changed`,
/// `run-caps-changed`, `node-settled`, `node-progress`, `usage-updated`, `log`,
/// `import-cache-closed`, `phase-entered`, `hole-reached`, `hole-filled`, `report`,
/// `artifact-published`, `artifact-failed`, `compaction`, `escalation-raised`,
/// `escalation-resolved`, `run-stalled`, `run-settled`).
///
/// The JavaScript engine produces these and the journal stores them verbatim; this newtype keeps
/// the object with its keys in the producer's order (see the file header).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RunEvent(pub Map<String, Value>);

impl RunEvent {
    /// The `type` discriminator (`None` only for a malformed object).
    pub fn type_(&self) -> Option<&str> {
        self.0.get("type").and_then(Value::as_str)
    }

    /// The event as a JSON value.
    pub fn to_value(&self) -> Value {
        Value::Object(self.0.clone())
    }

    /// Wraps a JSON value; an error when it is not an object.
    pub fn from_value(value: Value) -> Result<RunEvent, serde_json::Error> {
        match value {
            Value::Object(map) => Ok(RunEvent(map)),
            other => Err(serde_json::Error::custom(format!(
                "a run event must be a JSON object, got {}",
                zc_json::value::type_name(&other)
            ))),
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Journal store port and records (engine/types.ts)
// ---------------------------------------------------------------------------------------------

/// A `dwf_run` record (the core depends only on caps/status/failure; the rest is host metadata).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRecord {
    pub run_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// The run name a person gave (`CreateWorkflow`'s optional `input.name`). Display metadata
    /// only; absent = unnamed (the read side falls back to the script's first line).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The id of the CreateWorkflow tool call that started this run. Host metadata, the only
    /// correlation anchor that survives a restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_hash: Option<String>,
    /// The run's arguments (a saved workflow's declared parameters, validated with defaults
    /// filled in). Part of the run identity like `scriptText`: resume replays the stored
    /// arguments and never accepts new ones. Absent (an old row's NULL) reads as `{}`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
    /// The amend-resume lineage pointer: the predecessor run this run amends. Absent = not an
    /// amendment (most runs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resumed_from: Option<String>,
    pub caps: Caps,
    /// Accumulated token usage (an observation, not a control).
    pub spent_tokens: i64,
    pub status: RunStatus,
    /// Present when `status === "stopped"` (an old row decodes as `user`, see the repository
    /// codecs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<RunStopReason>,
    /// Present when `stopReason === "superseded"`: the successor run that replaced this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<WorkflowErrorJson>,
    /// The script's top-level return value; present only for completed runs. `Some(Value::Null)`
    /// is a legitimate `null` result.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "present_value"
    )]
    pub result: Option<Value>,
}

/// A `dwf_actor` record, unique (runId, siteId, ordinal).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActorRecord {
    pub run_id: String,
    pub site_id: String,
    pub ordinal: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persona: Option<PersonaSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The model the actor actually runs on (`providerId/modelId`), written by the driver. Not in
    /// `persona`: the persona is the engine's frozen identity, the model is a host fact. Stored so
    /// the run's cost is auditable and a resume re-attaches to the same model. Like `sessionId` a
    /// driver-owned field: the engine only carries an existing value along.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_model: Option<String>,
}

/// The stored state of a node. A node is stored as `running` at admission (with actorSeq and
/// inputHash) and updated to completed/failed at settlement, so a node that crashed mid-run
/// leaves a `running` record that resume re-dispatches live. Report nodes are the one exception:
/// written once, already `completed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NodeRecordStatus {
    #[serde(rename = "running")]
    Running,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "failed")]
    Failed,
}

impl NodeRecordStatus {
    /// The status as written in JSON and in `dwf_node.status`.
    pub fn as_str(self) -> &'static str {
        match self {
            NodeRecordStatus::Running => "running",
            NodeRecordStatus::Completed => "completed",
            NodeRecordStatus::Failed => "failed",
        }
    }

    /// Parses the column text; `None` outside the vocabulary.
    pub fn parse(text: &str) -> Option<NodeRecordStatus> {
        [
            NodeRecordStatus::Running,
            NodeRecordStatus::Completed,
            NodeRecordStatus::Failed,
        ]
        .into_iter()
        .find(|status| status.as_str() == text)
    }
}

/// A `dwf_node` record. Unique (runId, siteId, ordinal); asks are also unique (runId,
/// actorSiteId, actorOrdinal, actorSeq). World-read and report rows have no actor fields; a
/// report row is written once, always `completed`, `result` is the reported item and `inputHash`
/// covers it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeRecord {
    pub run_id: String,
    pub site_id: String,
    pub ordinal: i64,
    pub kind: NodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_site_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_ordinal: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_seq: Option<i64>,
    pub input_hash: String,
    pub status: NodeRecordStatus,
    /// `Some(Value::Null)` is a legitimate `null` result.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "present_value"
    )]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<WorkflowErrorJson>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stats: Option<AskStats>,
    /// The id of a user-facing artifact (`dwf_node.artifact_id`): on `kind: "artifact"` rows (the
    /// artifact it published or declared) and on tagged `kind: "report"` rows (the preset the
    /// item fed). Absent elsewhere.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact_id: Option<String>,
    /// World-read / world-run nodes only: the op and arguments actually executed, bounded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<WorldReadInput>,
    /// Ask nodes only: the length of the actor session's message log after the ask's whole
    /// exchange (a count offset, not a message id range; invariant under prefix copies).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_boundary: Option<i64>,
}

/// A stored event; `sequence` is assigned monotonically by `appendEvent`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredEvent {
    pub sequence: i64,
    pub event: RunEvent,
    /// When the store appended the event (epoch ms): the only clock of the event log. Optional
    /// in the type so test doubles compile; both real implementations always fill it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_created: Option<i64>,
}

/// The stored content that comes with a run settlement, written in one statement. An absent key
/// means "leave that column alone".
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSettlementRecord {
    /// Written together with `status === "stopped"`; absent for other statuses.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<RunStopReason>,
    /// Written in the same statement as `stopReason === "superseded"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<WorkflowErrorJson>,
    /// `Some(Value::Null)` is a legitimate `null` result.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "present_value"
    )]
    pub result: Option<Value>,
}

/// The error of a journal store method (the TypeScript methods throw).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalStoreError {
    /// The JavaScript error class name (`Error`, `SessionStoreError`, ...).
    pub name: String,
    /// The error message.
    pub message: String,
}

impl std::fmt::Display for JournalStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for JournalStoreError {}

/// The journal store port: repository-style synchronous methods, no SQL leaks. The in-memory
/// implementation (JavaScript) and the SQLite implementation share it.
pub trait JournalStorePort: Send + Sync {
    fn create_run(&self, record: &RunRecord) -> Result<(), JournalStoreError>;
    fn get_run(&self, run_id: &str) -> Result<Option<RunRecord>, JournalStoreError>;
    fn update_run_status(
        &self,
        run_id: &str,
        status: RunStatus,
        settlement: Option<&RunSettlementRecord>,
    ) -> Result<(), JournalStoreError>;
    /// Persists the accumulated token usage alone (a frequent small write outside settlement).
    /// An unknown runId must fail; never touches status / failure.
    fn update_run_usage(&self, run_id: &str, spent_tokens: i64) -> Result<(), JournalStoreError>;
    /// Persists this run's concurrency bound alone (`dwf_run.caps_max_concurrency`). An unknown
    /// runId must fail; touches only that column.
    fn update_run_caps(&self, run_id: &str, caps: Caps) -> Result<(), JournalStoreError>;
    /// Writes the effective script back to the run row (`script_text` / `script_hash` in one
    /// statement). An unknown runId must fail; nothing else on the row is touched.
    fn update_run_script(
        &self,
        run_id: &str,
        script_text: &str,
        script_hash: &str,
    ) -> Result<(), JournalStoreError>;

    fn put_actor(&self, record: &ActorRecord) -> Result<(), JournalStoreError>;
    fn get_actor(
        &self,
        run_id: &str,
        site_id: &str,
        ordinal: i64,
    ) -> Result<Option<ActorRecord>, JournalStoreError>;
    fn list_actors(
        &self,
        run_id: &str,
        opts: &ListActorsOptions,
    ) -> Result<Vec<ActorRecord>, JournalStoreError>;

    fn put_node(&self, record: &NodeRecord) -> Result<(), JournalStoreError>;
    fn get_node(
        &self,
        run_id: &str,
        site_id: &str,
        ordinal: i64,
        opts: Option<&GetNodeOptions>,
    ) -> Result<Option<NodeRecord>, JournalStoreError>;
    /// A read says what it wants; a whole-table read writes `"all"`.
    fn list_nodes(
        &self,
        run_id: &str,
        opts: &ListNodesOptions,
    ) -> Result<Vec<NodeRecord>, JournalStoreError>;
    /// `count(*)`: readers that only need the row count do not read rows.
    fn count_nodes(&self, run_id: &str, kind: NodeKind) -> Result<i64, JournalStoreError>;
    /// The sum of the UTF-8 byte lengths of the kind's serialized `result`s (rows without a
    /// result count 0).
    fn sum_result_bytes(&self, run_id: &str, kind: NodeKind) -> Result<i64, JournalStoreError>;

    fn append_event(
        &self,
        run_id: &str,
        event: &RunEvent,
    ) -> Result<StoredEvent, JournalStoreError>;
    /// Lists events by ascending sequence. Type filters, cursor, limit and report item
    /// stripping happen in the store. Unknown runIds and cursors past the end give an empty list.
    fn list_events(
        &self,
        run_id: &str,
        opts: &ListEventsOptions,
    ) -> Result<Vec<StoredEvent>, JournalStoreError>;
}

// ---------------------------------------------------------------------------------------------
// Journal read options (engine/journal-read-types.ts)
// ---------------------------------------------------------------------------------------------

/// An event type word (the `dwf_event.type` column).
pub type RunEventType = String;

/// Every node kind, in declaration order.
pub const NODE_KINDS: [NodeKind; 5] = [
    NodeKind::Ask,
    NodeKind::WorldRead,
    NodeKind::WorldRun,
    NodeKind::Report,
    NodeKind::Artifact,
];

/// Every kind except `report`: readers of "what this run did" that do not touch report items.
pub const NON_REPORT_NODE_KINDS: [NodeKind; 4] = [
    NodeKind::Ask,
    NodeKind::WorldRead,
    NodeKind::WorldRun,
    NodeKind::Artifact,
];

/// `readonly T[] | "all"`: a filter that is either everything or the listed values (an empty
/// list selects nothing).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListFilter<T> {
    /// `"all"`: no filtering.
    All,
    /// Only these values (`in (...)`).
    Only(Vec<T>),
}

impl<T: Serialize> Serialize for ListFilter<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            ListFilter::All => serializer.serialize_str("all"),
            ListFilter::Only(values) => values.serialize(serializer),
        }
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for ListFilter<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire<T> {
            Word(String),
            List(Vec<T>),
        }
        match Wire::<T>::deserialize(deserializer)? {
            Wire::Word(word) if word == "all" => Ok(ListFilter::All),
            Wire::Word(word) => Err(D::Error::custom(format!("expected \"all\", got {word:?}"))),
            Wire::List(values) => Ok(ListFilter::Only(values)),
        }
    }
}

/// A node list read. Rows ascend by `id` (insertion order); `limit` applies after filtering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListNodesOptions {
    /// Only rows of these kinds (`kind in (...)`); `All` = no filter. An empty list gives an
    /// empty result.
    pub kinds: ListFilter<NodeKind>,
    /// false = do not read `result_json`; `result` is absent on the returned rows.
    pub with_result: bool,
    /// At most this many rows; unbounded when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
    /// The result byte bound: rows are taken in order and the read ends when one more row would
    /// push the sum of the taken rows' serialized `result` bytes over it; the first row is always
    /// taken. Meaningful only with `withResult: true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_result_bytes: Option<i64>,
}

/// A single node read. Reads the whole row by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetNodeOptions {
    /// false = do not read `result_json`; `result` is absent on the returned row.
    pub with_result: bool,
}

/// An actor list read. Rows ascend by `id` (insertion order).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListActorsOptions {
    /// Only rows with this name (`name = ?`); no filter when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// false = do not read `persona_json`; `persona` is absent on the returned rows.
    pub with_persona: bool,
}

/// How far `report` events keep their `item`: `"all"` or `{limit: N}` (every `report` event after
/// the run's N-th, by sequence, comes back without `item`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportItems {
    /// `"all"`: no stripping.
    All,
    /// `{ limit: N }`.
    Limit(i64),
}

impl Serialize for ReportItems {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            ReportItems::All => serializer.serialize_str("all"),
            ReportItems::Limit(limit) => {
                let mut map = Map::new();
                map.insert("limit".to_string(), Value::from(*limit));
                Value::Object(map).serialize(serializer)
            }
        }
    }
}

impl<'de> Deserialize<'de> for ReportItems {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Wire {
            Word(String),
            Limit { limit: i64 },
        }
        match Wire::deserialize(deserializer)? {
            Wire::Word(word) if word == "all" => Ok(ReportItems::All),
            Wire::Word(word) => Err(D::Error::custom(format!("expected \"all\", got {word:?}"))),
            Wire::Limit { limit } => Ok(ReportItems::Limit(limit)),
        }
    }
}

/// An event list read (cursor = journal sequence). Events ascend by sequence; the `types` filter
/// applies before the cursor and `limit`, so paging runs over the filtered sequence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListEventsOptions {
    /// Only events of these types (`type in (...)`); `All` = no filter. An empty list gives an
    /// empty result.
    pub types: ListFilter<RunEventType>,
    /// How far `report` events keep their `item`. With `Limit(N)` every `report` event after the
    /// run's N-th (by sequence) comes back without `item`; instance, `artifactId`, birth phase
    /// fields and time stay. The stripping happens in the store (SQLite `json_remove`). The rank
    /// counts all report events of the run, independent of `types`, cursor and `limit`.
    pub report_items: ReportItems,
    /// Only events whose sequence is strictly greater (the last sequence already read, not an
    /// offset).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_sequence: Option<i64>,
    /// At most this many events per page; unbounded when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

/// The whole event log with report items kept: only for readers that really replay every event
/// byte for byte (and tests).
pub const ALL_EVENTS: ListEventsOptions = ListEventsOptions {
    types: ListFilter::All,
    report_items: ReportItems::All,
    after_sequence: None,
    limit: None,
};

// ---------------------------------------------------------------------------------------------
// Policy constants (engine/types.ts)
// ---------------------------------------------------------------------------------------------

/// The most repairs (refusal retries) within one node: 3.
pub const REPAIR_ATTEMPTS: i64 = 3;

/// The most nudges when a turn ends without a submission: 1.
pub const NUDGE_ATTEMPTS: i64 = 1;

/// Serde for `result?: unknown`: `None` is an absent key, `Some(Value::Null)` a present `null`.
mod present_value {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use serde_json::Value;

    pub fn serialize<S: Serializer>(
        value: &Option<Value>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        match value {
            Some(value) => value.serialize(serializer),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Value>, D::Error> {
        Value::deserialize(deserializer).map(Some)
    }
}

// ---------------------------------------------------------------------------------------------
// The analyzer's host surface (analysis/analyze.ts, analysis/actor-models.ts,
// analysis/artifacts.ts, compiler/compile.ts; ruling R-T14-1)
// ---------------------------------------------------------------------------------------------
//
// `analyzeWorkflowScript` stays JavaScript under an external child. The Rust side keeps the
// original's call shape (a plain function of the script text) through a process-wide slot that
// the program owning the child fills once. The one deviation the process boundary forces: the
// original function cannot fail, this one answers `Err(WorkflowHostUnavailable)` when no
// analyzer is installed. Keys are declared in the order the analyzer emits them (its JSON
// carries its keys sorted).

/// `compiler/compile.ts` `CompileDiagnostic`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompileDiagnostic {
    pub code: i64,
    pub column: i64,
    pub line: i64,
    pub message: String,
}

/// `analysis/artifacts.ts` `DeclaredArtifact`. `kind` is an `ArtifactOp` (`file`, `markdown`,
/// `chart`, `table`, `metrics`, `board`), kept as the analyzer's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeclaredArtifact {
    pub id: String,
    pub kind: String,
}

/// `analysis/actor-models.ts` `MODEL_UNRESOLVED_CODE`: a model name of the script that the
/// host's model catalog cannot resolve (reported by the launch tools, not by the analyzer).
pub const MODEL_UNRESOLVED_CODE: i64 = 9011;

/// `analysis/actor-models.ts` `ModelReference`: one model name the script can hand a subagent,
/// verbatim as written, and one place it occurs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelReference {
    pub column: i64,
    pub line: i64,
    pub name: String,
}

/// `analysis/analyze.ts` `AnalyzeResult`. `ok` means submittable. The core and the four
/// projected graphs are present whenever the script was analyzable; no Rust handler reads into
/// them field by field through this type, so each stays the analyzer's JSON value with its key
/// order (the handlers that bound the graphs read those values).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzeResult {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub causality: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub core: Option<Value>,
    pub declared_artifacts: Vec<DeclaredArtifact>,
    pub diagnostics: Vec<CompileDiagnostic>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handoff: Option<Value>,
    pub model_references: Vec<ModelReference>,
    pub ok: bool,
}

impl AnalyzeResult {
    /// `result.causality` decoded; `None` when absent or not a causality graph.
    pub fn causality_graph(&self) -> Option<CausalityGraph> {
        self.causality
            .clone()
            .and_then(|value| serde_json::from_value(value).ok())
    }

    /// `result.flow` decoded; `None` when absent or not a control-flow graph.
    pub fn control_flow_graph(&self) -> Option<ControlFlowGraph> {
        self.flow
            .clone()
            .and_then(|value| serde_json::from_value(value).ok())
    }

    /// `result.handoff` decoded; `None` when absent or not a hand-off graph.
    pub fn handoff_graph(&self) -> Option<HandoffGraph> {
        self.handoff
            .clone()
            .and_then(|value| serde_json::from_value(value).ok())
    }
}

// The analyzer's graph vocabulary (dynamic-workflow analysis/causality-graph-types.ts,
// flow-graph.ts, handoff-graph.ts, types.ts, compiler/compile.ts). Field order is the order the
// analyzer emits (measured by lanes/t14/analyze_probe.ts: required keys sorted, optional keys
// after them in construction order); enum-like string unions stay `String`.

/// `ScriptLoc` / `SiteLoc`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScriptLoc {
    pub column: i64,
    pub line: i64,
}

/// `NamePattern`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct NamePattern {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<String>,
}

/// Causality `Step`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CausalityStep {
    pub certainty: String,
    pub id: String,
    pub kind: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_pattern: Option<NamePattern>,
    pub lane: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lanes: Option<Vec<String>>,
    pub loc: ScriptLoc,
    pub region: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
}

/// Causality `Region`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CausalityRegion {
    pub id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loc: Option<ScriptLoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Causality `OrderEdge`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OrderEdge {
    pub certainty: String,
    pub from: String,
    pub kind: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exact: Option<bool>,
}

/// Causality `Lane`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CausalityLane {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loc: Option<ScriptLoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_pattern: Option<NamePattern>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub families: Option<Vec<String>>,
}

/// Causality `Phase`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CausalityPhase {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loc: Option<ScriptLoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
}

/// Causality `sink`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CausalitySink {
    pub fed_by: Vec<String>,
}

/// `CausalityGraph`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CausalityGraph {
    pub edges: Vec<OrderEdge>,
    pub lanes: Vec<CausalityLane>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_edges: Option<Vec<OrderEdge>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<CausalityPhase>>,
    pub regions: Vec<CausalityRegion>,
    pub steps: Vec<CausalityStep>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sink: Option<CausalitySink>,
}

/// `FlowNode`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowNode {
    pub id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    pub phase: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alongside: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detached: Option<bool>,
}

/// `FlowEdge`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowEdge {
    pub from: String,
    pub kind: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub via: Option<String>,
}

/// `FlowPhase`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FlowPhase {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loc: Option<ScriptLoc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alongside: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
}

/// `FlowHole`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowHole {
    pub site_id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub type_: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<bool>,
}

/// `FLOW_ENTRY`, `FLOW_SINK`, `FLOW_ABORT`.
pub const FLOW_ENTRY: &str = "entry";
pub const FLOW_SINK: &str = "sink";
pub const FLOW_ABORT: &str = "abort";

/// `ControlFlowGraph`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlFlowGraph {
    pub edges: Vec<FlowEdge>,
    pub nodes: Vec<FlowNode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_edges: Option<Vec<FlowEdge>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<FlowPhase>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<FlowHole>>,
}

/// `HandoffParticipant.member`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HandoffMember {
    pub index: i64,
    pub of: i64,
}

/// `HandoffParticipant`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HandoffParticipant {
    pub id: String,
    pub lane: String,
    pub phase: String,
    pub steps: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<HandoffMember>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub many: Option<bool>,
}

/// `Handoff`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Handoff {
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<Vec<String>>,
}

/// `HandoffGraph`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HandoffGraph {
    pub handoffs: Vec<Handoff>,
    pub participants: Vec<HandoffParticipant>,
}

/// `UNPHASED` (the synthetic phase id).
pub const UNPHASED: &str = "unphased";

/// No workflow script analyzer is installed in this process (the JavaScript host that runs
/// `analyzeWorkflowScript` is not available).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkflowHostUnavailable;

impl std::fmt::Display for WorkflowHostUnavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the workflow script analyzer is not available")
    }
}

impl std::error::Error for WorkflowHostUnavailable {}

/// The host side of `analyzeWorkflowScript`: implemented by the program that owns the
/// JavaScript child, and by test fakes.
pub trait WorkflowScriptAnalyzer: Send + Sync {
    fn analyze_workflow_script(
        &self,
        script_text: &str,
    ) -> Result<AnalyzeResult, WorkflowHostUnavailable>;
}

type InstalledWorkflowScriptAnalyzer =
    std::sync::RwLock<Option<std::sync::Arc<dyn WorkflowScriptAnalyzer>>>;

static WORKFLOW_SCRIPT_ANALYZER: InstalledWorkflowScriptAnalyzer = std::sync::RwLock::new(None);

/// Installs the process-wide analyzer (replacing an earlier one).
pub fn install_workflow_script_analyzer(analyzer: std::sync::Arc<dyn WorkflowScriptAnalyzer>) {
    let mut slot = WORKFLOW_SCRIPT_ANALYZER
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *slot = Some(analyzer);
}

/// `analyzeWorkflowScript(scriptText)`: calls the installed analyzer, or answers
/// `Err(WorkflowHostUnavailable)` when none is installed.
pub fn analyze_workflow_script(
    script_text: &str,
) -> Result<AnalyzeResult, WorkflowHostUnavailable> {
    let analyzer = WORKFLOW_SCRIPT_ANALYZER
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    match analyzer {
        Some(analyzer) => analyzer.analyze_workflow_script(script_text),
        None => Err(WorkflowHostUnavailable),
    }
}

/// TEST SUPPORT (public so the tests of other crates can use it; no program calls it): an
/// analyzer that answers each scripted script text with a recorded `AnalyzeResult` JSON (the
/// original analyzer's output, captured by a probe). A script it was not given panics.
pub struct ScriptedWorkflowScriptAnalyzer {
    answers: Vec<(String, AnalyzeResult)>,
}

impl WorkflowScriptAnalyzer for ScriptedWorkflowScriptAnalyzer {
    fn analyze_workflow_script(
        &self,
        script_text: &str,
    ) -> Result<AnalyzeResult, WorkflowHostUnavailable> {
        match self
            .answers
            .iter()
            .find(|(script, _)| script == script_text)
        {
            Some((_, result)) => Ok(result.clone()),
            None => panic!("scripted workflow script analyzer: no answer for {script_text:?}"),
        }
    }
}

static WORKFLOW_SCRIPT_ANALYZER_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// TEST SUPPORT: holds the analyzer test lock; on drop it empties the process-wide slot, then
/// releases the lock.
pub struct WorkflowScriptAnalyzerTestGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Drop for WorkflowScriptAnalyzerTestGuard {
    fn drop(&mut self) {
        let mut slot = WORKFLOW_SCRIPT_ANALYZER
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *slot = None;
    }
}

/// TEST SUPPORT: takes the analyzer test lock for the life of the returned guard (tests that
/// use the analyzer run one after another) and installs a [`ScriptedWorkflowScriptAnalyzer`]
/// built from `(script text, AnalyzeResult JSON)` pairs, or no analyzer when `answers` is
/// `None`. Panics when an answer is not an `AnalyzeResult`.
pub fn install_scripted_workflow_script_analyzer(
    answers: Option<&[(&str, &str)]>,
) -> WorkflowScriptAnalyzerTestGuard {
    let lock = WORKFLOW_SCRIPT_ANALYZER_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let guard = WorkflowScriptAnalyzerTestGuard { _lock: lock };
    let analyzer: Option<std::sync::Arc<dyn WorkflowScriptAnalyzer>> = answers.map(|answers| {
        let answers = answers
            .iter()
            .map(|(script, json)| {
                let result: AnalyzeResult =
                    serde_json::from_str(json).expect("scripted answer is an AnalyzeResult");
                ((*script).to_owned(), result)
            })
            .collect();
        std::sync::Arc::new(ScriptedWorkflowScriptAnalyzer { answers }) as _
    });
    *WORKFLOW_SCRIPT_ANALYZER
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = analyzer;
    guard
}

/// TEST SUPPORT: the original analyzer's answers for two scripts, printed by
/// `lanes/t14/analyze_probe.ts` (2026-12-09): `(script text, AnalyzeResult JSON)`.
pub const ANALYZE_PROBE_ANSWERS: [(&str, &str); 2] = [
    (
        "const x: number = \"s\";\n",
        r#"{"declaredArtifacts":[],"diagnostics":[{"code":2322,"column":7,"line":1,"message":"Type 'string' is not assignable to type 'number'."}],"modelReferences":[],"ok":false}"#,
    ),
    (
        "const fast = model(\"fast\");\nawait agent(\"hello\", { model: fast });\n",
        r#"{"causality":{"edges":[],"lanes":[],"regions":[],"steps":[]},"core":{"facts":{"askActor":{},"askData":{},"fanoutIn":{},"holeData":{},"joinIn":{},"returnData":[],"worldReadData":{}},"sites":{"actors":[{"id":"actor#1","loc":{"column":7,"line":2},"name":"hello","order":0}],"asks":[],"fanouts":[],"holes":[],"joins":[],"worldReads":[]},"trace":{"controls":[],"events":[{"actor":"actor#1","at":"actor","phase":"unphased","regions":["seq#1"]}],"phases":[],"regions":[{"id":"seq#1","kind":"seq","entered":true}],"root":"seq#1"},"types":{"joinPortTypes":{},"siteType":{}}},"declaredArtifacts":[],"diagnostics":[],"flow":{"edges":[{"from":"entry","kind":"next","to":"sink"}],"nodes":[]},"graph":{"actors":[{"id":"actor#1","loc":{"column":7,"line":2},"name":"hello"}],"edges":[],"nodes":[{"id":"source","kind":"source","label":"source"},{"id":"sink","kind":"sink","label":"sink"}]},"handoff":{"handoffs":[],"participants":[]},"modelReferences":[{"column":20,"line":1,"name":"fast"}],"ok":true}"#,
    ),
];

/// TEST SUPPORT: the `causality`, `flow` and `handoff` members of the original analyzer's
/// answer for two scripts with phases, a hole and a fan-out, printed by
/// `lanes/t14/analyze_probe.ts phases|fanout` (2026-12-09): `(script text, causality JSON,
/// flow JSON, handoff JSON)`, each member copied byte for byte from the answer.
pub const ANALYZE_PROBE_GRAPHS: [(&str, &str, &str, &str); 2] = [
    (
        "phase(\"plan\");\nconst a = agent(\"planner\");\nconst p = await a.ask(\"make a plan\");\nphase(\"build\");\nconst b = agent(\"builder\");\nconst r = await b.ask(`build ${p}`);\nconst d = await hole<string>(\"decide\", `pick ${r}`);\nreturn d;\n",
        r#"{"edges":[{"certainty":"always","from":"ask#1","kind":"data","to":"ask#2","exact":true},{"certainty":"always","from":"ask#2","kind":"data","to":"hole#ee171321","exact":true}],"lanes":[{"id":"main"},{"id":"actor#1","loc":{"column":11,"line":2},"name":"planner"},{"id":"actor#2","loc":{"column":11,"line":5},"name":"builder"}],"phaseEdges":[{"certainty":"always","from":"phase#1","kind":"data","to":"phase#2"}],"phases":[{"id":"phase#1","loc":{"column":1,"line":1},"name":"plan"},{"id":"phase#2","loc":{"column":1,"line":4},"name":"build"}],"regions":[{"id":"seq#1","kind":"seq"}],"steps":[{"certainty":"always","id":"ask#1","kind":"ask","label":"a","lane":"actor#1","loc":{"column":19,"line":3},"region":"seq#1","phase":"phase#1"},{"certainty":"always","id":"ask#2","kind":"ask","label":"b","lane":"actor#2","loc":{"column":19,"line":6},"region":"seq#1","phase":"phase#2"},{"certainty":"always","id":"hole#ee171321","kind":"hole","label":"decide","lane":"main","loc":{"column":17,"line":7},"region":"seq#1","phase":"phase#2"}],"sink":{"fedBy":["hole#ee171321"]}}"#,
        r#"{"edges":[{"from":"entry","kind":"next","to":"phase#1@1"},{"from":"phase#1@1","kind":"next","to":"ask#1@1"},{"from":"ask#1@1","kind":"next","to":"phase#2@1"},{"from":"phase#2@1","kind":"next","to":"ask#2@1"},{"from":"ask#2@1","kind":"next","to":"hole#ee171321@1"},{"from":"hole#ee171321@1","kind":"next","to":"hole#ee171321@2"},{"from":"hole#ee171321@2","kind":"jump","to":"sink","via":"return"}],"nodes":[{"id":"phase#1@1","kind":"mark","phase":"phase#1"},{"id":"ask#1@1","kind":"issue","site":"ask#1","phase":"phase#1"},{"id":"phase#2@1","kind":"mark","phase":"phase#2"},{"id":"ask#2@1","kind":"issue","site":"ask#2","phase":"phase#2"},{"id":"hole#ee171321@1","kind":"issue","site":"hole#ee171321","phase":"phase#2"},{"id":"hole#ee171321@2","kind":"mark","phase":"hole#ee171321"}],"phaseEdges":[{"from":"entry","kind":"next","to":"phase#1"},{"from":"phase#1","kind":"next","to":"phase#2"},{"from":"phase#2","kind":"next","to":"hole#ee171321"},{"from":"hole#ee171321","kind":"jump","to":"sink","via":"return"}],"phases":[{"id":"phase#1","loc":{"column":1,"line":1},"name":"plan"},{"id":"phase#2","loc":{"column":1,"line":4},"name":"build"},{"id":"hole#ee171321","loc":{"column":17,"line":7},"name":"decide"}],"holes":[{"siteId":"hole#ee171321","name":"decide","type":"string","phase":"phase#2"}]}"#,
        r#"{"handoffs":[{"from":"phase#2:actor#2","to":"phase#2:main","types":["string"]}],"participants":[{"id":"phase#1:actor#1","lane":"actor#1","phase":"phase#1","steps":["ask#1"]},{"id":"phase#2:actor#2","lane":"actor#2","phase":"phase#2","steps":["ask#2"]},{"id":"phase#2:main","lane":"main","phase":"phase#2","steps":["hole#ee171321"]}]}"#,
    ),
    (
        "phase(\"split\");\nconst parts = await files.glob(\"*.ts\");\nphase(\"work\");\nconst outs = await Promise.all(parts.map((f) => agent().ask(`review ${f}`)));\nreturn outs.join(\"\\n\");\n",
        r#"{"edges":[{"certainty":"maybe","from":"world-read#1","kind":"data","to":"ask#1","exact":true}],"lanes":[{"id":"workspace"},{"id":"actor#1","loc":{"column":49,"line":4},"families":["fanout#1"]}],"phaseEdges":[{"certainty":"maybe","from":"phase#1","kind":"data","to":"phase#2"}],"phases":[{"id":"phase#1","loc":{"column":1,"line":1},"name":"split"},{"id":"phase#2","loc":{"column":1,"line":3},"name":"work"}],"regions":[{"id":"seq#1","kind":"seq"},{"id":"fanout#1","kind":"fanout","parent":"seq#1","loc":{"column":32,"line":4},"label":"map"}],"steps":[{"certainty":"always","id":"world-read#1","kind":"world-read","label":"glob *.ts","lane":"workspace","loc":{"column":27,"line":2},"region":"seq#1","phase":"phase#1"},{"certainty":"maybe","id":"ask#1","kind":"ask","label":"ask","lane":"actor#1","loc":{"column":57,"line":4},"region":"fanout#1","repeat":"stack","phase":"phase#2"}],"sink":{"fedBy":["ask#1"]}}"#,
        r#"{"edges":[{"from":"entry","kind":"next","to":"phase#1@1"},{"from":"phase#1@1","kind":"next","to":"world-read#1@1"},{"from":"world-read#1@1","kind":"next","to":"phase#2@1"},{"from":"phase#2@1","kind":"fork","to":"ask#1@1"},{"from":"ask#1@1","kind":"join","to":"sink"}],"nodes":[{"id":"phase#1@1","kind":"mark","phase":"phase#1"},{"id":"world-read#1@1","kind":"issue","site":"world-read#1","phase":"phase#1"},{"id":"phase#2@1","kind":"mark","phase":"phase#2"},{"id":"ask#1@1","kind":"issue","site":"ask#1","phase":"phase#2"}],"phaseEdges":[{"from":"entry","kind":"next","to":"phase#1"},{"from":"phase#1","kind":"next","to":"phase#2"},{"from":"phase#2","kind":"join","to":"sink"}],"phases":[{"id":"phase#1","loc":{"column":1,"line":1},"name":"split"},{"id":"phase#2","loc":{"column":1,"line":3},"name":"work"}]}"#,
        r#"{"handoffs":[],"participants":[{"id":"phase#1:workspace","lane":"workspace","phase":"phase#1","steps":["world-read#1"]},{"id":"phase#2:actor#1","lane":"actor#1","phase":"phase#2","steps":["ask#1"],"many":true}]}"#,
    ),
];

// ---------------------------------------------------------------------------------------------
// Port of dynamic-workflow `analysis/causality-reduce.ts` (206 lines), ruling R-T14-2: a pure
// function a core handler imports directly. Type-aware transitive reduction over the
// happens-before relation. Precedence: `data` = `control` > `fifo` > `seq`.
//
// Notes of the original (translated): (1) forward edges are dropped one at a time against the
// SURVIVING set, which needs no restore step and stays irredundant on residual cycles; on a DAG
// it equals the unique typed transitive reduction. (2) `carry` edges are minimized too: a carry
// `A@k -> B@k+1` is redundant when "forward path within round k, exactly one carry hop, forward
// path within round k+1" asserts the same fact, every hop at least as strong as the candidate's
// underlying kind. Two carries that witness each other never both vanish.
// ---------------------------------------------------------------------------------------------

/// `OrderKind`: `"data" | "control" | "fifo" | "seq" | "carry"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OrderKind {
    Data,
    Control,
    Fifo,
    Seq,
    Carry,
}

impl OrderKind {
    /// `KIND_RANK[kind]`: dedup precedence when several facts hold for one ordered pair.
    pub fn rank(self) -> i64 {
        match self {
            OrderKind::Carry => 0,
            OrderKind::Control => 4,
            OrderKind::Data => 3,
            OrderKind::Fifo => 2,
            OrderKind::Seq => 1,
        }
    }

    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            OrderKind::Data => "data",
            OrderKind::Control => "control",
            OrderKind::Fifo => "fifo",
            OrderKind::Seq => "seq",
            OrderKind::Carry => "carry",
        }
    }

    /// Reads a wire name.
    pub fn parse(text: &str) -> Option<OrderKind> {
        match text {
            "data" => Some(OrderKind::Data),
            "control" => Some(OrderKind::Control),
            "fifo" => Some(OrderKind::Fifo),
            "seq" => Some(OrderKind::Seq),
            "carry" => Some(OrderKind::Carry),
            _ => None,
        }
    }
}

/// `JUSTIFIED_BY`: kinds a justifying path may consist of, per the kind of the edge under test.
/// A hard dependency (`data`, `control`) yields only to a path of hard dependencies; `fifo`
/// yields to a hard dependency or another FIFO hop; `seq` yields to any ordering. `carry` has
/// no entry.
fn order_kind_justified_by(kind: OrderKind) -> Option<&'static [OrderKind]> {
    match kind {
        OrderKind::Control | OrderKind::Data => Some(&[OrderKind::Data, OrderKind::Control]),
        OrderKind::Fifo => Some(&[OrderKind::Data, OrderKind::Control, OrderKind::Fifo]),
        OrderKind::Seq => Some(&[
            OrderKind::Data,
            OrderKind::Control,
            OrderKind::Fifo,
            OrderKind::Seq,
        ]),
        OrderKind::Carry => None,
    }
}

/// `ReducibleEdge`: `from`, `to`, `kind`, and `carryOf` (the forward kind a back edge had
/// before it was retyped to `carry`; absent reads as hard, `data`).
pub trait ReducibleEdge {
    fn from(&self) -> &str;
    fn to(&self) -> &str;
    fn kind(&self) -> OrderKind;
    fn carry_of(&self) -> Option<OrderKind>;
}

/// `underlyingOf(edge)`: `edge.carryOf ?? "data"`.
fn order_edge_underlying_of<E: ReducibleEdge>(edge: &E) -> OrderKind {
    edge.carry_of().unwrap_or(OrderKind::Data)
}

/// `reduceOrdering(edges)`: drops edges a strong-enough path of surviving edges already
/// implies, forward edges first (each decided against the surviving set, in input order), then
/// `carry` edges against the surviving result. The original identifies an edge by object
/// identity; the port identifies it by its input index (the same thing for an array of distinct
/// objects). Output keeps input order.
pub fn reduce_ordering<E: ReducibleEdge + Clone>(edges: &[E]) -> Vec<E> {
    use std::collections::{HashMap, HashSet};
    let mut dropped = vec![false; edges.len()];
    let forward: Vec<usize> = (0..edges.len())
        .filter(|&i| edges[i].kind() != OrderKind::Carry)
        .collect();
    let carries: Vec<usize> = (0..edges.len())
        .filter(|&i| edges[i].kind() == OrderKind::Carry)
        .collect();

    let mut outgoing: HashMap<&str, Vec<usize>> = HashMap::new();
    for &i in &forward {
        outgoing.entry(edges[i].from()).or_default().push(i);
    }

    // Is `to` reachable from `from` over surviving `allowed`-kind forward edges without using a
    // direct `from -> to` hop? Certainty-blind on purpose (see the original).
    let reaches = |from: &str, to: &str, allowed: &[OrderKind], dropped: &[bool]| -> bool {
        let mut seen: HashSet<&str> = HashSet::from([from]);
        let mut stack: Vec<&str> = Vec::new();
        for &i in outgoing.get(from).map(Vec::as_slice).unwrap_or(&[]) {
            let edge = &edges[i];
            if edge.to() == to || !allowed.contains(&edge.kind()) || dropped[i] {
                continue;
            }
            if seen.insert(edge.to()) {
                stack.push(edge.to());
            }
        }
        while let Some(node) = stack.pop() {
            for &i in outgoing.get(node).map(Vec::as_slice).unwrap_or(&[]) {
                let edge = &edges[i];
                if !allowed.contains(&edge.kind()) || dropped[i] {
                    continue;
                }
                if edge.to() == to {
                    return true;
                }
                if seen.insert(edge.to()) {
                    stack.push(edge.to());
                }
            }
        }
        false
    };

    for &i in &forward {
        let edge = &edges[i];
        let Some(allowed) = order_kind_justified_by(edge.kind()) else {
            continue;
        };
        if edge.from() == edge.to() {
            continue;
        }
        if reaches(edge.from(), edge.to(), allowed, &dropped) {
            dropped[i] = true;
        }
    }

    let mut carry_outgoing: HashMap<&str, Vec<usize>> = HashMap::new();
    for &i in &carries {
        carry_outgoing.entry(edges[i].from()).or_default().push(i);
    }

    // Does a surviving composition `forward* -> one carry hop -> forward*` connect the
    // candidate's ends without using the candidate? State 1 = the carry hop is spent.
    let carry_witness = |candidate: usize, allowed: &[OrderKind], dropped: &[bool]| -> bool {
        let target = edges[candidate].to();
        let mut seen: HashSet<(&str, u8)> = HashSet::from([(edges[candidate].from(), 0)]);
        let mut stack: Vec<(&str, u8)> = vec![(edges[candidate].from(), 0)];
        while let Some((node, spent)) = stack.pop() {
            let mut next_states: Vec<(&str, u8)> = Vec::new();
            for &i in outgoing.get(node).map(Vec::as_slice).unwrap_or(&[]) {
                if !allowed.contains(&edges[i].kind()) || dropped[i] {
                    continue;
                }
                next_states.push((edges[i].to(), spent));
            }
            if spent == 0 {
                for &i in carry_outgoing.get(node).map(Vec::as_slice).unwrap_or(&[]) {
                    if i == candidate
                        || dropped[i]
                        || !allowed.contains(&order_edge_underlying_of(&edges[i]))
                    {
                        continue;
                    }
                    next_states.push((edges[i].to(), 1));
                }
            }
            // `push` of the original, applied in the same order (forward hops, then carry hops).
            for (next, state) in next_states {
                if state == 1 && next == target {
                    return true;
                }
                if seen.insert((next, state)) {
                    stack.push((next, state));
                }
            }
        }
        false
    };

    for &i in &carries {
        let Some(allowed) = order_kind_justified_by(order_edge_underlying_of(&edges[i])) else {
            continue;
        };
        if carry_witness(i, allowed, &dropped) {
            dropped[i] = true;
        }
    }

    (0..edges.len())
        .filter(|&i| !dropped[i])
        .map(|i| edges[i].clone())
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Script walker host surface (ruling R-T14-1): the two answers a core handler needs from a walk
// of a script's syntax tree, `collectSites(createWorkflowProgram(text)).holes` (the positions
// `spliceHoleBody` reads) and `collectWorldRunCommands` of a snippet. The walk stays JavaScript;
// Rust holds the vocabulary and reaches it through an installed walker, in the same shape as
// the analyzer above.
// ---------------------------------------------------------------------------------------------

/// `SCRIPT_PRELUDE_LENGTH` of dynamic-workflow `compiler/compile.ts` (UTF-16 code units the
/// compiler prepends to a script), printed by `lanes/t14/walker_probe.ts` (2026-12-21): 38.
pub const SCRIPT_PRELUDE_LENGTH: i64 = 38;

/// What `spliceHoleBody` reads of one `HoleSite` of a `SiteTable`: its id, whether it has a
/// body, the end of the call's last argument (`lastArg.getEnd()`, absent with no argument) and
/// the call's start (`call.getStart()`), both UTF-16 offsets of the wrapped program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HoleSpliceSite {
    pub id: String,
    pub has_body: bool,
    pub last_argument_end: Option<i64>,
    pub call_start: i64,
}

/// `WorldRunCommands`: the declared command set (deduplicated, sorted) and the diagnostics of
/// `world.run` calls whose command is not a literal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldRunCommands {
    pub commands: Vec<String>,
    pub diagnostics: Vec<CompileDiagnostic>,
}

/// `WORLD_RUN_LITERAL_CODE`.
pub const WORLD_RUN_LITERAL_CODE: i64 = 9003;

/// A snippet's walk as `prepareEvalWorkflowSnippetApproval` performs it:
/// `createWorkflowProgram(code, { facadeDts: SNIPPET_FACADE_DTS })`, the count of
/// `collectDiagnostics(workflow.program)`, and, only when that count is 0,
/// `collectWorldRunCommands(workflow, collectSites(workflow))`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SnippetWorldRunScan {
    pub compile_diagnostic_count: i64,
    pub world_run: Option<WorldRunCommands>,
}

/// The host side of the script walks: implemented by the program that owns the JavaScript
/// child, and by test fakes.
pub trait WorkflowScriptWalker: Send + Sync {
    /// `collectSites(createWorkflowProgram(scriptText)).holes`; `Ok(None)` when either throws.
    fn hole_splice_sites(
        &self,
        script_text: &str,
    ) -> Result<Option<Vec<HoleSpliceSite>>, WorkflowHostUnavailable>;

    /// The snippet walk of [`SnippetWorldRunScan`].
    fn snippet_world_run_scan(
        &self,
        code: &str,
    ) -> Result<SnippetWorldRunScan, WorkflowHostUnavailable>;
}

static WORKFLOW_SCRIPT_WALKER: std::sync::RwLock<Option<std::sync::Arc<dyn WorkflowScriptWalker>>> =
    std::sync::RwLock::new(None);

/// Installs the process-wide script walker (replacing an earlier one).
pub fn install_workflow_script_walker(walker: std::sync::Arc<dyn WorkflowScriptWalker>) {
    *WORKFLOW_SCRIPT_WALKER
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(walker);
}

fn installed_workflow_script_walker()
-> Result<std::sync::Arc<dyn WorkflowScriptWalker>, WorkflowHostUnavailable> {
    WORKFLOW_SCRIPT_WALKER
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .ok_or(WorkflowHostUnavailable)
}

/// The hole sites of a script through the installed walker (see the trait).
pub fn hole_splice_sites(
    script_text: &str,
) -> Result<Option<Vec<HoleSpliceSite>>, WorkflowHostUnavailable> {
    installed_workflow_script_walker()?.hole_splice_sites(script_text)
}

/// The snippet walk through the installed walker (see [`SnippetWorldRunScan`]).
pub fn snippet_world_run_scan(code: &str) -> Result<SnippetWorldRunScan, WorkflowHostUnavailable> {
    installed_workflow_script_walker()?.snippet_world_run_scan(code)
}

/// `SplicedHoleBody`: the new text, the script line (1-based) of the first inserted line, and
/// the number of inserted lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SplicedHoleBody {
    pub inserted_at_line: i64,
    pub inserted_lines: i64,
    pub text: String,
}

/// `BODY_EXTRA_INDENT`.
const BODY_EXTRA_INDENT: usize = 2;

/// Port of `spliceHoleBody(scriptText, table, holeSiteId, body)` of dynamic-workflow
/// `analysis/hole-splice.ts` (ruling R-T14-2; the table is the hole list of the site table):
/// splices `body` in as the hole call's last argument, right after the end of the current last
/// argument (`, async () => {\n<body>\n}`), body lines indented two spaces past the call line's
/// indent. `None` when the hole is unknown, already has a body, or has no argument. Offsets are
/// UTF-16 code units, as in the original.
pub fn splice_hole_body(
    script_text: &str,
    holes: &[HoleSpliceSite],
    hole_site_id: &str,
    body: &str,
) -> Option<SplicedHoleBody> {
    use std::sync::OnceLock;
    static INDENT: OnceLock<zc_regex::JsRegex> = OnceLock::new();
    static TRAILING_NEWLINE: OnceLock<zc_regex::JsRegex> = OnceLock::new();
    static NEWLINE: OnceLock<zc_regex::JsRegex> = OnceLock::new();
    let regex = |slot: &'static OnceLock<zc_regex::JsRegex>, pattern: &str| {
        slot.get_or_init(|| zc_regex::JsRegex::new(pattern, "").expect("valid pattern"))
    };
    let site = holes.iter().find(|hole| hole.id == hole_site_id)?;
    if site.has_body {
        return None;
    }
    let last_argument_end = site.last_argument_end?;
    let units: Vec<u16> = script_text.encode_utf16().collect();
    let length = units.len() as i64;
    // `String.prototype.slice` clamps its bounds into [0, length].
    let clamp = |at: i64| at.clamp(0, length) as usize;
    let insert_at = clamp(last_argument_end - SCRIPT_PRELUDE_LENGTH);
    // `lastIndexOf("\n", from)`: the last "\n" at or before `from` (clamped into [0, length]).
    let from = (site.call_start - SCRIPT_PRELUDE_LENGTH).clamp(0, length) as usize;
    let line_start = units[..units.len().min(from + 1)]
        .iter()
        .rposition(|&unit| unit == u16::from(b'\n'))
        .map_or(0, |at| at + 1);
    let rest = String::from_utf16_lossy(&units[line_start..]);
    let indent = regex(&INDENT, "^[ \\t]*")
        .find(&rest)
        .map(|found| found.as_str().to_owned())
        .unwrap_or_default();
    let body_indent = format!("{indent}{}", " ".repeat(BODY_EXTRA_INDENT));
    let trimmed = regex(&TRAILING_NEWLINE, "\\r?\\n$").replace(body, "");
    let mut inserted: Vec<String> = vec![", async () => {".to_owned()];
    for line in regex(&NEWLINE, "\\r?\\n").split(&trimmed) {
        inserted.push(
            if line
                .trim_matches(zc_json::number::is_js_whitespace)
                .is_empty()
            {
                String::new()
            } else {
                format!("{body_indent}{line}")
            },
        );
    }
    inserted.push(format!("{indent}}}"));
    let before = String::from_utf16_lossy(&units[..insert_at]);
    let after = String::from_utf16_lossy(&units[insert_at..]);
    let text = format!("{before}{}{after}", inserted.join("\n"));
    let call_line = before.split('\n').count() as i64;
    Some(SplicedHoleBody {
        inserted_at_line: call_line + 1,
        inserted_lines: inserted.len() as i64 - 1,
        text,
    })
}

/// `spliceHoleBody(scriptText, collectSites(createWorkflowProgram(scriptText)), holeSiteId,
/// body)?.text` with a thrown walk read as `None` (the composition of core's
/// `spliceHoleBodyPreview`); `Err` when no walker is installed.
pub fn splice_hole_body_text(
    script_text: &str,
    hole_site_id: &str,
    body: &str,
) -> Result<Option<String>, WorkflowHostUnavailable> {
    Ok(hole_splice_sites(script_text)?.and_then(|holes| {
        splice_hole_body(script_text, &holes, hole_site_id, body).map(|spliced| spliced.text)
    }))
}

/// TEST SUPPORT: a walker that answers scripted texts with recorded answers (the original's,
/// captured by `lanes/t14/walker_probe.ts`). A text it was not given panics.
pub struct ScriptedWorkflowScriptWalker {
    holes: Vec<(String, Option<Vec<HoleSpliceSite>>)>,
    scans: Vec<(String, SnippetWorldRunScan)>,
}

impl WorkflowScriptWalker for ScriptedWorkflowScriptWalker {
    fn hole_splice_sites(
        &self,
        script_text: &str,
    ) -> Result<Option<Vec<HoleSpliceSite>>, WorkflowHostUnavailable> {
        match self.holes.iter().find(|(script, _)| script == script_text) {
            Some((_, holes)) => Ok(holes.clone()),
            None => panic!("scripted workflow script walker: no hole sites for {script_text:?}"),
        }
    }

    fn snippet_world_run_scan(
        &self,
        code: &str,
    ) -> Result<SnippetWorldRunScan, WorkflowHostUnavailable> {
        match self.scans.iter().find(|(script, _)| script == code) {
            Some((_, scan)) => Ok(scan.clone()),
            None => panic!("scripted workflow script walker: no world-run scan for {code:?}"),
        }
    }
}

static WORKFLOW_SCRIPT_WALKER_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// TEST SUPPORT: holds the walker test lock; on drop it empties the process-wide slot, then
/// releases the lock.
pub struct WorkflowScriptWalkerTestGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl Drop for WorkflowScriptWalkerTestGuard {
    fn drop(&mut self) {
        *WORKFLOW_SCRIPT_WALKER
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
}

/// TEST SUPPORT: `(hole sites answers, world-run scan answers)`, each `(text, JSON)` pairs.
pub type ScriptedWalkerAnswers<'a> = (&'a [(&'a str, &'a str)], &'a [(&'a str, &'a str)]);

/// TEST SUPPORT: takes the walker test lock for the life of the returned guard and installs a
/// [`ScriptedWorkflowScriptWalker`] built from `(script, hole sites JSON or "null")` and
/// `(snippet, SnippetWorldRunScan JSON)` pairs, or no walker when `answers` is `None`.
pub fn install_scripted_workflow_script_walker(
    answers: Option<ScriptedWalkerAnswers<'_>>,
) -> WorkflowScriptWalkerTestGuard {
    let lock = WORKFLOW_SCRIPT_WALKER_TEST_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let guard = WorkflowScriptWalkerTestGuard { _lock: lock };
    let walker: Option<std::sync::Arc<dyn WorkflowScriptWalker>> = answers.map(|(holes, scans)| {
        let holes = holes
            .iter()
            .map(|(script, json)| {
                let sites: Option<Vec<HoleSpliceSite>> =
                    serde_json::from_str(json).expect("scripted hole sites");
                ((*script).to_owned(), sites)
            })
            .collect();
        let scans = scans
            .iter()
            .map(|(code, json)| {
                let scan: SnippetWorldRunScan =
                    serde_json::from_str(json).expect("scripted world-run scan");
                ((*code).to_owned(), scan)
            })
            .collect();
        std::sync::Arc::new(ScriptedWorkflowScriptWalker { holes, scans }) as _
    });
    *WORKFLOW_SCRIPT_WALKER
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = walker;
    guard
}

/// TEST SUPPORT: hole sites the original printed (`lanes/t14/walker_probe.ts`, 2026-12-21,
/// lines "sites"): `(script text, hole sites JSON)`.
pub const WALKER_PROBE_HOLE_SITES: [(&str, &str); 5] = [
    (
        "const d = await hole<string>(\"decide\", \"pick one\");\nreturn d;\n",
        r#"[{"id":"hole#ee171321","hasBody":false,"lastArgumentEnd":87,"callStart":54}]"#,
    ),
    (
        "phase(\"a\");\nif (true) {\n    const v = await hole<number>(\n      \"count\",\n      `how many`,\n    );\n    return v;\n}\n",
        r#"[{"id":"hole#39b1ddf4","hasBody":false,"lastArgumentEnd":127,"callStart":82}]"#,
    ),
    (
        "const d = await hole<string>(\"done\", \"x\", async () => {\n  return \"y\";\n});\nreturn d;\n",
        r#"[{"id":"hole#26f38071","hasBody":true,"lastArgumentEnd":109,"callStart":54}]"#,
    ),
    (
        "const s = \"\u{e9}\u{1F600}\";\nconst d = await hole<string>(\"w\", `p ${s}`);\nreturn d;\n",
        r#"[{"id":"hole#f20c3f36","hasBody":false,"lastArgumentEnd":97,"callStart":71}]"#,
    ),
    ("const = ;\n", "[]"),
];

/// TEST SUPPORT: snippet walks the original printed (`lanes/t14/walker_probe.ts`, 2026-12-21,
/// lines "worldrun"): `(snippet, SnippetWorldRunScan JSON)`. The original's approval answers
/// `proceed`, `ask`, `proceed`, `proceed` for them.
pub const WALKER_PROBE_WORLD_RUN: [(&str, &str); 4] = [
    (
        "const t = await files.read(\"a.txt\");\nreturn t;\n",
        r#"{"compileDiagnosticCount":0,"worldRun":{"commands":[],"diagnostics":[]}}"#,
    ),
    (
        "const a = await world.run(\"lean\", [\"--version\"]);\nconst b = await world.run(`git`, [\"status\"]);\nconst c = await world.run(\"lean\", []);\nreturn [a, b, c];\n",
        r#"{"compileDiagnosticCount":0,"worldRun":{"commands":["git","lean"],"diagnostics":[]}}"#,
    ),
    (
        "const cmd = \"ls\";\nconst a = await world.run(cmd, []);\nreturn a;\n",
        r#"{"compileDiagnosticCount":0,"worldRun":{"commands":[],"diagnostics":[{"code":9003,"column":27,"line":2,"message":"world.run's first argument must be a compile-time string literal (\"lean\" or a no-substitution template): the script's command set is shown to the user at confirmation and only those commands are executable. Move the command name out of the variable/template, and put runtime values in the args array instead."}]}}"#,
    ),
    (
        "const x: number = \"s\";\nreturn x;\n",
        r#"{"compileDiagnosticCount":1,"worldRun":null}"#,
    ),
];

#[cfg(test)]
mod script_walker_tests {
    use super::*;

    /// Expected values printed by `lanes/t14/walker_probe.ts` (lines "splice" and "preview"),
    /// which runs the original `spliceHoleBody` and `spliceHoleBodyPreview`.
    #[test]
    fn splices_equal_the_original() {
        let holes = |index: usize| -> Vec<HoleSpliceSite> {
            serde_json::from_str(WALKER_PROBE_HOLE_SITES[index].1).expect("sites")
        };
        let script = |index: usize| WALKER_PROBE_HOLE_SITES[index].0;
        let bodies = [
            "return \"ok\";",
            "const a = 1;\r\n\r\nreturn String(a);\n",
            "",
        ];
        let expected: [(usize, &str, [&str; 3]); 3] = [
            (
                0,
                "hole#ee171321",
                [
                    r#"{"insertedAtLine":2,"insertedLines":2,"text":"const d = await hole<string>(\"decide\", \"pick one\", async () => {\n  return \"ok\";\n});\nreturn d;\n"}"#,
                    r#"{"insertedAtLine":2,"insertedLines":4,"text":"const d = await hole<string>(\"decide\", \"pick one\", async () => {\n  const a = 1;\n\n  return String(a);\n});\nreturn d;\n"}"#,
                    r#"{"insertedAtLine":2,"insertedLines":2,"text":"const d = await hole<string>(\"decide\", \"pick one\", async () => {\n\n});\nreturn d;\n"}"#,
                ],
            ),
            (
                1,
                "hole#39b1ddf4",
                [
                    r#"{"insertedAtLine":6,"insertedLines":2,"text":"phase(\"a\");\nif (true) {\n    const v = await hole<number>(\n      \"count\",\n      `how many`, async () => {\n      return \"ok\";\n    },\n    );\n    return v;\n}\n"}"#,
                    r#"{"insertedAtLine":6,"insertedLines":4,"text":"phase(\"a\");\nif (true) {\n    const v = await hole<number>(\n      \"count\",\n      `how many`, async () => {\n      const a = 1;\n\n      return String(a);\n    },\n    );\n    return v;\n}\n"}"#,
                    r#"{"insertedAtLine":6,"insertedLines":2,"text":"phase(\"a\");\nif (true) {\n    const v = await hole<number>(\n      \"count\",\n      `how many`, async () => {\n\n    },\n    );\n    return v;\n}\n"}"#,
                ],
            ),
            (
                3,
                "hole#f20c3f36",
                [
                    "{\"insertedAtLine\":3,\"insertedLines\":2,\"text\":\"const s = \\\"\u{e9}\u{1F600}\\\";\\nconst d = await hole<string>(\\\"w\\\", `p ${s}`, async () => {\\n  return \\\"ok\\\";\\n});\\nreturn d;\\n\"}",
                    "{\"insertedAtLine\":3,\"insertedLines\":4,\"text\":\"const s = \\\"\u{e9}\u{1F600}\\\";\\nconst d = await hole<string>(\\\"w\\\", `p ${s}`, async () => {\\n  const a = 1;\\n\\n  return String(a);\\n});\\nreturn d;\\n\"}",
                    "{\"insertedAtLine\":3,\"insertedLines\":2,\"text\":\"const s = \\\"\u{e9}\u{1F600}\\\";\\nconst d = await hole<string>(\\\"w\\\", `p ${s}`, async () => {\\n\\n});\\nreturn d;\\n\"}",
                ],
            ),
        ];
        for (index, id, answers) in expected {
            for (body, answer) in bodies.iter().zip(answers) {
                let spliced =
                    splice_hole_body(script(index), &holes(index), id, body).expect("spliced");
                assert_eq!(serde_json::to_string(&spliced).expect("encodes"), answer);
            }
            assert_eq!(
                splice_hole_body(script(index), &holes(index), "hole#missing", bodies[0]),
                None
            );
        }
        // An already filled hole and a script without holes splice nothing.
        assert_eq!(
            splice_hole_body(script(2), &holes(2), "hole#26f38071", bodies[0]),
            None
        );
        assert_eq!(
            splice_hole_body(script(4), &holes(4), "hole#missing", bodies[0]),
            None
        );
    }

    #[test]
    fn the_walker_answers_when_installed_and_is_unavailable_otherwise() {
        {
            let _guard = install_scripted_workflow_script_walker(None);
            assert_eq!(
                splice_hole_body_text("x", "hole#1", "b"),
                Err(WorkflowHostUnavailable)
            );
            assert_eq!(snippet_world_run_scan("x"), Err(WorkflowHostUnavailable));
        }
        let _guard = install_scripted_workflow_script_walker(Some((
            &WALKER_PROBE_HOLE_SITES,
            &WALKER_PROBE_WORLD_RUN,
        )));
        let preview = splice_hole_body_text(
            WALKER_PROBE_HOLE_SITES[0].0,
            "hole#ee171321",
            "return \"ok\";",
        )
        .expect("installed");
        assert_eq!(
            preview.as_deref(),
            Some(
                "const d = await hole<string>(\"decide\", \"pick one\", async () => {\n  return \"ok\";\n});\nreturn d;\n"
            )
        );
        let scan = snippet_world_run_scan(WALKER_PROBE_WORLD_RUN[1].0).expect("installed");
        assert_eq!(scan.world_run.expect("walked").commands, ["git", "lean"]);
        for (_, json) in WALKER_PROBE_WORLD_RUN {
            let scan: SnippetWorldRunScan = serde_json::from_str(json).expect("decodes");
            assert_eq!(serde_json::to_string(&scan).expect("encodes"), json);
        }
    }
}

#[cfg(test)]
mod reduce_ordering_tests {
    use super::*;

    #[derive(Debug, Clone)]
    struct Edge(
        &'static str,
        &'static str,
        &'static str,
        Option<&'static str>,
    );

    impl ReducibleEdge for Edge {
        fn from(&self) -> &str {
            self.0
        }
        fn to(&self) -> &str {
            self.1
        }
        fn kind(&self) -> OrderKind {
            OrderKind::parse(self.2).expect("kind")
        }
        fn carry_of(&self) -> Option<OrderKind> {
            self.3.map(|kind| OrderKind::parse(kind).expect("carryOf"))
        }
    }

    fn e(from: &'static str, to: &'static str, kind: &'static str) -> Edge {
        Edge(from, to, kind, None)
    }

    fn c(from: &'static str, to: &'static str, carry_of: Option<&'static str>) -> Edge {
        Edge(from, to, "carry", carry_of)
    }

    fn kept(edges: &[Edge]) -> Vec<usize> {
        let kept = reduce_ordering(edges);
        let mut indexes = Vec::new();
        let mut next = 0;
        for edge in &kept {
            while !(edges[next].0 == edge.0
                && edges[next].1 == edge.1
                && edges[next].2 == edge.2
                && edges[next].3 == edge.3)
            {
                next += 1;
            }
            indexes.push(next);
            next += 1;
        }
        indexes
    }

    /// Every expected index list printed by `lanes/t14/reduce_probe.ts` (2026-12-21), which runs
    /// the original `reduceOrdering` on the same edge lists.
    #[test]
    fn kept_edges_equal_the_original() {
        let cases: Vec<(Vec<Edge>, Vec<usize>)> = vec![
            (
                vec![
                    e("ask#1", "ask#2", "data"),
                    e("ask#2", "hole#ee171321", "data"),
                ],
                vec![0, 1],
            ),
            (vec![e("world-read#1", "ask#1", "data")], vec![0]),
            (vec![e("phase#1", "phase#2", "data")], vec![0]),
            (
                vec![e("a", "b", "data"), e("b", "c", "data"), e("a", "c", "seq")],
                vec![0, 1],
            ),
            (
                vec![
                    e("scan", "plan", "seq"),
                    e("plan", "review", "seq"),
                    e("review", "judge", "seq"),
                    e("scan", "judge", "data"),
                    e("scan", "review", "seq"),
                ],
                vec![0, 1, 2, 3],
            ),
            (
                vec![
                    e("p", "r", "data"),
                    e("p", "q", "control"),
                    e("q", "r", "data"),
                    e("x", "y", "fifo"),
                    e("y", "z", "fifo"),
                    e("x", "z", "fifo"),
                    e("x", "w", "seq"),
                    e("w", "z", "seq"),
                ],
                vec![1, 2, 3, 4, 6, 7],
            ),
            (
                vec![
                    e("a", "b", "seq"),
                    e("b", "a", "seq"),
                    e("a", "c", "seq"),
                    e("b", "c", "seq"),
                    e("c", "a", "seq"),
                ],
                vec![0, 3, 4],
            ),
            (
                vec![
                    e("s1", "s2", "seq"),
                    e("s2", "s3", "seq"),
                    c("s3", "s1", Some("seq")),
                    c("s3", "s2", Some("seq")),
                    c("s2", "s1", Some("seq")),
                    c("s3", "s3", None),
                    c("s1", "s1", Some("seq")),
                ],
                vec![0, 1, 2, 5],
            ),
            (
                vec![
                    e("A", "B", "seq"),
                    e("B", "C", "seq"),
                    e("A", "C", "seq"),
                    c("C", "A", Some("seq")),
                    c("C", "B", Some("seq")),
                ],
                vec![0, 1, 3],
            ),
        ];
        for (edges, expected) in cases {
            assert_eq!(kept(&edges), expected, "{edges:?}");
        }
        assert_eq!(OrderKind::Control.rank(), 4);
        assert_eq!(OrderKind::Carry.rank(), 0);
    }
}

#[cfg(test)]
mod analyzer_host_tests {
    use super::*;

    #[test]
    fn recorded_graphs_decode_and_re_encode_to_the_same_bytes() {
        for (_, causality, flow, handoff) in ANALYZE_PROBE_GRAPHS {
            let graph: CausalityGraph = serde_json::from_str(causality).expect("causality");
            assert_eq!(serde_json::to_string(&graph).expect("encodes"), causality);
            let graph: ControlFlowGraph = serde_json::from_str(flow).expect("flow");
            assert_eq!(serde_json::to_string(&graph).expect("encodes"), flow);
            let graph: HandoffGraph = serde_json::from_str(handoff).expect("handoff");
            assert_eq!(serde_json::to_string(&graph).expect("encodes"), handoff);
        }
    }

    #[test]
    fn the_typed_decoders_read_the_members_of_a_result() {
        let (_, causality, flow, handoff) = ANALYZE_PROBE_GRAPHS[0];
        let result = AnalyzeResult {
            causality: serde_json::from_str(causality).ok(),
            core: None,
            declared_artifacts: Vec::new(),
            diagnostics: Vec::new(),
            flow: serde_json::from_str(flow).ok(),
            graph: None,
            handoff: serde_json::from_str(handoff).ok(),
            model_references: Vec::new(),
            ok: true,
        };
        assert_eq!(result.causality_graph().expect("causality").steps.len(), 3);
        assert_eq!(
            result
                .control_flow_graph()
                .expect("flow")
                .holes
                .expect("holes")
                .len(),
            1
        );
        assert_eq!(
            result.handoff_graph().expect("handoff").participants.len(),
            3
        );
    }

    #[test]
    fn probe_answers_round_trip_byte_for_byte() {
        for (_, json) in ANALYZE_PROBE_ANSWERS {
            let result: AnalyzeResult = serde_json::from_str(json).expect("decodes");
            assert_eq!(serde_json::to_string(&result).expect("encodes"), json);
        }
    }

    #[test]
    fn installed_analyzer_answers_and_absent_one_is_unavailable() {
        {
            let _guard = install_scripted_workflow_script_analyzer(None);
            assert_eq!(analyze_workflow_script("x"), Err(WorkflowHostUnavailable));
        }
        let _guard = install_scripted_workflow_script_analyzer(Some(&ANALYZE_PROBE_ANSWERS));
        let result = analyze_workflow_script(ANALYZE_PROBE_ANSWERS[1].0).expect("installed");
        assert!(result.ok);
        assert_eq!(result.model_references[0].name, "fast");
        assert_eq!(result.model_references[0].column, 20);
        let bad = analyze_workflow_script(ANALYZE_PROBE_ANSWERS[0].0).expect("installed");
        assert!(!bad.ok);
        assert_eq!(bad.diagnostics[0].code, 2322);
        assert!(bad.graph.is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn result_null_is_kept_apart_from_absent() {
        let with_null: NodeRecord = serde_json::from_str(
            r#"{"runId":"r","siteId":"ask#1","ordinal":1,"kind":"ask","inputHash":"h","status":"completed","result":null}"#,
        )
        .expect("valid node record");
        assert_eq!(with_null.result, Some(Value::Null));
        let absent: NodeRecord = serde_json::from_str(
            r#"{"runId":"r","siteId":"ask#1","ordinal":1,"kind":"ask","inputHash":"h","status":"running"}"#,
        )
        .expect("valid node record");
        assert_eq!(absent.result, None);
        let text = serde_json::to_string(&with_null).expect("serializable");
        assert!(
            text.ends_with(r#""status":"completed","result":null}"#),
            "{text}"
        );
    }

    #[test]
    fn error_json_keeps_unknown_codes_and_keys() {
        let text = r#"{"code":"FutureCode","message":"m","finalText":"t","later":1}"#;
        let error: WorkflowErrorJson = serde_json::from_str(text).expect("decodes");
        assert_eq!(error.code, WorkflowErrorCode::Other("FutureCode".into()));
        assert_eq!(serde_json::to_string(&error).expect("serializable"), text);
        assert_eq!(
            WorkflowErrorCode::parse("Interrupted"),
            WorkflowErrorCode::Interrupted
        );
        assert_eq!(
            WorkflowErrorCode::ArtifactPrimaryConflict.as_str(),
            "ArtifactPrimaryConflict"
        );
    }

    #[test]
    fn filters_and_report_items_read_both_forms() {
        let all: ListFilter<NodeKind> = serde_json::from_str("\"all\"").expect("all");
        assert_eq!(all, ListFilter::All);
        let some: ListFilter<NodeKind> =
            serde_json::from_str(r#"["ask","world-run"]"#).expect("list");
        assert_eq!(
            some,
            ListFilter::Only(vec![NodeKind::Ask, NodeKind::WorldRun])
        );
        let limit: ReportItems = serde_json::from_str(r#"{"limit":3}"#).expect("limit");
        assert_eq!(limit, ReportItems::Limit(3));
        assert_eq!(
            serde_json::to_string(&ReportItems::Limit(3)).expect("ser"),
            r#"{"limit":3}"#
        );
        assert_eq!(
            serde_json::to_string(&ALL_EVENTS).expect("ser"),
            r#"{"types":"all","reportItems":"all"}"#
        );
    }

    #[test]
    fn run_event_keeps_key_order_and_reads_its_type() {
        let text =
            r#"{"type":"node-settled","instance":{"siteId":"a","ordinal":1},"outcome":"ok"}"#;
        let event: RunEvent = serde_json::from_str(text).expect("object");
        assert_eq!(event.type_(), Some("node-settled"));
        assert_eq!(serde_json::to_string(&event).expect("ser"), text);
        assert!(RunEvent::from_value(Value::from(1)).is_err());
    }

    #[test]
    fn kinds_and_refs() {
        assert_eq!(NON_REPORT_NODE_KINDS.len() + 1, NODE_KINDS.len());
        assert_eq!(NodeKind::parse("world-read"), Some(NodeKind::WorldRead));
        assert_eq!(NodeKind::parse("x"), None);
        assert_eq!(ref_to_string("ask#3", 2), "ask#3@2");
    }
}
