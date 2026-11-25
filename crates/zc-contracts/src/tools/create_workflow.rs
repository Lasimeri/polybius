//! Port of `apps/zcode-cli/packages/contracts/src/tools/create-workflow.ts`: the CreateWorkflow
//! tool (typecheck a dynamic-workflow script and start a background run), its bounded causality
//! graph and the two phase tables both launch paths share.
//!
//! Differences from the TypeScript: schema constants and JSON Schema constants are functions;
//! `z.literal(true)` fields are `Option<True>`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_schema::{Schema, array, boolean, enum_, literal, number, object, record, string, unknown};

use super::contract::True;
use super::json_schema::to_tool_json_schema;
use super::saved_workflow::{
    SAVED_WORKFLOW_MAX_NAME_CHARS, SavedWorkflowScope, saved_workflow_scope_schema,
};
use super::workflow_settings::{
    WorkflowAdjustableSettings, WorkflowModelBindings, workflow_adjustable_settings_schema,
    workflow_model_bindings_schema,
};
use crate::model::index::JsonSchema;

/// The tool name.
pub const CREATE_WORKFLOW_TOOL_NAME: &str = "CreateWorkflow";

/// The bundled skill that teaches the model to write workflows
/// (apps/zcode-cli/packages/bundled-skills/skills/<name>/SKILL.md). The resolveInput of the four
/// authoring tools (Create/Amend/Save/EvalWorkflowSnippet) gates on it: a session that has not
/// loaded the skill may not submit scripts. It lives in contracts because core's gate and
/// bootstrap's skill bundle both read it and cannot import each other.
pub const DYNAMIC_WORKFLOW_SKILL_NAME: &str = "dynamic-workflows";

/// The violation text of "give exactly one source". A constant because the model is its only
/// reader and all three paths say the same sentence.
pub const CREATE_WORKFLOW_SOURCE_ERROR: &str = "Provide exactly one workflow source: `script` for a one-off script written inline, `saved` to run a workflow saved in this project, or `path` for a script file on disk (the file a previous result named). Passing more than one, or none, is ambiguous.";

/// The violation text of `args` without `path` (`saved` has its own `saved.args`, an inline
/// script declares nothing).
pub const CREATE_WORKFLOW_ARGS_WITHOUT_PATH_ERROR: &str = "`args` belongs to the `path` source: it carries values for the arguments a script file declares in its `/* zcode-workflow` block. For a saved workflow pass `saved.args`; an inline `script` declares no arguments, so it takes none.";

fn saved_source_fields() -> Vec<(&'static str, Schema)> {
    vec![
        (
            "name",
            string()
                .min(1)
                .max(SAVED_WORKFLOW_MAX_NAME_CHARS)
                .describe("Name of a saved workflow (see ListSavedWorkflows)."),
        ),
        (
            "args",
            record(string(), unknown())
                .optional()
                .describe("Values for the arguments the saved workflow declares."),
        ),
        // Filled by resolution: where the saved file lives. The model does not fill it.
        ("path", string().min(1).optional()),
        // Disambiguation: which archive to take the workflow from. Absent follows the normal
        // lookup order (a project workflow shadows a global one of the same name); after
        // normalization `scope` is the archive that matched.
        (
            "scope",
            saved_workflow_scope_schema()
                .optional()
                .describe("Which archive to take it from; omit for the normal lookup order."),
        ),
    ]
}

/// `CreateWorkflowSavedSourceSchema`: the `saved` source. The model fills `name`, optionally
/// `args` and `scope`; `path` is written back by `resolveInput`, so a normalized input has both
/// `script` and `saved`, which is why the XOR cannot live on the schema.
pub fn create_workflow_saved_source_schema() -> Schema {
    object(saved_source_fields()).strict()
}

/// The `saved` source (`CreateWorkflowSavedSource`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateWorkflowSavedSource {
    /// The saved workflow's name.
    pub name: String,
    /// Argument values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
    /// Filled by resolution: where the saved file lives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Which archive to take it from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<SavedWorkflowScope>,
}

/// `CreateWorkflowResolvedSavedSourceSchema`: the runtime `saved` block, the model-facing fields
/// plus `draft`, the working copy `resolveInput` wrote (a saved definition is never changed by a
/// run; the model edits the copy). Absent when it could not be written (best effort).
pub fn create_workflow_resolved_saved_source_schema() -> Schema {
    create_workflow_saved_source_schema()
        .extend([("draft", string().min(1).optional())])
        .strict()
}

