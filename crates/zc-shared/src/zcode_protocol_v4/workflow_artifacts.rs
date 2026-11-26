//! Port of `packages/shared/src/zcode-protocol-v4/workflow-artifacts.ts`: the protocol
//! vocabulary of user-facing artifacts.
//!
//! Terminology: an artifact here is **an output the script publishes to the user through
//! `artifact.*`**: a file, a piece of markdown, or a preset board fed by the `report` stream.
//! It is **not** the artifact of `serializeWorkflowArtifact` in the sibling
//! `workflow-artifact` (singular): that one is the engine's internal name for "the top-level
//! return value of the script" (`RunSettlement.artifact`), shown to the **model**. The two file
//! names differ by one s; tell them apart by this note, not by the file name.
//!
//! This module holds only schemas and the parameter and result shapes of three v4 queries. The
//! **summary** element on the state key (`workflowRuns[].artifacts`) lives here too instead of
//! in workflow-runs: it shares the `kind` enum and the trimming rule "no spec, no bytes, no
//! items" with the three queries, and two copies would drift sooner or later.
//!
//! Layering: bytes never enter any schema (except the one-chunk-at-a-time base64 of
//! `workflowRunArtifactRead`). The journal is the authority; `workflowRuns.artifacts` is only a
//! "did it change" signal.
//!
//! Literal `true` fields are `Option<bool>`; the schemas admit only `true`.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_regex::JsRegex;
use zc_schema::{
    IssueCode, IssueSpec, PathSegment, Schema, array, boolean, enum_, literal, number, object,
    record, string, unknown,
};

use super::core::PROTOCOL_V4_LIMITS;

/// The member kinds of user-facing artifacts, the six members of the facade `artifact.*`.
///
/// Two families: content members (`file`, `markdown`) have bytes and a version history; preset
/// boards (`chart`, `table`, `metrics`, `board`) have no bytes, every point of them is a tagged
/// `report` journal row (a board is a projection of the journal).
///
/// A closed enum. Adding a value is a **breaking** skew (old readers reject the whole frame),
/// the same class as `workflowRuns[].status`.
pub fn workflow_run_artifact_kind_schema() -> Schema {
    enum_(&["file", "markdown", "chart", "table", "metrics", "board"])
}

/// The type inferred from [`workflow_run_artifact_kind_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowRunArtifactKind {
    /// `"file"`
    File,
    /// `"markdown"`
    Markdown,
    /// `"chart"`
    Chart,
    /// `"table"`
    Table,
    /// `"metrics"`
    Metrics,
    /// `"board"`
    Board,
}

/// The display bounds of artifact fields (`WORKFLOW_ARTIFACT_LIMITS`). The numbers are the
/// contract; the engine's limits of the same names are in `ARTIFACT_CAPS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorkflowArtifactLimits {
    /// The longest id.
    pub max_id_length: u64,
    /// The longest title.
    pub max_title_length: u64,
    /// The longest description.
    pub max_description_length: u64,
    /// At most 16 versions per id (`ARTIFACT_CAPS.maxVersionsPerArtifact`).
    pub max_versions: u64,
    /// The most items of one `workflowRunArtifactData` page; the gateway clamps `limit`.
    pub max_items_per_page: u64,
    /// The default page size (used by the gateway when the caller passes no limit).
    pub default_items_per_page: u64,
    /// The byte bound of one `workflowRunArtifactData` page (serialized bytes in storage),
    /// passed by the gateway to the storage layer. A quarter of the protocol frame limit
    /// (16 MiB): the item bound alone does not bound bytes, 500 items of 32 KiB already reach
    /// the frame limit, and the page might not be sendable at all. A page carries at least one
    /// item, so the single-item limit (`REPORT_CAPS`) must stay far below the frame limit.
    pub max_page_bytes: u64,
    /// The most field paths one `workflowRunArtifactData` request may name (a board spec never
    /// needs that many).
    pub max_fields_per_request: u64,
    /// The longest field path.
    pub max_field_path_length: u64,
    /// The serialized byte bound of one field value. Larger values come back as a shortened
    /// string (the first 1,000 characters plus an ellipsis): charts use only numbers, and table
    /// and board cells show only short text anyway.
    pub max_field_value_bytes: u64,
}

