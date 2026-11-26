//! Port of `packages/shared/src/zcode-protocol-v4/workflow-row-meta.ts`: the row-level metadata
//! of workflow turns (the turnHeader / userInput members of rows.ts).
//!
//! Split out of rows.ts: the three schemas of the notification manifest, the background result
//! attribution and the direct launch pushed rows.ts over the max-lines limit (the same precedent
//! as create-workflow-display.ts: feature-level schemas get a module of their own). The public
//! names do not change: rows.ts re-exports them as they are, and both the `@zcode/shared` barrel
//! and relative imports keep working.
//!
//! Differences from the TypeScript: `.optional().catch(undefined)` is `.optional().catch_(null)`
//! (a `zc_schema` catch value is a JSON value) and the typed struct reads the `null` as an absent
//! field; inline `z.enum` and nested objects get named types; the members of the notification
//! union are structs carrying their own literal `kind`.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_json::utf16;
use zc_schema::{
    Schema, array, discriminated_union, enum_, literal, number, object, record, string, unknown,
};

use super::create_workflow_display::{
    ToolCallCreateWorkflowDisplay, tool_call_create_workflow_display_schema,
};
use super::workflow_artifacts::WorkflowRunArtifactKind;
use super::workflow_runs::{WORKFLOW_RUNS_LIMITS, WorkflowRunStopReason};
use crate::zcode_task_types_core::{js_number_opt, literal_tag, tagged_union};

// The structured payload of workflow notifications.
// Minted and bounded by the emitting side; parsing it back out of the model-facing notification
// text is forbidden. The bound principle: the payload travels with the turnHeader row through the
// protocol + snapshot, and truncation is honest (resultTruncated / count != shown means the
// preview is partial, the whole is available through the run id). Batch turns deliberately carry
// none (one manifest per turn does not hold for a batch).

/// `workflowNotificationMetaSchema`.
pub fn workflow_notification_meta_schema() -> Schema {
    discriminated_union(
        "kind",
        vec![
            object([
                ("kind", literal("terminal")),
                ("status", enum_(&["completed", "errored", "stopped"])),
                // Present only when `status === "stopped"`.
                (
                    "stopReason",
                    enum_(&["user", "model", "provider", "interrupted", "superseded"]).optional(),
                ),
                ("summary", string().min(1).max(500)),
                ("result", string().max(4000).optional()),
                ("resultForm", enum_(&["prose", "json"]).optional()),
                ("resultTruncated", literal(true).optional()),
                ("error", string().max(2000).optional()),
                (
                    "reports",
                    object([
                        ("count", number().int().nonnegative()),
                        ("shown", number().int().nonnegative()),
                        ("preview", array(string().max(500)).max(8)),
                    ])
                    .optional(),
                ),
                // The chip payload of user-facing artifacts.
                // Terminology: an artifact here is an output the script publishes for the user
                // through `artifact.*`, unrelated to `result` on the same payload (the script's
                // top-level return value, which the engine also calls an artifact).
                // Only the fields a chip can draw: byte and entry counts are visible once the side
                // panel opens, they do not fit on a chip.
                // Bound 8; beyond it (including those filtered out by kind) artifactsTruncated is
                // set; the 120 of title equals ARTIFACT_CAPS.maxTitleLength and the emitting side
                // truncates in place.
                // The exception is the deliverable (`primary`) entry: it also carries
                // `description` (at most 500, like ARTIFACT_CAPS), because the completion card
                // draws it as a deliverable line with text, and on a cold transcript only this
                // payload can be read. The primary one comes first in the list.
                (
                    "artifacts",
                    array(object([
                        ("id", string().min(1).max(64)),
                        (
                            "kind",
                            enum_(&["file", "markdown", "chart", "table", "metrics", "board"]),
                        ),
                        ("title", string().max(120).optional()),
                        ("version", number().int().positive()),
                        ("contentType", string().max(255).optional()),
                        ("primary", literal(true).optional()),
                        ("description", string().max(500).optional()),
                    ]))
                    .max(8)
                    .optional(),
                ),
                ("artifactsTruncated", literal(true).optional()),
                ("durationMs", number().nonnegative().optional()),
            ]),
            object([
                ("kind", literal("escalation")),
                ("qid", string().min(1)),
                ("actor", string().min(1)),
                ("question", string().min(1).max(4000)),
                ("context", string().max(4000).optional()),
                ("askedAt", number().optional()),
            ]),
            // A hole (the `hole` kind of docs/dynamic-workflow/transcript-and-notifications.md "The
            // payload"): the run reached an open `hole<T>()`, that branch is parked and the main
            // agent owes a piece of code. `type` is the type text the author wrote (`Plan`);
            // `before` / `after` are the phase names on both sides of the hole; `draftPath` /
            // `line` point at the line of the draft file where the hole is. prompt has the same
            // 4000 bound as escalation questions, cut by the emitting side first. Named like the
            // contract (mirrored by hand on the apps/zcode-cli contracts side).
            object([
                ("kind", literal("hole")),
                ("siteId", string().min(1).max(64)),
                ("ordinal", number().int().nonnegative()),
                ("name", string().min(1).max(128)),
                ("type", string().min(1).max(128)),
                ("prompt", string().max(4000).optional()),
                ("draftPath", string().max(1024).optional()),
                ("line", number().int().positive().optional()),
                ("before", string().max(128).optional()),
                ("after", string().max(128).optional()),
                ("reachedAt", number().optional()),
            ]),
            // A run-level stall: one per stall segment, not a terminal state.
            object([
                ("kind", literal("stall")),
                ("sinceMs", number().int().nonnegative()),
                ("reason", string().max(64).optional()),
                ("cap", number().int().nonnegative().optional()),
            ]),
        ],
    )
}