/// The runtime `saved` block (`CreateWorkflowResolvedSavedSource`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateWorkflowResolvedSavedSource {
    /// The saved workflow's name.
    pub name: String,
    /// Argument values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
    /// Where the saved file lives.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The archive that matched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<SavedWorkflowScope>,
    /// The working copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
}

fn model_input_fields() -> Vec<(&'static str, Schema)> {
    vec![
        (
            "name",
            string().min(1).optional().describe(
                "Short run label in the user's language. Always pass it for an inline script; defaults to the saved workflow's name.",
            ),
        ),
        (
            "script",
            string().optional().describe(
                "The whole workflow script, inline. Exactly one of `script`, `saved` and `path`.",
            ),
        ),
        (
            "saved",
            create_workflow_saved_source_schema().optional().describe(
                "A saved workflow to run, by name. Exactly one of `script`, `saved` and `path`.",
            ),
        ),
        // The third source: a script file on disk, the return trip of an inline submission (the
        // tool writes a draft, the result names the file, the model edits one line and passes
        // the same path back).
        (
            "path",
            string().min(1).optional().describe(
                "A script file on disk (relative or absolute), usually the file a previous result named. Exactly one of `script`, `saved` and `path`.",
            ),
        ),
        // Values for the arguments a `path` file declares; goes together with `path`.
        (
            "args",
            record(string(), unknown())
                .optional()
                .describe("Values for the arguments a `path` file declares. Only with `path`."),
        ),
        // The run's own concurrency cap; resolveInput floors it to at least 1.
        (
            "max_concurrency",
            number().int().positive().optional().describe(
                "Subagents working at once, above or below the default. Only when the user asks for more or less parallelism; never as a reaction to provider errors.",
            ),
        ),
        // The model of the subagents, resolved by resolveInput to providerId/modelId[$level].
        (
            "subagent_model",
            string().trim().min(1).optional().describe(
                "Model for the subagents (`providerId/modelId` or a model id). Only when the user asks, and never a model under another provider the user did not name \u{2014} ask them first if one would help; you stay on the session model.",
            ),
        ),
    ]
}

/// The model-facing input schema. The XOR of the three sources is enforced by
/// `entry.validateInput` on the model's input; `.strict()` turns the old `resume_from` into a
/// visible schema error (resuming is AmendWorkflow's job).
fn create_workflow_model_input_schema() -> Schema {
    object(model_input_fields()).strict()
}

/// `CreateWorkflowInputSchema`: the runtime input, the model fields plus the facts
/// `resolveInput` writes back (never listed in the model's JSON schema; a model that forces them
/// is overwritten).
pub fn create_workflow_input_schema() -> Schema {
    create_workflow_model_input_schema()
        .extend([
            (
                "saved",
                create_workflow_resolved_saved_source_schema().optional(),
            ),
            // Body line to file line offset (non-zero only when a `path` / `saved` file has a
            // metadata block); added to diagnostics so line numbers paste into an Edit.
            (
                "script_line_offset",
                number().int().nonnegative().optional(),
            ),
            // The two settings the confirmation window can adjust, filled when the port exists.
            (
                "adjustable_settings",
                workflow_adjustable_settings_schema().optional(),
            ),
            // The bindings of the models the script names.
            (
                "model_bindings",
                workflow_model_bindings_schema().optional(),
            ),
        ])
        .strict()
}

/// The runtime input (`CreateWorkflowInput`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateWorkflowInput {
    /// The run label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The inline script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// The saved source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved: Option<CreateWorkflowResolvedSavedSource>,
    /// The script file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Arguments of the script file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
    /// The concurrency cap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_concurrency: Option<i64>,
    /// The subagent model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_model: Option<String>,
    /// The body-to-file line offset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script_line_offset: Option<i64>,
    /// The adjustable settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub adjustable_settings: Option<WorkflowAdjustableSettings>,
    /// The model bindings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_bindings: Option<WorkflowModelBindings>,
}

/// `CreateWorkflowInputJsonSchema`: the model's JSON schema, without `script_line_offset`,
/// `adjustable_settings`, `model_bindings` and `saved.draft`.
pub fn create_workflow_input_json_schema() -> JsonSchema {
    to_tool_json_schema(&create_workflow_model_input_schema())
}

