//! Port of `packages/shared/src/zcode-protocol-v4/create-workflow-display.ts`: the tool card
//! display payload of CreateWorkflow (a member of `toolCallDisplaySchema` in rows).
//!
//! Split out of rows: the workflow display and the two causality graph schemas pushed rows over
//! its line limit, and they form a self-contained vocabulary (the same precedent as
//! workspace-hook-review: feature-level schemas get a module of their own).
//!
//! The TypeScript exports two inferred types; the nested object types are named here with the
//! `CreateWorkflow` prefix (this module is glob re-exported by `zcode_protocol_v4::index`, so
//! short names would collide). Literal `true` fields are `Option<bool>`; the schema admits only
//! `true`.

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, array, boolean, enum_, literal, number, object, string};

// The CreateWorkflow display is a bounded projection independent of the model text; the number
// of diagnostics and the length of each message must be bounded at the protocol boundary, so a
// type check result cannot blow continuous or replayable messages up into unbounded payloads.
// The causalityGraph likewise: the number of steps, lanes and edges and the label lengths are
// bounded at the tool output boundary, and the same bounds are mirrored here. The vocabulary of
// the graph is deliberately small: participant cards, one arrow kind (runs after; `back` only
// marks back edges), phase modules and a marker for returned values; the analyser's kind,
// certainty, exact and region stay out of the payload. Handoff edges are the causal facts taken
// modulo subagents, edges of the phase layer are the phase quotient of the control flow graph;
// steps and lanes are only keys of run state and the inspector, and are no longer drawn.
//
// A name formed only at run time (`` agent(`researcher${i + 1}`) ``) carries the shape that is
// statically known: the literal before the first hole (head) and the literal after the last
// hole (tail). At least one is present; both are trimmed and contain meaningful characters.
// Only **data** travels: the ellipsis of "researcher..." is added by name-pattern at render
// time, and the projection stores no text (the same reasoning as the anonymous fallback, see the
// header of lane-name).
fn name_pattern_schema() -> Schema {
    object([
        ("head", string().min(1).max(128).optional()),
        ("tail", string().min(1).max(128).optional()),
    ])
    .strict()
}

/// The type of `namePatternSchema`: the static shape of a name formed at run time.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowNamePattern {
    /// The literal before the first hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// The literal after the last hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<String>,
}

// One edge means runs after; handoff edges and phase edges have the same shape. `back` only
// marks a loop back edge (read by layout ranking and cycle counting); it is drawn like any other
// edge.
fn workflow_edge_schema() -> Schema {
    object([
        ("from", string().min(1).max(64)),
        ("to", string().min(1).max(64)),
        ("back", literal(true).optional()),
    ])
    .strict()
}

/// The type of `workflowEdgeSchema`: `to` runs after `from`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowEdge {
    /// The earlier end.
    pub from: String,
    /// The later end.
    pub to: String,
    /// `true` on a loop back edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<bool>,
}