/// The display bounds of artifact fields.
pub const WORKFLOW_ARTIFACT_LIMITS: WorkflowArtifactLimits = WorkflowArtifactLimits {
    max_id_length: 64,
    max_title_length: 120,
    max_description_length: 500,
    max_versions: 16,
    max_items_per_page: 500,
    default_items_per_page: 200,
    max_page_bytes: PROTOCOL_V4_LIMITS.logical_frame_assembly_max_bytes / 4,
    max_fields_per_request: 32,
    max_field_path_length: 256,
    max_field_value_bytes: 4096,
};

/// Reads a value out of a report item by dotted path: "timing.after", "rounds.0.ms"
/// (docs/execution-engine.md "Reading the journal").
///
/// This is a **protocol contract**, not just a renderer helper: when a board fetches data the
/// CLI extracts the fields in SQLite by the same rules (dwf-journal-fields of the adapters), and
/// the renderer must get exactly the value it would read from the whole item itself. Rules:
/// split at `.`; on an array the segment is an index by `Number(segment)` (only a non-negative
/// integer in range counts); on an object it is a key; anything else (null, a scalar, out of
/// range, a missing key) gives `None` (`undefined`).
pub fn read_workflow_artifact_field<'a>(item: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cursor = item;
    for segment in path.split('.') {
        match cursor {
            Value::Null => return None,
            Value::Array(items) => {
                let index = zc_json::number::parse_js_number(segment);
                if !zc_json::number::is_integer(index) || index < 0.0 || index >= items.len() as f64
                {
                    return None;
                }
                cursor = &items[index as usize];
            }
            Value::Object(object) => cursor = object.get(segment)?,
            _ => return None,
        }
    }
    Some(cursor)
}

/// The **metadata** of one artifact version (the zod mirror of `ArtifactVersionRecord` on the
/// journal `dwf_node.result_json`). The bytes are not here: `uri` points into the tool-artifact
/// store, and bytes are read through `workflowRunArtifactRead`.
///
/// `publishedAt` is **required**: the driver always writes `Date.now()` on every record (the
/// engine has no clock, so the pure package's TS type keeps it optional). Requiring it here makes
/// "a version without a time" fail at the protocol boundary instead of handing the UI's version
/// stepper an undefined to sort.
pub fn workflow_run_artifact_version_schema() -> Schema {
    let limits = WORKFLOW_ARTIFACT_LIMITS;
    object([
        (
            "version",
            number().int().positive().max(limits.max_versions),
        ),
        (
            "title",
            string().min(1).max(limits.max_title_length).optional(),
        ),
        (
            "description",
            string()
                .min(1)
                .max(limits.max_description_length)
                .optional(),
        ),
        ("contentType", string().min(1).max(128).optional()),
        ("bytes", number().int().nonnegative().optional()),
        ("uri", string().min(1).max(512).optional()),
        ("sourcePath", string().min(1).max(1024).optional()),
        ("spec", unknown().optional()),
        ("publishedAt", number().int().nonnegative()),
        ("primary", literal(true).optional()),
    ])
    .strict()
}

/// The type inferred from [`workflow_run_artifact_version_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunArtifactVersion {
    /// The version number.
    pub version: u64,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The content type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// The bytes of this version in the store (content members only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// The store `zcode-artifact://...`; **for the CLI only**, neither the model nor the
    /// renderer can read it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// The workspace-relative original path (`file` only): "show in workspace" of the card
    /// locates by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// The spec of a preset board (canonical). Each of the four UI renderers interprets its
    /// shape; the protocol does not repeat it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<Value>,
    /// When it was published (epoch ms).
    pub published_at: u64,
    /// `true` when this version belongs to the run's deliverable; stamped by the engine, sticky
    /// per id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<bool>,
}

/// **All** versions of an artifact plus the count of tagged reports feeding it. The element of
/// the `workflowRunArtifacts` query, and the durable read of cold recovery and hub details.
///
/// The top-level `title`, `description`, `contentType`, `sourcePath` and `spec` take the values
/// of the **latest** version, so readers that only care about "what is it now" need not walk
/// `versions`. The same shape as `DynamicWorkflowRunArtifact` of the contracts (a TS mirror
/// there, wire validation here).
pub fn workflow_run_artifact_schema() -> Schema {
    let limits = WORKFLOW_ARTIFACT_LIMITS;
    object([
        ("id", string().min(1).max(limits.max_id_length)),
        ("kind", workflow_run_artifact_kind_schema()),
        (
            "title",
            string().min(1).max(limits.max_title_length).optional(),
        ),
        (
            "description",
            string()
                .min(1)
                .max(limits.max_description_length)
                .optional(),
        ),
        ("contentType", string().min(1).max(128).optional()),
        ("sourcePath", string().min(1).max(1024).optional()),
        ("spec", unknown().optional()),
        (
            "version",
            number().int().positive().max(limits.max_versions),
        ),
        (
            "versions",
            array(workflow_run_artifact_version_schema()).max(limits.max_versions),
        ),
        ("itemCount", number().int().nonnegative()),
        ("primary", literal(true).optional()),
    ])
    .strict()
}