/// `CreateWorkflowDiagnosticSchema`.
pub fn create_workflow_diagnostic_schema() -> Schema {
    object([
        ("code", number()),
        ("column", number()),
        ("line", number()),
        ("message", string()),
    ])
    .strict()
}

/// A typecheck diagnostic (`CreateWorkflowDiagnostic`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowDiagnostic {
    /// The TypeScript error code.
    pub code: i64,
    /// The column.
    pub column: i64,
    /// The line.
    pub line: i64,
    /// The message.
    pub message: String,
}

/// The display is a bounded projection independent of the model text: diagnostics can be many,
/// so they are bounded at the protocol edge. The entry shape is shared by the create_workflow and
/// eval_workflow_snippet display payloads, which is why it lives here.
pub const CREATE_WORKFLOW_DISPLAY_MAX_DIAGNOSTICS: usize = 100;
/// The character bound of a display diagnostic message.
pub const CREATE_WORKFLOW_DISPLAY_MAX_MESSAGE_CHARS: usize = 2_048;

/// `createWorkflowToolResultDisplayDiagnosticSchema`.
pub fn create_workflow_tool_result_display_diagnostic_schema() -> Schema {
    object([
        ("line", number().int().nonnegative()),
        ("column", number().int().nonnegative()),
        ("code", number().int().nonnegative()),
        (
            "message",
            string()
                .min(1)
                .max(CREATE_WORKFLOW_DISPLAY_MAX_MESSAGE_CHARS),
        ),
    ])
    .strict()
}

/// A display diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowToolResultDisplayDiagnostic {
    /// The line.
    pub line: i64,
    /// The column.
    pub column: i64,
    /// The code.
    pub code: i64,
    /// The message.
    pub message: String,
}

// The causality graph is a bounded projection of the display channel, bounded right at the tool
// output edge: persisted tool output and live display share one contract. The payload carries
// only fields the GUI reads.

/// Most steps.
pub const CREATE_WORKFLOW_GRAPH_MAX_STEPS: usize = 64;
/// Most lanes.
pub const CREATE_WORKFLOW_GRAPH_MAX_LANES: usize = 32;
/// Most participants.
pub const CREATE_WORKFLOW_GRAPH_MAX_PARTICIPANTS: usize = 64;
/// Most handoffs.
pub const CREATE_WORKFLOW_GRAPH_MAX_HANDOFFS: usize = 256;
/// Most product types per handoff.
pub const CREATE_WORKFLOW_GRAPH_MAX_HANDOFF_TYPES: usize = 8;
/// Most phases.
pub const CREATE_WORKFLOW_GRAPH_MAX_PHASES: usize = 32;
/// Most phase edges.
pub const CREATE_WORKFLOW_GRAPH_MAX_PHASE_EDGES: usize = 128;
/// The character bound of ids.
pub const CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS: usize = 64;
/// The character bound of names.
pub const CREATE_WORKFLOW_GRAPH_MAX_NAME_CHARS: usize = 128;

/// The step kinds. `hole`: an open hole is a site (docs/dynamic-workflow/presentation.md "Holes
/// on the timeline"), on the main agent's `main` lane; a filled hole is no longer a site.
pub const CREATE_WORKFLOW_STEP_KINDS: [&str; 3] = ["ask", "world-read", "hole"];

fn graph_id() -> Schema {
    string().min(1).max(CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS)
}

fn graph_name() -> Schema {
    string().min(1).max(CREATE_WORKFLOW_GRAPH_MAX_NAME_CHARS)
}

/// `CreateWorkflowNamePatternSchema`: the statically known part of a name formed at run time
/// (`` agent(`researcher${i + 1}`) ``): the literal before the first hole (head) and after the
/// last (tail). At least one is present, otherwise the field is absent; rendering the ellipsis is
/// the renderer's choice.
pub fn create_workflow_name_pattern_schema() -> Schema {
    object([
        ("head", graph_name().optional()),
        ("tail", graph_name().optional()),
    ])
    .strict()
}

/// `CreateWorkflowNamePattern`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowNamePattern {
    /// The literal before the first hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// The literal after the last hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<String>,
}

