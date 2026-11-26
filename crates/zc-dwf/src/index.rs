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