literal_tag!(
    /// `kind: "terminal"`.
    WorkflowNotificationTerminalKind => "terminal"
);
literal_tag!(
    /// `kind: "escalation"`.
    WorkflowNotificationEscalationKind => "escalation"
);
literal_tag!(
    /// `kind: "hole"`.
    WorkflowNotificationHoleKind => "hole"
);
literal_tag!(
    /// `kind: "stall"`.
    WorkflowNotificationStallKind => "stall"
);

crate::wire_string_enum! {
    /// The terminal status of a notified run.
    pub enum WorkflowNotificationTerminalStatus {
        /// `"completed"`
        Completed = "completed",
        /// `"errored"`
        Errored = "errored",
        /// `"stopped"`
        Stopped = "stopped",
    }
}

crate::wire_string_enum! {
    /// How the result text is formed.
    pub enum WorkflowNotificationResultForm {
        /// `"prose"`
        Prose = "prose",
        /// `"json"`
        Json = "json",
    }
}

/// The report summary of a terminal notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNotificationReports {
    /// How many reports the run made.
    pub count: u64,
    /// How many are previewed.
    pub shown: u64,
    /// The previews.
    pub preview: Vec<String>,
}

/// One artifact chip of a terminal notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNotificationArtifact {
    /// The artifact id.
    pub id: String,
    /// The artifact kind.
    pub kind: WorkflowRunArtifactKind,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The version.
    pub version: u64,
    /// The content type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// `true` for the deliverable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<bool>,
    /// The description of the deliverable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// The `terminal` notification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNotificationTerminalMeta {
    /// `"terminal"`.
    pub kind: WorkflowNotificationTerminalKind,
    /// The terminal status.
    pub status: WorkflowNotificationTerminalStatus,
    /// Present only when `status === "stopped"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<WorkflowRunStopReason>,
    /// The summary.
    pub summary: String,
    /// The result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<String>,
    /// How the result is formed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_form: Option<WorkflowNotificationResultForm>,
    /// `true` when the result was truncated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result_truncated: Option<bool>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The report summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reports: Option<WorkflowNotificationReports>,
    /// The artifact chips.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifacts: Option<Vec<WorkflowNotificationArtifact>>,
    /// `true` when chips were left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifacts_truncated: Option<bool>,
    /// The run duration.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub duration_ms: Option<f64>,
}

/// The `escalation` notification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNotificationEscalationMeta {
    /// `"escalation"`.
    pub kind: WorkflowNotificationEscalationKind,
    /// The question id.
    pub qid: String,
    /// The asking actor.
    pub actor: String,
    /// The question.
    pub question: String,
    /// The context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
    /// When it was asked.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub asked_at: Option<f64>,
}

/// The `hole` notification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNotificationHoleMeta {
    /// `"hole"`.
    pub kind: WorkflowNotificationHoleKind,
    /// The site id.
    pub site_id: String,
    /// The ordinal.
    pub ordinal: u64,
    /// The hole name.
    pub name: String,
    /// The type text.
    #[serde(rename = "type")]
    pub type_: String,
    /// The prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// The draft file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_path: Option<String>,
    /// The line in the draft file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// The phase before the hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    /// The phase after the hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after: Option<String>,
    /// When it was reached.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "js_number_opt"
    )]
    pub reached_at: Option<f64>,
}