/// The kind of a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreateWorkflowStepKind {
    /// An ask.
    #[serde(rename = "ask")]
    Ask,
    /// A world read (`files.*`).
    #[serde(rename = "world-read")]
    WorldRead,
    /// An open hole.
    #[serde(rename = "hole")]
    Hole,
}

/// The multiplicity hint of a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreateWorkflowStepRepeat {
    /// Instances coexist (stacked cards).
    #[serde(rename = "stack")]
    Stack,
    /// Instances follow each other (already shown by a loop arrow).
    #[serde(rename = "serial")]
    Serial,
}

/// `CreateWorkflowStepSchema`: one awaited facade operation (ask / files.*). `lane` is the actor
/// executing it (or workspace / unknown); `lanes` appears only when the receiver is a may-set,
/// and the step is then expanded into one copy per candidate lane (each with `source`).
pub fn create_workflow_step_schema() -> Schema {
    object([
        ("id", graph_id()),
        ("kind", enum_(&CREATE_WORKFLOW_STEP_KINDS)),
        ("label", graph_name()),
        // The static shape of the name when `label` has only a fallback (inline agent()).
        (
            "labelPattern",
            create_workflow_name_pattern_schema().optional(),
        ),
        ("line", number().int().positive().optional()),
        ("column", number().int().positive().optional()),
        ("lane", graph_id()),
        (
            "lanes",
            array(graph_id())
                .max(CREATE_WORKFLOW_GRAPH_MAX_LANES)
                .optional(),
        ),
        // The site this copy was expanded from (copy ids look like `ask#2~actor#1`); the key of
        // the live overlay. Deliberately outside referential integrity.
        ("source", graph_id().optional()),
        // The phase marked by `phase("...")`; present on every step exactly when `phases`,
        // `phaseEdges` and `exits` are present.
        ("phase", graph_id().optional()),
        ("repeat", enum_(&["stack", "serial"]).optional()),
        // The hole fill that wrote this site (`hole#<8 hex>`); absent for scripts never filled.
        ("fill", graph_id().optional()),
    ])
    .strict()
}

/// `CreateWorkflowStep`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowStep {
    /// The step.
    pub id: String,
    /// Its kind.
    pub kind: CreateWorkflowStepKind,
    /// Its label.
    pub label: String,
    /// The static name shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_pattern: Option<CreateWorkflowNamePattern>,
    /// The line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    /// The column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<i64>,
    /// The lane.
    pub lane: String,
    /// Candidate lanes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lanes: Option<Vec<String>>,
    /// The site this copy was expanded from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// The multiplicity hint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<CreateWorkflowStepRepeat>,
    /// The filling hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
}

/// `CreateWorkflowLaneSchema`: an actor (plus a workspace lane).
pub fn create_workflow_lane_schema() -> Schema {
    object([
        ("id", graph_id()),
        ("name", graph_name().optional()),
        // The static shape when `name` is absent and the first argument of agent() is a
        // template with holes; exclusive with `name`.
        (
            "namePattern",
            create_workflow_name_pattern_schema().optional(),
        ),
        ("line", number().int().positive().optional()),
        ("column", number().int().positive().optional()),
    ])
    .strict()
}

/// `CreateWorkflowLane`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowLane {
    /// The lane.
    pub id: String,
    /// Its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The static name shape.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_pattern: Option<CreateWorkflowNamePattern>,
    /// The line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    /// The column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<i64>,
}

fn edge_fields() -> Vec<(&'static str, Schema)> {
    vec![
        ("from", graph_id()),
        ("to", graph_id()),
        ("back", literal(true).optional()),
    ]
}

/// `CreateWorkflowEdgeSchema`: "runs after"; `back` marks a loop back edge (read only by layout
/// ranking and the cycle count).
pub fn create_workflow_edge_schema() -> Schema {
    object(edge_fields()).strict()
}

/// `CreateWorkflowEdge`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowEdge {
    /// The source.
    pub from: String,
    /// The target.
    pub to: String,
    /// A loop back edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<True>,
}

/// `CreateWorkflowStreamSchema`: the `from` phase hands things to the `to` phase while both run
/// (two future phases joined by a channel); not "runs after".
pub fn create_workflow_stream_schema() -> Schema {
    object([("from", graph_id()), ("to", graph_id())]).strict()
}

