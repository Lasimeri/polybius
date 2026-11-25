//! Port of `packages/shared/src/conversation-share-content.ts`: the public content blocks of a
//! shared conversation (workflow blocks and tool presentation blocks) and their decoding.
//!
//! Differences from the TypeScript:
//! - `CONVERSATION_SHARE_CONTENT_VERSIONS` and `SHARE_CONTENT_LIMITS` are constants of small
//!   structs; `shareArtifactSpecSchemas` is [`share_artifact_spec_schemas`] returning the four
//!   schemas in a struct.
//! - The types inferred from the schemas are written out: a literal `type` / `kind` is a
//!   one-variant enum, `z.literal(true).optional()` is `Option<bool>`, the run subset of
//!   `shareWorkflowRunSchema` is [`ShareWorkflowRun`] (with [`ShareWorkflowRunActor`] /
//!   [`ShareWorkflowRunNode`]), the artifact union is [`ShareWorkflowArtifact`] (content members
//!   and preset boards), and the block union is [`ConversationShareContentBlock`].
//! - `supportsConversationShareContent` takes the capabilities as
//!   [`ShareContentCapabilities`] and its defaulted parameters as `Option`s.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_regex::JsRegex;
use zc_schema::schema::{
    Schema, array, boolean, enum_, literal, number, object, string, union, unknown,
};
use zc_schema::{IssueSpec, PathSegment};

use crate::conversation_share_tool_presentation::{
    ShareToolPresentationPayload, share_tool_presentation_payload_schema,
};
use crate::zcode_protocol_v4::create_workflow_display::{
    ToolCallCreateWorkflowCausalityGraph, tool_call_create_workflow_display_schema,
};
use crate::zcode_protocol_v4::workflow_runs::{
    WorkflowRunActorStatus, WorkflowRunNodeKind, WorkflowRunNodeOutcome, WorkflowRunNodePhase,
    WorkflowRunPhase, WorkflowRunStatus, WorkflowRunUsage, workflow_run_actor_schema,
    workflow_run_node_schema, workflow_run_schema,
};

/// The content block versions this build writes (`CONVERSATION_SHARE_CONTENT_VERSIONS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConversationShareContentVersions {
    /// `workflow`.
    pub workflow: u64,
    /// `tool-presentation`.
    pub tool_presentation: u64,
}

/// `{ workflow: 2, "tool-presentation": 1 }`.
pub const CONVERSATION_SHARE_CONTENT_VERSIONS: ConversationShareContentVersions =
    ConversationShareContentVersions {
        workflow: 2,
        tool_presentation: 1,
    };

/// The bounds of shared content (`SHARE_CONTENT_LIMITS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShareContentLimits {
    /// Content blocks per share.
    pub blocks: usize,
    /// Artifacts per workflow block.
    pub artifacts: usize,
    /// Items per preset board.
    pub items: usize,
    /// Nesting depth of an item value.
    pub json_depth: usize,
    /// Serialized UTF-8 bytes of an item value.
    pub json_bytes: usize,
}

/// The bounds of shared content.
pub const SHARE_CONTENT_LIMITS: ShareContentLimits = ShareContentLimits {
    blocks: 200,
    artifacts: 32,
    items: 256,
    json_depth: 16,
    json_bytes: 32768,
};

fn text() -> Schema {
    string().min(1).max(512)
}

fn count() -> Schema {
    number().int().nonnegative()
}

fn field() -> Schema {
    object([
        ("field", text()),
        ("label", text().optional()),
        ("unit", text().optional()),
    ])
    .strict()
}