fn tool_call_create_workflow_causality_graph_schema() -> Schema {
    let id = || string().min(1).max(64);
    let position = || number().int().positive().optional();
    object([
        (
            "steps",
            array(
                object([
                    ("id", id()),
                    // `hole`: the site of an open hole itself (docs/dynamic-workflow/
                    // presentation.md "Holes on the timeline"); its lane is always `main` and its
                    // phase is the hole's own phase (without members); the `holes[]` of the run
                    // join it by siteId. Kept in sync with CREATE_WORKFLOW_STEP_KINDS of the
                    // contracts.
                    ("kind", enum_(&["ask", "world-read", "hole"])),
                    ("label", string().min(1).max(128)),
                    // The static shape of the name when an inline `agent()` receiver makes the
                    // label fall back.
                    ("labelPattern", name_pattern_schema().optional()),
                    ("line", position()),
                    ("column", position()),
                    ("lane", id()),
                    ("lanes", array(id()).max(32).optional()),
                    // The site id this copy was expanded from; present only on copies of a
                    // may-set lane expansion (the join key of the live overlay). Adding the field
                    // is additive: older payloads without it still pass `.strict()`.
                    ("source", id().optional()),
                    // The phase the author's `phase("...")` marker put the step in. It comes and
                    // goes together with the graph's phases, phaseEdges and exits: all present or
                    // all absent.
                    ("phase", id().optional()),
                    ("repeat", enum_(&["stack", "serial"]).optional()),
                    // The site was written by a fill (docs/dynamic-workflow/presentation.md
                    // "Holes on the timeline"): the value is the site id of that hole (name key
                    // `hole#<8 hex digits>`); the hole's **own** phase and site carry the hole
                    // that encloses it (nesting lives only here, not in the id). The timeline
                    // draws the fill head and region from the same key on the phase; the copy on
                    // the step is inspector material. Additive: older payloads without it still
                    // pass `.strict()`.
                    ("fill", id().optional()),
                ])
                .strict(),
            )
            .max(64),
        ),
        (
            "lanes",
            array(
                object([
                    ("id", id()),
                    ("name", string().min(1).max(128).optional()),
                    // The static shape when `name` is absent and the first argument of agent()
                    // is a template with holes; exclusive with name.
                    ("namePattern", name_pattern_schema().optional()),
                    ("line", position()),
                    ("column", position()),
                ])
                .strict(),
            )
            .max(32),
        ),
        // Participants: one subagent card per phase (workspace and unresolved have the same
        // shape); the array order is the handoff order and the first card is the opener. A
        // fan-out family expands into members by its literal cardinality, or one `many` card
        // when the cardinality is unknown.
        (
            "participants",
            array(
                object([
                    ("id", id()),
                    ("phase", id()),
                    ("lane", id()),
                    ("steps", array(id()).min(1).max(64)),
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
                .strict(),
            )
            .max(64),
        ),
        // Handoffs: runs after between participants; `types` are the artifact types crossing it
        // (inspector material, not drawn on the arrow).
        (
            "handoffs",
            array(
                workflow_edge_schema()
                    .extend([(
                        "types",
                        array(string().min(1).max(128)).min(1).max(8).optional(),
                    )])
                    .strict(),
            )
            .max(256),
        ),
        // The phase vocabulary: the grouping structure the author imposes; the main view uses it
        // as its nodes. All or nothing together with phaseEdges, exits and Step.phase: a script
        // without markers has none of them, and the UI falls back to the step and lane view.
        // Phases without members are listed too. `unphased` has no name; the UI localises its
        // display name.
        (
            "phases",
            array(
                object([
                    ("id", id()),
                    ("name", string().min(1).max(128).optional()),
                    ("line", position()),
                    ("column", position()),
                    // The other phases still running when this phase is entered (their strands
                    // have not joined yet), in phase table order, without itself, absent when
                    // empty. A node fact, not an edge: control did not transfer from there, so it
                    // stays out of phaseEdges. The timeline folds adjacent phases into one forked
                    // band from it, and the sidebar mini track draws a double line.
                    ("alongside", array(id()).min(1).max(32).optional()),
                    // The phase was written by a fill: the value is the site id of that hole. The
                    // timeline folds consecutive sites of one `fill` into a "fill head plus
                    // region" (docs/dynamic-workflow/presentation.md "Holes on the timeline").
                    ("fill", id().optional()),
                ])
                .strict(),
            )
            .max(32)
            .optional(),
        ),
        (
            "phaseEdges",
            array(workflow_edge_schema()).max(128).optional(),
        ),
        // Phase streams (docs/dynamic-workflow/presentation.md "Streams"): data edges whose ends
        // are alongside each other, only {from, to}; not runs after, so not in phaseEdges and
        // without back. They come and go together with the vocabulary.
        (
            "phaseStreams",
            array(object([("from", id()), ("to", id())]).strict())
                .max(128)
                .optional(),
        ),
        // Holes still open, in source order (docs/dynamic-workflow/authoring.md "Holes"): a hole
        // is a phase (id = site id, name = the literal), so it is in `phases` too; this table
        // adds only what the phase table cannot say (that it is a hole, the original text of its
        // type) plus `tail` (it is the tail of the script: the track runs 40px past it before
        // fading out). Filled holes are not listed.
        (
            "holes",
            array(
                object([
                    ("siteId", id()),
                    ("name", string().min(1).max(128)),
                    ("type", string().min(1).max(128)),
                    ("phase", id().optional()),
                    ("tail", boolean().optional()),
                ])
                .strict(),
            )
            .max(32)
            .optional(),
        ),
        // Phases after which control flow can complete normally (the "phase to returned value"
        // arrows of the phase view); the list may be empty.
        ("exits", array(id()).max(32).optional()),
        ("sink", array(id()).max(64).optional()),
        ("truncated", boolean().optional()),
    ])
    .strict()
}

/// The `kind` of a [`CreateWorkflowStep`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CreateWorkflowStepKind {
    /// `"ask"`
    Ask,
    /// `"world-read"`
    WorldRead,
    /// `"hole"`
    Hole,
}

/// The `repeat` of a [`CreateWorkflowStep`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CreateWorkflowStepRepeat {
    /// `"stack"`
    Stack,
    /// `"serial"`
    Serial,
}

