//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/dynamic-workflow-run-settings-turn.ts` (123 lines).
//!
//! The settings turn of the GUI "configure" action: how it is recorded and what it says
//! (docs/dynamic-workflow/launch.md "The settings turn"). Split from
//! dynamic_workflow_run_settings.rs: there the order of decisions and side effects, here how the
//! change is told to the model and the session: the enqueue, the from/to of the two settings,
//! and the two canonical sentences (a revision made a new run / applied in place, same run).

use zc_contracts::events::session_events::SettingChange;
use zc_contracts::interfaces::dynamic_workflow_run_port::DynamicWorkflowRunSnapshot;
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::{Clock, SystemClock};
use zc_shared::uuid::uuidv7;
use zc_shared::zcode_protocol_v4::workflow_row_meta::{
    WorkflowLaunchMeta, WorkflowSettingsAmendMeta,
};

use crate::runtime::agent_runtime::AgentRuntime;
use crate::runtime::command_queue::{
    ControlOnlyTurnRuntimeCommand, RuntimeCommand, RuntimeCommandBase, RuntimeCommandPriority,
    create_runtime_command_id,
};
use crate::runtime::methods::runtime_command_queue::enqueue_runtime_command;

/// The normal form of a run's two settings: absent means the default (session model / default
/// concurrency).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RunSettings {
    /// `subagentModel?`.
    pub subagent_model: Option<String>,
    /// `maxConcurrency?`.
    pub max_concurrency: Option<i64>,
}

/// The turn argument of [`enqueue_settings_turn`].
#[derive(Debug, Clone)]
pub struct SettingsTurn {
    /// `text`.
    pub text: String,
    /// `meta` (`ReturnType<typeof boundWorkflowLaunchMeta>`).
    pub meta: WorkflowLaunchMeta,
    /// `titleInput`.
    pub title_input: String,
    /// `traceContext`.
    pub trace_context: TraceContext,
}

/// `enqueueSettingsTurn(turn)`: the settings turn is not written in the command handler: the
/// main agent may be in a turn and a user message cannot be inserted. It goes into the runtime
/// queue, runs at once when idle and after the current turn when busy; with the priority of a
/// notification, so before any notification of the new run.
pub fn enqueue_settings_turn(runtime: &AgentRuntime, turn: SettingsTurn) {
    let branch_generation = runtime.lock().branch_generation;
    let now = SystemClock::new().wall_ms();
    enqueue_runtime_command(
        runtime,
        RuntimeCommand::ControlOnlyTurn(Box::new(ControlOnlyTurnRuntimeCommand {
            base: RuntimeCommandBase {
                off_peak_execution_id: None,
                created_at: now,
                id: create_runtime_command_id(),
                priority: RuntimeCommandPriority::Next,
                trace_context: turn.trace_context,
            },
            branch_generation: branch_generation as u64,
            text: turn.text,
            title_input: turn.title_input,
            input_id: Some(uuidv7(now)),
            workflow_launch: turn.meta,
        })),
    );
}

/// `fromTo(from, to)`.
pub fn from_to<T>(from: Option<T>, to: Option<T>) -> SettingChange<T> {
    SettingChange { from, to }
}

/// The input of [`build_settings_message_text`].
#[derive(Debug, Clone)]
pub struct SettingsMessageTextInput {
    /// `name?`.
    pub name: Option<String>,
    /// `previous`.
    pub previous: String,
    /// `runId`.
    pub run_id: String,
    /// `superseded`.
    pub superseded: bool,
    /// `amend`.
    pub amend: WorkflowSettingsAmendMeta,
}

/// `buildSettingsMessageText(input)`: the model-facing canonical sentence of a settings turn
/// (English, not localized: it enters the provider transcript). Only changed settings are
/// named. The two outcomes fork on whether `amend.predecessorRunId` is present (absent = applied
/// in place).
pub fn build_settings_message_text(input: &SettingsMessageTextInput) -> String {
    let in_place = input.amend.predecessor_run_id.is_none();
    let name_part = match &input.name {
        None => String::new(),
        Some(name) => format!(" (\"{name}\")"),
    };
    let lead = format!(
        "Changed the settings of workflow run {}{} from the GUI: {}.",
        input.previous,
        name_part,
        settings_change_clauses(&input.amend, in_place).join("; ")
    );
    let closing = "Progress and results arrive as background notifications; do not amend, resume or restart it.";
    if in_place {
        let kept = if input
            .amend
            .max_concurrency
            .as_ref()
            .and_then(|bound| bound.to)
            .is_none()
        {
            format!("Run {} keeps running with no limit", input.previous)
        } else {
            format!("Run {} keeps running under the new limit", input.previous)
        };
        return [
            lead,
            format!("{kept}; nothing was stopped and no new run was started."),
            closing.to_string(),
        ]
        .join(" ");
    }
    let relation = if input.superseded {
        "supersedes"
    } else {
        "takes over from"
    };
    [
        lead,
        format!(
            "The same script continues as run {}, which {} run {} and imports everything run {} finished as cache.",
            input.run_id, relation, input.previous, input.previous
        ),
        closing.to_string(),
    ]
    .join(" ")
}