fn options() -> [(&'static str, Schema); 2] {
    [
        ("title", text().optional()),
        ("description", text().optional()),
    ]
}

/// The spec schemas of the four preset boards (`shareArtifactSpecSchemas`).
#[derive(Debug, Clone)]
pub struct ShareArtifactSpecSchemas {
    /// `board`.
    pub board: Schema,
    /// `table`.
    pub table: Schema,
    /// `metrics`.
    pub metrics: Schema,
    /// `chart`.
    pub chart: Schema,
}

impl ShareArtifactSpecSchemas {
    /// The schema of one preset kind.
    pub fn get(&self, kind: ShareWorkflowPresetArtifactKind) -> &Schema {
        match kind {
            ShareWorkflowPresetArtifactKind::Board => &self.board,
            ShareWorkflowPresetArtifactKind::Table => &self.table,
            ShareWorkflowPresetArtifactKind::Metrics => &self.metrics,
            ShareWorkflowPresetArtifactKind::Chart => &self.chart,
        }
    }
}

/// The spec schemas of the four preset boards.
pub fn share_artifact_spec_schemas() -> ShareArtifactSpecSchemas {
    ShareArtifactSpecSchemas {
        board: object(options().into_iter().chain([
            ("key", text()),
            ("status", text()),
            ("columns", array(text()).min(1).max(64)),
            ("cardTitle", text().optional()),
            ("detail", array(field()).max(64).optional()),
        ]))
        .strict(),
        table: object(options().into_iter().chain([
            ("columns", array(field()).min(1).max(64)),
            ("key", text().optional()),
        ]))
        .strict(),
        metrics: object(
            options()
                .into_iter()
                .chain([("metrics", array(field()).min(1).max(64))]),
        )
        .strict(),
        chart: object(options().into_iter().chain([
            ("type", enum_(&["line", "bar", "scatter"]).optional()),
            ("x", field()),
            ("y", union(vec![field(), array(field()).min(1).max(64)])),
            ("scale", enum_(&["linear", "log"]).optional()),
            ("baseline", field().optional()),
        ]))
        .strict(),
    }
}

/// One field reference of a board spec (`{ field, label?, unit? }`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareArtifactField {
    /// The field path inside an item.
    pub field: String,
    /// The display label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

/// The `board` spec.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareBoardSpec {
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The item field that identifies a card.
    pub key: String,
    /// The item field that names the column.
    pub status: String,
    /// The columns.
    pub columns: Vec<String>,
    /// The item field shown as the card title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card_title: Option<String>,
    /// The detail fields of a card.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<Vec<ShareArtifactField>>,
}

/// The `table` spec.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareTableSpec {
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The columns.
    pub columns: Vec<ShareArtifactField>,
    /// The item field that identifies a row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

/// The `metrics` spec.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareMetricsSpec {
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The metric fields.
    pub metrics: Vec<ShareArtifactField>,
}

/// The chart type of a `chart` spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShareChartType {
    /// A line chart.
    Line,
    /// A bar chart.
    Bar,
    /// A scatter plot.
    Scatter,
}

/// The axis scale of a `chart` spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShareChartScale {
    /// Linear.
    Linear,
    /// Logarithmic.
    Log,
}

/// The `y` of a `chart` spec: one field or several.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ShareChartY {
    /// One series.
    One(ShareArtifactField),
    /// Several series.
    Many(Vec<ShareArtifactField>),
}

/// The `chart` spec.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareChartSpec {
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The chart type.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<ShareChartType>,
    /// The x field.
    pub x: ShareArtifactField,
    /// The y field or fields.
    pub y: ShareChartY,
    /// The scale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<ShareChartScale>,
    /// The baseline field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<ShareArtifactField>,
}

/// The spec of a preset board, by kind (the schema pairs each kind with its own spec).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ShareArtifactSpec {
    /// `board`.
    Board(ShareBoardSpec),
    /// `table`.
    Table(ShareTableSpec),
    /// `metrics`.
    Metrics(ShareMetricsSpec),
    /// `chart`.
    Chart(ShareChartSpec),
}

/// The URI schemes a shared value may not start with (`/^(?:file|data|javascript|zcode-artifact):/iu`).
fn unsafe_scheme() -> &'static JsRegex {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        JsRegex::new("^(?:file|data|javascript|zcode-artifact):", "iu")
            .expect("the constant scheme pattern compiles")
    })
}

