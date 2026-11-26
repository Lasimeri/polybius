//! Port of `packages/shared/src/off-peak-types.ts`: the domain types of off-peak tasks (a Z.ai
//! feature; the shapes and their small helpers are ported in full).
//!
//! off_peak_tasks live in tasks-index.sqlite. They share the scheduler process and the dispatch
//! pipeline with automations, but the table, the message types and the state machine are all
//! separate; never add fields to `ZCodeAutomation` for them. The sqlite columns are snake_case,
//! these are the cross-domain camelCase domain types.
//!
//! `x?: T | null` fields are `zc_json::Maybe<T>`.

use serde::{Deserialize, Serialize};
use zc_json::Maybe;

use crate::model_selection::ModelSelection;
use crate::zcode_protocol::index::{False, True};
use crate::zcode_task_types_core::{ZCodeTaskMode, literal_tag};

/// The six client execution states (the server admission states queued / ready / active /
/// expired / settled are another axis): queued = waiting in line for the server's ready;
/// paused = the user paused dispatch; running = executing (permission / elicitation waits inside
/// an ordinary session keep the aggregate state running); completed / failed / cancelled =
/// final.
///
/// The protocol module defines this enum with the same six literals for its schemas; the one
/// definition is shared so the crate root's glob re-exports stay unambiguous.
pub use crate::zcode_protocol::index::ZCodeOffPeakTaskStatus;

/// The final states: never left again (a state machine invariant).
pub const OFF_PEAK_TERMINAL_STATUSES: [ZCodeOffPeakTaskStatus; 3] = [
    ZCodeOffPeakTaskStatus::Completed,
    ZCodeOffPeakTaskStatus::Failed,
    ZCodeOffPeakTaskStatus::Cancelled,
];

/// Whether the status is final.
pub fn is_off_peak_terminal_status(status: ZCodeOffPeakTaskStatus) -> bool {
    OFF_PEAK_TERMINAL_STATUSES.contains(&status)
}

/// The stable error marker of an unusable ticket (server 400/3102: active expired after 3 h /
/// ready voided after 5 min / settled / not the owner). The zcode-cli adapter classifies that
/// business code as a non-retryable failure and embeds this marker in the error message; the old
/// host final-state compatibility branch takes a new number from it; resident execution asks
/// for a new ticket through strict lifecycle notifications and does not steer continuation by
/// error text. The compatibility marker stays stable; it has the same value as the constant of
/// the same name in apps/zcode-cli/packages/adapters/src/model/offpeak-retry.ts.
pub const OFF_PEAK_TICKET_EXPIRED_MARKER: &str = "off-peak-ticket-expired";

/// The off-peak provider shares the identity of the current account family; a task stores the
/// exact selection and never migrates silently across families.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OffPeakProviderIds {
    /// `zai`
    pub zai: &'static str,
    /// `bigmodel`
    pub bigmodel: &'static str,
}

/// `OFF_PEAK_PROVIDER_IDS`.
pub const OFF_PEAK_PROVIDER_IDS: OffPeakProviderIds = OffPeakProviderIds {
    zai: "account:zai-offpeak-idle-plan",
    bigmodel: "account:bigmodel-offpeak-idle-plan",
};

/// The provider family of an off-peak plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OffPeakProviderFamily {
    /// `"zai"`
    Zai,
    /// `"bigmodel"`
    Bigmodel,
}

/// The off-peak provider id of a family.
pub fn resolve_off_peak_provider_id(family: OffPeakProviderFamily) -> &'static str {
    match family {
        OffPeakProviderFamily::Zai => OFF_PEAK_PROVIDER_IDS.zai,
        OffPeakProviderFamily::Bigmodel => OFF_PEAK_PROVIDER_IDS.bigmodel,
    }
}

/// The real coding plan shapes the selected connection can offer to off-peak (zai / bigmodel
/// team plans are symmetric, with the zai-team kind).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OffPeakCodingPlanKind {
    /// `"zai-personal"`
    ZaiPersonal,
    /// `"bigmodel-personal"`
    BigmodelPersonal,
    /// `"bigmodel-team"`
    BigmodelTeam,
    /// `"zai-team"`
    ZaiTeam,
}

/// Why the coding plan cannot back off-peak. The renderer only consumes this result and never
/// reads JWTs or API keys. `connection_unavailable` covers a missing, disabled or expired provider
/// and an invalid team runtime key alike; none of these may fall back to another cached
/// connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OffPeakCodingPlanUnsupportedReason {
    /// `"provider_family_unselected"`
    ProviderFamilyUnselected,
    /// `"provider_family_api_key_mode"`
    ProviderFamilyApiKeyMode,
    /// `"provider_identity_mismatch"`
    ProviderIdentityMismatch,
    /// `"connection_unselected"`
    ConnectionUnselected,
    /// `"start_plan_not_supported"`
    StartPlanNotSupported,
    /// `"connection_unavailable"`
    ConnectionUnavailable,
    /// `"selection_changed"`
    SelectionChanged,
    /// `"jwt_missing"`
    JwtMissing,
}