/// The `stall` notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowNotificationStallMeta {
    /// `"stall"`.
    pub kind: WorkflowNotificationStallKind,
    /// How long it has stalled.
    pub since_ms: u64,
    /// Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The cap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<u64>,
}

tagged_union! {
    /// The type inferred from [`workflow_notification_meta_schema`].
    pub enum WorkflowNotificationMeta ("kind") {
        /// `kind: "terminal"`.
        Terminal(WorkflowNotificationTerminalMeta) = "terminal",
        /// `kind: "escalation"`.
        Escalation(WorkflowNotificationEscalationMeta) = "escalation",
        /// `kind: "hole"`.
        Hole(WorkflowNotificationHoleMeta) = "hole",
        /// `kind: "stall"`.
        Stall(WorkflowNotificationStallMeta) = "stall",
    }
}

// The reminder while the main agent is idle and a run still owes a decision
// (docs/dynamic-workflow/transcript-and-notifications.md "Reminding an idle main agent"): one per
// run, carrying only the counts at the moment it was sent and the longest wait; the text of each
// decision is on its own escalation / hole row, this row does not repeat it and does not flip
// with later state.
//
// It is an **independent key** on originMeta, not a member of the union above (the same document,
// "The payload"). It used to be `kind: "blocked"`: one more member of the closed set, and clients
// that did not know it (the mobile remote page is deployed separately and can be older than the
// CLI) failed to parse the whole frame; the forced snapshot holds the same row and failed again,
// so the whole session could not be opened. An unknown **key** is merely stripped, and the row
// falls back to the bare title. So new notification kinds always get a new optional key, and this
// union gets no more members.

/// `workflowBlockedMetaSchema`.
pub fn workflow_blocked_meta_schema() -> Schema {
    object([
        ("questions", number().int().nonnegative()),
        ("holes", number().int().nonnegative()),
        ("sinceMs", number().int().nonnegative()),
    ])
}

/// The type inferred from [`workflow_blocked_meta_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowBlockedMeta {
    /// Open questions.
    pub questions: u64,
    /// Open holes.
    pub holes: u64,
    /// The longest wait.
    pub since_ms: u64,
}

/// `backgroundResultOriginMetaSchema`.
pub fn background_result_origin_meta_schema() -> Schema {
    object([
        // The three values stay in sync with BackgroundResultOriginMeta of the contracts.
        // "workflow" is a dynamic-workflow run (workId equals runId), reusing the whole
        // background notification pipeline.
        ("backgroundSource", enum_(&["bash", "subagent", "workflow"])),
        ("workId", string().min(1)),
        ("title", string().min(1)),
        // Present only on single-notification turns with backgroundSource === "workflow"; zod
        // strips unknown keys, so leaving it out here silently drops it along the whole chain;
        // this field is the only data source of the manifest rendering.
        (
            "workflowNotification",
            workflow_notification_meta_schema().optional(),
        ),
        // The reminder payload; at most one of it and workflowNotification is present.
        // `.catch(undefined)`: should its shape change one day, a client that knows this key
        // treats it as absent (a bare title row) instead of dropping the whole frame.
        (
            "workflowBlocked",
            workflow_blocked_meta_schema()
                .optional()
                .catch_(Value::Null),
        ),
    ])
}

crate::wire_string_enum! {
    /// Where a background result comes from.
    pub enum BackgroundResultSource {
        /// `"bash"`
        Bash = "bash",
        /// `"subagent"`
        Subagent = "subagent",
        /// `"workflow"`
        Workflow = "workflow",
    }
}

/// The type inferred from [`background_result_origin_meta_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundResultOriginMeta {
    /// The background source.
    pub background_source: BackgroundResultSource,
    /// The work id.
    pub work_id: String,
    /// The title.
    pub title: String,
    /// The notification manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_notification: Option<WorkflowNotificationMeta>,
    /// The reminder payload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workflow_blocked: Option<WorkflowBlockedMeta>,
}

// The launch turn metadata of a direct launch.
// The GUI launches a saved workflow directly in a new session with the hub's "run", and the agent
// mints a controlOnly turn; the turnHeader and userInput of that turn both project with
// origin: "workflowLaunch" and each carry this metadata. Cold restore (message metadata) and live
// projection (TurnStarted payload) take the same copy, cold and hot have the same shape.
// The same bound principle as workflowNotificationMetaSchema: minted by the emitting side,
// bounded, honest truncation; the full script / diagnostics are available in the detail side
// panel through runId, the card draws only this fixed-length summary.
// Deliberately not reusing the backgroundSource shape of backgroundResultOriginMeta: that is
// "background notification attribution", this is "a launch the user started from the hub";
// different meanings, independent shapes, so the two do not drag each other when they evolve.
fn workflow_subagent_model_text_schema() -> Schema {
    string()
        .min(1)
        .max(WORKFLOW_RUNS_LIMITS.max_subagent_model_length)
}