/// The business fields of a report are open, but the values may only be bounded JSON; no
/// executable code, prototype keys or internal URIs are accepted.
fn safe_json(value: &Value, depth: usize) -> bool {
    if depth > SHARE_CONTENT_LIMITS.json_depth {
        return false;
    }
    match value {
        Value::Null | Value::Bool(_) => true,
        Value::Number(number) => number.as_f64().is_some_and(f64::is_finite),
        Value::String(text) => {
            zc_json::utf16::len(text) <= 32768 && !unsafe_scheme().is_match(text)
        }
        Value::Array(entries) => {
            entries.len() <= 1024 && entries.iter().all(|entry| safe_json(entry, depth + 1))
        }
        Value::Object(map) => map.iter().all(|(key, entry)| {
            !matches!(key.as_str(), "__proto__" | "prototype" | "constructor")
                && zc_json::utf16::len(key) <= 512
                && safe_json(entry, depth + 1)
        }),
    }
}

fn json_value() -> Schema {
    unknown().refine(
        |value| {
            safe_json(value, 0)
                && zc_json::stringify::to_string(value).len() <= SHARE_CONTENT_LIMITS.json_bytes
        },
        "Unsafe or oversized share JSON",
    )
}

fn item() -> Schema {
    object([
        ("sequence", count()),
        ("siteId", string().min(1).max(64)),
        ("ordinal", count()),
        ("item", json_value()),
    ])
    .strict()
}

fn artifact_fields() -> [(&'static str, Schema); 6] {
    [
        ("id", string().min(1).max(128)),
        ("title", text()),
        ("version", number().int().positive().max(16)),
        ("primary", literal(true).optional()),
        ("description", text().optional()),
        (
            "unavailable",
            enum_(&["source_unavailable", "unsupported", "limit_exceeded"]).optional(),
        ),
    ]
}

fn preview_text() -> Schema {
    string()
        .max(65536)
        .refine(
            |value| value.as_str().is_some_and(|text| text.len() <= 65536),
            None,
        )
        .optional()
}

fn content_artifact(kind: &str) -> Schema {
    object(artifact_fields().into_iter().chain([
        ("kind", literal(kind)),
        ("resource_id", string().min(1).max(128).optional()),
        ("content_type", text().optional()),
        ("preview_text", preview_text()),
        ("bytes", count().optional()),
    ]))
    .strict()
}

/// One artifact of a shared workflow (`shareWorkflowArtifactSchema`).
pub fn share_workflow_artifact_schema() -> Schema {
    let specs = share_artifact_spec_schemas();
    let mut members = vec![content_artifact("file"), content_artifact("markdown")];
    for kind in [
        ShareWorkflowPresetArtifactKind::Board,
        ShareWorkflowPresetArtifactKind::Table,
        ShareWorkflowPresetArtifactKind::Metrics,
        ShareWorkflowPresetArtifactKind::Chart,
    ] {
        members.push(
            object(artifact_fields().into_iter().chain([
                ("kind", literal(kind.as_str())),
                ("spec", specs.get(kind).optional()),
                (
                    "items",
                    array(item()).max(SHARE_CONTENT_LIMITS.items).optional(),
                ),
            ]))
            .strict(),
        );
    }
    zc_schema::discriminated_union("kind", members)
}

/// Why an artifact or a payload is not available in the share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShareUnavailableReason {
    /// The source could not be read.
    SourceUnavailable,
    /// The kind is not supported.
    Unsupported,
    /// A share limit was exceeded.
    LimitExceeded,
}

/// The kind of a content artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShareWorkflowContentArtifactKind {
    /// A file.
    File,
    /// A markdown document.
    Markdown,
}

/// The kind of a preset board artifact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShareWorkflowPresetArtifactKind {
    /// A kanban board.
    Board,
    /// A table.
    Table,
    /// Metrics.
    Metrics,
    /// A chart.
    Chart,
}

impl ShareWorkflowPresetArtifactKind {
    /// The wire value.
    pub fn as_str(self) -> &'static str {
        match self {
            ShareWorkflowPresetArtifactKind::Board => "board",
            ShareWorkflowPresetArtifactKind::Table => "table",
            ShareWorkflowPresetArtifactKind::Metrics => "metrics",
            ShareWorkflowPresetArtifactKind::Chart => "chart",
        }
    }
}