/// The supported side of [`OffPeakCodingPlanSupport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OffPeakCodingPlanSupported {
    /// `supported: true`
    pub supported: True,
    /// The plan shape.
    pub kind: OffPeakCodingPlanKind,
    /// The provider family.
    pub provider_family: OffPeakProviderFamily,
    /// The provider.
    pub provider_id: String,
}

/// The unsupported side of [`OffPeakCodingPlanSupport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OffPeakCodingPlanUnsupported {
    /// `supported: false`
    pub supported: False,
    /// Why.
    pub reason: OffPeakCodingPlanUnsupportedReason,
}

/// The redacted support boundary of the coding plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OffPeakCodingPlanSupport {
    /// `supported: true`
    Supported(OffPeakCodingPlanSupported),
    /// `supported: false`
    Unsupported(OffPeakCodingPlanUnsupported),
}

/// An immediate snapshot of the server's take-a-number quota. Only used to judge whether a new
/// ticket can be created; the real `POST /ticket` stays the final admission authority.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OffPeakTakeNumberAvailability {
    /// Whether a number can be taken now.
    pub can_take_number: bool,
    /// When no number can be taken: the earliest recovery time the server gave, Unix
    /// milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_take_at: Option<i64>,
}

/// Whether the error message carries [`OFF_PEAK_TICKET_EXPIRED_MARKER`].
pub fn is_off_peak_ticket_expired_error(message: Option<&str>) -> bool {
    message.is_some_and(|message| message.contains(OFF_PEAK_TICKET_EXPIRED_MARKER))
}

literal_tag!(
    /// `code: "repair-required"`.
    OffPeakRepairRequired => "repair-required"
);

/// The read-only diagnostic fact of an old record whose selection cannot be recovered reliably.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OffPeakModelSelectionIssue {
    /// `"repair-required"`
    pub code: OffPeakRepairRequired,
    /// The legacy model id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_model_id: Option<String>,
    /// The legacy reasoning level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub legacy_reasoning_level: Option<String>,
}

/// One off-peak task: creating it from the form takes a number and queues it; dispatch creates
/// a session through createTask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeOffPeakTask {
    /// The project.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub project_id: Maybe<String>,
    /// The host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    /// Fixed when the definition is created; does not follow later edits of the virtual project
    /// roots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_directories: Option<Vec<String>>,
    /// The local primary key, also the server task_id (stable across tickets, D26).
    pub off_peak_task_id: String,
    /// The Snowflake ticket_id the server returned; updated on every new number (continuation
    /// after the 3 h expiry / Continue taking a new one).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_ticket_id: Option<String>,
    /// The form's task title.
    pub title: String,
    /// The host conversation task id; filled after the first successful dispatch (form: a new
    /// session; created inside a session: the bound session's first run); non-empty = has run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    /// The run session. Filled after the first run for form-created tasks; tasks created inside
    /// a session write the current session id at creation, and the first run resumes that
    /// session instead of creating one. Continuation and interruption recovery resume the same
    /// session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The current title of the bound session (joined from tasks-index when listing; read-only,
    /// derived, never stored).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_title: Option<String>,
    /// The form's instructions.
    pub prompt: String,
    /// All four permission levels are open, mapped to the existing task mode; `"default"` (Ask
    /// for approval) by default.
    pub permission_mode: ZCodeTaskMode,
    /// The structured submission selection fixed when creation was accepted.
    ///
    /// Old database records may only have model / thought_level and read as empty for now;
    /// such tasks must stay for the user to repair, but cannot be scheduled until a full
    /// selection is back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The read-only diagnostic fact when an old record's selection cannot be recovered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection_issue: Option<OffPeakModelSelectionIssue>,
    /// `workspaceIdentity?.trim() || workspacePath`.
    pub workspace_key: String,
    /// The workspace.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The status.
    pub status: ZCodeOffPeakTaskStatus,
    /// The FIFO key (the server's authoritative order follows the numbers taken; locally only
    /// for display and dispatch ordering).
    pub queued_at: i64,
    /// When it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    /// When it ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    /// Why it failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
    /// For the completion notice and the status bar; reuses the existing task diff fill.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files_changed: Option<u64>,
    /// When the server acked the final-state settlement; absent = not settled, the outbox
    /// reports it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settled_at: Option<i64>,
    /// When the user deleted the local History row. Only controls History visibility; deletes
    /// no task or session and clears no execution field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history_deleted_at: Option<i64>,
    // -- the server sync snapshot (written by the host's offPeakTaskSync, read across processes
    // by the scheduler) --
    /// When a number was taken (the `POST /ticket` ack); absent = no number yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub registered_at: Option<i64>,
    /// The server's ready (coarse valve): true = the off-peak window is open and the number came
    /// up; the scheduler may claim and dispatch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedulable: Option<bool>,
    /// The queue position, UI "#N in queue".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_position: Option<u64>,
    /// The next poll (the interval comes from the server's next_poll_after).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_poll_at: Option<i64>,
    /// When it was created.
    pub created_at: i64,
    /// When it was updated.
    pub updated_at: i64,
}

