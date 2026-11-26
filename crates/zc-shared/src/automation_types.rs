//! Port of `packages/shared/src/automation-types.ts`: the domain types of scheduled tasks
//! (automations).
//!
//! automation / automation_runs live in tasks-index.sqlite. These are the camelCase domain
//! types shared by services / cli / desktop / ui; the sqlite column names are snake_case.
//!
//! `x?: T | null` update fields are `zc_json::Maybe<T>` (absent = unchanged, `null` = clear).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_json::Maybe;

use crate::bots::bots::ZCodeAutomationBotDeliveryTarget;
use crate::model_selection::ModelSelection;
use crate::zcode_task_types_core::ZCodeTaskMode;

/// The total number of automation definitions one local task index keeps; every lifecycle
/// state counts.
pub const AUTOMATION_CREATE_LIMIT: usize = 20;
/// The error code of reaching [`AUTOMATION_CREATE_LIMIT`].
pub const AUTOMATION_CREATE_LIMIT_ERROR_CODE: &str = "AUTOMATION_CREATE_LIMIT_REACHED";

/// Whether an error (a string, or an error object's `message`) is the creation limit.
pub fn is_automation_create_limit_error(error: &Value) -> bool {
    let message = match error {
        Value::String(text) => text.as_str(),
        other => other.get("message").and_then(Value::as_str).unwrap_or(""),
    };
    message.contains(AUTOMATION_CREATE_LIMIT_ERROR_CODE)
}

/// The lifecycle of a whole automation (`"active" | "completed" | "failed" | "paused"`), the
/// unit of a custom repeat rule (`"minute" | "hourly" | "daily" | "weekly" | "monthly" |
/// "yearly"`) and how a monthly rule picks its day (`"date" | "weekday"`). The protocol module
/// already defines these three enums with the same literals for its schemas; one definition is
/// shared so the crate root's glob re-exports stay unambiguous.
///
/// `ZCodeAutomationIntervalUnit` is `ZCodeAutomationScheduleRule["unit"]`: the same set as the
/// schedule rule unit, but the session-side carrier is a controlled input (the model cannot
/// write a full scheduleRule); the service layer normalizes it into the authoritative
/// scheduleRule.
pub use crate::zcode_protocol::index::{
    ZCodeAutomationIntervalUnit, ZCodeAutomationLifecycleStatus, ZCodeAutomationMonthlyMode,
};

/// The dispatch state of an automation's current round (for UI / diagnostics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeAutomationDispatchStatus {
    /// `"idle"`
    Idle,
    /// `"claimed"`
    Claimed,
    /// `"dispatched"`
    Dispatched,
    /// `"failed_to_dispatch"`
    FailedToDispatch,
}

/// Where the workspace is; always local for now, remote is reserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeAutomationLocationKind {
    /// `"local"`
    Local,
    /// `"remote"`
    Remote,
}

/// What triggered a run: the schedule or run-now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeAutomationTrigger {
    /// `"schedule"`
    Schedule,
    /// `"manual"`
    Manual,
}

/// A custom repeat rule; cronExpr stays for compatible display, scheduling follows this rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomationScheduleRule {
    /// The unit.
    pub unit: ZCodeAutomationIntervalUnit,
    /// Every N units.
    pub interval: u64,
    /// The hour.
    pub hour: u64,
    /// The minute.
    pub minute: u64,
    /// The anchor (epoch milliseconds).
    pub anchor_at: i64,
    /// The weekdays.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekdays: Option<Vec<u64>>,
    /// The days of the month.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month_days: Option<Vec<u64>>,
    /// For yearly: human months 1 to 12. When absent, the month of anchorAt is used
    /// (compatible with old records without the field).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub months: Option<Vec<u64>>,
    /// How a monthly rule picks its day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_mode: Option<ZCodeAutomationMonthlyMode>,
}

/// The dispatch result of one run (scheduler-authoritative, drives retries). `skipped` means the
/// trigger window was missed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZCodeAutomationRunDispatchStatus {
    /// `"claimed"`
    Claimed,
    /// `"dispatched"`
    Dispatched,
    /// `"failed_to_dispatch"`
    FailedToDispatch,
    /// `"skipped"`
    Skipped,
}

/// The outcome of the session a run produced (written back by the session runtime, display
/// only).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZCodeAutomationRunOutcome {
    /// `"running"`
    Running,
    /// `"succeeded"`
    Succeeded,
    /// `"failed"`
    Failed,
    /// `"stopped"`
    Stopped,
}