/// A content artifact (`file` / `markdown`) of a shared workflow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareWorkflowContentArtifact {
    /// The artifact id.
    pub id: String,
    /// The title.
    pub title: String,
    /// The version.
    pub version: u64,
    /// The run's deliverable (only `true` on the wire).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<bool>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Why the content is not available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<ShareUnavailableReason>,
    /// The kind.
    pub kind: ShareWorkflowContentArtifactKind,
    /// The share resource holding the bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resource_id: Option<String>,
    /// The content type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// A text preview (content version 2 only), at most 65536 UTF-8 bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview_text: Option<String>,
    /// The byte size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
}

/// One item of a preset board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareArtifactItem {
    /// The journal sequence.
    pub sequence: u64,
    /// The report site.
    pub site_id: String,
    /// The ordinal at that site.
    pub ordinal: u64,
    /// The bounded, safe item value.
    #[serde(default)]
    pub item: Value,
}

/// A preset board artifact (`board` / `table` / `metrics` / `chart`) of a shared workflow.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareWorkflowPresetArtifact {
    /// The artifact id.
    pub id: String,
    /// The title.
    pub title: String,
    /// The version.
    pub version: u64,
    /// The run's deliverable (only `true` on the wire).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<bool>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Why the content is not available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<ShareUnavailableReason>,
    /// The kind.
    pub kind: ShareWorkflowPresetArtifactKind,
    /// The spec of the board (shaped by `kind`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<ShareArtifactSpec>,
    /// The items.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items: Option<Vec<ShareArtifactItem>>,
}

/// The type inferred from [`share_workflow_artifact_schema`] (`ShareWorkflowArtifact`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ShareWorkflowArtifact {
    /// `file` / `markdown`.
    Content(ShareWorkflowContentArtifact),
    /// `board` / `table` / `metrics` / `chart`.
    Preset(Box<ShareWorkflowPresetArtifact>),
}

/// The run state of a shared workflow (`shareWorkflowRunSchema`). It reuses the vocabulary and
/// algorithms of the execution state, but the public surface only allows the facts needed to
/// draw: no child sessions, no execution grants, no raw tool input.
pub fn share_workflow_run_schema() -> Schema {
    workflow_run_schema()
        .pick(&[
            "status",
            "usage",
            "phases",
            "currentPhase",
            "phaseNames",
            "phaseAlongside",
            "lastEventSequence",
            "truncated",
        ])
        .extend([
            (
                "actors",
                array(workflow_run_actor_schema().omit(&["sessionId"]).strict()).max(256),
            ),
            (
                "nodes",
                array(
                    workflow_run_node_schema()
                        .pick(&[
                            "siteId",
                            "ordinal",
                            "kind",
                            "phase",
                            "outcome",
                            "cached",
                            "actorSiteId",
                            "actorOrdinal",
                            "phaseName",
                        ])
                        .strict(),
                )
                .max(256),
            ),
        ])
        .strict()
}

/// An actor of a shared run: a workflow actor without its `sessionId`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareWorkflowRunActor {
    /// The site id.
    pub site_id: String,
    /// The ordinal.
    pub ordinal: u64,
    /// The persona name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The derived status.
    pub status: WorkflowRunActorStatus,
    /// The birth phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_name: Option<String>,
    /// The subagent model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// A node of a shared run: the drawing facts of a workflow node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareWorkflowRunNode {
    /// The site id.
    pub site_id: String,
    /// The ordinal.
    pub ordinal: u64,
    /// The node kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<WorkflowRunNodeKind>,
    /// The lifecycle phase.
    pub phase: WorkflowRunNodePhase,
    /// The outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<WorkflowRunNodeOutcome>,
    /// Settled from the cache.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cached: Option<bool>,
    /// The owning actor's site id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_site_id: Option<String>,
    /// The owning actor's ordinal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub actor_ordinal: Option<u64>,
    /// The birth phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_name: Option<String>,
}