// The settings turn: the user changed settings in the "configure" of a run card / detail page,
// the agent revised a new run from the same script, and recorded this with a controlOnly turn of
// the same shape as a direct launch. This block says **what changed**: only the changed settings
// are present; a missing from / to end of an item means that end is the default (model = the
// session model, bound = the default concurrency). `ceiling` is the default concurrency D (the key
// name predates "default concurrency" and is kept for old ends), for readings like "default 13 ->
// 4".

/// `workflowSettingsAmendMetaSchema`.
pub fn workflow_settings_amend_meta_schema() -> Schema {
    object([
        // Which run this revises. **Absent = took effect in place**
        // (docs/dynamic-workflow/concurrency.md): when only the concurrency bound changed and the
        // run was in flight, that "configure" neither stops this run nor starts another, so there
        // is no predecessor to point at; `runId` is the adjusted one itself. The renderer then
        // shows only that line and no card (two cards for one run would read as two runs).
        // A recorded skew (the same class as scope / path below): on old desktops it is required,
        // and an in-place settings turn fails to parse there and the whole row is dropped; what is
        // dropped is one line of record, the run card and the run itself are unaffected.
        ("predecessorRunId", string().min(1).max(128).optional()),
        (
            "subagentModel",
            object([
                ("from", workflow_subagent_model_text_schema().optional()),
                ("to", workflow_subagent_model_text_schema().optional()),
            ])
            .optional(),
        ),
        (
            "maxConcurrency",
            object([
                ("from", number().int().positive().optional()),
                ("to", number().int().positive().optional()),
            ])
            .optional(),
        ),
        ("ceiling", number().int().positive().optional()),
    ])
}

/// The from / to of the subagent model in a settings turn.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSettingsAmendSubagentModel {
    /// Before (absent = the session model).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// After (absent = the session model).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
}

/// The from / to of the concurrency bound in a settings turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSettingsAmendMaxConcurrency {
    /// Before (absent = the default concurrency).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u64>,
    /// After (absent = the default concurrency).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<u64>,
}

/// The type inferred from [`workflow_settings_amend_meta_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSettingsAmendMeta {
    /// The revised run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predecessor_run_id: Option<String>,
    /// The subagent model change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_model: Option<WorkflowSettingsAmendSubagentModel>,
    /// The concurrency bound change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrency: Option<WorkflowSettingsAmendMaxConcurrency>,
    /// The default concurrency D.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<u64>,
}

/// `workflowLaunchMetaSchema`.
pub fn workflow_launch_meta_schema() -> Schema {
    object([
        // runId equals workId: drives the live status / step count of the launch turn's run
        // card, and is the join key of cancel / resume / the detail side panel.
        ("runId", string().min(1).max(128)),
        // The launch-<uuid> prefix (unlike model tool call ids); the same id as the synthetic
        // CreateWorkflow toolCall.
        ("toolCallId", string().min(1).max(128)),
        // The workflow name of the resolve result (filled in by the agent; neither the user nor
        // the model can invent one). Always present for hub launches; a settings turn takes the
        // adjusted run's own name, and a run that never got a name has none: the card and side
        // panel use the fallback word like for any nameless run, instead of a run id as title.
        ("name", string().min(1).max(200).optional()),
        // scope / path belong to hub launches only: a settings turn (`amend` below) changes an
        // existing run and has no saved file to point at.
        // A recorded skew: on old desktops both are required, and a settings turn of a new CLI
        // fails to parse there and the whole row is dropped (the same class as adding a value to
        // the closed origin set); hub launch turns always have both and are unaffected.
        ("scope", enum_(&["project", "global"]).optional()),
        // The path of the matched script on disk; only for details / diagnostics, the card does
        // not show it. 1024 covers deep global / project paths.
        ("path", string().min(1).max(1024).optional()),
        // The argument key / value table (the card's render source). Bounded: serialized at most
        // 4 KB, the same bound as TurnStartedPayload on the contracts side, so a big object is
        // not stuffed into every persisted message and live event.
        (
            "args",
            record(string(), unknown())
                .refine(
                    |value| utf16::len(&zc_json::stringify::to_string(value)) <= 4096,
                    "workflowLaunch.args JSON must be \u{2264} 4096 bytes",
                )
                .optional(),
        ),
        // The description line (if any); the same text as the argument dialog / hub card, 500
        // like the notification summary.
        ("description", string().max(500).optional()),
        // The create_workflow display compiled before the launch (bounded causal graph +
        // diagnostics): the run detail side panel finds the "origin row" by toolCallId to take the
        // graph; a direct launch has no tool row, so the graph comes from here. The same schema as
        // the tool row display. Likewise no gate: a graph that fails to parse only leaves this row
        // without a graph and does not reject the whole frame (see the comment in toolDisplay.ts).
        (
            "display",
            tool_call_create_workflow_display_schema()
                .optional()
                .catch_(Value::Null),
        ),
        // The script text this run actually executes (the Script area of the side panel),
        // corresponding to input.script of the tool row; the bound equals
        // WORKFLOW_LAUNCH_SCRIPT_MAX_CHARS of the contracts.
        ("script", string().max(256_000).optional()),
        // Only on settings turns: which run this run was revised from with "configure", and what
        // changed.
        ("amend", workflow_settings_amend_meta_schema().optional()),
    ])
}