/// The "what changed" clauses. The in-place one names its subject in full ("at most n of
/// **its subagents**"): on that path no model clause comes first.
fn settings_change_clauses(amend: &WorkflowSettingsAmendMeta, in_place: bool) -> Vec<String> {
    let mut changes = Vec::new();
    if let Some(model) = &amend.subagent_model {
        changes.push(match &model.to {
            None => "its subagents are back on the session model".to_string(),
            Some(to) => format!("its subagents now run on {to}"),
        });
    }
    if let Some(bound) = &amend.max_concurrency {
        changes.push(match bound.to {
            None => "the limit on subagents at once is back to the default".to_string(),
            Some(to) if in_place => format!("at most {to} of its subagents run at once"),
            Some(to) => format!("at most {to} of them run at once"),
        });
    }
    changes
}

/// `runSettingsOfSnapshot(snapshot)`: both settings are "absent when none", so absent is the
/// default, the same reading as [`RunSettings`].
pub fn run_settings_of_snapshot(snapshot: &DynamicWorkflowRunSnapshot) -> RunSettings {
    RunSettings {
        subagent_model: snapshot.subagent_model.clone(),
        max_concurrency: snapshot.max_concurrency,
    }
}

/// Pinned by `lanes/t5/settings_turn_probe.ts` (run 2026-12-21).
#[cfg(test)]
mod tests {
    use zc_shared::zcode_protocol_v4::workflow_row_meta::{
        WorkflowSettingsAmendMaxConcurrency, WorkflowSettingsAmendSubagentModel,
    };

    use super::*;

    const CLOSING: &str = "Progress and results arrive as background notifications; do not amend, resume or restart it.";

    fn input(
        name: Option<&str>,
        run_id: &str,
        superseded: bool,
        amend: WorkflowSettingsAmendMeta,
    ) -> SettingsMessageTextInput {
        SettingsMessageTextInput {
            name: name.map(str::to_string),
            previous: "r1".to_string(),
            run_id: run_id.to_string(),
            superseded,
            amend,
        }
    }

    fn bound(from: Option<u64>, to: Option<u64>) -> Option<WorkflowSettingsAmendMaxConcurrency> {
        Some(WorkflowSettingsAmendMaxConcurrency { from, to })
    }

    fn model(from: Option<&str>, to: Option<&str>) -> Option<WorkflowSettingsAmendSubagentModel> {
        Some(WorkflowSettingsAmendSubagentModel {
            from: from.map(str::to_string),
            to: to.map(str::to_string),
        })
    }

    #[test]
    fn an_in_place_limit_change_keeps_the_run() {
        let amend = WorkflowSettingsAmendMeta {
            max_concurrency: bound(Some(2), Some(5)),
            ..WorkflowSettingsAmendMeta::default()
        };
        assert_eq!(
            build_settings_message_text(&input(None, "r1", false, amend)),
            format!(
                "Changed the settings of workflow run r1 from the GUI: at most 5 of its subagents run at once. Run r1 keeps running under the new limit; nothing was stopped and no new run was started. {CLOSING}"
            )
        );
        let amend = WorkflowSettingsAmendMeta {
            max_concurrency: bound(Some(2), None),
            ..WorkflowSettingsAmendMeta::default()
        };
        assert_eq!(
            build_settings_message_text(&input(Some("Build"), "r1", false, amend)),
            format!(
                "Changed the settings of workflow run r1 (\"Build\") from the GUI: the limit on subagents at once is back to the default. Run r1 keeps running with no limit; nothing was stopped and no new run was started. {CLOSING}"
            )
        );
    }

    #[test]
    fn a_revision_names_the_new_run() {
        let amend = WorkflowSettingsAmendMeta {
            predecessor_run_id: Some("r1".to_string()),
            subagent_model: model(None, Some("m-x")),
            max_concurrency: bound(None, Some(3)),
            ceiling: None,
        };
        assert_eq!(
            build_settings_message_text(&input(Some("W"), "r2", true, amend)),
            format!(
                "Changed the settings of workflow run r1 (\"W\") from the GUI: its subagents now run on m-x; at most 3 of them run at once. The same script continues as run r2, which supersedes run r1 and imports everything run r1 finished as cache. {CLOSING}"
            )
        );
        let amend = WorkflowSettingsAmendMeta {
            predecessor_run_id: Some("r1".to_string()),
            subagent_model: model(Some("m-x"), None),
            ..WorkflowSettingsAmendMeta::default()
        };
        assert_eq!(
            build_settings_message_text(&input(None, "r2", false, amend)),
            format!(
                "Changed the settings of workflow run r1 from the GUI: its subagents are back on the session model. The same script continues as run r2, which takes over from run r1 and imports everything run r1 finished as cache. {CLOSING}"
            )
        );
    }

    #[test]
    fn from_to_keeps_only_present_ends() {
        assert_eq!(
            serde_json::to_string(&from_to(None, Some(4))).expect("json"),
            r#"{"to":4}"#
        );
        assert_eq!(
            serde_json::to_string(&from_to(Some("a"), None)).expect("json"),
            r#"{"from":"a"}"#
        );
    }
}