/// The type inferred from [`share_workflow_run_schema`]. Field order is the order of the pick
/// mask, then the extension (what zod produces).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareWorkflowRun {
    /// The run status.
    pub status: WorkflowRunStatus,
    /// Run-level usage.
    pub usage: WorkflowRunUsage,
    /// The entered phases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<WorkflowRunPhase>>,
    /// The last entered phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_phase: Option<String>,
    /// The declared phases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_names: Option<Vec<String>>,
    /// The "running at the same time" table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_alongside: Option<Vec<Vec<u64>>>,
    /// The last reduced journal sequence.
    pub last_event_sequence: u64,
    /// Bounds were hit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
    /// The actors (at most 256).
    pub actors: Vec<ShareWorkflowRunActor>,
    /// The nodes (at most 256).
    pub nodes: Vec<ShareWorkflowRunNode>,
}

fn causality_graph_schema() -> Schema {
    tool_call_create_workflow_display_schema()
        .shape()
        .and_then(|shape| shape.iter().find(|(key, _)| key == "causalityGraph"))
        .map(|(_, schema)| schema.clone())
        .expect("the create-workflow display schema is an object with a causalityGraph field")
}

/// The payload of a workflow block (`shareWorkflowPayloadSchema`).
pub fn share_workflow_payload_schema() -> Schema {
    object([
        ("name", text()),
        ("summary", string().max(2048).optional()),
        ("completion", boolean()),
        ("run", share_workflow_run_schema().optional()),
        ("graph", causality_graph_schema()),
        ("duration_ms", count().optional()),
        (
            "artifacts",
            array(share_workflow_artifact_schema()).max(SHARE_CONTENT_LIMITS.artifacts),
        ),
        (
            "unavailable",
            enum_(&["source_unavailable", "unsupported", "limit_exceeded"]).optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`share_workflow_payload_schema`] (`ShareWorkflowPayload`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShareWorkflowPayload {
    /// The workflow name.
    pub name: String,
    /// The summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Whether the workflow completed.
    pub completion: bool,
    /// The run state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<ShareWorkflowRun>,
    /// The causality graph of the create-workflow display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph: Option<ToolCallCreateWorkflowCausalityGraph>,
    /// The run duration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    /// The artifacts.
    pub artifacts: Vec<ShareWorkflowArtifact>,
    /// Why the payload is not available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unavailable: Option<ShareUnavailableReason>,
}

fn id_pattern(pattern: &str) -> JsRegex {
    JsRegex::new(pattern, "u").expect("the constant id pattern compiles")
}

fn conversation_share_content_block_base_schema() -> Schema {
    object([
        (
            "id",
            string().regex(id_pattern("^share-content-[1-9]\\d*$")),
        ),
        ("type", literal("workflow")),
        ("version", union(vec![literal(1), literal(2)])),
        (
            "product_turn_id",
            string().regex(id_pattern("^share-product-turn-[1-9]\\d*$")),
        ),
        ("fallback_row_id", number().int().positive()),
        ("captured_at", count()),
        (
            "resource_ids",
            array(string().regex(id_pattern("^share-artifact-[1-9]\\d*$"))).max(32),
        ),
        ("payload", share_workflow_payload_schema()),
    ])
    .strict()
}

/// A workflow content block (`conversationShareWorkflowContentBlockSchema`).
pub fn conversation_share_workflow_content_block_schema() -> Schema {
    conversation_share_content_block_base_schema().super_refine(|block, context| {
        let version_one = block.get("version").and_then(Value::as_f64) == Some(1.0);
        let has_preview = block
            .get("payload")
            .and_then(|payload| payload.get("artifacts"))
            .and_then(Value::as_array)
            .is_some_and(|artifacts| {
                artifacts.iter().any(|artifact| {
                    artifact
                        .get("preview_text")
                        .is_some_and(|preview| !preview.is_null())
                })
            });
        if version_one && has_preview {
            context.add_issue(
                IssueSpec::custom("Text previews require workflow content version 2").path(vec![
                    PathSegment::Key("payload".to_string()),
                    PathSegment::Key("artifacts".to_string()),
                ]),
            );
        }
    })
}

/// A tool presentation content block (`conversationShareToolContentBlockSchema`).
pub fn conversation_share_tool_content_block_schema() -> Schema {
    conversation_share_content_block_base_schema()
        .extend([
            ("type", literal("tool-presentation")),
            ("version", literal(1)),
            ("payload", share_tool_presentation_payload_schema()),
        ])
        .super_refine(|block, context| {
            let used: Vec<&str> = block
                .get("payload")
                .and_then(|payload| payload.get("images"))
                .and_then(Value::as_array)
                .map(|images| {
                    images
                        .iter()
                        .filter_map(|image| image.get("resource_id").and_then(Value::as_str))
                        .collect()
                })
                .unwrap_or_default();
            let mut used_set = used.clone();
            used_set.sort_unstable();
            used_set.dedup();
            let ids: Vec<&str> = block
                .get("resource_ids")
                .and_then(Value::as_array)
                .map(|ids| ids.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let mut id_set = ids.clone();
            id_set.sort_unstable();
            id_set.dedup();
            if used_set.len() != id_set.len()
                || ids.len() != used_set.len()
                || ids.iter().any(|id| used_set.binary_search(id).is_err())
            {
                context.add_issue(
                    IssueSpec::custom("Tool media references must match resource_ids")
                        .path(vec![PathSegment::Key("resource_ids".to_string())]),
                );
            }
        })
}

/// Any known content block (`conversationShareContentBlockSchema`).
pub fn conversation_share_content_block_schema() -> Schema {
    union(vec![
        conversation_share_workflow_content_block_schema(),
        conversation_share_tool_content_block_schema(),
    ])
}

/// The literal `type` of a workflow block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShareWorkflowContentType {
    /// `"workflow"`.
    #[serde(rename = "workflow")]
    Workflow,
}

/// The literal `type` of a tool presentation block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShareToolContentType {
    /// `"tool-presentation"`.
    #[serde(rename = "tool-presentation")]
    ToolPresentation,
}

/// The type inferred from [`conversation_share_workflow_content_block_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationShareWorkflowContentBlock {
    /// `share-content-<n>`.
    pub id: String,
    /// Always `workflow`.
    #[serde(rename = "type")]
    pub type_: ShareWorkflowContentType,
    /// 1 or 2 (text previews need 2).
    pub version: u64,
    /// `share-product-turn-<n>`.
    pub product_turn_id: String,
    /// The row this block stands in for.
    pub fallback_row_id: u64,
    /// When the block was captured.
    pub captured_at: i64,
    /// `share-artifact-<n>` resources the block references.
    pub resource_ids: Vec<String>,
    /// The payload.
    pub payload: ShareWorkflowPayload,
}

/// The type inferred from [`conversation_share_tool_content_block_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationShareToolContentBlock {
    /// `share-content-<n>`.
    pub id: String,
    /// Always `tool-presentation`.
    #[serde(rename = "type")]
    pub type_: ShareToolContentType,
    /// Always 1.
    pub version: u64,
    /// `share-product-turn-<n>`.
    pub product_turn_id: String,
    /// The row this block stands in for.
    pub fallback_row_id: u64,
    /// When the block was captured.
    pub captured_at: i64,
    /// Exactly the image resources of the payload.
    pub resource_ids: Vec<String>,
    /// The payload.
    pub payload: ShareToolPresentationPayload,
}

/// The type inferred from [`conversation_share_content_block_schema`]
/// (`ConversationShareContentBlock`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConversationShareContentBlock {
    /// A workflow block.
    Workflow(Box<ConversationShareWorkflowContentBlock>),
    /// A tool presentation block.
    ToolPresentation(Box<ConversationShareToolContentBlock>),
}