/// The type inferred from [`workflow_run_artifact_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunArtifact {
    /// The artifact id.
    pub id: String,
    /// The member kind.
    pub kind: WorkflowRunArtifactKind,
    /// The latest title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The latest description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The latest content type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// The latest source path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_path: Option<String>,
    /// The latest spec.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spec: Option<Value>,
    /// The latest version number (the version of the last entry of `versions`).
    pub version: u64,
    /// The versions in ascending order. Failed publishes are **not** here: a failed row claims
    /// no id, kind or version.
    pub versions: Vec<WorkflowRunArtifactVersion>,
    /// The `report` entries tagged with this id (the data volume of a preset board; always 0
    /// for content artifacts).
    pub item_count: u64,
    /// `true` for the run's deliverable (at most one); the list leads with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<bool>,
}

/// The element of `workflowRuns[].artifacts`: **only the metadata of the latest version**.
///
/// It deliberately carries no `versions`, `spec`, `sourcePath` or `uri`, let alone bytes or
/// entries: this is a high-frequency state key, and its readers only need "which artifacts,
/// which version now, did it change". Content is pulled on demand through the queries
/// (`workflowRunArtifacts` for all metadata, `workflowRunArtifactData` for board entries,
/// `workflowRunArtifactRead` for bytes); the journal stays the authority.
///
/// `itemCount` here is a **refresh signal**: a board hook that sees it change fetches
/// incrementally with `afterSequence`. Putting the raw values of tagged reports into this
/// high-frequency key would move every byte of a run's entries in every frame.
pub fn workflow_run_artifact_summary_schema() -> Schema {
    let limits = WORKFLOW_ARTIFACT_LIMITS;
    object([
        ("id", string().min(1).max(limits.max_id_length)),
        ("kind", workflow_run_artifact_kind_schema()),
        (
            "title",
            string().min(1).max(limits.max_title_length).optional(),
        ),
        (
            "version",
            number().int().positive().max(limits.max_versions),
        ),
        ("contentType", string().min(1).max(128).optional()),
        ("bytes", number().int().nonnegative().optional()),
        ("itemCount", number().int().nonnegative().optional()),
        ("primary", literal(true).optional()),
    ])
    .strict()
}

/// The type inferred from [`workflow_run_artifact_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRunArtifactSummary {
    /// The artifact id.
    pub id: String,
    /// The member kind.
    pub kind: WorkflowRunArtifactKind,
    /// The latest title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The latest version number.
    pub version: u64,
    /// The latest content type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// The latest byte size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    /// The tagged report count (the refresh signal of boards).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item_count: Option<u64>,
    /// `true` for the run's deliverable (at most one); the UI orders and picks the form by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary: Option<bool>,
}

// v4 query 1: workflowRunArtifacts (the artifact list). The same family as workflowRunEvents:
// read-only, stateless, safe to resend on timeout, deliberately not a v4 command. Likewise
// **without** atSeq or atLogEpoch: it reads the journal, unrelated to the conversation log, so
// there is no staleness to guard (the full argument follows the workflowRunEvents result schema
// in transport). A new method is skew-safe by nature: old desktops never call it.
/// The parameters of `workflowRunArtifacts`.
pub fn v4_conversation_workflow_run_artifacts_params_schema() -> Schema {
    object([("sessionId", string().min(1)), ("runId", string().min(1))]).strict()
}

/// The type inferred from [`v4_conversation_workflow_run_artifacts_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationWorkflowRunArtifactsParams {
    /// The session.
    pub session_id: String,
    /// The run.
    pub run_id: String,
}

/// The result of `workflowRunArtifacts`.
pub fn v4_conversation_workflow_run_artifacts_result_schema() -> Schema {
    object([("artifacts", array(workflow_run_artifact_schema()))]).strict()
}

/// The type inferred from [`v4_conversation_workflow_run_artifacts_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct V4ConversationWorkflowRunArtifactsResult {
    /// The artifacts in order of first appearance (the ordinal of the first artifact row of the
    /// id in the journal).
    pub artifacts: Vec<WorkflowRunArtifact>,
}