/// One automation definition and its scheduling state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomation {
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
    /// The automation id.
    pub automation_id: String,
    /// The title.
    pub title: String,
    /// A 5-field cron in the local time zone.
    pub cron_expr: String,
    /// The prompt.
    pub prompt: String,
    /// Absent means the Select phase keeps following the workspace preference; present fixes
    /// the structured model intent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The permission mode passed to createTask on dispatch; the workspace default when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ZCodeTaskMode>,
    /// `workspaceIdentity?.trim() || workspacePath`.
    pub workspace_key: String,
    /// The workspace.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// A cron created in a session is bound to that task; every later trigger is delivered
    /// back to it instead of creating a session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_task_id: Option<String>,
    /// Where the workspace is.
    pub location_kind: ZCodeAutomationLocationKind,
    /// true = repeats forever; false = a limited number of runs (with maxRuns).
    pub recurring: bool,
    /// The most runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_runs: Option<u64>,
    /// The end of a custom repeat (the end of the chosen local day, epoch milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_at: Option<i64>,
    /// The custom repeat rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_rule: Option<ZCodeAutomationScheduleRule>,
    /// Whether the user explicitly deleted and reset the read-only schedule of a session-born
    /// automation on the management page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_edited_by_user: Option<bool>,
    /// The runs so far.
    pub run_count: u64,
    /// Whether it is enabled.
    pub enabled: bool,
    /// The lifecycle.
    pub lifecycle_status: ZCodeAutomationLifecycleStatus,
    /// The next run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_run_at: Option<i64>,
    /// The last run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<i64>,
    /// The dispatch state.
    pub dispatch_status: ZCodeAutomationDispatchStatus,
    /// The dispatch attempts.
    pub dispatch_attempts: u64,
    /// When to retry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_at: Option<i64>,
    /// The last error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// When it was created.
    pub created_at: i64,
    /// When it was updated.
    pub updated_at: i64,
}

/// The parts of a run id; `scheduled_at` only for scheduled triggers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomationRunIdParts {
    /// The automation.
    pub automation_id: String,
    /// The trigger.
    pub trigger: ZCodeAutomationTrigger,
    /// The theoretical trigger time of the round embedded in the run id (Unix milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_at: Option<i64>,
}

/// The single parser of the run id contract (see [`ZCodeAutomationRun::run_id`]); the desktop
/// host / scheduler and the CLI never guess the format from strings themselves. Inputs matching
/// neither declared format give `None`.
pub fn parse_automation_run_id(run_id: &str) -> Option<ZCodeAutomationRunIdParts> {
    let separator = run_id.find(':').filter(|index| *index > 0)?;
    let automation_id = run_id[..separator].to_owned();
    let rest = &run_id[separator + 1..];
    if let Some(manual) = rest.strip_prefix("manual:") {
        return (!manual.is_empty()).then_some(ZCodeAutomationRunIdParts {
            automation_id,
            trigger: ZCodeAutomationTrigger::Manual,
            scheduled_at: None,
        });
    }
    let scheduled_at = zc_json::number::parse_js_number(rest);
    if !zc_json::number::is_safe_integer(scheduled_at) || scheduled_at <= 0.0 {
        return None;
    }
    Some(ZCodeAutomationRunIdParts {
        automation_id,
        trigger: ZCodeAutomationTrigger::Schedule,
        // A safe integer: exact in i64.
        scheduled_at: Some(scheduled_at as i64),
    })
}

/// The history of one trigger, also the idempotency ledger of run ids.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomationRun {
    /// `automationId:scheduledAt` or `automationId:manual:uuid`.
    pub run_id: String,
    /// The automation.
    pub automation_id: String,
    /// The workspace key.
    pub workspace_key: String,
    /// The theoretical trigger time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled_at: Option<i64>,
    /// The trigger.
    pub trigger: ZCodeAutomationTrigger,
    /// Fixed once Select becomes Submission; dispatch retries of the same run never re-read the
    /// workspace preference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The dispatch result.
    pub dispatch_status: ZCodeAutomationRunDispatchStatus,
    /// The outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<ZCodeAutomationRunOutcome>,
    /// Filled after a successful dispatch, for jumping to the history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The attempts.
    pub attempts: u64,
    /// When it was created.
    pub created_at: i64,
    /// When it was updated.
    pub updated_at: i64,
}