/// The stable envelope recognises the anchor first; a new type or a bad payload must still keep
/// the order of the body and the in-place summary (`conversationShareContentEnvelopeSchema`).
pub fn conversation_share_content_envelope_schema() -> Schema {
    conversation_share_content_block_base_schema()
        .extend([
            ("type", string().min(1).max(128)),
            ("version", number().int().positive()),
            ("payload", unknown()),
        ])
        .strip()
}

/// The type inferred from [`conversation_share_content_envelope_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationShareContentEnvelope {
    /// `share-content-<n>`.
    pub id: String,
    /// The block type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The block version.
    pub version: u64,
    /// `share-product-turn-<n>`.
    pub product_turn_id: String,
    /// The row this block stands in for.
    pub fallback_row_id: u64,
    /// When the block was captured.
    pub captured_at: i64,
    /// Referenced resources.
    pub resource_ids: Vec<String>,
    /// The undecoded payload.
    #[serde(default)]
    pub payload: Value,
}

/// The reading side decodes on its own: a block it does not recognise claims no fallback row,
/// and the in-place text stays.
pub fn decode_conversation_share_content_blocks(
    blocks: Option<&[Value]>,
) -> Vec<ConversationShareContentBlock> {
    let schema = conversation_share_content_block_schema();
    blocks
        .unwrap_or(&[])
        .iter()
        .filter_map(|block| {
            let parsed = schema.safe_parse(block);
            if !parsed.success {
                return None;
            }
            parsed
                .data
                .and_then(|data| zc_schema::typed::from_value(data).ok())
        })
        .collect()
}