/// One step of the causality graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowStep {
    /// The step id.
    pub id: String,
    /// The step kind.
    pub kind: CreateWorkflowStepKind,
    /// The label.
    pub label: String,
    /// The static shape of a fallback label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_pattern: Option<CreateWorkflowNamePattern>,
    /// The source line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// The source column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u64>,
    /// The lane.
    pub lane: String,
    /// The lanes of a may-set step.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lanes: Option<Vec<String>>,
    /// The site this copy was expanded from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// How the step repeats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<CreateWorkflowStepRepeat>,
    /// The hole whose fill wrote this site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
}

/// One lane of the causality graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowLane {
    /// The lane id.
    pub id: String,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The static shape of a name formed at run time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_pattern: Option<CreateWorkflowNamePattern>,
    /// The source line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// The source column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u64>,
}

/// The position of a participant in its fan-out family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowParticipantMember {
    /// The zero-based index.
    pub index: u64,
    /// The family size.
    pub of: u64,
}

/// One participant card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowParticipant {
    /// The participant id.
    pub id: String,
    /// The phase.
    pub phase: String,
    /// The lane.
    pub lane: String,
    /// The steps (at least one).
    pub steps: Vec<String>,
    /// The member position in a fan-out family.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<CreateWorkflowParticipantMember>,
    /// `true` for a family of unknown cardinality.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub many: Option<bool>,
}

/// One handoff edge between participants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowHandoff {
    /// The earlier participant.
    pub from: String,
    /// The later participant.
    pub to: String,
    /// `true` on a loop back edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<bool>,
    /// The artifact types crossing the edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<Vec<String>>,
}

/// One phase of the vocabulary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowPhase {
    /// The phase id.
    pub id: String,
    /// The name (absent for `unphased`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The source line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// The source column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u64>,
    /// The phases still running when this one is entered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alongside: Option<Vec<String>>,
    /// The hole whose fill wrote this phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
}

/// One data stream between phases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowPhaseStream {
    /// The producing phase.
    pub from: String,
    /// The consuming phase.
    pub to: String,
}

/// One open hole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowHole {
    /// The site id.
    pub site_id: String,
    /// The name (the literal).
    pub name: String,
    /// The original text of its type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// Whether the hole is the tail of the script.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<bool>,
}

/// The type of `toolCallCreateWorkflowCausalityGraphSchema`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallCreateWorkflowCausalityGraph {
    /// The steps.
    pub steps: Vec<CreateWorkflowStep>,
    /// The lanes.
    pub lanes: Vec<CreateWorkflowLane>,
    /// The participant cards, in handoff order.
    pub participants: Vec<CreateWorkflowParticipant>,
    /// The handoff edges.
    pub handoffs: Vec<CreateWorkflowHandoff>,
    /// The phase vocabulary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<CreateWorkflowPhase>>,
    /// The phase edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_edges: Option<Vec<CreateWorkflowEdge>>,
    /// The phase streams.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_streams: Option<Vec<CreateWorkflowPhaseStream>>,
    /// The open holes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<CreateWorkflowHole>>,
    /// The phases after which control can complete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exits: Option<Vec<String>>,
    /// The returned values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sink: Option<Vec<String>>,
    /// Whether the graph was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// The display of a CreateWorkflow (or FillWorkflowHole) tool call.
pub fn tool_call_create_workflow_display_schema() -> Schema {
    object([
        ("kind", literal("create_workflow")),
        ("ok", boolean()),
        ("errorCount", number().int().nonnegative()),
        (
            "diagnostics",
            array(
                object([
                    ("line", number().int().nonnegative()),
                    ("column", number().int().nonnegative()),
                    ("code", number().int().nonnegative()),
                    ("message", string().min(1).max(2_048)),
                ])
                .strict(),
            )
            .max(100),
        ),
        (
            "causalityGraph",
            tool_call_create_workflow_causality_graph_schema().optional(),
        ),
        ("truncated", boolean().optional()),
        // Which hole a FillWorkflowHole row fills (docs/dynamic-workflow/presentation.md "The
        // fill row"): site id, **name**, draft path and line. The row names itself by it and the
        // card join accumulates the head label from it; the transcript stores only the model's
        // own input, and the `hole` block resolveInput fills in never reaches the row, so the
        // name must travel with the display. Present on success and on rejection.
        (
            "fill",
            object([
                ("siteId", string().min(1).max(64)),
                ("name", string().min(1).max(128)),
                ("draftPath", string().min(1).max(1_024).optional()),
                ("line", number().int().positive().optional()),
            ])
            .strict()
            .optional(),
        ),
    ])
    .strict()
}