/// The input of creating an automation (the workspace is injected by the caller from the
/// session context).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomationCreateParams {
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
    /// The cron expression.
    pub cron_expr: String,
    /// Creation only: the service layer turns it into cronExpr from the real current time; it
    /// is not stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_delay_minutes: Option<u64>,
    /// The prompt.
    pub prompt: String,
    /// The model selection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The permission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ZCodeTaskMode>,
    /// The workspace.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// Injected by the runtime when created inside a session; the model cannot control it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_task_id: Option<String>,
    /// Injected by the host for bot sessions; only for the scheduler's final push, never in the
    /// UI display model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_delivery_target: Option<ZCodeAutomationBotDeliveryTarget>,
    /// Whether it repeats forever.
    pub recurring: bool,
    /// The most runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_runs: Option<u64>,
    /// The end.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_at: Option<i64>,
    /// The custom repeat rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_rule: Option<ZCodeAutomationScheduleRule>,
    /// The session-side custom repeat carrier. Every N minutes / hours / days / weeks / months /
    /// years is submitted as intervalUnit + interval together; the service layer normalizes the
    /// real interval into the authoritative scheduleRule, cronExpr is only a valid compatible
    /// display. Mutually exclusive with scheduleRule and relativeDelayMinutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_unit: Option<ZCodeAutomationIntervalUnit>,
    /// An integer interval of 1 to 200, paired with intervalUnit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<u64>,
}

/// The editable fields of an automation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomationUpdateParams {
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The cron expression.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cron_expr: Option<String>,
    /// The prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Absent = unchanged; `null` = cleared, back to the workspace preference.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub model_selection: Maybe<ModelSelection>,
    /// Absent = unchanged; `null` = cleared, back to the workspace default permission mode.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub mode: Maybe<ZCodeTaskMode>,
    /// Whether it repeats forever.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurring: Option<bool>,
    /// Absent = usually unchanged; with recurring=true the domain layer clears the old limit;
    /// an explicit `null` must come with recurring=true.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub max_runs: Maybe<u64>,
    /// Absent = unchanged; `null` = never ends.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub end_at: Maybe<i64>,
    /// Absent = unchanged; `null` = back to a plain cron.
    #[serde(default, skip_serializing_if = "Maybe::is_absent")]
    pub schedule_rule: Maybe<ZCodeAutomationScheduleRule>,
    /// The session-side custom repeat carrier (as on create). intervalUnit + interval are
    /// submitted together; the service layer normalizes them into the authoritative scheduleRule
    /// (anchorAt reset to the time of this change). Absent = unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_unit: Option<ZCodeAutomationIntervalUnit>,
    /// An integer interval of 1 to 200, paired with intervalUnit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<u64>,
    /// Only written by the management page when the user really changes the schedule; absent
    /// keeps the original source state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_edited_by_user: Option<bool>,
}

/// The execution directories the host resolved when the definition was created; dispatch only
/// reads this snapshot and never resolves project roots again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectExecutionSnapshot {
    /// The project, `null` for none.
    pub project_id: Option<String>,
    /// The host.
    pub host_id: String,
    /// The workspace.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The additional directories.
    pub additional_directories: Vec<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn run_ids_parse_both_formats() {
        assert_eq!(
            parse_automation_run_id("auto-1:1700000000000"),
            Some(ZCodeAutomationRunIdParts {
                automation_id: "auto-1".to_owned(),
                trigger: ZCodeAutomationTrigger::Schedule,
                scheduled_at: Some(1_700_000_000_000),
            })
        );
        assert_eq!(
            parse_automation_run_id("auto-1:manual:uuid").map(|parts| parts.trigger),
            Some(ZCodeAutomationTrigger::Manual)
        );
        for bad in [
            ":1",
            "auto-1:manual:",
            "auto-1:0",
            "auto-1:1.5",
            "auto-1:abc",
            "noseparator",
        ] {
            assert_eq!(parse_automation_run_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn limit_errors_and_update_params() {
        assert!(is_automation_create_limit_error(&json!(
            "AUTOMATION_CREATE_LIMIT_REACHED: 20"
        )));
        assert!(is_automation_create_limit_error(
            &json!({"message": "x AUTOMATION_CREATE_LIMIT_REACHED"})
        ));
        assert!(!is_automation_create_limit_error(&json!(5)));
        let update: ZCodeAutomationUpdateParams =
            serde_json::from_value(json!({"modelSelection": null, "maxRuns": 3})).expect("typed");
        assert_eq!(update.model_selection, Maybe::Null);
        assert_eq!(update.max_runs, Maybe::Value(3));
        assert_eq!(update.end_at, Maybe::Absent);
        assert_eq!(
            serde_json::to_value(&update).expect("serializes"),
            json!({"modelSelection": null, "maxRuns": 3})
        );
    }
}