/// `CreateWorkflowStream`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowStream {
    /// The source phase.
    pub from: String,
    /// The target phase.
    pub to: String,
}

/// `CreateWorkflowParticipantSchema`: one card of the board's second layer, the subagent (or
/// workspace / unresolved) with steps on a lane within a phase. Array order is the handoff order.
pub fn create_workflow_participant_schema() -> Schema {
    object([
        // `${phase}:${lane}`, family members `${phase}:${lane}[${index}]`.
        ("id", graph_id()),
        // The phase; always `unphased` when the script has no phase vocabulary.
        ("phase", graph_id()),
        ("lane", graph_id()),
        (
            "steps",
            array(graph_id())
                .min(1)
                .max(CREATE_WORKFLOW_GRAPH_MAX_STEPS),
        ),
        (
            "member",
            object([
                ("index", number().int().nonnegative()),
                ("of", number().int().positive()),
            ])
            .strict()
            .optional(),
        ),
        ("many", literal(true).optional()),
    ])
    .strict()
}

/// The family membership of a participant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowParticipantMember {
    /// The member index.
    pub index: i64,
    /// The family size.
    pub of: i64,
}

/// `CreateWorkflowParticipant`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowParticipant {
    /// The card.
    pub id: String,
    /// The phase.
    pub phase: String,
    /// The lane.
    pub lane: String,
    /// Its steps in this phase.
    pub steps: Vec<String>,
    /// Family membership with a literal cardinality.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<CreateWorkflowParticipantMember>,
    /// One card for all members of an unknown-size family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub many: Option<True>,
}

/// `CreateWorkflowHandoffSchema`: "runs after" between participants; `types` are the product
/// types crossing the edge (inspector only).
pub fn create_workflow_handoff_schema() -> Schema {
    create_workflow_edge_schema()
        .extend([(
            "types",
            array(graph_name())
                .min(1)
                .max(CREATE_WORKFLOW_GRAPH_MAX_HANDOFF_TYPES)
                .optional(),
        )])
        .strict()
}

/// `CreateWorkflowHandoff`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowHandoff {
    /// The source participant.
    pub from: String,
    /// The target participant.
    pub to: String,
    /// A loop back edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<True>,
    /// The product types crossing the edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<Vec<String>>,
}

/// `CreateWorkflowPhaseSchema`: a group of steps marked by `phase("...")`; the synthetic
/// `unphased` phase has **no name** (the UI localizes it).
pub fn create_workflow_phase_schema() -> Schema {
    object([
        ("id", graph_id()),
        ("name", graph_name().optional()),
        ("line", number().int().positive().optional()),
        ("column", number().int().positive().optional()),
        // Other phases **still running** when this one is entered (their strands have not
        // joined). A node fact, not an edge.
        (
            "alongside",
            array(graph_id())
                .min(1)
                .max(CREATE_WORKFLOW_GRAPH_MAX_PHASES)
                .optional(),
        ),
        // The hole fill that wrote this phase (as Step.fill).
        ("fill", graph_id().optional()),
    ])
    .strict()
}

/// `CreateWorkflowPhase`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowPhase {
    /// The phase.
    pub id: String,
    /// The author's name; absent for `unphased`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The line of the first marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
    /// The column of the first marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<i64>,
    /// Phases still running when this one is entered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alongside: Option<Vec<String>>,
    /// The filling hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
}

/// The bound of `holes`: the same as the phase table (a hole is a phase).
pub const CREATE_WORKFLOW_GRAPH_MAX_HOLES: usize = CREATE_WORKFLOW_GRAPH_MAX_PHASES;

/// `CreateWorkflowHoleSchema`: an **open** hole (docs/dynamic-workflow/authoring.md "Holes"),
/// drawn as a dashed site on the timeline and a chip in the confirmation window.
pub fn create_workflow_hole_schema() -> Schema {
    object([
        // The hole's site id (`hole#<8 hex>`), also its id as a phase.
        ("siteId", graph_id()),
        ("name", graph_name()),
        // The type argument (`Verdict`).
        ("type", graph_name()),
        // The phase it was born in.
        ("phase", graph_id().optional()),
        // A tail hole: `return await hole(...)`, the script's end is not written yet.
        ("tail", literal(true).optional()),
    ])
    .strict()
}