/// The input of creating an off-peak task (the workspace is injected by the caller from the
/// context; the number is taken first in the service layer and only success is stored).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeOffPeakTaskCreateParams {
    /// The project.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub project_id: Maybe<String>,
    /// The host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_id: Option<String>,
    /// Fixed when the definition is created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_directories: Option<Vec<String>>,
    /// The title.
    pub title: String,
    /// The prompt.
    pub prompt: String,
    /// The permission mode.
    pub permission_mode: ZCodeTaskMode,
    /// The model selection.
    pub model_selection: ModelSelection,
    /// The workspace.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// Created inside a session: bound to the session it was created in, the first run resumes
    /// it (like CronCreate's targetTaskId). Not passed for form creation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound_session_id: Option<String>,
}

/// The stable ticket state the creation boundary returns; the same values as the server's
/// ticket states, without exposing the server ticket id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OffPeakTaskTicketInitialState {
    /// `"queued"`
    Queued,
    /// `"ready"`
    Ready,
    /// `"active"`
    Active,
    /// `"expired"`
    Expired,
    /// `"settled"`
    Settled,
    /// `"not_found"`
    NotFound,
}

/// Where creation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OffPeakTaskCreateFailureStage {
    /// `"client_validation"`
    ClientValidation,
    /// `"ticket_request"`
    TicketRequest,
    /// `"local_persist"`
    LocalPersist,
}

/// The category of a creation failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OffPeakTaskCreateErrorCategory {
    /// `"client_validation"`
    #[serde(rename = "client_validation")]
    ClientValidation,
    /// `"eligibility_3101"`
    #[serde(rename = "eligibility_3101")]
    Eligibility3101,
    /// `"quota_3103"`
    #[serde(rename = "quota_3103")]
    Quota3103,
    /// `"network"`
    #[serde(rename = "network")]
    Network,
    /// `"invalid_response"`
    #[serde(rename = "invalid_response")]
    InvalidResponse,
    /// `"local_persist"`
    #[serde(rename = "local_persist")]
    LocalPersist,
    /// `"unknown"`
    #[serde(rename = "unknown")]
    Unknown,
}

/// The success side of [`OffPeakTaskCreateResult`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OffPeakTaskCreateSuccess {
    /// `ok: true`
    pub ok: True,
    /// The task.
    pub task: ZCodeOffPeakTask,
    /// The ticket state.
    pub ticket_initial_state: OffPeakTaskTicketInitialState,
    /// The queue position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_position: Option<u64>,
    /// The provider's safe hostname.
    pub provider_name: String,
}

/// The failure side of [`OffPeakTaskCreateResult`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OffPeakTaskCreateFailure {
    /// `ok: false`
    pub ok: False,
    /// The stage.
    pub failure_stage: OffPeakTaskCreateFailureStage,
    /// The category.
    pub error_category: OffPeakTaskCreateErrorCategory,
    /// The business code.
    pub error_code: String,
    /// The provider's safe hostname.
    pub provider_name: String,
}

/// The discriminated union of the creation RPC. Failures keep only the stable category and
/// business code; raw errors and response bodies never cross the RPC. providerName is already
/// narrowed on the host side to an explicit safe hostname; full URLs are not allowed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OffPeakTaskCreateResult {
    /// `ok: true`
    Ok(Box<OffPeakTaskCreateSuccess>),
    /// `ok: false`
    Failed(OffPeakTaskCreateFailure),
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn helpers() {
        assert!(is_off_peak_terminal_status(
            ZCodeOffPeakTaskStatus::Cancelled
        ));
        assert!(!is_off_peak_terminal_status(ZCodeOffPeakTaskStatus::Paused));
        assert_eq!(
            resolve_off_peak_provider_id(OffPeakProviderFamily::Bigmodel),
            "account:bigmodel-offpeak-idle-plan"
        );
        assert!(is_off_peak_ticket_expired_error(Some(
            "x off-peak-ticket-expired y"
        )));
        assert!(!is_off_peak_ticket_expired_error(None));
    }

    #[test]
    fn shapes_round_trip() {
        let support = json!({"supported": false, "reason": "jwt_missing"});
        let typed: OffPeakCodingPlanSupport =
            serde_json::from_value(support.clone()).expect("typed");
        assert!(matches!(typed, OffPeakCodingPlanSupport::Unsupported(_)));
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), support);
        let failure = json!({"ok": false, "failureStage": "ticket_request",
            "errorCategory": "quota_3103", "errorCode": "3103", "providerName": "z.ai"});
        let typed: OffPeakTaskCreateResult =
            serde_json::from_value(failure.clone()).expect("typed");
        assert!(matches!(typed, OffPeakTaskCreateResult::Failed(_)));
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), failure);
    }
}