/// The literal `kind` of [`ToolCallCreateWorkflowDisplay`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolCallCreateWorkflowDisplayKind {
    /// `"create_workflow"`
    #[default]
    #[serde(rename = "create_workflow")]
    CreateWorkflow,
}

/// One type check diagnostic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateWorkflowDiagnostic {
    /// The line.
    pub line: u64,
    /// The column.
    pub column: u64,
    /// The diagnostic code.
    pub code: u64,
    /// The message.
    pub message: String,
}

/// The hole a FillWorkflowHole row fills.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkflowFill {
    /// The site id.
    pub site_id: String,
    /// The hole name.
    pub name: String,
    /// The draft path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft_path: Option<String>,
    /// The line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
}

/// The type inferred from [`tool_call_create_workflow_display_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCallCreateWorkflowDisplay {
    /// Always `"create_workflow"`.
    pub kind: ToolCallCreateWorkflowDisplayKind,
    /// Whether the workflow type-checked.
    pub ok: bool,
    /// The number of errors.
    pub error_count: u64,
    /// The diagnostics (at most 100).
    pub diagnostics: Vec<CreateWorkflowDiagnostic>,
    /// The causality graph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub causality_graph: Option<ToolCallCreateWorkflowCausalityGraph>,
    /// Whether the display was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// The hole a fill row fills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<CreateWorkflowFill>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn sample() -> serde_json::Value {
        json!({
            "kind": "create_workflow",
            "ok": true,
            "errorCount": 0,
            "diagnostics": [{"line": 1, "column": 0, "code": 2322, "message": "m"}],
            "causalityGraph": {
                "steps": [{
                    "id": "s1", "kind": "world-read", "label": "read",
                    "labelPattern": {"head": "researcher"}, "line": 3, "lane": "main",
                    "phase": "p1", "repeat": "serial", "fill": "hole#0011aabb"
                }],
                "lanes": [{"id": "main", "namePattern": {"tail": "x"}}],
                "participants": [{
                    "id": "a", "phase": "p1", "lane": "main", "steps": ["s1"],
                    "member": {"index": 0, "of": 2}
                }],
                "handoffs": [{"from": "a", "to": "b", "back": true, "types": ["Report"]}],
                "phases": [{"id": "p1", "name": "Plan", "alongside": ["p2"]}],
                "phaseEdges": [{"from": "p1", "to": "p2"}],
                "phaseStreams": [{"from": "p1", "to": "p2"}],
                "holes": [{"siteId": "hole#1", "name": "n", "type": "string", "tail": true}],
                "exits": [],
                "sink": ["p2"],
                "truncated": false
            },
            "fill": {"siteId": "hole#1", "name": "n", "draftPath": "/d.ts", "line": 4}
        })
    }

    #[test]
    fn round_trips_a_full_display() {
        let parsed = tool_call_create_workflow_display_schema()
            .parse(&sample())
            .expect("valid display");
        let typed: ToolCallCreateWorkflowDisplay =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&parsed)
        );
        assert_eq!(
            zc_json::stringify::to_string(&parsed),
            zc_json::stringify::to_string(&sample())
        );
    }

    #[test]
    fn enforces_literals_bounds_and_strictness() {
        let schema = tool_call_create_workflow_display_schema();
        let mut back_false = sample();
        back_false["causalityGraph"]["handoffs"][0]["back"] = json!(false);
        let mut empty_steps = sample();
        empty_steps["causalityGraph"]["participants"][0]["steps"] = json!([]);
        let mut extra = sample();
        extra["causalityGraph"]["steps"][0]["extra"] = json!(1);
        let mut long_message = sample();
        long_message["diagnostics"][0]["message"] = json!("x".repeat(2_049));
        let mut zero_line = sample();
        zero_line["fill"]["line"] = json!(0);
        for value in [back_false, empty_steps, extra, long_message, zero_line] {
            assert!(!schema.safe_parse(&value).success);
        }
    }
}