/// `CreateWorkflowHole`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowHole {
    /// The site.
    pub site_id: String,
    /// The name.
    pub name: String,
    /// The type argument.
    #[serde(rename = "type")]
    pub type_: String,
    /// The phase it was born in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// A tail hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<True>,
}

/// `CreateWorkflowCausalityGraphSchema`: three layers (steps = sites, participants per phase with
/// handoffs, phases = the control flow quotient), bridged by `Participant.phase` /
/// `Participant.steps`, `Step.phase` and `exits`.
pub fn create_workflow_causality_graph_schema() -> Schema {
    object([
        (
            "steps",
            array(create_workflow_step_schema()).max(CREATE_WORKFLOW_GRAPH_MAX_STEPS),
        ),
        (
            "lanes",
            array(create_workflow_lane_schema()).max(CREATE_WORKFLOW_GRAPH_MAX_LANES),
        ),
        (
            "participants",
            array(create_workflow_participant_schema()).max(CREATE_WORKFLOW_GRAPH_MAX_PARTICIPANTS),
        ),
        (
            "handoffs",
            array(create_workflow_handoff_schema()).max(CREATE_WORKFLOW_GRAPH_MAX_HANDOFFS),
        ),
        // The phase vocabulary: all or nothing with phaseEdges, exits and Step.phase; absent as a
        // whole (plus `truncated`) when over the bound, since half a phase graph lies.
        (
            "phases",
            array(create_workflow_phase_schema())
                .max(CREATE_WORKFLOW_GRAPH_MAX_PHASES)
                .optional(),
        ),
        (
            "phaseEdges",
            array(create_workflow_edge_schema())
                .max(CREATE_WORKFLOW_GRAPH_MAX_PHASE_EDGES)
                .optional(),
        ),
        // Phase streams: data edges whose two ends are mutually alongside.
        (
            "phaseStreams",
            array(create_workflow_stream_schema())
                .max(CREATE_WORKFLOW_GRAPH_MAX_PHASE_EDGES)
                .optional(),
        ),
        // The phases after which control flow can complete normally, in phase table order.
        (
            "exits",
            array(graph_id())
                .max(CREATE_WORKFLOW_GRAPH_MAX_PHASES)
                .optional(),
        ),
        // The steps that feed the return value (data fact); absent when the script returns
        // nothing.
        (
            "sink",
            array(graph_id())
                .max(CREATE_WORKFLOW_GRAPH_MAX_STEPS)
                .optional(),
        ),
        // Open holes in source order; absent when there are none.
        (
            "holes",
            array(create_workflow_hole_schema())
                .max(CREATE_WORKFLOW_GRAPH_MAX_HOLES)
                .optional(),
        ),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// `CreateWorkflowCausalityGraph`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowCausalityGraph {
    /// The steps.
    pub steps: Vec<CreateWorkflowStep>,
    /// The lanes.
    pub lanes: Vec<CreateWorkflowLane>,
    /// The participants.
    pub participants: Vec<CreateWorkflowParticipant>,
    /// The handoffs.
    pub handoffs: Vec<CreateWorkflowHandoff>,
    /// The phase vocabulary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<CreateWorkflowPhase>>,
    /// The phase edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_edges: Option<Vec<CreateWorkflowEdge>>,
    /// The phase streams.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_streams: Option<Vec<CreateWorkflowStream>>,
    /// The exit phases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exits: Option<Vec<String>>,
    /// The steps feeding the return value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sink: Option<Vec<String>>,
    /// The open holes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<CreateWorkflowHole>>,
    /// Whether something was cut off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// The declared phase table of a run (`createWorkflowPhaseNames`): the **named** phases of the
/// graph in declaration order. Both submission paths (the CreateWorkflow tool and hub launches)
/// use it, so one script draws one track on both. No graph / no phase vocabulary / only the
/// synthetic `unphased` gives `None` (the field is absent, not an empty list).
pub fn create_workflow_phase_names(phases: Option<&[CreateWorkflowPhase]>) -> Option<Vec<String>> {
    named_phases(phases).map(|named| {
        named
            .into_iter()
            .filter_map(|phase| phase.name.clone())
            .collect()
    })
}

/// The "running alongside" table aligned **by position** with [`create_workflow_phase_names`]
/// (`createWorkflowPhaseAlongside`): `out[i]` holds the indexes, in the same named-phase table,
/// of other phases whose strands still ran when named phase i was entered. Unnamed phases,
/// references to them, to unlisted phases or to the phase itself are dropped, as are repeats.
/// No graph / no vocabulary / no phase with alongside gives `None`.
pub fn create_workflow_phase_alongside(
    phases: Option<&[CreateWorkflowPhase]>,
) -> Option<Vec<Vec<usize>>> {
    let named = named_phases(phases)?;
    let index_of: HashMap<&str, usize> = named
        .iter()
        .enumerate()
        .map(|(index, phase)| (phase.id.as_str(), index))
        .collect();
    let mut any = false;
    let out: Vec<Vec<usize>> = named
        .iter()
        .enumerate()
        .map(|(self_index, phase)| {
            let mut indexes: Vec<usize> = Vec::new();
            for id in phase.alongside.iter().flatten() {
                let Some(&index) = index_of.get(id.as_str()) else {
                    continue;
                };
                if index == self_index || indexes.contains(&index) {
                    continue;
                }
                indexes.push(index);
            }
            any = any || !indexes.is_empty();
            indexes
        })
        .collect();
    any.then_some(out)
}

/// The named phases (declaration order, cut at [`CREATE_WORKFLOW_GRAPH_MAX_PHASES`]) that both
/// functions above share, so they filter the same way and live in one index space.
fn named_phases(phases: Option<&[CreateWorkflowPhase]>) -> Option<Vec<&CreateWorkflowPhase>> {
    let phases = phases?;
    let mut named: Vec<&CreateWorkflowPhase> = Vec::new();
    for phase in phases {
        if phase.name.is_none() {
            continue;
        }
        named.push(phase);
        if named.len() >= CREATE_WORKFLOW_GRAPH_MAX_PHASES {
            break;
        }
    }
    (!named.is_empty()).then_some(named)
}

/// `CreateWorkflowOutputSchema`. The two new fields appear only when a run really started after
/// confirmation; a diagnostics-only result keeps its shape. `.strict()` makes a shape change an
/// explicit commit.
pub fn create_workflow_output_schema() -> Schema {
    object([
        ("diagnostics", array(create_workflow_diagnostic_schema())),
        ("ok", boolean()),
        ("response", string()),
        (
            "causalityGraph",
            create_workflow_causality_graph_schema().optional(),
        ),
        // Only when a background run started; not a general status field.
        ("status", literal("backgrounded").optional()),
        // The background task id = taskId = runId.
        ("backgroundTaskId", string().min(1).optional()),
        // Present only when AmendWorkflow changed only the concurrency, applied in place (no new
        // run, so no status / backgroundTaskId). Not carried across v4.
        (
            "retuned",
            object([
                ("runId", string().min(1)),
                ("maxConcurrency", number().int().positive()),
                ("previous", number().int().positive()),
                ("defaultConcurrency", number().int().positive()),
            ])
            .strict()
            .optional(),
        ),
        // Which hole FillWorkflowHole filled: site id and **name**, plus draft path and line.
        // Present on success and rejection, and carried across v4 (the tool row names itself
        // from it).
        (
            "fill",
            object([
                ("siteId", string().min(1).max(64)),
                ("name", string().min(1).max(128)),
                ("draftPath", string().min(1).optional()),
                ("line", number().int().positive().optional()),
            ])
            .strict()
            .optional(),
        ),
    ])
    .strict()
}

/// The `status` of a started run: only `"backgrounded"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CreateWorkflowStatus {
    /// A background run started.
    #[serde(rename = "backgrounded")]
    Backgrounded,
}

/// The concurrency change of an in-place retune.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowRetuned {
    /// The run.
    pub run_id: String,
    /// The new cap.
    pub max_concurrency: i64,
    /// The old cap.
    pub previous: i64,
    /// The default concurrency.
    pub default_concurrency: i64,
}

/// The hole a FillWorkflowHole call filled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowFill {
    /// The hole's site.
    pub site_id: String,
    /// The hole's name.
    pub name: String,
    /// The draft file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_path: Option<String>,
    /// The line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<i64>,
}