/// The capabilities `supportsConversationShareContent` reads (`{ content_block_versions? }`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ShareContentCapabilities {
    /// The highest supported version per block type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_block_versions: Option<Map<String, Value>>,
}

/// Whether the capabilities support a block `type_` (default `workflow`) at `version` (default
/// 1).
pub fn supports_conversation_share_content(
    capabilities: &ShareContentCapabilities,
    type_: Option<&str>,
    version: Option<f64>,
) -> bool {
    let supported = capabilities
        .content_block_versions
        .as_ref()
        .and_then(|versions| versions.get(type_.unwrap_or("workflow")))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    supported >= version.unwrap_or(1.0)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn block() -> Value {
        json!({
            "id": "share-content-1",
            "type": "workflow",
            "version": 1,
            "product_turn_id": "share-product-turn-1",
            "fallback_row_id": 3,
            "captured_at": 1,
            "resource_ids": [],
            "payload": {"name": "\u{519b}\u{68cb}", "completion": true, "artifacts": []}
        })
    }

    fn ok(value: &Value) -> bool {
        conversation_share_content_block_schema()
            .safe_parse(value)
            .success
    }

    fn with_artifacts(base: &Value, artifacts: Value) -> Value {
        let mut out = base.clone();
        out["payload"]["artifacts"] = artifacts;
        out
    }

    fn board(item: Value) -> Value {
        with_artifacts(
            &block(),
            json!([{
                "id": "b", "title": "t", "kind": "board", "version": 1,
                "items": [{"sequence": 1, "siteId": "r", "ordinal": 1, "item": item}]
            }]),
        )
    }

    #[test]
    fn v2_text_previews_are_bounded_and_v1_rejects_them() {
        let artifact = json!({
            "id": "doc", "resource_id": "share-artifact-1", "kind": "markdown", "title": "\u{62a5}\u{544a}",
            "version": 1, "content_type": "text/markdown", "preview_text": "# Frozen report"
        });
        let mut extended = with_artifacts(&block(), json!([artifact.clone()]));
        extended["version"] = json!(2);
        assert!(ok(&extended));
        let mut v1 = extended.clone();
        v1["version"] = json!(1);
        assert!(!ok(&v1));
        let mut big = artifact;
        big["preview_text"] = json!("\u{4e2d}".repeat(25000));
        assert!(!ok(&with_artifacts(&extended, json!([big]))));
    }

    #[test]
    fn known_blocks_are_strict_and_unknown_blocks_degrade_alone() {
        let parsed = conversation_share_content_block_schema()
            .parse(&block())
            .expect("the plain block is valid");
        assert_eq!(parsed, block());
        let mut unknown_version = block();
        unknown_version["version"] = json!(99);
        let decoded =
            decode_conversation_share_content_blocks(Some(&[block(), unknown_version, json!(3)]));
        assert_eq!(decoded.len(), 1);
        assert_eq!(
            serde_json::to_value(&decoded[0]).ok(),
            Some(block()),
            "the decoded block serializes back to the input"
        );
        let mut private = block();
        private["payload"]["sessionId"] = json!("private");
        assert!(!ok(&private));
    }

    #[test]
    fn boards_reject_executable_fields_and_local_references() {
        let artifact = json!({
            "id": "board", "title": "\u{8fdb}\u{5ea6}", "kind": "board", "version": 1,
            "spec": {"key": "id", "status": "status", "columns": ["done"]},
            "items": [{"sequence": 1, "siteId": "report", "ordinal": 1, "item": {"id": "a", "status": "done"}}]
        });
        assert!(ok(&with_artifacts(&block(), json!([artifact.clone()]))));
        let mut on_click = artifact.clone();
        on_click["spec"]["onClick"] = json!("execute");
        assert!(!ok(&with_artifacts(&block(), json!([on_click]))));
        let mut secret = artifact;
        secret["items"][0]["item"] = json!("file:///secret");
        assert!(!ok(&with_artifacts(&block(), json!([secret]))));
    }

    #[test]
    fn safe_json_matches_the_original() {
        // Values printed by lanes/o2/probe_share.ts under `./x js`.
        fn deep(n: usize) -> Value {
            if n == 0 {
                json!(1)
            } else {
                json!([deep(n - 1)])
            }
        }
        assert!(ok(&board(deep(15))));
        assert!(ok(&board(deep(16))));
        assert!(!ok(&board(deep(17))));
        assert!(!ok(&board(json!("java\u{17f}cript:x"))));
        assert!(!ok(&board(json!("DATA:x"))));
        assert!(ok(&board(json!("x file:y"))));
        assert!(!ok(&board(json!({"constructor": 1}))));
        assert!(ok(&board(json!({"a": 1.5}))));
        assert!(ok(&board(json!("\u{4e2d}".repeat(10000)))));
        assert!(!ok(&board(json!("\u{4e2d}".repeat(11000)))));
    }

    #[test]
    fn the_run_subset_keeps_the_pick_order() {
        let run = json!({
            "truncated": true,
            "lastEventSequence": 4,
            "nodes": [{"phaseName": "P", "ordinal": 0, "siteId": "a", "phase": "settled"}],
            "actors": [{"status": "completed", "ordinal": 0, "siteId": "a"}],
            "status": "completed",
            "usage": {"nodesUsed": 1, "spentTokens": 2},
            "phases": [{"name": "P", "rounds": 1}]
        });
        let parsed = share_workflow_run_schema()
            .parse(&run)
            .expect("the run subset is valid");
        let expected = r#"{"status":"completed","usage":{"spentTokens":2,"nodesUsed":1},"phases":[{"name":"P","rounds":1}],"lastEventSequence":4,"truncated":true,"actors":[{"siteId":"a","ordinal":0,"status":"completed"}],"nodes":[{"siteId":"a","ordinal":0,"phase":"settled","phaseName":"P"}]}"#;
        assert_eq!(zc_json::stringify::to_string(&parsed), expected);
        let typed: ShareWorkflowRun =
            zc_schema::typed::from_value(parsed).expect("the subset deserializes");
        assert_eq!(
            serde_json::to_string(&typed).ok().as_deref(),
            Some(expected)
        );
        let mut with_session = run.clone();
        with_session["actors"][0]["sessionId"] = json!("s");
        assert!(share_workflow_run_schema().parse(&with_session).is_err());
    }

    #[test]
    fn supports_reads_the_version_table() {
        let none = ShareContentCapabilities::default();
        assert!(!supports_conversation_share_content(&none, None, None));
        let mut versions = Map::new();
        versions.insert("workflow".to_string(), json!(2));
        let two = ShareContentCapabilities {
            content_block_versions: Some(versions),
        };
        assert!(supports_conversation_share_content(
            &two,
            Some("workflow"),
            Some(2.0)
        ));
        assert!(!supports_conversation_share_content(
            &two,
            Some("tool-presentation"),
            None
        ));
    }

    #[test]
    fn constants_keep_their_values() {
        assert_eq!(CONVERSATION_SHARE_CONTENT_VERSIONS.workflow, 2);
        assert_eq!(CONVERSATION_SHARE_CONTENT_VERSIONS.tool_presentation, 1);
        assert_eq!(SHARE_CONTENT_LIMITS.json_bytes, 32768);
    }
}