// v4 query 2: workflowRunArtifactData (the data surface of preset boards). Deliberately does
// **not** reuse workflowRunEvents: that would walk the whole journal to filter one id's
// entries. cursor = journal sequence (the same cursor semantics as the event log;
// `afterSequence` is strictly greater).
/// The parameters of `workflowRunArtifactData`.
pub fn v4_conversation_workflow_run_artifact_data_params_schema() -> Schema {
    let limits = WORKFLOW_ARTIFACT_LIMITS;
    object([
        ("sessionId", string().min(1)),
        ("runId", string().min(1)),
        ("artifactId", string().min(1).max(limits.max_id_length)),
        ("afterSequence", number().int().nonnegative().optional()),
        (
            "limit",
            number()
                .int()
                .positive()
                .max(limits.max_items_per_page)
                .optional(),
        ),
        (
            "fields",
            array(string().min(1).max(limits.max_field_path_length))
                .min(1)
                .max(limits.max_fields_per_request)
                .optional(),
        ),
    ])
    .strict()
}

/// The type inferred from [`v4_conversation_workflow_run_artifact_data_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationWorkflowRunArtifactDataParams {
    /// The session.
    pub session_id: String,
    /// The run.
    pub run_id: String,
    /// The artifact.
    pub artifact_id: String,
    /// Only entries with a sequence strictly greater than this; absent reads from the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_sequence: Option<u64>,
    /// Default 200, clamped to [1, 500], both by the gateway (the storage layer must neither
    /// invent a page size nor clamp again).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    /// Only these field paths (by the rules of [`read_workflow_artifact_field`]) instead of the
    /// whole item: a board reads only the fields its spec names, and a 1 MiB item must not move
    /// into the renderer for one number. With it, each result entry carries `fields` instead of
    /// `item`. Absent = the whole item (the shape of older renderers).
    ///
    /// Skew: the strict schema of an older CLI does not know this key and rejects the whole
    /// request; the renderer then retries without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Vec<String>>,
}

/// The result of `workflowRunArtifactData`.
pub fn v4_conversation_workflow_run_artifact_data_result_schema() -> Schema {
    object([
        (
            "items",
            array(
                object([
                    ("sequence", number().int().nonnegative()),
                    ("siteId", string().min(1).max(64)),
                    ("ordinal", number().int().nonnegative()),
                    ("item", unknown()),
                    ("fields", record(string(), unknown()).optional()),
                ])
                .strict(),
            ),
        ),
        ("hasMore", boolean()),
    ])
    .strict()
}

/// One entry of a `workflowRunArtifactData` page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationWorkflowRunArtifactDataItem {
    /// The journal sequence: passed back as `afterSequence` it is the cursor of the next page.
    pub sequence: u64,
    /// The report site that produced the entry (such as `report#1`).
    pub site_id: String,
    /// The ordinal.
    pub ordinal: u64,
    /// The raw value of the entry, **without preview serialization**: board pure functions read
    /// fields by path (`ChartSpec.x.field` like "timing.after"), which a pretty JSON text would
    /// not allow. One entry is bounded by `REPORT_CAPS.maxItemSerializedBytes` on the writing
    /// side, one page by `WORKFLOW_ARTIFACT_LIMITS.maxPageBytes`. Absent when the request names
    /// `fields`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<Value>,
    /// With requested `fields`: path to value. Paths that lead nowhere are absent (=
    /// `undefined`); values above `maxFieldValueBytes` are a shortened string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fields: Option<Map<String, Value>>,
}

/// The type inferred from [`v4_conversation_workflow_run_artifact_data_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationWorkflowRunArtifactDataResult {
    /// The entries.
    pub items: Vec<V4ConversationWorkflowRunArtifactDataItem>,
    /// Entries remain after this page (a page may end early by its count or byte bound; the
    /// storage layer decides).
    pub has_more: bool,
}