/// `CreateWorkflowOutput`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowOutput {
    /// Typecheck diagnostics.
    pub diagnostics: Vec<CreateWorkflowDiagnostic>,
    /// Whether the script typechecked.
    pub ok: bool,
    /// The response for the model.
    pub response: String,
    /// The causality graph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub causality_graph: Option<CreateWorkflowCausalityGraph>,
    /// `backgrounded` when a run started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<CreateWorkflowStatus>,
    /// The run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_task_id: Option<String>,
    /// An in-place retune.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retuned: Option<CreateWorkflowRetuned>,
    /// The filled hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<CreateWorkflowFill>,
}

/// `CreateWorkflowOutputJsonSchema`.
pub fn create_workflow_output_json_schema() -> JsonSchema {
    to_tool_json_schema(&create_workflow_output_schema())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn phase(id: &str, name: Option<&str>, alongside: &[&str]) -> CreateWorkflowPhase {
        CreateWorkflowPhase {
            id: id.to_string(),
            name: name.map(str::to_string),
            line: None,
            column: None,
            alongside: (!alongside.is_empty())
                .then(|| alongside.iter().map(|id| id.to_string()).collect()),
            fill: None,
        }
    }

    #[test]
    fn phase_tables_skip_unnamed_phases_and_align_indexes() {
        let phases = vec![
            phase("unphased", None, &[]),
            phase("phase#1", Some("Research"), &[]),
            phase(
                "phase#2",
                Some("Write"),
                &["phase#1", "phase#2", "unphased", "phase#1"],
            ),
        ];
        assert_eq!(
            create_workflow_phase_names(Some(&phases)),
            Some(vec!["Research".to_string(), "Write".to_string()])
        );
        assert_eq!(
            create_workflow_phase_alongside(Some(&phases)),
            Some(vec![vec![], vec![0]])
        );
        let lone = vec![phase("phase#1", Some("A"), &[])];
        assert_eq!(create_workflow_phase_alongside(Some(&lone)), None);
        assert_eq!(
            create_workflow_phase_names(Some(&[phase("unphased", None, &[])])),
            None
        );
        assert_eq!(create_workflow_phase_names(None), None);
    }

    #[test]
    fn phase_names_stop_at_the_bound() {
        let phases: Vec<CreateWorkflowPhase> = (0..40)
            .map(|i| phase(&format!("phase#{i}"), Some(&format!("P{i}")), &[]))
            .collect();
        assert_eq!(
            create_workflow_phase_names(Some(&phases)).unwrap().len(),
            CREATE_WORKFLOW_GRAPH_MAX_PHASES
        );
    }

    #[test]
    fn output_round_trips_and_validates() {
        let value = json!({
            "diagnostics": [{"code": 2304, "column": 3, "line": 1, "message": "Cannot find name"}],
            "ok": true,
            "response": "started",
            "causalityGraph": {
                "steps": [{"id": "ask#1", "kind": "ask", "label": "Research", "lane": "actor#1"}],
                "lanes": [{"id": "actor#1", "namePattern": {"head": "r"}}],
                "participants": [{"id": "unphased:actor#1", "phase": "unphased", "lane": "actor#1", "steps": ["ask#1"], "many": true}],
                "handoffs": [{"from": "a", "to": "b", "back": true, "types": ["Report"]}],
                "holes": [{"siteId": "hole#1", "name": "verdict", "type": "Verdict", "tail": true}]
            },
            "status": "backgrounded",
            "backgroundTaskId": "run_1"
        });
        let parsed = zc_schema::zod3::parse(&create_workflow_output_schema(), &value).unwrap();
        let output: CreateWorkflowOutput = serde_json::from_value(parsed).unwrap();
        assert_eq!(serde_json::to_value(&output).unwrap(), value);
        let mut bad = value.clone();
        bad["status"] = json!("running");
        assert!(zc_schema::zod3::parse(&create_workflow_output_schema(), &bad).is_err());
    }

    #[test]
    fn model_input_rejects_resolved_fields_and_old_resume() {
        let schema = create_workflow_input_schema();
        assert!(
            zc_schema::zod3::parse(&schema, &json!({"script": "x", "script_line_offset": 2}))
                .is_ok()
        );
        assert!(zc_schema::zod3::parse(&schema, &json!({"resume_from": "run_1"})).is_err());
        let json_schema = create_workflow_input_json_schema();
        assert!(
            json_schema["properties"]
                .get("script_line_offset")
                .is_none()
        );
        assert!(json_schema["properties"].get("subagent_model").is_some());
    }
}