crate::wire_string_enum! {
    /// Where a launched saved workflow lives.
    pub enum WorkflowLaunchScope {
        /// `"project"`
        Project = "project",
        /// `"global"`
        Global = "global",
    }
}

/// The type inferred from [`workflow_launch_meta_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowLaunchMeta {
    /// The run id.
    pub run_id: String,
    /// The tool call id.
    pub tool_call_id: String,
    /// The workflow name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The scope of the saved workflow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<WorkflowLaunchScope>,
    /// The script path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The compiled display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<ToolCallCreateWorkflowDisplay>,
    /// The script text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// The settings change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amend: Option<WorkflowSettingsAmendMeta>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn notification_members_round_trip() {
        let cases = [
            json!({"kind": "terminal", "status": "stopped", "stopReason": "user",
                "summary": "s", "reports": {"count": 2, "shown": 1, "preview": ["p"]},
                "artifacts": [{"id": "a", "kind": "board", "version": 1, "primary": true}],
                "durationMs": 1.5}),
            json!({"kind": "escalation", "qid": "q", "actor": "a", "question": "?",
                "askedAt": 3}),
            json!({"kind": "hole", "siteId": "s", "ordinal": 0, "name": "n", "type": "Plan",
                "line": 4}),
            json!({"kind": "stall", "sinceMs": 10, "cap": 2}),
        ];
        for value in cases {
            let parsed = workflow_notification_meta_schema()
                .parse(&value)
                .expect("valid");
            let typed: WorkflowNotificationMeta =
                zc_schema::typed::from_value(parsed.clone()).expect("deserializes");
            assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        }
        assert!(
            !workflow_notification_meta_schema()
                .safe_parse(&json!({"kind": "blocked"}))
                .success
        );
    }

    #[test]
    fn origin_meta_catches_a_bad_reminder_and_launch_bounds_args() {
        let parsed = background_result_origin_meta_schema()
            .parse(
                &json!({"backgroundSource": "workflow", "workId": "w", "title": "t",
                "workflowBlocked": {"questions": -1}}),
            )
            .expect("valid");
        let typed: BackgroundResultOriginMeta =
            zc_schema::typed::from_value(parsed).expect("deserializes");
        assert_eq!(typed.workflow_blocked, None);
        let launch = json!({"runId": "r", "toolCallId": "launch-1", "scope": "project",
            "args": {"x": "y".repeat(5000)}});
        let error = workflow_launch_meta_schema()
            .parse(&launch)
            .expect_err("args too large");
        assert!(
            error
                .to_string()
                .contains("workflowLaunch.args JSON must be")
        );
        let ok = json!({"runId": "r", "toolCallId": "launch-1", "display": {"bogus": 1},
            "amend": {"maxConcurrency": {"to": 4}, "ceiling": 13}});
        let parsed = workflow_launch_meta_schema().parse(&ok).expect("valid");
        let typed: WorkflowLaunchMeta = zc_schema::typed::from_value(parsed).expect("typed");
        assert_eq!(typed.display, None);
        assert_eq!(
            typed
                .amend
                .and_then(|amend| amend.max_concurrency)
                .and_then(|bound| bound.to),
            Some(4)
        );
    }
}