// v4 query 3: workflowRunArtifactRead (the bytes of content artifacts). **Verbatim after
// `v4AttachmentRead*`**: chunks of at most 512 KiB (PROTOCOL_V4_LIMITS.attachmentChunkMaxBytes,
// the same constant, not a new one), so the existing proof of at most 1 MiB per host-to-CLI
// request carries over unchanged.
//
// Deliberately not attachmentRead itself: that authorises by a user row of the conversation,
// and artifacts hang on no message row. The authorisation chain is on the CLI side: sessionId
// must be the parentSessionId of the run and (artifactId, version) must have a completed row in
// the journal; only then is the row's uri read from the store. No id the renderer sends ever
// becomes a path directly, the same rule as attachmentRead.
/// The parameters of `workflowRunArtifactRead`.
pub fn v4_conversation_workflow_run_artifact_read_params_schema() -> Schema {
    let limits = WORKFLOW_ARTIFACT_LIMITS;
    object([
        ("sessionId", string().min(1)),
        ("runId", string().min(1)),
        ("artifactId", string().min(1).max(limits.max_id_length)),
        (
            "version",
            number().int().positive().max(limits.max_versions),
        ),
        ("offset", number().int().nonnegative()),
        (
            "limit",
            number()
                .int()
                .positive()
                .max(PROTOCOL_V4_LIMITS.attachment_chunk_max_bytes),
        ),
    ])
    .strict()
}

/// The type inferred from [`v4_conversation_workflow_run_artifact_read_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationWorkflowRunArtifactReadParams {
    /// The session.
    pub session_id: String,
    /// The run.
    pub run_id: String,
    /// The artifact.
    pub artifact_id: String,
    /// The version.
    pub version: u64,
    /// The byte offset.
    pub offset: u64,
    /// The chunk size.
    pub limit: u64,
}

fn read_issue(code: IssueCode, message: &str, key: &str) -> IssueSpec {
    IssueSpec::new(code)
        .message(message)
        .path(vec![PathSegment::Key(key.to_owned())])
}

/// The result of `workflowRunArtifactRead`.
pub fn v4_conversation_workflow_run_artifact_read_result_schema() -> Schema {
    object([
        ("dataBase64", string()),
        ("mediaType", string().min(1).max(128)),
        (
            "totalBytes",
            number()
                .int()
                .nonnegative()
                .max(PROTOCOL_V4_LIMITS.attachment_max_bytes),
        ),
        ("nextOffset", number().int().positive().nullable()),
    ])
    .strict()
    .super_refine(|value, context| {
        let data = value["dataBase64"].as_str().unwrap_or_default();
        let Some(decoded_bytes) = decoded_base64_byte_length(data) else {
            context.add_issue(read_issue(
                IssueCode::Custom,
                "invalid base64",
                "dataBase64",
            ));
            return;
        };
        let limit = PROTOCOL_V4_LIMITS.attachment_chunk_max_bytes;
        if decoded_bytes as u64 > limit {
            context.add_issue(
                IssueSpec::new(IssueCode::TooBig)
                    .with("maximum", limit)
                    .with("origin", "string")
                    .with("inclusive", true)
                    .message("workflow artifact read chunk exceeds decoded byte limit")
                    .path(vec![PathSegment::Key("dataBase64".to_owned())]),
            );
        }
        if let (Some(next_offset), Some(total_bytes)) =
            (value["nextOffset"].as_f64(), value["totalBytes"].as_f64())
            && next_offset > total_bytes
        {
            context.add_issue(read_issue(
                IssueCode::Custom,
                "nextOffset exceeds totalBytes",
                "nextOffset",
            ));
        }
    })
}

/// The type inferred from [`v4_conversation_workflow_run_artifact_read_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V4ConversationWorkflowRunArtifactReadResult {
    /// Base64 without a data: prefix; at most attachmentChunkMaxBytes after decoding.
    pub data_base64: String,
    /// The content type of the version, the value on the journal record (computed by the driver
    /// from its extension table, overridable by `opts.contentType`): the **exact match**
    /// contract by which the UI dispatches renderers. Unlike attachmentRead the media type is
    /// deliberately not limited to image/video/pdf: the legal types of artifacts are the driver's
    /// 17-entry extension table plus `application/octet-stream`, and limiting them would make
    /// markdown and office files unreadable.
    pub media_type: String,
    /// The total bytes of the version (at most ARTIFACT_CAPS.maxFileBytes = attachmentMaxBytes).
    pub total_bytes: u64,
    /// The offset of the next chunk; null when this chunk reaches the end.
    pub next_offset: Option<u64>,
}

/// The decoded byte length of a base64 string, `None` for invalid input.
///
/// Verbatim the same as the private helper of the same name in transport instead of an export
/// of it: that file does not export it, and importing it would form a cycle (transport to
/// snapshot to workflow-runs to this module). Copying ten lines of pure arithmetic is cheaper
/// than a new public module for it; if the two drift, both superRefine tests fail.
fn decoded_base64_byte_length(value: &str) -> Option<usize> {
    static PATTERN: OnceLock<JsRegex> = OnceLock::new();
    if value.is_empty() {
        return Some(0);
    }
    if !zc_json::utf16::len(value).is_multiple_of(4) {
        return None;
    }
    let pattern = PATTERN.get_or_init(|| {
        JsRegex::new("^[A-Za-z0-9+/]+={0,2}$", "").expect("the base64 pattern is valid")
    });
    if !pattern.is_match(value) {
        return None;
    }
    let padding = if value.ends_with("==") {
        2
    } else if value.ends_with('=') {
        1
    } else {
        0
    };
    Some(value.len() / 4 * 3 - padding)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn reads_fields_by_dotted_path() {
        let item = json!({"timing": {"after": 5}, "rounds": [{"ms": 1}, {"ms": 2}], "n": null});
        assert_eq!(
            read_workflow_artifact_field(&item, "timing.after"),
            Some(&json!(5))
        );
        assert_eq!(
            read_workflow_artifact_field(&item, "rounds.1.ms"),
            Some(&json!(2))
        );
        assert_eq!(
            read_workflow_artifact_field(&item, "rounds. 0 .ms"),
            Some(&json!(1))
        );
        let missing = [
            "rounds.2.ms",
            "rounds.-1",
            "rounds.0.5",
            "rounds.x",
            "timing.after.deeper",
            "n.x",
            "nope.x",
        ];
        for path in missing {
            assert_eq!(read_workflow_artifact_field(&item, path), None, "{path}");
        }
        assert_eq!(read_workflow_artifact_field(&item, "n"), Some(&Value::Null));
    }

    #[test]
    fn artifacts_round_trip() {
        let artifacts = json!({"artifacts": [{
            "id": "report", "kind": "chart", "title": "T", "spec": {"x": {"field": "a"}},
            "version": 2, "itemCount": 3, "primary": true,
            "versions": [
                {"version": 1, "publishedAt": 1},
                {"version": 2, "publishedAt": 2, "spec": {"x": {"field": "a"}}, "primary": true}
            ]
        }]});
        let parsed = v4_conversation_workflow_run_artifacts_result_schema()
            .parse(&artifacts)
            .expect("valid");
        let typed: V4ConversationWorkflowRunArtifactsResult =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let mut too_new = artifacts.clone();
        too_new["artifacts"][0]["version"] = json!(17);
        assert!(
            !v4_conversation_workflow_run_artifacts_result_schema()
                .safe_parse(&too_new)
                .success
        );
        let summary = json!({"id": "f", "kind": "file", "version": 1, "bytes": 10});
        let parsed = workflow_run_artifact_summary_schema()
            .parse(&summary)
            .expect("valid");
        let typed: WorkflowRunArtifactSummary =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
    }

    #[test]
    fn read_results_check_base64_size_and_offsets() {
        let schema = v4_conversation_workflow_run_artifact_read_result_schema();
        let valid = json!({"dataBase64": "AQID", "mediaType": "text/markdown", "totalBytes": 3,
                           "nextOffset": null});
        let parsed = schema.parse(&valid).expect("valid");
        let typed: V4ConversationWorkflowRunArtifactReadResult =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        let error = schema
            .parse(
                &json!({"dataBase64": "AQI", "mediaType": "x", "totalBytes": 3,
                           "nextOffset": null}),
            )
            .expect_err("invalid base64");
        assert_eq!(error.issues[0].message, "invalid base64");
        let error = schema
            .parse(
                &json!({"dataBase64": "AQID", "mediaType": "x", "totalBytes": 3,
                           "nextOffset": 4}),
            )
            .expect_err("offset beyond the end");
        assert_eq!(error.issues[0].message, "nextOffset exceeds totalBytes");
        let big = "A".repeat(700_000);
        let error = schema
            .parse(
                &json!({"dataBase64": big, "mediaType": "x", "totalBytes": 600000,
                           "nextOffset": null}),
            )
            .expect_err("chunk too large");
        assert_eq!(
            error.issues[0].to_json(),
            json!({
                "code": "too_big", "maximum": 524288, "origin": "string", "inclusive": true,
                "message": "workflow artifact read chunk exceeds decoded byte limit",
                "path": ["dataBase64"]
            })
        );
        assert_eq!(decoded_base64_byte_length(""), Some(0));
        assert_eq!(decoded_base64_byte_length("Zg=="), Some(1));
        assert_eq!(decoded_base64_byte_length("Zg=a"), None);
    }
}
