//! Port of `packages/shared/src/zcode-protocol/index.ts`: the ZCode Protocol (the legacy main
//! protocol between app and agent): the request, notification, response and error envelopes,
//! the method and notification tables, and the parameter, result and event schemas of every
//! method, with the types inferred from them.
//!
//! The TypeScript file is the deletion boundary of the old protocol: it goes away as a whole
//! when the old protocol client and server groups are deleted. Schemas that nothing outside
//! consumes are mostly inner parts of live unions and stay with their host.
//!
//! Differences from the TypeScript:
//! - Every `fooSchema` is `pub fn foo_schema() -> Schema`, built once and cached (the schemas
//!   are trees of `Arc` nodes, so a clone is cheap). Every exported `type Foo = z.infer<...>`
//!   is a serde type `Foo`; schemas without an exported type in the TypeScript have no Rust
//!   type either, unless an exported type needs their shape.
//! - String-literal unions are enums declared with [`wire_string_enum!`](crate::wire_string_enum)
//!   (serde names, `as_str`, `ALL` in declaration order). A field holding a single literal is a
//!   one-value enum of the same kind; when the literal is the first key of the object it is the
//!   serde tag of the struct instead.
//! - Discriminated unions whose discriminator is the first key of every option are
//!   `#[serde(tag = ...)]` enums. When the discriminator is not the first key (options built
//!   with `.extend`), the enum is untagged and every option keeps the discriminator as a typed
//!   one-value field in its place, so serialisation keeps the key order of the TypeScript.
//! - Numbers: `.int()` with a lower bound of 0 is `u64`, other `.int()` is `i64`, everything
//!   else `f64`. `x?: T` is `Option<T>` (skipped when absent), `T | null` is `Option<T>`
//!   (written as `null`), `x?: T | null` and optional `unknown` values are `zc_json::Maybe<T>`.
//! - `z.record(z.string(), T)` with a typed `T` is [`WireRecord<T>`], a map that keeps the key
//!   order of the input; records of `unknown` are `serde_json::Map`.
//! - `Object.freeze`d method tables are `pub const` string constants grouped in structs of
//!   `&'static str` fields with the TypeScript key names in snake case.

use std::fmt;
use std::marker::PhantomData;
use std::sync::OnceLock;

use serde::de::{MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};
use zc_schema::{
    IssueSpec, PathSegment, RefineCtx, Schema, array, boolean, discriminated_union, enum_, literal,
    number, object, record, string, union, unknown,
};

use crate::account_provider_state::account_provider_unavailable_reason_schema;
use crate::app_runtime_preferences::{AppToolSearchMode, app_tool_search_mode_schema};
use crate::bash_output_display::bash_output_display_schema;
use crate::bots::{ZCodeAutomationBotDeliveryTarget, zcode_automation_bot_delivery_target_schema};
use crate::browser_use::backend::{
    BrowserBackendListResult, BrowserSessionContextKind, browser_backend_list_result_schema,
    browser_session_context_kind_schema,
};
use crate::browser_use::command_metadata::{BrowserClientMode, browser_client_mode_schema};
use crate::browser_use::commands::{BrowserCommand, browser_command_schema};
use crate::browser_use::result::{BrowserCommandResult, browser_command_result_schema};
use crate::database_startup::{
    DatabaseMigrationFacts, DatabaseStartupErrorCode, database_migration_facts_schema,
    database_startup_error_code_schema, database_startup_error_details_schema,
};
use crate::dynamic_workflow_feature::{DYNAMIC_WORKFLOW_MODES, DynamicWorkflowMode};
use crate::execution_output_preview::execution_output_preview_schema;
use crate::mcp_apps::app_tools::{
    MCP_APPS_APP_TOOL_CALL_ID_MAX_CHARS, MCP_APPS_APP_TOOL_ERROR_MESSAGE_MAX_CHARS,
    MCP_APPS_APP_TOOLS_MAX_PER_INSTANCE, McpAppsAppToolCallResult, McpAppsAppToolDescriptor,
    mcp_apps_app_tool_call_result_schema, mcp_apps_app_tool_descriptor_schema,
};
use crate::mcp_apps::instance::{McpAppInstance, mcp_app_instance_schema};
use crate::mcp_apps::sampling::{
    McpAppsSamplingParams, mcp_apps_sampling_params_schema, mcp_apps_sampling_result_schema,
};
use crate::model_config::{
    ModelInputFormatData, ModelOutputFormatData, complete_model_properties_data_schema,
};
use crate::model_execution::model_execution_schema;
use crate::model_selection::{ModelSelection, model_selection_schema};
use crate::official_mcp_auth::{
    OFFICIAL_MCP_AUTH_PORT_FAILURE_REASONS, OfficialMcpAuthPortFailureReason,
};
use crate::remote_target::presence;
use crate::request_security_edition::verification_policy::{
    REQUEST_VERIFICATION_REASONS, RequestVerificationReason,
};
use crate::usage_stats::{APP_USAGE_RANGES, AppUsageRange, app_usage_snapshot_schema};
use crate::validation_app_settings::{
    IntegratedTerminalShellSelection, integrated_terminal_shell_selection_schema,
};
use crate::zcode_protocol_legacy_types::{
    ZCodeInteractionRequestOrigin, ZCodeMessageWithParts, ZCodeSessionInfo,
    ZCodeSessionRuntimeState, ZCodeSessionStatus, zcode_delivery_kind_schema,
    zcode_interaction_request_origin_schema, zcode_message_part_schema,
    zcode_message_visibility_schema, zcode_message_with_parts_schema,
    zcode_permission_decision_schema, zcode_permission_response_schema,
    zcode_permission_update_schema, zcode_session_goal_schema, zcode_session_info_schema,
    zcode_session_mode_schema, zcode_session_runtime_state_schema, zcode_session_status_schema,
    zcode_synthetic_user_message_source_schema, zcode_workspace_ref_schema,
};
use crate::zcode_protocol_v4::core::PROTOCOL_V4_LIMITS;
use crate::zcode_protocol_v4::snapshot::{ErrorAttribution, error_attribution_schema};
use crate::zcode_task_mode_schema::{ZCodeTaskMode, zcode_task_mode_schema};
// The inferred types of the slash command and permission option schemas are the interfaces of
// zcode-task-types-core.ts (same shapes); the TypeScript protocol file declares no type of its
// own for them.
use crate::zcode_task_types_core::{ZCodePermissionOption, ZCodeSlashCommand};

// Name resolution and pending results of bot replies use the same strict schema in the app and
// the CLI.
use super::trace::zcode_protocol_trace_schema as trace_schema;
pub use super::trace::{ZCodeProtocolTrace, zcode_protocol_trace_schema};
pub use crate::channel_mention::{channel_reply_request_schema, channel_reply_result_schema};
pub use crate::conversation_selection::{conversation_quote_schema, conversation_quotes_schema};
pub use crate::model_execution::ModelExecutionSelectionFallback;
pub use crate::off_peak_execution::*;
// Background details share a reduced read-only response schema without command or timing
// metadata.
pub use crate::attachment_source::{AttachmentSourceKind, attachment_source_kind_schema};
pub use crate::background_bash_output::*;
pub use crate::local_ttft::*;
pub use crate::process_diagnostic::*;
pub use crate::zcode_protocol_legacy_types::{ZCodeDeliveryKind, ZCodeWorkspaceRef};
pub use crate::zcode_protocol_v4::rows::{
    HookExecutionProjection, HookInvocationRow, hook_execution_projection_schema,
    hook_invocation_row_schema,
};
pub use crate::zcode_protocol_v4::sessions_index::{
    SessionsIndexReconcileParams, SessionsIndexReconcileResult,
    sessions_index_reconcile_params_schema, sessions_index_reconcile_result_schema,
};
pub use crate::zcode_protocol_v4::snapshot::{ActiveWorkSummary, active_work_summary_schema};

/// Declares a string-literal union as a Copy enum: one variant per literal, serialised as the
/// literal, with `as_str()` and `ALL` (the literals in declaration order, the order of the
/// TypeScript tuple). Used by the files of `zc-shared` that port zod enums.
#[doc(hidden)]
#[macro_export]
macro_rules! wire_string_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $($(#[$vmeta:meta])* $variant:ident = $value:literal),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, Hash, ::serde::Serialize, ::serde::Deserialize,
        )]
        $vis enum $name {
            $($(#[$vmeta])* #[serde(rename = $value)] $variant),+
        }

        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// Every literal, in declaration order (the tuple given to `z.enum`).
            pub const VALUES: &'static [&'static str] = &[$($value),+];

            /// The literal of this value.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $($name::$variant => $value),+
                }
            }
        }
    };
}

/// Builds a schema once per process and hands out clones (a clone shares the nodes).
macro_rules! cached {
    ($build:expr) => {{
        static CELL: OnceLock<Schema> = OnceLock::new();
        CELL.get_or_init(|| $build).clone()
    }};
}

/// A `z.record(z.string(), T)` value: string keys mapped to typed values, kept in input order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WireRecord<T>(pub Vec<(String, T)>);

impl<T> WireRecord<T> {
    /// The value under `key`.
    pub fn get(&self, key: &str) -> Option<&T> {
        self.0
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value)
    }

    /// The entries in order.
    pub fn iter(&self) -> impl Iterator<Item = &(String, T)> {
        self.0.iter()
    }

    /// The number of entries.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// True when there is no entry.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl<T: Serialize> Serialize for WireRecord<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (key, value) in &self.0 {
            map.serialize_entry(key, value)?;
        }
        map.end()
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for WireRecord<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct RecordVisitor<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for RecordVisitor<T> {
            type Value = WireRecord<T>;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> Result<Self::Value, A::Error> {
                let mut entries: Vec<(String, T)> = Vec::new();
                while let Some((key, value)) = access.next_entry::<String, T>()? {
                    match entries.iter_mut().find(|(name, _)| *name == key) {
                        Some(slot) => slot.1 = value,
                        None => entries.push((key, value)),
                    }
                }
                Ok(WireRecord(entries))
            }
        }

        deserializer.deserialize_map(RecordVisitor(PhantomData))
    }
}

/// `z.string().min(1).max(n)`.
fn bounded(max: usize) -> Schema {
    string().min(1).max(max)
}

/// The schema of the parameters of a topic resource read.
pub fn zcode_topic_resource_read_params_schema() -> Schema {
    cached!(
        object([
            ("requestId", bounded(256)),
            ("taskId", bounded(256)),
            ("inputId", bounded(256)),
            ("authorizationId", bounded(256)),
            ("messageId", bounded(256)),
            ("resourceIndex", number().int().nonnegative()),
        ])
        .strict()
    )
}

/// The schema of the result of a topic resource read.
pub fn zcode_topic_resource_read_result_schema() -> Schema {
    cached!(
        object([
            ("ref", string().min(1)),
            ("fileName", bounded(1024)),
            ("mime", bounded(256)),
            (
                "bytes",
                number()
                    .int()
                    .min(0)
                    .max(PROTOCOL_V4_LIMITS.attachment_max_bytes as f64),
            ),
        ])
        .strict()
    )
}

/// The schema of the parameters of a topic resource cancel.
pub fn zcode_topic_resource_cancel_params_schema() -> Schema {
    cached!(object([("requestId", bounded(256)), ("taskId", bounded(256))]).strict())
}

/// The schema of the result of a topic resource cancel.
pub fn zcode_topic_resource_cancel_result_schema() -> Schema {
    cached!(object([("cancelled", boolean())]).strict())
}

/// The type inferred from [`zcode_topic_resource_read_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTopicResourceReadParams {
    /// The relay request.
    pub request_id: String,
    /// The task.
    pub task_id: String,
    /// The input.
    pub input_id: String,
    /// The authorization.
    pub authorization_id: String,
    /// The message.
    pub message_id: String,
    /// The index of the resource in the message.
    pub resource_index: u64,
}

/// The type inferred from [`zcode_topic_resource_read_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTopicResourceReadResult {
    /// The reference of the stored resource.
    #[serde(rename = "ref")]
    pub ref_: String,
    /// The file name.
    pub file_name: String,
    /// The MIME type.
    pub mime: String,
    /// The size in bytes.
    pub bytes: u64,
}

/// The protocol name.
pub const ZCODE_PROTOCOL_NAME: &str = "ZCode Protocol";
/// The protocol version.
pub const ZCODE_PROTOCOL_VERSION: u32 = 1;
/// The V4 wire version. The V4 wire and the legacy main protocol coexist; the legacy version
/// must never be rewritten for the physical framing of V4.
pub const ZCODE_PROTOCOL_V4_WIRE_VERSION: u32 = 3;

/// The schema of the runtime capabilities.
pub fn zcode_runtime_capabilities_schema() -> Schema {
    cached!(object([
        ("historyFirst", boolean().optional()),
        ("independentPlanState", boolean().optional()),
    ]))
}

/// The error codes of the protocol (`zcodeProtocolErrorCodes`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZCodeProtocolErrorCodes {
    /// The session is unavailable.
    pub session_unavailable: i64,
}

/// The error codes of the protocol.
pub const ZCODE_PROTOCOL_ERROR_CODES: ZCodeProtocolErrorCodes = ZCodeProtocolErrorCodes {
    session_unavailable: -32004,
};

/// `z.string().trim().min(1)`.
fn non_empty_string() -> Schema {
    string().trim().min(1)
}

/// `z.record(z.string(), z.unknown())`.
fn json_object_schema() -> Schema {
    record(string(), unknown())
}

/// `z.number().int().nonnegative()`.
fn timestamp_ms_schema() -> Schema {
    number().int().nonnegative()
}

/// A timestamp in milliseconds, a non-empty string or a date.
fn protocol_instant_schema() -> Schema {
    union(vec![
        timestamp_ms_schema(),
        non_empty_string(),
        zc_schema::date(),
    ])
}

/// A JavaScript regular expression for a string check.
fn js_regex(source: &str, flags: &str) -> zc_regex::JsRegex {
    zc_regex::JsRegex::new(source, flags)
        .expect("the regular expressions of the protocol are valid JavaScript patterns")
}

// The display of a tool result is not bound by the text budget of the model; Node REPL images
// must be strictly bounded at the Agent/App protocol boundary so that screenshots cannot grow
// continuous or replayable messages without bound.
/// The schema of the Node REPL image display of a tool result.
pub fn zcode_node_repl_image_tool_result_display_schema() -> Schema {
    cached!(
        object([
            ("kind", literal("node_repl_images")),
            (
                "images",
                array(
                    object([
                        ("base64", string().min(1).max(200 * 1024)),
                        (
                            "mimeType",
                            string().regex(js_regex("^image\\/[a-z0-9.+-]+$", "iu")),
                        ),
                    ])
                    .strict(),
                )
                .min(1)
                .max(2),
            ),
            ("truncated", boolean().optional()),
            ("source", literal("browser_turn_end").optional()),
        ])
        .strict()
    )
}

// Likewise: the type check diagnostics of CreateWorkflow are a display channel too and must be
// bounded at the protocol boundary. The causality graph is already bounded at the tool output
// boundary; the same bounds are mirrored here (kept in line with the v4 rows).
// The vocabulary of the graph is deliberately small: step cards, actor lanes, one kind of arrow
// ("runs after"; `back` only marks a back edge) and the return marker. The analyser's kind,
// certainty, exact and region do not enter the payload.
// A name formed only at run time (`agent(`researcher${i + 1}`)`) has the shape known
// statically: the literal before the first hole (head) and the literal after the last hole
// (tail). At least one is present; both are trimmed and hold meaningful characters.
// Bug fix: these two fields landed in contracts and the v4 mirror with 0a8b059f40 but this v3
// copy was missed; under .strict() a workflow with interpolated names failed the whole display
// validation and the graph vanished, so this must match v4 field for field.
fn zcode_workflow_name_pattern_schema() -> Schema {
    cached!(
        object([
            ("head", string().min(1).max(128).optional()),
            ("tail", string().min(1).max(128).optional()),
        ])
        .strict()
    )
}

/// The static shape of a name formed at run time.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ZCodeWorkflowNamePattern {
    /// The literal before the first hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// The literal after the last hole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<String>,
}

// One edge = runs after; step edges and phase edges have the same shape, `back` only marks a
// loop back edge.
fn zcode_workflow_edge_schema() -> Schema {
    cached!(
        object([
            ("from", bounded(64)),
            ("to", bounded(64)),
            ("back", literal(true).optional()),
        ])
        .strict()
    )
}

/// A `true` that is only ever present as `true` (`z.literal(true)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct True;

impl Serialize for True {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(true)
    }
}

impl<'de> Deserialize<'de> for True {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? {
            Ok(True)
        } else {
            Err(serde::de::Error::custom("expected the literal true"))
        }
    }
}

/// A "runs after" edge of the workflow graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeWorkflowEdge {
    /// The earlier node.
    pub from: String,
    /// The later node.
    pub to: String,
    /// Marks a loop back edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<True>,
}

fn zcode_create_workflow_causality_graph_display_schema() -> Schema {
    let id = || bounded(64);
    let position = || number().int().positive().optional();
    cached!(
        object([
            (
                "steps",
                array(
                    object([
                        ("id", id()),
                        // `hole`: the site of an open hole itself
                        // (docs/dynamic-workflow/presentation.md "Holes on the timeline");
                        // mirrors v4.
                        ("kind", enum_(&["ask", "world-read", "hole"])),
                        ("label", bounded(128)),
                        // The static shape of the name when an inline `agent()` receiver makes
                        // the label fall back to the default text.
                        (
                            "labelPattern",
                            zcode_workflow_name_pattern_schema().optional()
                        ),
                        ("line", position()),
                        ("column", position()),
                        ("lane", id()),
                        ("lanes", array(id()).max(32).optional()),
                        // The site id this was expanded from; only on copies expanded from a
                        // may-set lane (the join key of the live overlay). The field is
                        // additive: older payloads without it still pass .strict().
                        ("source", id().optional()),
                        // The phase the author marked with `phase("...")`. Present or absent
                        // together with the phases / phaseEdges / exits of the graph.
                        ("phase", id().optional()),
                        ("repeat", enum_(&["stack", "serial"]).optional()),
                        // This site was written by a fill: the value is the site id of that
                        // hole; mirrors v4.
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
                        ("name", bounded(128).optional()),
                        // The static shape when `name` is absent and the first argument of
                        // agent() is a template string with holes; exclusive with name.
                        (
                            "namePattern",
                            zcode_workflow_name_pattern_schema().optional()
                        ),
                        ("line", position()),
                        ("column", position()),
                    ])
                    .strict(),
                )
                .max(32),
            ),
            // Participants and handoffs; mirrors v4.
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
            (
                "handoffs",
                array(
                    zcode_workflow_edge_schema()
                        .extend([("types", array(bounded(128)).min(1).max(8).optional(),)])
                        .strict(),
                )
                .max(256),
            ),
            // The phase vocabulary: the grouping the author imposed, the nodes of the main
            // view. All or nothing with phaseEdges / exits / Step.phase: a script without marks
            // has none of them and the UI falls back to the step/lane view. Phases without
            // members are listed too. `unphased` has no name; the UI localises its label.
            (
                "phases",
                array(
                    object([
                        ("id", id()),
                        ("name", bounded(128).optional()),
                        ("line", position()),
                        ("column", position()),
                        // The other phases still running when this one is entered (their
                        // strands have not joined), in phase table order, without itself;
                        // absent when empty. A node fact, not an edge: control did not move
                        // from there, so it stays out of phaseEdges. The timeline folds
                        // neighbouring phases into one forked band from it, and the side bar
                        // mini track draws a double segment.
                        ("alongside", array(id()).min(1).max(32).optional()),
                        // This phase was written by a fill: the value is the site id of that
                        // hole; mirrors v4.
                        ("fill", id().optional()),
                    ])
                    .strict(),
                )
                .max(32)
                .optional(),
            ),
            (
                "phaseEdges",
                array(zcode_workflow_edge_schema()).max(128).optional(),
            ),
            // Phase streams (docs/dynamic-workflow/presentation.md "Streams"): data edges whose
            // two ends are alongside each other, only {from, to}: not "runs after", not in
            // phaseEdges, no back. Present or absent together with the vocabulary.
            (
                "phaseStreams",
                array(object([("from", id()), ("to", id())]).strict())
                    .max(128)
                    .optional(),
            ),
            // The holes still open, in source order (docs/dynamic-workflow/authoring.md
            // "Holes"); mirrors v4.
            (
                "holes",
                array(
                    object([
                        ("siteId", id()),
                        ("name", bounded(128)),
                        ("type", bounded(128)),
                        ("phase", id().optional()),
                        ("tail", boolean().optional()),
                    ])
                    .strict(),
                )
                .max(32)
                .optional(),
            ),
            // The phases after which control flow can complete normally (the "phase to return
            // value" arrows of the phase view); may be an empty array within the group.
            ("exits", array(id()).max(32).optional()),
            ("sink", array(id()).max(64).optional()),
            ("truncated", boolean().optional()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The kind of a step of the workflow graph.
    pub enum ZCodeWorkflowStepKind {
        /// An agent ask.
        Ask = "ask",
        /// A read of the world.
        WorldRead = "world-read",
        /// The site of an open hole.
        Hole = "hole",
    }
}

crate::wire_string_enum! {
    /// How a repeated step is drawn.
    pub enum ZCodeWorkflowStepRepeat {
        /// Stacked copies.
        Stack = "stack",
        /// One after another.
        Serial = "serial",
    }
}

/// A step card of the workflow graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkflowGraphStep {
    /// The step id.
    pub id: String,
    /// The kind.
    pub kind: ZCodeWorkflowStepKind,
    /// The label.
    pub label: String,
    /// The static shape of the name behind a fallback label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_pattern: Option<ZCodeWorkflowNamePattern>,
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
    /// How a repeated step is drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat: Option<ZCodeWorkflowStepRepeat>,
    /// The hole whose fill wrote this site.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
}

/// An actor lane of the workflow graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkflowGraphLane {
    /// The lane id.
    pub id: String,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The static shape of a name formed at run time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_pattern: Option<ZCodeWorkflowNamePattern>,
    /// The source line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// The source column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u64>,
}

/// The position of a participant in its group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeWorkflowParticipantMember {
    /// The index.
    pub index: u64,
    /// The size of the group.
    pub of: u64,
}

/// A participant of the workflow graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeWorkflowGraphParticipant {
    /// The participant id.
    pub id: String,
    /// The phase.
    pub phase: String,
    /// The lane.
    pub lane: String,
    /// The steps.
    pub steps: Vec<String>,
    /// The position in its group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub member: Option<ZCodeWorkflowParticipantMember>,
    /// Marks a group of many.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub many: Option<True>,
}

/// A handoff edge of the workflow graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeWorkflowGraphHandoff {
    /// The earlier node.
    pub from: String,
    /// The later node.
    pub to: String,
    /// Marks a loop back edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<True>,
    /// The types handed over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<Vec<String>>,
}

/// A phase of the workflow graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeWorkflowGraphPhase {
    /// The phase id.
    pub id: String,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The source line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
    /// The source column.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u64>,
    /// The other phases still running when this one is entered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alongside: Option<Vec<String>>,
    /// The hole whose fill wrote this phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
}

/// A phase stream of the workflow graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeWorkflowGraphStream {
    /// One end.
    pub from: String,
    /// The other end.
    pub to: String,
}

/// An open hole of the workflow graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkflowGraphHole {
    /// The site id.
    pub site_id: String,
    /// The name.
    pub name: String,
    /// The type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The phase.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    /// Whether the hole is in tail position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tail: Option<bool>,
}

/// The causality graph of a CreateWorkflow display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeCreateWorkflowCausalityGraphDisplay {
    /// The step cards.
    pub steps: Vec<ZCodeWorkflowGraphStep>,
    /// The actor lanes.
    pub lanes: Vec<ZCodeWorkflowGraphLane>,
    /// The participants.
    pub participants: Vec<ZCodeWorkflowGraphParticipant>,
    /// The handoffs.
    pub handoffs: Vec<ZCodeWorkflowGraphHandoff>,
    /// The phase vocabulary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phases: Option<Vec<ZCodeWorkflowGraphPhase>>,
    /// The phase edges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_edges: Option<Vec<ZCodeWorkflowEdge>>,
    /// The phase streams.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_streams: Option<Vec<ZCodeWorkflowGraphStream>>,
    /// The open holes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<ZCodeWorkflowGraphHole>>,
    /// The phases after which control can complete normally.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exits: Option<Vec<String>>,
    /// The return value markers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sink: Option<Vec<String>>,
    /// Whether the graph was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

/// The schema of the CreateWorkflow display of a tool result.
pub fn zcode_create_workflow_tool_result_display_schema() -> Schema {
    cached!(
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
                zcode_create_workflow_causality_graph_display_schema().optional(),
            ),
            ("truncated", boolean().optional()),
            // The hole a FillWorkflowHole row fills (docs/dynamic-workflow/presentation.md "The
            // fill row"); mirrors v4. Why: dwf-recursive added the hole fields only to contracts
            // and v4, the .strict() of v3 rejected the whole tool.updated, and the desktop v3
            // subscription dropped CreateWorkflow / FillWorkflowHole results with holes as
            // invalid events.
            (
                "fill",
                object([
                    ("siteId", bounded(64)),
                    ("name", bounded(128)),
                    ("draftPath", string().min(1).max(1_024).optional()),
                    ("line", number().int().positive().optional()),
                ])
                .strict()
                .optional(),
            ),
        ])
        .strict()
    )
}

/// The tool result objects whose `display` has a known kind are checked against the display
/// schema of that kind; issues are reported under `display`.
fn zcode_tool_result_object_schema() -> Schema {
    cached!(json_object_schema().super_refine(check_tool_result_display))
}

fn check_tool_result_display(result: &Value, context: &mut RefineCtx) {
    let Some(display) = result.get("display") else {
        return;
    };
    if !display.is_object() {
        return;
    }
    let schema = match display.get("kind").and_then(Value::as_str) {
        Some("node_repl_images") => zcode_node_repl_image_tool_result_display_schema(),
        Some("create_workflow") => zcode_create_workflow_tool_result_display_schema(),
        Some("bash_output") => bash_output_display_schema(),
        _ => return,
    };
    let parsed = schema.safe_parse(display);
    if parsed.success {
        return;
    }
    let Some(error) = parsed.error else {
        return;
    };
    for issue in error.issues {
        let mut path = vec![PathSegment::Key("display".to_string())];
        path.extend(issue.path.iter().cloned());
        // `ctx.addIssue({ ...issue, path: ["display", ...issue.path] })`: the spread keeps the
        // issue's own key order (`expected` before `code`).
        context.add_issue(IssueSpec::from_issue(&issue).path(path));
    }
}

/// The schema of a request id: a string or an integer.
pub fn zcode_protocol_request_id_schema() -> Schema {
    cached!(union(vec![string(), number().int()]))
}

/// The type inferred from [`zcode_protocol_request_id_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeProtocolRequestId {
    /// A string id.
    String(String),
    /// An integer id.
    Number(i64),
}

// Remote history attachments travel only over the private reverse channel of the existing
// connection; one chunk stays within the RPC frame budget.
/// The size of one relay chunk.
pub const TOPIC_RESOURCE_RELAY_CHUNK_BYTES: u64 = 384 * 1024;
/// The relay channel of topic resources.
pub const TOPIC_RESOURCE_RELAY_CHANNEL: &str = "host-topic-resource";

/// The schema of a topic resource relay request.
pub fn zcode_topic_resource_relay_request_schema() -> Schema {
    cached!(
        zcode_topic_resource_read_params_schema()
            .extend([
                ("workspacePath", bounded(4096)),
                ("workspaceIdentity", bounded(4096)),
                ("remoteSessionId", bounded(256)),
                ("trace", trace_schema().optional()),
            ])
            .strict()
    )
}

/// The type inferred from [`zcode_topic_resource_relay_request_schema`]. What the authorization id
/// lets its holder do is not known, so the debug text says only whether it is there.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTopicResourceRelayRequest {
    /// The relay request.
    pub request_id: String,
    /// The task.
    pub task_id: String,
    /// The input.
    pub input_id: String,
    /// The authorization.
    pub authorization_id: String,
    /// The message.
    pub message_id: String,
    /// The index of the resource in the message.
    pub resource_index: u64,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    pub workspace_identity: String,
    /// The remote session.
    pub remote_session_id: String,
    /// The trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<ZCodeProtocolTrace>,
}

impl fmt::Debug for ZCodeTopicResourceRelayRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ZCodeTopicResourceRelayRequest {
            request_id,
            task_id,
            input_id,
            authorization_id,
            message_id,
            resource_index,
            workspace_path,
            workspace_identity,
            remote_session_id,
            trace,
        } = self;
        let authorization = if authorization_id.is_empty() {
            "absent"
        } else {
            "present"
        };
        f.debug_struct("ZCodeTopicResourceRelayRequest")
            .field("request_id", request_id)
            .field("task_id", task_id)
            .field("input_id", input_id)
            .field("authorization_id", &authorization)
            .field("message_id", message_id)
            .field("resource_index", resource_index)
            .field("workspace_path", workspace_path)
            .field("workspace_identity", workspace_identity)
            .field("remote_session_id", remote_session_id)
            .field("trace", trace)
            .finish()
    }
}

/// The schema of the key of a relay transfer.
pub fn zcode_topic_resource_relay_key_schema() -> Schema {
    zcode_topic_resource_cancel_params_schema()
}

/// The schema of a relay chunk request.
pub fn zcode_topic_resource_relay_chunk_request_schema() -> Schema {
    cached!(
        zcode_topic_resource_relay_key_schema()
            .extend([("index", number().int().nonnegative())])
            .strict()
    )
}

/// The schema of the metadata of a relayed resource.
pub fn zcode_topic_resource_relay_metadata_schema() -> Schema {
    let max_bytes = PROTOCOL_V4_LIMITS.attachment_max_bytes as f64;
    cached!(
        object([
            ("fileName", bounded(1024)),
            ("mime", bounded(256)),
            ("bytes", number().int().min(0).max(max_bytes)),
            (
                "totalChunks",
                number()
                    .int()
                    .min(0)
                    .max((max_bytes / TOPIC_RESOURCE_RELAY_CHUNK_BYTES as f64).ceil()),
            ),
            (
                "checksum",
                string().regex(js_regex("^sha256:[a-f0-9]{64}$", "")),
            ),
        ])
        .strict()
    )
}

/// The schema of one relay chunk.
pub fn zcode_topic_resource_relay_chunk_schema() -> Schema {
    cached!(
        object([(
            "dataBase64",
            string().max((TOPIC_RESOURCE_RELAY_CHUNK_BYTES / 3) * 4),
        )])
        .strict()
    )
}

/// The schema of a request envelope.
pub fn zcode_protocol_request_schema() -> Schema {
    cached!(
        object([
            ("id", zcode_protocol_request_id_schema()),
            ("method", non_empty_string()),
            ("params", unknown().optional()),
            ("trace", trace_schema().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_protocol_request_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeProtocolRequest {
    /// The request id.
    pub id: ZCodeProtocolRequestId,
    /// The method.
    pub method: String,
    /// The parameters.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub params: zc_json::Maybe<Value>,
    /// The trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<ZCodeProtocolTrace>,
}

/// The schema of a notification envelope.
pub fn zcode_protocol_notification_schema() -> Schema {
    cached!(
        object([
            ("method", non_empty_string()),
            ("params", unknown().optional()),
            ("trace", trace_schema().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_protocol_notification_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeProtocolNotification {
    /// The method.
    pub method: String,
    /// The parameters.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub params: zc_json::Maybe<Value>,
    /// The trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace: Option<ZCodeProtocolTrace>,
}

/// The schema of a response envelope.
pub fn zcode_protocol_response_schema() -> Schema {
    cached!(
        object([
            ("id", zcode_protocol_request_id_schema()),
            ("result", unknown()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_protocol_response_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeProtocolResponse {
    /// The id of the request answered.
    pub id: ZCodeProtocolRequestId,
    /// The result (`null` when the key is absent).
    #[serde(default)]
    pub result: Value,
}

/// The schema of an error envelope.
pub fn zcode_protocol_error_schema() -> Schema {
    cached!(
        object([
            ("id", zcode_protocol_request_id_schema()),
            (
                "error",
                object([
                    ("code", number().int()),
                    ("message", non_empty_string()),
                    ("data", unknown().optional()),
                ])
                .strict(),
            ),
        ])
        .strict()
    )
}

/// The error object of an error envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeProtocolErrorBody {
    /// The error code.
    pub code: i64,
    /// The message.
    pub message: String,
    /// Extra data.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub data: zc_json::Maybe<Value>,
}

/// The type inferred from [`zcode_protocol_error_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeProtocolError {
    /// The id of the request answered.
    pub id: ZCodeProtocolRequestId,
    /// The error.
    pub error: ZCodeProtocolErrorBody,
}

/// The schema of any protocol message.
pub fn zcode_protocol_message_schema() -> Schema {
    cached!(union(vec![
        zcode_protocol_request_schema(),
        zcode_protocol_notification_schema(),
        zcode_protocol_response_schema(),
        zcode_protocol_error_schema(),
    ]))
}

/// The type inferred from [`zcode_protocol_message_schema`]. Deserialisation tries the options
/// in schema order; the strict schema decides which one a value is, so parse with the schema
/// first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeProtocolMessage {
    /// A request.
    Request(ZCodeProtocolRequest),
    /// A notification.
    Notification(ZCodeProtocolNotification),
    /// An error (tried before the response: an error has no `result`).
    Error(ZCodeProtocolError),
    /// A response.
    Response(ZCodeProtocolResponse),
}

/// The notification methods (`zcodeProtocolNotifications`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZCodeProtocolNotifications {
    /// The storage startup state.
    pub storage_startup: &'static str,
    /// The provider runtime headers request was cancelled.
    pub provider_runtime_headers_cancelled: &'static str,
    /// MCP telemetry.
    pub mcp_telemetry: &'static str,
    /// MCP resource samples.
    pub mcp_resource_samples: &'static str,
    /// Tool execution resources.
    pub tool_exec_resource: &'static str,
    /// Plugin operation progress.
    pub plugin_operation_progress: &'static str,
    /// A process resource sample.
    pub process_resource_sample: &'static str,
    /// Process network requests.
    pub process_network_requests: &'static str,
}

/// The notification methods.
pub const ZCODE_PROTOCOL_NOTIFICATIONS: ZCodeProtocolNotifications = ZCodeProtocolNotifications {
    storage_startup: "startup/storageState",
    provider_runtime_headers_cancelled: "interaction/providerRuntimeHeadersCancelled",
    mcp_telemetry: "process/mcpTelemetry",
    mcp_resource_samples: "process/mcpResourceSamples",
    tool_exec_resource: "process/toolExecResource",
    plugin_operation_progress: "plugins/operationProgress",
    process_resource_sample: "process/resourceSample",
    process_network_requests: "process/networkRequests",
};

/// The startup control plane is independent of the task stream; the database identity must not
/// carry paths or credentials.
pub fn zcode_storage_startup_state_schema() -> Schema {
    cached!(
        object([
            ("schemaVersion", literal(1)),
            ("attemptId", bounded(128)),
            ("sequence", number().int().positive()),
            ("databaseId", bounded(128)),
            ("databaseKind", enum_(&["session", "tasks-index"])),
            (
                "phase",
                enum_(&[
                    "checking",
                    "waiting_for_lock",
                    "migrating",
                    "committing",
                    "ready",
                    "failed",
                ]),
            ),
            // Includes the optional lastAppliedMigrationId read under the lock before the
            // version SQL; older notifications still parse.
            ("migration", database_migration_facts_schema().optional()),
            ("elapsedMs", number().nonnegative().finite()),
            ("completed", number().int().nonnegative().optional()),
            ("total", number().int().nonnegative().optional()),
            ("errorCode", database_startup_error_code_schema().optional()),
        ])
        .extend(
            database_startup_error_details_schema()
                .shape()
                .map(<[(String, Schema)]>::to_vec)
                .unwrap_or_default(),
        )
        .strict()
        .super_refine(|state, context| {
            let failed = state.get("phase").and_then(Value::as_str) == Some("failed");
            let has_code = state
                .get("errorCode")
                .is_some_and(|code| !code.is_null() && code.as_str() != Some(""));
            if failed && !has_code {
                context.add_issue(IssueSpec::custom("failed requires errorCode"));
            }
        })
    )
}

/// The schema version literal `1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct One;

impl Serialize for One {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u64(1)
    }
}

impl<'de> Deserialize<'de> for One {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if f64::deserialize(deserializer)? == 1.0 {
            Ok(One)
        } else {
            Err(serde::de::Error::custom("expected the literal 1"))
        }
    }
}

crate::wire_string_enum! {
    /// The kind of database being started.
    pub enum ZCodeStorageDatabaseKind {
        /// A session database.
        Session = "session",
        /// The task index database.
        TasksIndex = "tasks-index",
    }
}

crate::wire_string_enum! {
    /// The phase of a database startup.
    pub enum ZCodeStorageStartupPhase {
        /// Checking.
        Checking = "checking",
        /// Waiting for the lock.
        WaitingForLock = "waiting_for_lock",
        /// Running migrations.
        Migrating = "migrating",
        /// Committing.
        Committing = "committing",
        /// Ready.
        Ready = "ready",
        /// Failed.
        Failed = "failed",
    }
}

/// The type inferred from [`zcode_storage_startup_state_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeStorageStartupState {
    /// Always 1.
    pub schema_version: One,
    /// The startup attempt.
    pub attempt_id: String,
    /// The sequence number within the attempt.
    pub sequence: u64,
    /// The database identity.
    pub database_id: String,
    /// The kind of database.
    pub database_kind: ZCodeStorageDatabaseKind,
    /// The phase.
    pub phase: ZCodeStorageStartupPhase,
    /// The migration facts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration: Option<DatabaseMigrationFacts>,
    /// The elapsed time.
    pub elapsed_ms: f64,
    /// Completed steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed: Option<u64>,
    /// Total steps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
    /// The error code of a failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_code: Option<DatabaseStartupErrorCode>,
    /// The SQLite error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sqlite_code: Option<i64>,
    /// The system error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_code: Option<String>,
    /// The frozen migration id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub migration_id: Option<String>,
}

fn zcode_mcp_telemetry_platform_schema() -> Schema {
    cached!(enum_(&[
        "aix", "android", "darwin", "freebsd", "haiku", "linux", "netbsd", "openbsd", "sunos",
        "win32", "cygwin",
    ]))
}

crate::wire_string_enum! {
    /// The Node.js platform names of the telemetry.
    pub enum ZCodeMcpTelemetryPlatform {
        /// AIX.
        Aix = "aix",
        /// Android.
        Android = "android",
        /// macOS.
        Darwin = "darwin",
        /// FreeBSD.
        Freebsd = "freebsd",
        /// Haiku.
        Haiku = "haiku",
        /// Linux.
        Linux = "linux",
        /// NetBSD.
        Netbsd = "netbsd",
        /// OpenBSD.
        Openbsd = "openbsd",
        /// SunOS.
        Sunos = "sunos",
        /// Windows.
        Win32 = "win32",
        /// Cygwin.
        Cygwin = "cygwin",
    }
}

fn zcode_mcp_telemetry_arch_schema() -> Schema {
    cached!(enum_(&[
        "arm", "arm64", "ia32", "loong64", "mips", "mipsel", "ppc", "ppc64", "riscv64", "s390",
        "s390x", "x64",
    ]))
}

crate::wire_string_enum! {
    /// The Node.js architecture names of the telemetry.
    pub enum ZCodeMcpTelemetryArch {
        /// 32-bit ARM.
        Arm = "arm",
        /// 64-bit ARM.
        Arm64 = "arm64",
        /// 32-bit x86.
        Ia32 = "ia32",
        /// LoongArch 64.
        Loong64 = "loong64",
        /// MIPS.
        Mips = "mips",
        /// Little-endian MIPS.
        Mipsel = "mipsel",
        /// PowerPC.
        Ppc = "ppc",
        /// 64-bit PowerPC.
        Ppc64 = "ppc64",
        /// RISC-V 64.
        Riscv64 = "riscv64",
        /// S/390.
        S390 = "s390",
        /// 64-bit S/390.
        S390x = "s390x",
        /// x86-64.
        X64 = "x64",
    }
}

fn zcode_mcp_telemetry_base_schema() -> Schema {
    cached!(
        object([
            ("arch", zcode_mcp_telemetry_arch_schema()),
            ("occurredAt", number().int().nonnegative()),
            ("platform", zcode_mcp_telemetry_platform_schema()),
        ])
        .strict()
    )
}

fn zcode_mcp_id_schema() -> Schema {
    cached!(string().regex(js_regex(
        "^(?:builtin:(?:[A-Za-z0-9._~-]|%[0-9A-F]{2})+(?::(?:[A-Za-z0-9._~-]|%[0-9A-F]{2})+)*|(?:plugin|custom):[a-f0-9]{12})$",
        "",
    )))
}

fn zcode_mcp_process_telemetry_base_shape() -> Vec<(&'static str, Schema)> {
    vec![
        ("mcpId", zcode_mcp_id_schema()),
        ("mcpInstanceId", non_empty_string()),
        ("mcpIsolation", enum_(&["session", "workspace"])),
        ("mcpSource", enum_(&["builtin", "plugin", "custom"])),
    ]
}

/// The schema of an MCP telemetry event.
pub fn zcode_mcp_telemetry_event_schema() -> Schema {
    let count = || number().int().nonnegative().max(10_000);
    let finite_ms = || {
        number()
            .finite()
            .nonnegative()
            .max(zc_json::number::MAX_SAFE_INTEGER)
    };
    cached!(discriminated_union(
        "kind",
        vec![
            zcode_mcp_telemetry_base_schema()
                .extend([("kind", literal("process_start"))])
                .extend(zcode_mcp_process_telemetry_base_shape())
                .strict(),
            zcode_mcp_telemetry_base_schema()
                .extend([("kind", literal("process_crash"))])
                .extend(zcode_mcp_process_telemetry_base_shape())
                .extend([
                    ("affectedSessionCount", count()),
                    ("exitCode", number().int().nullable()),
                    ("signal", non_empty_string().nullable()),
                    ("uptimeMs", finite_ms()),
                ])
                .strict(),
            zcode_mcp_telemetry_base_schema()
                .extend([
                    ("kind", literal("session_startup")),
                    ("configuredCount", count()),
                    ("connectedCount", count()),
                    ("failedCount", count()),
                    ("processCount", count()),
                    ("sessionId", non_empty_string()),
                ])
                .strict(),
            zcode_mcp_telemetry_base_schema()
                .extend([("kind", literal("memory"))])
                .extend(zcode_mcp_process_telemetry_base_shape())
                .extend([
                    ("memoryKb", finite_ms()),
                    ("memoryScope", enum_(&["process_tree", "direct_process"]),),
                    ("orphanSuspected", boolean()),
                    ("ownerSessionCount", count()),
                    ("unownedSeconds", finite_ms()),
                ])
                .strict(),
        ],
    ))
}

crate::wire_string_enum! {
    /// Whether an MCP server is shared by a workspace or owned by a session.
    pub enum ZCodeMcpIsolation {
        /// One per session.
        Session = "session",
        /// Shared by the workspace.
        Workspace = "workspace",
    }
}

crate::wire_string_enum! {
    /// Where an MCP server comes from.
    pub enum ZCodeMcpSource {
        /// Built in.
        Builtin = "builtin",
        /// From a plugin.
        Plugin = "plugin",
        /// Configured by the user.
        Custom = "custom",
    }
}

crate::wire_string_enum! {
    /// The `process_start` telemetry kind.
    pub enum ZCodeMcpTelemetryProcessStartKind {
        /// A process started.
        ProcessStart = "process_start",
    }
}

crate::wire_string_enum! {
    /// The `process_crash` telemetry kind.
    pub enum ZCodeMcpTelemetryProcessCrashKind {
        /// A process crashed.
        ProcessCrash = "process_crash",
    }
}

crate::wire_string_enum! {
    /// The `session_startup` telemetry kind.
    pub enum ZCodeMcpTelemetrySessionStartupKind {
        /// A session finished its MCP startup.
        SessionStartup = "session_startup",
    }
}

crate::wire_string_enum! {
    /// The `memory` telemetry kind.
    pub enum ZCodeMcpTelemetryMemoryKind {
        /// A memory sample.
        Memory = "memory",
    }
}

crate::wire_string_enum! {
    /// What a memory sample measured.
    pub enum ZCodeMcpMemoryScope {
        /// The whole process tree.
        ProcessTree = "process_tree",
        /// The direct process only.
        DirectProcess = "direct_process",
    }
}

/// A `process_start` MCP telemetry event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpTelemetryProcessStart {
    /// The architecture.
    pub arch: ZCodeMcpTelemetryArch,
    /// When it happened (milliseconds).
    pub occurred_at: u64,
    /// The platform.
    pub platform: ZCodeMcpTelemetryPlatform,
    /// The kind.
    pub kind: ZCodeMcpTelemetryProcessStartKind,
    /// The MCP id.
    pub mcp_id: String,
    /// The MCP instance.
    pub mcp_instance_id: String,
    /// The isolation.
    pub mcp_isolation: ZCodeMcpIsolation,
    /// The source.
    pub mcp_source: ZCodeMcpSource,
}

/// A `process_crash` MCP telemetry event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpTelemetryProcessCrash {
    /// The architecture.
    pub arch: ZCodeMcpTelemetryArch,
    /// When it happened (milliseconds).
    pub occurred_at: u64,
    /// The platform.
    pub platform: ZCodeMcpTelemetryPlatform,
    /// The kind.
    pub kind: ZCodeMcpTelemetryProcessCrashKind,
    /// The MCP id.
    pub mcp_id: String,
    /// The MCP instance.
    pub mcp_instance_id: String,
    /// The isolation.
    pub mcp_isolation: ZCodeMcpIsolation,
    /// The source.
    pub mcp_source: ZCodeMcpSource,
    /// The sessions that lost the server.
    pub affected_session_count: u64,
    /// The exit code.
    pub exit_code: Option<i64>,
    /// The signal.
    pub signal: Option<String>,
    /// The uptime.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub uptime_ms: f64,
}

/// A `session_startup` MCP telemetry event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpTelemetrySessionStartup {
    /// The architecture.
    pub arch: ZCodeMcpTelemetryArch,
    /// When it happened (milliseconds).
    pub occurred_at: u64,
    /// The platform.
    pub platform: ZCodeMcpTelemetryPlatform,
    /// The kind.
    pub kind: ZCodeMcpTelemetrySessionStartupKind,
    /// Configured servers.
    pub configured_count: u64,
    /// Connected servers.
    pub connected_count: u64,
    /// Failed servers.
    pub failed_count: u64,
    /// Server processes.
    pub process_count: u64,
    /// The session.
    pub session_id: String,
}

/// A `memory` MCP telemetry event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpTelemetryMemory {
    /// The architecture.
    pub arch: ZCodeMcpTelemetryArch,
    /// When it happened (milliseconds).
    pub occurred_at: u64,
    /// The platform.
    pub platform: ZCodeMcpTelemetryPlatform,
    /// The kind.
    pub kind: ZCodeMcpTelemetryMemoryKind,
    /// The MCP id.
    pub mcp_id: String,
    /// The MCP instance.
    pub mcp_instance_id: String,
    /// The isolation.
    pub mcp_isolation: ZCodeMcpIsolation,
    /// The source.
    pub mcp_source: ZCodeMcpSource,
    /// The memory in KiB.
    pub memory_kb: f64,
    /// What was measured.
    pub memory_scope: ZCodeMcpMemoryScope,
    /// Whether the process looks orphaned.
    pub orphan_suspected: bool,
    /// The sessions that own the process.
    pub owner_session_count: u64,
    /// How long the process has had no owner.
    pub unowned_seconds: f64,
}

/// The type inferred from [`zcode_mcp_telemetry_event_schema`] (discriminated by `kind`, which
/// follows the base keys).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeMcpTelemetryEvent {
    /// A process started.
    ProcessStart(ZCodeMcpTelemetryProcessStart),
    /// A process crashed.
    ProcessCrash(ZCodeMcpTelemetryProcessCrash),
    /// A session finished its MCP startup.
    SessionStartup(ZCodeMcpTelemetrySessionStartup),
    /// A memory sample.
    Memory(ZCodeMcpTelemetryMemory),
}

/// MCP is probed only once every five minutes; the period is shared by the producer and the
/// device-total staleness rule.
pub const ZCODE_MCP_RESOURCE_SAMPLE_INTERVAL_MS: u64 = 5 * 60_000;

/// The schema of one MCP resource sample.
pub fn zcode_mcp_resource_sample_schema() -> Schema {
    let finite = || {
        number()
            .finite()
            .nonnegative()
            .max(zc_json::number::MAX_SAFE_INTEGER)
    };
    cached!(
        object([
            ("mcpId", zcode_mcp_id_schema()),
            (
                "instanceToken",
                string().regex(js_regex("^[A-Za-z0-9_-]{8,64}$", "")),
            ),
            ("sampledAt", number().int().nonnegative()),
            ("intervalMs", number().finite().positive()),
            ("processCount", number().int().positive().max(100_000)),
            ("rssKbTotal", finite()),
            ("rssKbMaxProcess", finite()),
            ("cpuTimeMsDelta", finite()),
            ("uptimeMinutes", number().int().nonnegative()),
            ("platform", zcode_mcp_telemetry_platform_schema()),
            ("arch", zcode_mcp_telemetry_arch_schema()),
            ("logicalCpuCount", number().int().positive().max(4_096)),
            ("totalMemoryGb", number().int().nonnegative().max(1_048_576)),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_mcp_resource_sample_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpResourceSample {
    /// The MCP id.
    pub mcp_id: String,
    /// The random instance token.
    pub instance_token: String,
    /// When the sample was taken (milliseconds).
    pub sampled_at: u64,
    /// The sampling interval.
    pub interval_ms: f64,
    /// Processes in the tree.
    pub process_count: u64,
    /// Total RSS in KiB.
    pub rss_kb_total: f64,
    /// The RSS of the largest process in KiB.
    pub rss_kb_max_process: f64,
    /// CPU time since the last sample.
    pub cpu_time_ms_delta: f64,
    /// The uptime in minutes.
    pub uptime_minutes: u64,
    /// The platform.
    pub platform: ZCodeMcpTelemetryPlatform,
    /// The architecture.
    pub arch: ZCodeMcpTelemetryArch,
    /// Logical CPUs.
    pub logical_cpu_count: u64,
    /// Total memory in GiB.
    pub total_memory_gb: u64,
}

// The notification input is bounded; main additionally applies the event quota per group of 32
// MCPs in every report window.
/// The schema of a batch of MCP resource samples.
pub fn zcode_mcp_resource_samples_schema() -> Schema {
    cached!(array(zcode_mcp_resource_sample_schema()).max(1_024))
}

/// The sampling interval of Bash resources.
pub const BASH_RESOURCE_SAMPLE_INTERVAL_MS: u64 = 15_000;
/// The most samples of one Bash process.
pub const BASH_RESOURCE_MAX_SAMPLES: u64 = 20;

/// The bounded completion facts of a Bash child process; commands, paths and session ids must
/// never enter the telemetry side channel.
pub fn zcode_tool_exec_resource_schema() -> Schema {
    cached!(
        object([
            // The same completion fact may be forwarded by several hosts; the random id is only
            // for deduplication in main, and older CLIs without the field stay compatible.
            ("completionToken", string().uuid().optional()),
            ("platform", zcode_mcp_telemetry_platform_schema()),
            ("toolName", literal("bash")),
            (
                "durationMs",
                number().finite().min(BASH_RESOURCE_SAMPLE_INTERVAL_MS),
            ),
            (
                "exitKind",
                enum_(&["completed", "timeout", "killed", "error"]),
            ),
            ("treeRssKbPeak", number().finite().nonnegative().optional()),
            ("treeCpuTimeMs", number().finite().nonnegative().optional()),
            (
                "sampleCount",
                number().int().nonnegative().max(BASH_RESOURCE_MAX_SAMPLES),
            ),
            ("cliRssKb", number().finite().nonnegative()),
            ("systemFreeMemoryKb", number().finite().nonnegative()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The tool of a tool execution resource record (always `bash`).
    pub enum ZCodeToolExecResourceToolName {
        /// Bash.
        Bash = "bash",
    }
}

crate::wire_string_enum! {
    /// How a Bash process ended.
    pub enum ZCodeToolExecExitKind {
        /// It completed.
        Completed = "completed",
        /// It timed out.
        Timeout = "timeout",
        /// It was killed.
        Killed = "killed",
        /// It failed.
        Error = "error",
    }
}

/// The type inferred from [`zcode_tool_exec_resource_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeToolExecResource {
    /// The random completion token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completion_token: Option<String>,
    /// The platform.
    pub platform: ZCodeMcpTelemetryPlatform,
    /// Always `bash`.
    pub tool_name: ZCodeToolExecResourceToolName,
    /// The duration.
    pub duration_ms: f64,
    /// How the process ended.
    pub exit_kind: ZCodeToolExecExitKind,
    /// The peak RSS of the process tree in KiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_rss_kb_peak: Option<f64>,
    /// The CPU time of the process tree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_cpu_time_ms: Option<f64>,
    /// Samples taken.
    pub sample_count: u64,
    /// The RSS of the CLI in KiB.
    pub cli_rss_kb: f64,
    /// Free system memory in KiB.
    pub system_free_memory_kb: f64,
}

/// The schema of a process resource sample.
pub fn zcode_process_resource_sample_schema() -> Schema {
    let finite = |max: f64| number().finite().nonnegative().max(max);
    let safe = zc_json::number::MAX_SAFE_INTEGER;
    cached!(
        object([
            ("platform", zcode_mcp_telemetry_platform_schema()),
            ("arch", zcode_mcp_telemetry_arch_schema()),
            ("logicalCpuCount", number().int().positive().max(4_096)),
            (
                "intervalMs",
                number().int().positive().max(7 * 24 * 60 * 60 * 1_000),
            ),
            ("cpuCores", finite(4_096.0)),
            ("cpuPercent", finite(100_000.0)),
            ("rssKb", finite(safe)),
            // The four fields below were added for telemetry and are all optional: samples from
            // older CLIs still validate, so the protocol handshake version is NOT incremented
            // (the handshake version is a compatibility switch, not a field version).
            ("heapUsedKb", finite(safe).optional()),
            (
                "uptimeMinutes",
                number()
                    .int()
                    .nonnegative()
                    .max(10 * 365 * 24 * 60)
                    .optional(),
            ),
            (
                "totalMemoryGb",
                number().int().nonnegative().max(1_048_576).optional(),
            ),
            // The instance id generated at random when the CLI process starts, only for main in
            // the app to count "how many CLI processes are alive at once" and "the largest RSS
            // of one process". Never an ARMS attribute, never a pid. The narrow character set is
            // the mechanical guarantee of the privacy line: paths and workspace ids cannot pass.
            (
                "instanceToken",
                string()
                    .regex(js_regex("^[A-Za-z0-9_-]{8,64}$", ""))
                    .optional(),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_process_resource_sample_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeProcessResourceSample {
    /// The platform.
    pub platform: ZCodeMcpTelemetryPlatform,
    /// The architecture.
    pub arch: ZCodeMcpTelemetryArch,
    /// Logical CPUs.
    pub logical_cpu_count: u64,
    /// The sampling interval.
    pub interval_ms: u64,
    /// CPU cores in use.
    pub cpu_cores: f64,
    /// CPU use in percent.
    pub cpu_percent: f64,
    /// The RSS in KiB.
    pub rss_kb: f64,
    /// The used heap in KiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heap_used_kb: Option<f64>,
    /// The uptime in minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uptime_minutes: Option<u64>,
    /// Total memory in GiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_memory_gb: Option<u64>,
    /// The random instance token of the CLI process.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_token: Option<String>,
}

/// The schema of the parameters of the child process list.
pub fn zcode_process_child_processes_params_schema() -> Schema {
    cached!(object(Vec::<(&str, Schema)>::new()).strict())
}

/// The schema of one child process.
pub fn zcode_process_child_process_schema() -> Schema {
    cached!(
        object([
            ("pid", number().int().positive()),
            ("serverName", non_empty_string()),
            ("mcpSource", enum_(&["builtin", "plugin", "custom"])),
            // The plugin name of an official or third-party plugin (the name of
            // `plugin:<name>:<key>`, or the plugin of an official host MCP); custom has none.
            ("pluginName", non_empty_string().optional()),
        ])
        .strict()
    )
}

/// The schema of the child process list.
pub fn zcode_process_child_processes_result_schema() -> Schema {
    cached!(
        object([(
            "processes",
            array(zcode_process_child_process_schema()).max(10_000),
        )])
        .strict()
    )
}

/// The type inferred from [`zcode_process_child_process_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeProcessChildProcess {
    /// The process id.
    pub pid: u64,
    /// The MCP server.
    pub server_name: String,
    /// Where the server comes from.
    pub mcp_source: ZCodeMcpSource,
    /// The plugin of the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_name: Option<String>,
}

/// The type inferred from [`zcode_process_child_processes_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeProcessChildProcessesResult {
    /// The processes.
    pub processes: Vec<ZCodeProcessChildProcess>,
}

// TurnStarted and persisted messages must share one source vocabulary; otherwise a live event
// passes while the cold message is rejected at the app/agent boundary and the continuous and
// replayable semantics diverge. Persisted messages and input use the same source schema;
// agent_listing_delta is provider context only and never starts a turn.
fn zcode_turn_input_source_schema() -> Schema {
    zcode_synthetic_user_message_source_schema()
}

/// The schema of the persistence of a new session.
pub fn zcode_session_persistence_schema() -> Schema {
    cached!(enum_(&["immediate", "deferred"]))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_session_persistence_schema`].
    pub enum ZCodeSessionPersistence {
        /// Written at once.
        Immediate = "immediate",
        /// Written when the first message arrives.
        Deferred = "deferred",
    }
}

/// The schema of one permission option.
pub fn zcode_permission_option_schema() -> Schema {
    cached!(
        object([
            ("optionId", non_empty_string()),
            ("kind", non_empty_string()),
            ("name", non_empty_string()),
            ("description", string().optional()),
            ("response", zcode_permission_response_schema()),
        ])
        .strict()
    )
}

fn zcode_protocol_mcp_entry_schema() -> Schema {
    cached!(object([("name", non_empty_string()), ("value", string())]).strict())
}

/// A name and value pair of an MCP server configuration (an environment variable or a header).
/// Its debug text names the value by its length.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeProtocolMcpEntry {
    /// The name.
    pub name: String,
    /// The value.
    pub value: String,
}

fn zcode_protocol_mcp_oauth_schema() -> Schema {
    cached!(union(vec![
        object([
            ("type", literal("client_credentials")),
            ("clientId", non_empty_string()),
            ("clientSecret", non_empty_string()),
            ("clientName", non_empty_string().optional()),
            ("scope", string().optional()),
        ])
        .strict(),
        object([
            ("type", literal("authorization_code")),
            ("clientId", non_empty_string().optional()),
            ("clientSecret", non_empty_string().optional()),
            ("clientName", non_empty_string().optional()),
            ("redirectPath", non_empty_string().optional()),
            ("scope", string().optional()),
        ])
        .strict(),
    ]))
}

/// The length of a text that can hold a secret, for a debug text.
struct Length(usize);

impl fmt::Debug for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0)
    }
}

impl fmt::Debug for ZCodeProtocolMcpEntry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZCodeProtocolMcpEntry")
            .field("name", &self.name)
            .field("value", &Length(self.value.len()))
            .finish()
    }
}

/// The OAuth configuration of a remote MCP server. Its debug text says of the client secret only
/// whether it is there, and names the redirect path by its length.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum ZCodeProtocolMcpOAuth {
    /// The client credentials grant.
    #[serde(rename = "client_credentials")]
    ClientCredentials {
        /// The client id.
        client_id: String,
        /// The client secret.
        client_secret: String,
        /// The client name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_name: Option<String>,
        /// The scope.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<String>,
    },
    /// The authorization code grant.
    #[serde(rename = "authorization_code")]
    AuthorizationCode {
        /// The client id.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_id: Option<String>,
        /// The client secret.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_secret: Option<String>,
        /// The client name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        client_name: Option<String>,
        /// The redirect path.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        redirect_path: Option<String>,
        /// The scope.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scope: Option<String>,
    },
}

impl fmt::Debug for ZCodeProtocolMcpOAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ZCodeProtocolMcpOAuth::ClientCredentials {
                client_id,
                client_secret: _,
                client_name,
                scope,
            } => f
                .debug_struct("ClientCredentials")
                .field("client_id", client_id)
                .field("client_secret", &"present")
                .field("client_name", client_name)
                .field("scope", scope)
                .finish(),
            ZCodeProtocolMcpOAuth::AuthorizationCode {
                client_id,
                client_secret,
                client_name,
                redirect_path,
                scope,
            } => f
                .debug_struct("AuthorizationCode")
                .field("client_id", client_id)
                .field("client_secret", &presence(client_secret))
                .field("client_name", client_name)
                .field(
                    "redirect_path",
                    &redirect_path.as_ref().map(|path| Length(path.len())),
                )
                .field("scope", scope)
                .finish(),
        }
    }
}

/// The schema of an MCP server configuration.
pub fn zcode_protocol_mcp_server_schema() -> Schema {
    let isolation = || enum_(&["session", "workspace"]).optional();
    let protocol_version = || enum_(&["legacy", "auto", "2026-07-28"]).optional();
    cached!(union(vec![
        object([
            ("name", non_empty_string()),
            ("command", non_empty_string()),
            ("args", array(string())),
            ("env", array(zcode_protocol_mcp_entry_schema())),
            ("isolation", isolation()),
            ("protocolVersion", protocol_version()),
            ("alwaysLoad", boolean().optional()),
            ("timeoutMs", number().int().positive().optional()),
        ])
        .strict(),
        object([
            ("name", non_empty_string()),
            ("type", enum_(&["http", "sse"])),
            ("url", non_empty_string()),
            ("headers", array(zcode_protocol_mcp_entry_schema())),
            ("oauth", zcode_protocol_mcp_oauth_schema().optional()),
            ("isolation", isolation()),
            ("protocolVersion", protocol_version()),
            ("alwaysLoad", boolean().optional()),
            ("timeoutMs", number().int().positive().optional()),
        ])
        .strict(),
    ]))
}

crate::wire_string_enum! {
    /// The MCP protocol version a server is spoken to with.
    pub enum ZCodeMcpProtocolVersion {
        /// The legacy protocol.
        Legacy = "legacy",
        /// Negotiated.
        Auto = "auto",
        /// The 2026-07-28 revision.
        V20260728 = "2026-07-28",
    }
}

crate::wire_string_enum! {
    /// The transport of a remote MCP server.
    pub enum ZCodeMcpRemoteTransport {
        /// Streamable HTTP.
        Http = "http",
        /// Server-sent events.
        Sse = "sse",
    }
}

/// The names of an environment or of headers with the length of each value, for a debug text.
struct NamedLengths<'a>(Vec<(&'a str, Length)>);

impl fmt::Debug for NamedLengths<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let entries = self.0.iter().map(|(name, length)| (name, length));
        f.debug_map().entries(entries).finish()
    }
}

fn entry_lengths(entries: &[ZCodeProtocolMcpEntry]) -> NamedLengths<'_> {
    let entries = entries.iter();
    NamedLengths(
        entries
            .map(|entry| (entry.name.as_str(), Length(entry.value.len())))
            .collect(),
    )
}

/// The count of arguments with the length of each, for a debug text.
struct ArgumentLengths<'a>(&'a [String]);

impl fmt::Debug for ArgumentLengths<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ", self.0.len())?;
        let lengths = self.0.iter().map(|argument| Length(argument.len()));
        f.debug_list().entries(lengths).finish()
    }
}

/// A local (stdio) MCP server configuration. Its debug text names the command, the arguments and
/// the values of the environment by their lengths.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeProtocolMcpStdioServer {
    /// The server name.
    pub name: String,
    /// The command.
    pub command: String,
    /// The arguments.
    pub args: Vec<String>,
    /// The environment.
    pub env: Vec<ZCodeProtocolMcpEntry>,
    /// The isolation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<ZCodeMcpIsolation>,
    /// The protocol version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<ZCodeMcpProtocolVersion>,
    /// Whether the tools load without deferral.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_load: Option<bool>,
    /// The request timeout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

impl fmt::Debug for ZCodeProtocolMcpStdioServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZCodeProtocolMcpStdioServer")
            .field("name", &self.name)
            .field("command", &Length(self.command.len()))
            .field("args", &ArgumentLengths(&self.args))
            .field("env", &entry_lengths(&self.env))
            .field("isolation", &self.isolation)
            .field("protocol_version", &self.protocol_version)
            .field("always_load", &self.always_load)
            .field("timeout_ms", &self.timeout_ms)
            .finish()
    }
}

/// A remote (HTTP or SSE) MCP server configuration. Its debug text names the address (its path
/// can hold a key) and the values of the headers by their lengths.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeProtocolMcpRemoteServer {
    /// The server name.
    pub name: String,
    /// The transport.
    #[serde(rename = "type")]
    pub type_: ZCodeMcpRemoteTransport,
    /// The URL.
    pub url: String,
    /// The headers.
    pub headers: Vec<ZCodeProtocolMcpEntry>,
    /// The OAuth configuration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<ZCodeProtocolMcpOAuth>,
    /// The isolation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isolation: Option<ZCodeMcpIsolation>,
    /// The protocol version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_version: Option<ZCodeMcpProtocolVersion>,
    /// Whether the tools load without deferral.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub always_load: Option<bool>,
    /// The request timeout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

impl fmt::Debug for ZCodeProtocolMcpRemoteServer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZCodeProtocolMcpRemoteServer")
            .field("name", &self.name)
            .field("type_", &self.type_)
            .field("url", &Length(self.url.len()))
            .field("headers", &entry_lengths(&self.headers))
            .field("oauth", &self.oauth)
            .field("isolation", &self.isolation)
            .field("protocol_version", &self.protocol_version)
            .field("always_load", &self.always_load)
            .field("timeout_ms", &self.timeout_ms)
            .finish()
    }
}

/// The type inferred from [`zcode_protocol_mcp_server_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeProtocolMcpServer {
    /// A local server.
    Stdio(ZCodeProtocolMcpStdioServer),
    /// A remote server.
    Remote(ZCodeProtocolMcpRemoteServer),
}

/// The schema of the status kind of an MCP server.
pub fn zcode_mcp_server_status_kind_schema() -> Schema {
    cached!(enum_(&[
        "connecting",
        "connected",
        "disabled",
        "disconnected",
        "failed",
        "untrusted",
    ]))
}

crate::wire_string_enum! {
    /// The status kind of an MCP server.
    pub enum ZCodeMcpServerStatusKind {
        /// Connecting.
        Connecting = "connecting",
        /// Connected.
        Connected = "connected",
        /// Disabled.
        Disabled = "disabled",
        /// Disconnected.
        Disconnected = "disconnected",
        /// Failed.
        Failed = "failed",
        /// Not trusted.
        Untrusted = "untrusted",
    }
}

/// The failure kinds of an MCP server, in declaration order.
pub const MCP_SERVER_FAILURE_KINDS: &[McpServerFailureKind] = McpServerFailureKind::ALL;

/// The schema of the failure kind of an MCP server.
pub fn mcp_server_failure_kind_schema() -> Schema {
    cached!(enum_(McpServerFailureKind::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`mcp_server_failure_kind_schema`].
    pub enum McpServerFailureKind {
        /// The configuration is invalid.
        ConfigInvalid = "config_invalid",
        /// The runtime is unavailable.
        RuntimeUnavailable = "runtime_unavailable",
        /// The process did not start.
        ProcessStartFailed = "process_start_failed",
        /// The network is unreachable.
        NetworkUnreachable = "network_unreachable",
        /// The connection timed out.
        ConnectionTimeout = "connection_timeout",
        /// The protocol negotiation failed.
        ProtocolNegotiationFailed = "protocol_negotiation_failed",
        /// Listing the tools failed.
        ToolListFailed = "tool_list_failed",
        /// The server disconnected unexpectedly.
        UnexpectedDisconnect = "unexpected_disconnect",
        /// The OAuth authorization failed.
        OauthAuthorizationFailed = "oauth_authorization_failed",
        /// The official origin is not trusted.
        OfficialOriginUntrusted = "official_origin_untrusted",
        /// The user is not signed in.
        NotAuthenticated = "not_authenticated",
        /// A Coding Plan is required.
        CodingPlanRequired = "coding_plan_required",
        /// The server was not found.
        ServerNotFound = "server_not_found",
        /// The server is unavailable.
        ServerUnavailable = "server_unavailable",
        /// Rate limited.
        RateLimited = "rate_limited",
        /// The server failed internally.
        ServerInternalError = "server_internal_error",
        /// A protocol error.
        ProtocolError = "protocol_error",
        /// The status is unavailable.
        StatusUnavailable = "status_unavailable",
        /// The connection failed.
        ConnectionFailed = "connection_failed",
    }
}

/// The schema of the status snapshot of an MCP server.
pub fn zcode_mcp_server_status_snapshot_schema() -> Schema {
    cached!(
        object([
            ("status", zcode_mcp_server_status_kind_schema()),
            ("transport", enum_(&["stdio", "http", "sse"])),
            ("toolCount", number().int().nonnegative()),
            ("updatedAt", non_empty_string()),
            ("error", string().optional()),
            ("failureKind", mcp_server_failure_kind_schema().optional()),
            ("serverRequestId", non_empty_string().optional()),
            ("protocolEra", enum_(&["legacy", "modern"]).optional()),
            (
                "authorization",
                object([
                    ("type", literal("oauth_authorization_code")),
                    ("authorizationUrl", non_empty_string()),
                    ("startedAt", non_empty_string()),
                ])
                .strict()
                .optional(),
            ),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The transport of an MCP server.
    pub enum ZCodeMcpTransport {
        /// A local process.
        Stdio = "stdio",
        /// Streamable HTTP.
        Http = "http",
        /// Server-sent events.
        Sse = "sse",
    }
}

crate::wire_string_enum! {
    /// The protocol era a server speaks.
    pub enum ZCodeMcpProtocolEra {
        /// The legacy protocol.
        Legacy = "legacy",
        /// The modern protocol.
        Modern = "modern",
    }
}

/// A pending OAuth authorization of an MCP server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename = "oauth_authorization_code",
    rename_all = "camelCase"
)]
pub struct ZCodeMcpServerAuthorization {
    /// The URL to open.
    pub authorization_url: String,
    /// When the authorization started.
    pub started_at: String,
}

/// The type inferred from [`zcode_mcp_server_status_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpServerStatusSnapshot {
    /// The status.
    pub status: ZCodeMcpServerStatusKind,
    /// The transport.
    pub transport: ZCodeMcpTransport,
    /// Tools offered.
    pub tool_count: u64,
    /// When the status changed.
    pub updated_at: String,
    /// The error text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The failure kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_kind: Option<McpServerFailureKind>,
    /// The request id reported by the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_request_id: Option<String>,
    /// The protocol era.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol_era: Option<ZCodeMcpProtocolEra>,
    /// A pending OAuth authorization.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorization: Option<ZCodeMcpServerAuthorization>,
}

/// The schema of the list mode of MCP servers.
pub fn zcode_mcp_list_mode_schema() -> Schema {
    cached!(enum_(&["connect", "status"]))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_mcp_list_mode_schema`].
    pub enum ZCodeMcpListMode {
        /// Connect the servers and report.
        Connect = "connect",
        /// Report the status only.
        Status = "status",
    }
}

/// The schema of the parameters of the MCP list.
pub fn zcode_mcp_list_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            (
                "mcpServers",
                array(zcode_protocol_mcp_server_schema()).optional(),
            ),
            ("mode", zcode_mcp_list_mode_schema().default_("connect")),
        ])
        .strict()
    )
}

/// The schema of the result of the MCP list.
pub fn zcode_mcp_list_result_schema() -> Schema {
    cached!(
        object([(
            "statuses",
            record(string(), zcode_mcp_server_status_snapshot_schema()),
        )])
        .strict()
    )
}

/// The type inferred from [`zcode_mcp_list_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeMcpListResult {
    /// The status of every server, by name.
    pub statuses: WireRecord<ZCodeMcpServerStatusSnapshot>,
}

// Plugin UI: MCP resource reads and tool calls started by the UI; the server must belong to the
// pluginId, and the agent fails closed.
/// The schema of the parameters that open an MCP app instance.
pub fn zcode_mcp_ui_open_instance_params_schema() -> Schema {
    cached!(
        object([
            ("accountContext", string().max(256).optional()),
            ("workspace", zcode_workspace_ref_schema()),
            ("sessionId", non_empty_string()),
            ("pluginId", non_empty_string()),
            ("serverName", non_empty_string()),
            ("scopeId", non_empty_string().max(4096)),
            ("resourceUri", non_empty_string().max(2048)),
            ("ownerWebContentsId", number().int().positive()),
        ])
        .strict()
    )
}

/// The schema of the result of opening an MCP app instance.
pub fn zcode_mcp_ui_open_instance_result_schema() -> Schema {
    mcp_app_instance_schema()
}

/// The type inferred from [`zcode_mcp_ui_open_instance_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiOpenInstanceParams {
    /// The account context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_context: Option<String>,
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The session.
    pub session_id: String,
    /// The plugin.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
    /// The sandbox scope.
    pub scope_id: String,
    /// The `ui://` resource.
    pub resource_uri: String,
    /// The web contents that owns the instance.
    pub owner_web_contents_id: u64,
}

fn zcode_mcp_ui_plugin_scope_shape() -> Vec<(&'static str, Schema)> {
    vec![
        ("instance", mcp_app_instance_schema()),
        ("workspace", zcode_workspace_ref_schema()),
        ("sessionId", non_empty_string()),
        ("pluginId", non_empty_string()),
        ("serverName", non_empty_string()),
    ]
}

/// The plugin scope shared by the plugin UI requests (`zcodeMcpUiPluginScopeShape`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiPluginScope {
    /// The app instance.
    pub instance: McpAppInstance,
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The session.
    pub session_id: String,
    /// The plugin.
    pub plugin_id: String,
    /// The MCP server.
    pub server_name: String,
}

/// The schema of the parameters that close an MCP app instance.
pub fn zcode_mcp_ui_close_instance_params_schema() -> Schema {
    cached!(
        object(zcode_mcp_ui_plugin_scope_shape())
            .extend([("onlyIfIdle", boolean().optional())])
            .strict()
    )
}

/// The schema of the result of closing an MCP app instance.
pub fn zcode_mcp_ui_close_instance_result_schema() -> Schema {
    cached!(object([("closed", boolean())]).strict())
}

/// The schema of the parameters of an MCP resource read.
pub fn zcode_mcp_read_resource_params_schema() -> Schema {
    cached!(
        object(zcode_mcp_ui_plugin_scope_shape())
            .extend([("uri", non_empty_string().max(2048))])
            .strict()
    )
}

/// The type inferred from [`zcode_mcp_read_resource_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpReadResourceParams {
    /// The plugin scope.
    #[serde(flatten)]
    pub scope: ZCodeMcpUiPluginScope,
    /// The resource.
    pub uri: String,
}

/// The schema of one MCP resource content.
pub fn zcode_mcp_resource_content_schema() -> Schema {
    cached!(
        object([
            ("uri", string()),
            ("mimeType", string().optional()),
            ("text", string().optional()),
            ("blob", string().optional()),
            ("_meta", record(string(), unknown()).optional()),
        ])
        .strict()
    )
}

/// One MCP resource content.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpResourceContent {
    /// The resource.
    pub uri: String,
    /// The MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// The text content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The binary content in base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
    /// The MCP metadata.
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Map<String, Value>>,
}

/// The schema of the result of an MCP resource read.
pub fn zcode_mcp_read_resource_result_schema() -> Schema {
    cached!(object([("contents", array(zcode_mcp_resource_content_schema()))]).strict())
}

/// The type inferred from [`zcode_mcp_read_resource_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeMcpReadResourceResult {
    /// The contents.
    pub contents: Vec<ZCodeMcpResourceContent>,
}

/// The `resources/read` proxy started by a plugin page. Same parameters as `mcp/readResource`
/// (the host fetching the ui:// HTML), but the result drops `_meta` and is bound by 8 MiB and
/// the mimeType allow list.
pub fn zcode_mcp_ui_read_resource_params_schema() -> Schema {
    zcode_mcp_read_resource_params_schema()
}

/// The type inferred from [`zcode_mcp_ui_read_resource_params_schema`].
pub type ZCodeMcpUiReadResourceParams = ZCodeMcpReadResourceParams;

/// The schema of one resource content returned to a plugin page.
pub fn zcode_mcp_ui_resource_content_schema() -> Schema {
    cached!(
        object([
            ("uri", string()),
            ("mimeType", string().optional()),
            ("text", string().optional()),
            ("blob", string().optional()),
        ])
        .strict()
    )
}

/// One resource content returned to a plugin page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiResourceContent {
    /// The resource.
    pub uri: String,
    /// The MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// The text content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The binary content in base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blob: Option<String>,
}

/// The schema of the result of a resource read of a plugin page.
pub fn zcode_mcp_ui_read_resource_result_schema() -> Schema {
    cached!(object([("contents", array(zcode_mcp_ui_resource_content_schema()))]).strict())
}

/// The type inferred from [`zcode_mcp_ui_read_resource_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeMcpUiReadResourceResult {
    /// The contents.
    pub contents: Vec<ZCodeMcpUiResourceContent>,
}

/// The schema of the parameters of a sampling request of a plugin page.
pub fn zcode_mcp_ui_sampling_params_schema() -> Schema {
    cached!(
        object(zcode_mcp_ui_plugin_scope_shape())
            .extend([
                ("operationId", non_empty_string().max(128)),
                ("request", mcp_apps_sampling_params_schema()),
            ])
            .strict()
    )
}

/// The schema of the parameters that cancel a sampling request of a plugin page.
pub fn zcode_mcp_ui_cancel_sampling_params_schema() -> Schema {
    cached!(
        object(zcode_mcp_ui_plugin_scope_shape())
            .extend([("operationId", non_empty_string().max(128))])
            .strict()
    )
}

/// The schema of the result of a sampling request of a plugin page.
pub fn zcode_mcp_ui_sampling_result_schema() -> Schema {
    mcp_apps_sampling_result_schema()
}

/// The type inferred from [`zcode_mcp_ui_sampling_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiSamplingParams {
    /// The plugin scope.
    #[serde(flatten)]
    pub scope: ZCodeMcpUiPluginScope,
    /// The operation.
    pub operation_id: String,
    /// The sampling request.
    pub request: McpAppsSamplingParams,
}

/// The type inferred from [`zcode_mcp_ui_cancel_sampling_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiCancelSamplingParams {
    /// The plugin scope.
    #[serde(flatten)]
    pub scope: ZCodeMcpUiPluginScope,
    /// The operation.
    pub operation_id: String,
}

/// The schema of the parameters of a tool call of a plugin page.
pub fn zcode_mcp_ui_call_tool_params_schema() -> Schema {
    cached!(
        object(zcode_mcp_ui_plugin_scope_shape())
            .extend([
                ("toolName", non_empty_string()),
                ("arguments", record(string(), unknown()).optional()),
                // The call id generated by the host; `mcp/uiCancelCall` cancels the running
                // call with it.
                ("callId", non_empty_string().max(128)),
            ])
            .strict()
    )
}

/// The type inferred from [`zcode_mcp_ui_call_tool_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiCallToolParams {
    /// The plugin scope.
    #[serde(flatten)]
    pub scope: ZCodeMcpUiPluginScope,
    /// The tool.
    pub tool_name: String,
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Map<String, Value>>,
    /// The call id generated by the host.
    pub call_id: String,
}

/// Cancels a tool call started by a page (card unmounted, session switched); the agent aborts
/// down to the MCP client.
pub fn zcode_mcp_ui_cancel_call_params_schema() -> Schema {
    cached!(
        object(zcode_mcp_ui_plugin_scope_shape())
            .extend([("callId", non_empty_string().max(128))])
            .strict()
    )
}

/// The type inferred from [`zcode_mcp_ui_cancel_call_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiCancelCallParams {
    /// The plugin scope.
    #[serde(flatten)]
    pub scope: ZCodeMcpUiPluginScope,
    /// The call to cancel.
    pub call_id: String,
}

/// The schema of the result of cancelling a tool call of a plugin page.
pub fn zcode_mcp_ui_cancel_call_result_schema() -> Schema {
    cached!(object([("cancelled", boolean())]).strict())
}

/// The type inferred from [`zcode_mcp_ui_cancel_call_result_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeMcpUiCancelCallResult {
    /// Whether a running call was cancelled.
    pub cancelled: bool,
}

/// The resources/list, resources/templates/list, subscribe and unsubscribe proxies started by a
/// page.
pub fn zcode_mcp_ui_list_resources_params_schema() -> Schema {
    cached!(
        object(zcode_mcp_ui_plugin_scope_shape())
            .extend([("cursor", non_empty_string().max(2048).optional())])
            .strict()
    )
}

/// The type inferred from [`zcode_mcp_ui_list_resources_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiListResourcesParams {
    /// The plugin scope.
    #[serde(flatten)]
    pub scope: ZCodeMcpUiPluginScope,
    /// The page cursor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

fn zcode_mcp_ui_resource_descriptor_schema() -> Schema {
    cached!(
        object([
            ("uri", string()),
            ("name", string().optional()),
            ("title", string().optional()),
            ("description", string().optional()),
            ("mimeType", string().optional()),
            // The standard field of an MCP Resource; the specification puts the resource-level
            // csp / prefersBorder here, and the host falls back to it when the HTML entry has
            // no _meta.
            ("_meta", record(string(), unknown()).optional()),
        ])
        .strict()
    )
}

/// The descriptor of one MCP resource listed for a plugin page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiResourceDescriptor {
    /// The resource.
    pub uri: String,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// The MCP metadata.
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Map<String, Value>>,
}

/// The schema of the resource list returned to a plugin page.
pub fn zcode_mcp_ui_list_resources_result_schema() -> Schema {
    cached!(
        object([
            (
                "resources",
                array(zcode_mcp_ui_resource_descriptor_schema())
            ),
            ("nextCursor", string().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_mcp_ui_list_resources_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiListResourcesResult {
    /// The resources.
    pub resources: Vec<ZCodeMcpUiResourceDescriptor>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// The schema of the resource template list returned to a plugin page.
pub fn zcode_mcp_ui_list_resource_templates_result_schema() -> Schema {
    cached!(
        object([
            (
                "resourceTemplates",
                array(
                    object([
                        ("uriTemplate", string()),
                        ("name", string().optional()),
                        ("title", string().optional()),
                        ("description", string().optional()),
                        ("mimeType", string().optional()),
                    ])
                    .strict(),
                ),
            ),
            ("nextCursor", string().optional()),
        ])
        .strict()
    )
}

/// One resource template listed for a plugin page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiResourceTemplate {
    /// The URI template.
    pub uri_template: String,
    /// The name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The MIME type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
}

/// The type inferred from [`zcode_mcp_ui_list_resource_templates_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiListResourceTemplatesResult {
    /// The templates.
    pub resource_templates: Vec<ZCodeMcpUiResourceTemplate>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// The subscriber identity is session + sandbox scope + instance generation (initId); dispose
/// unsubscribes only its own generation, a new instance is not affected.
pub fn zcode_mcp_ui_resource_subscription_params_schema() -> Schema {
    cached!(
        object(zcode_mcp_ui_plugin_scope_shape())
            .extend([
                ("scopeId", non_empty_string().max(256)),
                ("generation", number().int().nonnegative()),
                ("uri", non_empty_string().max(2048)),
            ])
            .strict()
    )
}

/// The type inferred from [`zcode_mcp_ui_resource_subscription_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiResourceSubscriptionParams {
    /// The plugin scope.
    #[serde(flatten)]
    pub scope: ZCodeMcpUiPluginScope,
    /// The sandbox scope.
    pub scope_id: String,
    /// The instance generation.
    pub generation: u64,
    /// The resource.
    pub uri: String,
}

/// The schema of the result of a resource subscription change.
pub fn zcode_mcp_ui_resource_subscription_result_schema() -> Schema {
    cached!(object(Vec::<(&str, Schema)>::new()).strict())
}

// App-Provided Tools: the instance identity is session + sandbox scope + generation (the same
// triple as resource subscriptions). Registration replaces the whole set of an instance; claims
// and results are idempotent per callId.
fn zcode_mcp_ui_app_tool_instance_shape() -> Vec<(&'static str, Schema)> {
    let mut shape = zcode_mcp_ui_plugin_scope_shape();
    shape.push(("scopeId", non_empty_string().max(256)));
    shape.push(("generation", number().int().nonnegative()));
    shape
}

/// The app tool instance shared by the app tool requests (`zcodeMcpUiAppToolInstanceShape`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiAppToolInstance {
    /// The plugin scope.
    #[serde(flatten)]
    pub scope: ZCodeMcpUiPluginScope,
    /// The sandbox scope.
    pub scope_id: String,
    /// The instance generation.
    pub generation: u64,
}

/// The schema of the parameters that register the tools of an app instance.
pub fn zcode_mcp_ui_register_app_tools_params_schema() -> Schema {
    cached!(
        object(zcode_mcp_ui_app_tool_instance_shape())
            .extend([(
                "tools",
                array(mcp_apps_app_tool_descriptor_schema())
                    .max(MCP_APPS_APP_TOOLS_MAX_PER_INSTANCE),
            )])
            .strict()
    )
}

/// The type inferred from [`zcode_mcp_ui_register_app_tools_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeMcpUiRegisterAppToolsParams {
    /// The instance.
    #[serde(flatten)]
    pub instance: ZCodeMcpUiAppToolInstance,
    /// The tools.
    pub tools: Vec<McpAppsAppToolDescriptor>,
}

/// The schema of the result of registering app tools.
pub fn zcode_mcp_ui_register_app_tools_result_schema() -> Schema {
    cached!(
        object([(
            "tools",
            array(object([("name", string()), ("modelName", string())]).strict()),
        )])
        .strict()
    )
}

/// One registered app tool and the name the model sees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiRegisteredAppTool {
    /// The tool name of the app.
    pub name: String,
    /// The name the model sees.
    pub model_name: String,
}

/// The type inferred from [`zcode_mcp_ui_register_app_tools_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeMcpUiRegisterAppToolsResult {
    /// The registered tools.
    pub tools: Vec<ZCodeMcpUiRegisteredAppTool>,
}

/// The schema of the parameters that unregister the tools of an app instance.
pub fn zcode_mcp_ui_unregister_app_tools_params_schema() -> Schema {
    cached!(object(zcode_mcp_ui_app_tool_instance_shape()).strict())
}

/// The type inferred from [`zcode_mcp_ui_unregister_app_tools_params_schema`].
pub type ZCodeMcpUiUnregisterAppToolsParams = ZCodeMcpUiAppToolInstance;

/// The schema of the result of unregistering app tools.
pub fn zcode_mcp_ui_unregister_app_tools_result_schema() -> Schema {
    cached!(object([("removed", number().int().nonnegative())]).strict())
}

/// The type inferred from [`zcode_mcp_ui_unregister_app_tools_result_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeMcpUiUnregisterAppToolsResult {
    /// Tools removed.
    pub removed: u64,
}

/// The schema of the parameters that claim an app tool call.
pub fn zcode_mcp_ui_claim_app_tool_call_params_schema() -> Schema {
    cached!(
        object(zcode_mcp_ui_app_tool_instance_shape())
            .extend([(
                "callId",
                non_empty_string().max(MCP_APPS_APP_TOOL_CALL_ID_MAX_CHARS),
            )])
            .strict()
    )
}

/// The type inferred from [`zcode_mcp_ui_claim_app_tool_call_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiClaimAppToolCallParams {
    /// The instance.
    #[serde(flatten)]
    pub instance: ZCodeMcpUiAppToolInstance,
    /// The call.
    pub call_id: String,
}

/// The schema of the accepted flag of an app tool claim or result.
pub fn zcode_mcp_ui_app_tool_accepted_result_schema() -> Schema {
    cached!(object([("accepted", boolean())]).strict())
}

/// The type inferred from [`zcode_mcp_ui_app_tool_accepted_result_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeMcpUiAppToolAcceptedResult {
    /// Whether the claim or result was accepted.
    pub accepted: bool,
}

/// The schema of the parameters that resolve an app tool call: exactly one of result or error.
pub fn zcode_mcp_ui_resolve_app_tool_call_params_schema() -> Schema {
    cached!(
        object(zcode_mcp_ui_app_tool_instance_shape())
            .extend([
                (
                    "callId",
                    non_empty_string().max(MCP_APPS_APP_TOOL_CALL_ID_MAX_CHARS),
                ),
                ("result", mcp_apps_app_tool_call_result_schema().optional()),
                (
                    "error",
                    object([(
                        "message",
                        string().max(MCP_APPS_APP_TOOL_ERROR_MESSAGE_MAX_CHARS),
                    )])
                    .strict()
                    .optional(),
                ),
            ])
            .strict()
            .refine(
                |value| value.get("result").is_none() != value.get("error").is_none(),
                "exactly one of result or error is required",
            )
    )
}

/// The error of an app tool call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeMcpUiAppToolCallError {
    /// The message.
    pub message: String,
}

/// The type inferred from [`zcode_mcp_ui_resolve_app_tool_call_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiResolveAppToolCallParams {
    /// The instance.
    #[serde(flatten)]
    pub instance: ZCodeMcpUiAppToolInstance,
    /// The call.
    pub call_id: String,
    /// The result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<McpAppsAppToolCallResult>,
    /// The error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<ZCodeMcpUiAppToolCallError>,
}

/// The schema of the result of a tool call of a plugin page.
pub fn zcode_mcp_ui_call_tool_result_schema() -> Schema {
    cached!(
        object([
            ("content", array(record(string(), unknown()))),
            ("structuredContent", unknown().optional()),
            ("isError", boolean().optional()),
            ("_meta", record(string(), unknown()).optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_mcp_ui_call_tool_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeMcpUiCallToolResult {
    /// The content blocks.
    pub content: Vec<Map<String, Value>>,
    /// The structured content.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub structured_content: zc_json::Maybe<Value>,
    /// Whether the call failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
    /// The MCP metadata.
    #[serde(rename = "_meta", default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<Map<String, Value>>,
}

/// The schema of one imported message.
pub fn zcode_session_import_message_schema() -> Schema {
    cached!(
        object([
            ("role", enum_(&["user", "assistant"])),
            ("content", string()),
            ("timestamp", timestamp_ms_schema().optional()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The role of an imported message.
    pub enum ZCodeSessionImportRole {
        /// The user.
        User = "user",
        /// The assistant.
        Assistant = "assistant",
    }
}

/// The type inferred from [`zcode_session_import_message_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeSessionImportMessage {
    /// The role.
    pub role: ZCodeSessionImportRole,
    /// The text.
    pub content: String,
    /// When it was written (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<u64>,
}

/// The schema of an imported history.
pub fn zcode_session_import_history_schema() -> Schema {
    let sha256 = || string().regex(js_regex("^[0-9a-f]{64}$", "u"));
    let trimmed = || string().trim().min(1);
    cached!(discriminated_union(
        "source",
        vec![
            object([
                ("source", literal("claudeCode")),
                ("title", string().optional()),
                ("createdAt", timestamp_ms_schema().optional()),
                ("updatedAt", timestamp_ms_schema().optional()),
                (
                    "messages",
                    array(zcode_session_import_message_schema()).min(1),
                ),
            ])
            .strict(),
            object([
                ("source", literal("sharedContext")),
                ("title", trimmed()),
                ("createdAt", timestamp_ms_schema().optional()),
                ("markdown", string().min(1)),
                (
                    "provenance",
                    object([
                        ("shareId", trimmed()),
                        ("contextId", trimmed().optional()),
                        ("shareUrl", string().url().optional()),
                        (
                            "status",
                            enum_(&["pending", "reserved", "attached", "discarded"]).optional(),
                        ),
                        ("projectionSha256", sha256()),
                        ("artifactSetSha256", sha256()),
                        ("formatterVersion", literal(1)),
                        ("markdownSha256", sha256()),
                        (
                            "installedArtifacts",
                            array(
                                object([
                                    ("artifactId", trimmed()),
                                    ("workspaceRelativePath", trimmed()),
                                ])
                                .strict(),
                            ),
                        ),
                    ])
                    .strict(),
                ),
            ])
            .strict(),
        ],
    ))
}

crate::wire_string_enum! {
    /// The state of an imported shared context.
    pub enum ZCodeSharedContextImportStatus {
        /// Pending.
        Pending = "pending",
        /// Reserved.
        Reserved = "reserved",
        /// Attached.
        Attached = "attached",
        /// Discarded.
        Discarded = "discarded",
    }
}

/// An artifact installed by a shared context import.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSharedContextInstalledArtifact {
    /// The artifact.
    pub artifact_id: String,
    /// Where it was installed, relative to the workspace.
    pub workspace_relative_path: String,
}

/// Where an imported shared context comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSharedContextProvenance {
    /// The share.
    pub share_id: String,
    /// The context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_id: Option<String>,
    /// The share URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub share_url: Option<String>,
    /// The import state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<ZCodeSharedContextImportStatus>,
    /// The SHA-256 of the projection.
    pub projection_sha256: String,
    /// The SHA-256 of the artifact set.
    pub artifact_set_sha256: String,
    /// The formatter version (always 1).
    pub formatter_version: One,
    /// The SHA-256 of the markdown.
    pub markdown_sha256: String,
    /// The installed artifacts.
    pub installed_artifacts: Vec<ZCodeSharedContextInstalledArtifact>,
}

/// The type inferred from [`zcode_session_import_history_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source", rename_all_fields = "camelCase")]
pub enum ZCodeSessionImportHistory {
    /// A Claude Code history.
    #[serde(rename = "claudeCode")]
    ClaudeCode {
        /// The title.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        /// When it was created (milliseconds).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        created_at: Option<u64>,
        /// When it was updated (milliseconds).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        updated_at: Option<u64>,
        /// The messages.
        messages: Vec<ZCodeSessionImportMessage>,
    },
    /// A shared context.
    #[serde(rename = "sharedContext")]
    SharedContext {
        /// The title.
        title: String,
        /// When it was created (milliseconds).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        created_at: Option<u64>,
        /// The markdown.
        markdown: String,
        /// Where it comes from.
        provenance: ZCodeSharedContextProvenance,
    },
}

/// The schema of one reasoning level option.
pub fn zcode_thought_level_option_schema() -> Schema {
    cached!(
        object([
            ("value", non_empty_string()),
            ("label", non_empty_string()),
            ("description", string().optional()),
        ])
        .strict()
    )
}

/// One reasoning level option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeThoughtLevelOption {
    /// The value.
    pub value: String,
    /// The label.
    pub label: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// The schema of the reasoning options of a model.
pub fn zcode_model_reasoning_options_schema() -> Schema {
    cached!(
        object([
            ("levels", array(zcode_thought_level_option_schema())),
            ("defaultLevel", non_empty_string().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_model_reasoning_options_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelReasoningOptions {
    /// The levels.
    pub levels: Vec<ZCodeThoughtLevelOption>,
    /// The default level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_level: Option<String>,
}

/// The schema of the input and output formats of a model.
pub fn zcode_model_format_properties_schema() -> Schema {
    cached!(complete_model_properties_data_schema().pick(&["inputFormat", "outputFormat"]))
}

/// The type inferred from [`zcode_model_format_properties_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelFormatProperties {
    /// The input formats.
    pub input_format: ModelInputFormatData,
    /// The output formats.
    pub output_format: ModelOutputFormatData,
}

/// The schema of a model option.
pub fn zcode_model_option_schema() -> Schema {
    cached!(
        object([
            ("ref", model_selection_schema()),
            ("label", non_empty_string()),
            ("providerLabel", non_empty_string().optional()),
            ("description", string().optional()),
            ("contextWindow", number().int().positive().optional()),
            ("maxOutputTokens", number().int().positive().optional()),
            (
                "reasoning",
                zcode_model_reasoning_options_schema().optional()
            ),
            ("properties", zcode_model_format_properties_schema()),
            ("disabledReason", string().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_model_option_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelOption {
    /// The model selection.
    #[serde(rename = "ref")]
    pub ref_: ModelSelection,
    /// The label.
    pub label: String,
    /// The provider label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_label: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The context window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
    /// The output limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
    /// The reasoning options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<ZCodeModelReasoningOptions>,
    /// The input and output formats.
    pub properties: ZCodeModelFormatProperties,
    /// Why the option cannot be chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disabled_reason: Option<String>,
}

/// The schema of the account access context.
pub fn zcode_account_access_schema() -> Schema {
    let family = || enum_(&["zai", "bigmodel"]);
    cached!(discriminated_union(
        "planKind",
        vec![
            object([
                ("type", literal("zhipu-account")),
                ("family", family()),
                ("planKind", literal("start-plan")),
            ])
            .strict(),
            object([
                ("type", literal("zhipu-account")),
                ("family", family()),
                ("planKind", literal("individual-coding-plan")),
            ])
            .strict(),
            object([
                ("type", literal("zhipu-account")),
                ("family", family()),
                ("planKind", literal("team-coding-plan")),
                ("productId", non_empty_string()),
                ("organizationId", non_empty_string()),
                ("projectId", non_empty_string()),
            ])
            .strict(),
        ],
    ))
}

crate::wire_string_enum! {
    /// The account type literal of the Zhipu account access.
    pub enum ZhipuAccountType {
        /// A Zhipu account.
        ZhipuAccount = "zhipu-account",
    }
}

crate::wire_string_enum! {
    /// The family of a Zhipu account.
    pub enum ZhipuAccountFamily {
        /// Z.AI.
        Zai = "zai",
        /// BigModel.
        Bigmodel = "bigmodel",
    }
}

crate::wire_string_enum! {
    /// The `start-plan` plan kind.
    pub enum StartPlanKind {
        /// A Start Plan.
        StartPlan = "start-plan",
    }
}

crate::wire_string_enum! {
    /// The `individual-coding-plan` plan kind.
    pub enum IndividualCodingPlanKind {
        /// An individual Coding Plan.
        IndividualCodingPlan = "individual-coding-plan",
    }
}

crate::wire_string_enum! {
    /// The `team-coding-plan` plan kind.
    pub enum TeamCodingPlanKind {
        /// A team Coding Plan.
        TeamCodingPlan = "team-coding-plan",
    }
}

/// A Start Plan account access.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeStartPlanAccountAccess {
    /// Always `zhipu-account`.
    #[serde(rename = "type")]
    pub type_: ZhipuAccountType,
    /// The family.
    pub family: ZhipuAccountFamily,
    /// Always `start-plan`.
    pub plan_kind: StartPlanKind,
}

/// An individual Coding Plan account access.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeIndividualCodingPlanAccountAccess {
    /// Always `zhipu-account`.
    #[serde(rename = "type")]
    pub type_: ZhipuAccountType,
    /// The family.
    pub family: ZhipuAccountFamily,
    /// Always `individual-coding-plan`.
    pub plan_kind: IndividualCodingPlanKind,
}

/// A team Coding Plan account access.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTeamCodingPlanAccountAccess {
    /// Always `zhipu-account`.
    #[serde(rename = "type")]
    pub type_: ZhipuAccountType,
    /// The family.
    pub family: ZhipuAccountFamily,
    /// Always `team-coding-plan`.
    pub plan_kind: TeamCodingPlanKind,
    /// The product.
    pub product_id: String,
    /// The organization.
    pub organization_id: String,
    /// The project.
    pub project_id: String,
}

/// The type inferred from [`zcode_account_access_schema`] (discriminated by `planKind`, which
/// is not the first key).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeAccountAccess {
    /// A Start Plan.
    StartPlan(ZCodeStartPlanAccountAccess),
    /// An individual Coding Plan.
    IndividualCodingPlan(ZCodeIndividualCodingPlanAccountAccess),
    /// A team Coding Plan.
    TeamCodingPlan(ZCodeTeamCodingPlanAccountAccess),
}

/// The account access category fixed by the Active Model; the current product and Team scope
/// are resolved by the account service at request time.
pub fn zcode_provider_account_access_schema() -> Schema {
    cached!(
        object([
            ("type", literal("zhipu-account")),
            ("accountType", enum_(&["zai", "bigmodel"])),
            // `highspeed` is the account access category of the speed-up card (a hidden
            // provider plus a signature-free gateway); unrelated to the model name
            // GLM-5.1-Highspeed, the words only coincide. See
            // docs/highspeed/highspeed-access-mode-migration.md.
            (
                "mode",
                enum_(&[
                    "start-plan",
                    "individual-coding-plan",
                    "team-coding-plan",
                    "off-peak",
                    "highspeed",
                ]),
            ),
            ("entitled", boolean()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The account access mode of a provider.
    pub enum ZCodeProviderAccountAccessMode {
        /// A Start Plan.
        StartPlan = "start-plan",
        /// An individual Coding Plan.
        IndividualCodingPlan = "individual-coding-plan",
        /// A team Coding Plan.
        TeamCodingPlan = "team-coding-plan",
        /// Off-peak access.
        OffPeak = "off-peak",
        /// The speed-up card.
        Highspeed = "highspeed",
    }
}

/// The type inferred from [`zcode_provider_account_access_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "zhipu-account", rename_all = "camelCase")]
pub struct ZCodeProviderAccountAccess {
    /// The family.
    pub account_type: ZhipuAccountFamily,
    /// The access mode.
    pub mode: ZCodeProviderAccountAccessMode,
    /// Whether the account is entitled.
    pub entitled: bool,
}

pub use crate::zcode_protocol_legacy_types::{
    ZCodeSessionGoal, ZCodeSessionKind, ZCodeSessionMode,
};

/// The schema of one todo item of a session.
pub fn zcode_session_todo_item_schema() -> Schema {
    cached!(
        object([
            ("content", non_empty_string()),
            ("status", enum_(&["pending", "in_progress", "completed"])),
            ("priority", enum_(&["high", "medium", "low"])),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The state of a todo item.
    pub enum ZCodeSessionTodoStatus {
        /// Not started.
        Pending = "pending",
        /// Being worked on.
        InProgress = "in_progress",
        /// Done.
        Completed = "completed",
    }
}

crate::wire_string_enum! {
    /// The priority of a todo item.
    pub enum ZCodeSessionTodoPriority {
        /// High.
        High = "high",
        /// Medium.
        Medium = "medium",
        /// Low.
        Low = "low",
    }
}

/// One todo item of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeSessionTodoItem {
    /// The text.
    pub content: String,
    /// The state.
    pub status: ZCodeSessionTodoStatus,
    /// The priority.
    pub priority: ZCodeSessionTodoPriority,
}

/// The schema of the statistics of a session goal.
pub fn zcode_session_goal_stats_schema() -> Schema {
    let count = || number().int().nonnegative();
    cached!(
        object([
            ("timeUsedSeconds", count()),
            ("tokensUsed", count()),
            ("tokenBudget", number().int().positive().nullable()),
            ("contextUsed", count()),
            ("contextWindow", count()),
            ("toolCallCount", count()),
            ("iterationCount", count()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_goal_stats_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionGoalStats {
    /// Seconds used.
    pub time_used_seconds: u64,
    /// Tokens used.
    pub tokens_used: u64,
    /// The token budget.
    pub token_budget: Option<u64>,
    /// Context used.
    pub context_used: u64,
    /// The context window.
    pub context_window: u64,
    /// Tool calls.
    pub tool_call_count: u64,
    /// Iterations.
    pub iteration_count: u64,
}

pub use crate::zcode_protocol_legacy_types::{
    ZCodeSessionGoalVerification, ZCodeSessionGoalVerificationTimeline,
};

/// The schema of a todo group of a session.
pub fn zcode_session_todo_group_schema() -> Schema {
    cached!(
        object([
            ("id", non_empty_string()),
            ("source", enum_(&["goal_iteration", "session"])),
            ("goalIteration", number().int().positive().optional()),
            ("targetId", non_empty_string().optional()),
            ("startedAt", timestamp_ms_schema().optional()),
            ("updatedAt", timestamp_ms_schema().optional()),
            ("todos", array(zcode_session_todo_item_schema())),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// Where a todo group comes from.
    pub enum ZCodeSessionTodoGroupSource {
        /// A goal iteration.
        GoalIteration = "goal_iteration",
        /// The session.
        Session = "session",
    }
}

/// The type inferred from [`zcode_session_todo_group_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionTodoGroup {
    /// The group id.
    pub id: String,
    /// Where it comes from.
    pub source: ZCodeSessionTodoGroupSource,
    /// The goal iteration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_iteration: Option<u64>,
    /// The goal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_id: Option<String>,
    /// When it started (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    /// When it changed (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<u64>,
    /// The todos.
    pub todos: Vec<ZCodeSessionTodoItem>,
}

/// The schema of the settings state of a session.
pub fn zcode_session_settings_state_schema() -> Schema {
    cached!(
        object([
            (
                "model",
                object([
                    // Unbound is a legal restored state; the protocol must not fake a model or
                    // block reading the history to satisfy itself.
                    ("current", model_selection_schema().optional()),
                    ("available", array(zcode_model_option_schema())),
                    ("lastUsed", model_selection_schema().optional()),
                ])
                .strict(),
            ),
            (
                "thoughtLevel",
                object([
                    ("enabled", boolean()),
                    ("current", non_empty_string().optional()),
                    ("defaultLevel", non_empty_string().optional()),
                    ("available", array(zcode_thought_level_option_schema())),
                ])
                .strict(),
            ),
            (
                "mode",
                object([("current", zcode_session_mode_schema())]).strict(),
            ),
            (
                "permission",
                object([
                    ("mode", zcode_session_mode_schema().optional()),
                    ("rulesRevision", number().int().nonnegative().optional()),
                ])
                .strict()
                .optional(),
            ),
        ])
        .strict()
    )
}

/// The model settings of a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionModelSettings {
    /// The current model; absent when unbound.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<ModelSelection>,
    /// The models to choose from.
    pub available: Vec<ZCodeModelOption>,
    /// The model used last.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_used: Option<ModelSelection>,
}

/// The reasoning level settings of a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionThoughtLevelSettings {
    /// Whether reasoning levels apply.
    pub enabled: bool,
    /// The current level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    /// The default level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_level: Option<String>,
    /// The levels to choose from.
    pub available: Vec<ZCodeThoughtLevelOption>,
}

/// The mode settings of a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeSessionModeSettings {
    /// The current mode.
    pub current: ZCodeSessionMode,
}

/// The permission settings of a session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionPermissionSettings {
    /// The permission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ZCodeSessionMode>,
    /// The revision of the permission rules.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules_revision: Option<u64>,
}

/// The type inferred from [`zcode_session_settings_state_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionSettingsState {
    /// The model settings.
    pub model: ZCodeSessionModelSettings,
    /// The reasoning level settings.
    pub thought_level: ZCodeSessionThoughtLevelSettings,
    /// The mode settings.
    pub mode: ZCodeSessionModeSettings,
    /// The permission settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<ZCodeSessionPermissionSettings>,
}

/// The schema of a pending permission request.
pub fn zcode_pending_permission_schema() -> Schema {
    cached!(
        object([
            ("requestId", non_empty_string()),
            ("toolCallId", non_empty_string()),
            ("toolName", non_empty_string()),
            ("reason", string()),
            ("riskLevel", enum_(&["low", "medium", "high", "critical"])),
            ("input", unknown().optional()),
            (
                "origin",
                zcode_interaction_request_origin_schema().optional()
            ),
            ("options", array(zcode_permission_option_schema()).min(1)),
            ("requestedAt", timestamp_ms_schema()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The risk of a permission request.
    pub enum ZCodePermissionRiskLevel {
        /// Low.
        Low = "low",
        /// Medium.
        Medium = "medium",
        /// High.
        High = "high",
        /// Critical.
        Critical = "critical",
    }
}

/// The type inferred from [`zcode_pending_permission_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePendingPermission {
    /// The request.
    pub request_id: String,
    /// The tool call.
    pub tool_call_id: String,
    /// The tool.
    pub tool_name: String,
    /// Why permission is needed.
    pub reason: String,
    /// The risk.
    pub risk_level: ZCodePermissionRiskLevel,
    /// The tool input.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub input: zc_json::Maybe<Value>,
    /// Where the request comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ZCodeInteractionRequestOrigin>,
    /// The options.
    pub options: Vec<ZCodePermissionOption>,
    /// When it was requested (milliseconds).
    pub requested_at: u64,
}

/// The schema of an active tool call.
pub fn zcode_active_tool_call_schema() -> Schema {
    cached!(
        object([
            ("toolCallId", non_empty_string()),
            ("toolName", non_empty_string()),
            (
                "status",
                enum_(&["pending", "running", "completed", "failed", "denied"]),
            ),
            ("startedAt", timestamp_ms_schema().optional()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The state of an active tool call.
    pub enum ZCodeActiveToolCallStatus {
        /// Waiting.
        Pending = "pending",
        /// Running.
        Running = "running",
        /// Completed.
        Completed = "completed",
        /// Failed.
        Failed = "failed",
        /// Denied.
        Denied = "denied",
    }
}

/// The type inferred from [`zcode_active_tool_call_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeActiveToolCall {
    /// The tool call.
    pub tool_call_id: String,
    /// The tool.
    pub tool_name: String,
    /// The state.
    pub status: ZCodeActiveToolCallStatus,
    /// When it started (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
}

/// The schema of the projection of a session.
pub fn zcode_session_projection_schema() -> Schema {
    let count = || number().int().nonnegative();
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("status", zcode_session_status_schema()),
            ("mode", zcode_session_mode_schema()),
            ("turnCount", count()),
            ("totalTokenCount", count()),
            ("contextUsed", count()),
            ("contextWindow", count()),
            ("currentTurnId", non_empty_string().optional()),
            (
                "pendingPermissions",
                array(zcode_pending_permission_schema())
            ),
            ("activeToolCalls", array(zcode_active_tool_call_schema())),
            ("backgroundJobs", array(json_object_schema())),
            ("target", zcode_session_goal_schema().nullable().optional()),
            (
                "lastError",
                object([
                    ("type", non_empty_string()),
                    ("code", non_empty_string().optional()),
                    ("message", non_empty_string()),
                    ("detail", string().optional()),
                    ("attribution", error_attribution_schema().optional()),
                ])
                .strict()
                .optional(),
            ),
        ])
        .strict()
    )
}

/// The last error of a session projection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeSessionProjectionError {
    /// The error type.
    #[serde(rename = "type")]
    pub type_: String,
    /// The error code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The message.
    pub message: String,
    /// The detail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Who the error is attributed to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attribution: Option<ErrorAttribution>,
}

/// The type inferred from [`zcode_session_projection_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionProjection {
    /// The session.
    pub session_id: String,
    /// The state.
    pub status: ZCodeSessionStatus,
    /// The mode.
    pub mode: ZCodeSessionMode,
    /// Turns.
    pub turn_count: u64,
    /// Total tokens.
    pub total_token_count: u64,
    /// Context used.
    pub context_used: u64,
    /// The context window.
    pub context_window: u64,
    /// The running turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_turn_id: Option<String>,
    /// The pending permission requests.
    pub pending_permissions: Vec<ZCodePendingPermission>,
    /// The active tool calls.
    pub active_tool_calls: Vec<ZCodeActiveToolCall>,
    /// The background jobs.
    pub background_jobs: Vec<Map<String, Value>>,
    /// The goal.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub target: zc_json::Maybe<ZCodeSessionGoal>,
    /// The last error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<ZCodeSessionProjectionError>,
}

pub use crate::zcode_protocol_legacy_types::ZCodeToolState;

/// The schema of a slash command.
pub fn zcode_slash_command_schema() -> Schema {
    cached!(
        object([
            ("name", non_empty_string()),
            ("description", string()),
            ("inputHint", string().optional()),
            ("source", enum_(&["builtin", "custom"]).optional()),
        ])
        .strict()
    )
}

pub use crate::zcode_protocol_legacy_types::{
    ZCodeSessionApiRetryStatus, ZCodeSessionContextUsage,
};

/// The schema of the kind of a model streaming event.
pub fn zcode_model_streaming_kind_schema() -> Schema {
    cached!(enum_(&[
        "start",
        "finish",
        "error",
        "text_start",
        "text_delta",
        "text_end",
        "reasoning_start",
        "reasoning_delta",
        "reasoning_end",
        "tool_input_start",
        "tool_input_delta",
        "tool_input_end",
        "tool_call",
    ]))
}

crate::wire_string_enum! {
    /// The kind of a model streaming event.
    pub enum ZCodeModelStreamingKind {
        /// The stream started.
        Start = "start",
        /// The stream finished.
        Finish = "finish",
        /// The stream failed.
        Error = "error",
        /// A text part started.
        TextStart = "text_start",
        /// Text arrived.
        TextDelta = "text_delta",
        /// A text part ended.
        TextEnd = "text_end",
        /// A reasoning part started.
        ReasoningStart = "reasoning_start",
        /// Reasoning arrived.
        ReasoningDelta = "reasoning_delta",
        /// A reasoning part ended.
        ReasoningEnd = "reasoning_end",
        /// A tool input started.
        ToolInputStart = "tool_input_start",
        /// Tool input arrived.
        ToolInputDelta = "tool_input_delta",
        /// A tool input ended.
        ToolInputEnd = "tool_input_end",
        /// A tool call is complete.
        ToolCall = "tool_call",
    }
}

/// The schema of the payload of a model streaming event.
pub fn zcode_model_streaming_event_payload_schema() -> Schema {
    cached!(
        object([
            ("assistantMessageId", string().optional()),
            ("delta", string().optional()),
            ("done", boolean().optional()),
            ("input", unknown().optional()),
            ("kind", zcode_model_streaming_kind_schema()),
            ("partId", string().optional()),
            ("providerExecuted", boolean().optional()),
            ("toolCallId", string().optional()),
            ("toolName", string().optional()),
        ])
        .strict()
    )
}

/// The payload of a model streaming event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelStreamingEventPayload {
    /// The assistant message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant_message_id: Option<String>,
    /// The text delta.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    /// Whether the part is complete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<bool>,
    /// The tool input.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub input: zc_json::Maybe<Value>,
    /// The kind.
    pub kind: ZCodeModelStreamingKind,
    /// The part.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_id: Option<String>,
    /// Whether the provider ran the tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_executed: Option<bool>,
    /// The tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
}

/// The schema of the state snapshot of a session.
pub fn zcode_session_state_snapshot_schema() -> Schema {
    cached!(
        object([
            (
                "protocol",
                object([
                    ("name", literal(ZCODE_PROTOCOL_NAME)),
                    ("version", literal(ZCODE_PROTOCOL_VERSION)),
                ])
                .strict(),
            ),
            ("session", zcode_session_info_schema()),
            ("settings", zcode_session_settings_state_schema()),
            ("projection", zcode_session_projection_schema()),
            ("runtime", zcode_session_runtime_state_schema()),
            ("messages", array(zcode_message_with_parts_schema())),
            ("goalStats", zcode_session_goal_stats_schema().optional()),
            ("todos", array(zcode_session_todo_item_schema()).optional()),
            (
                "todoGroups",
                array(zcode_session_todo_group_schema()).optional(),
            ),
            (
                "slashCommands",
                array(zcode_slash_command_schema()).optional(),
            ),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The protocol name literal of a snapshot.
    pub enum ZCodeProtocolNameLiteral {
        /// "ZCode Protocol".
        ZCodeProtocol = "ZCode Protocol",
    }
}

/// The protocol stamp of a session state snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeSnapshotProtocol {
    /// Always "ZCode Protocol".
    pub name: ZCodeProtocolNameLiteral,
    /// Always 1.
    pub version: One,
}

/// The type inferred from [`zcode_session_state_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionStateSnapshot {
    /// The protocol stamp.
    pub protocol: ZCodeSnapshotProtocol,
    /// The session.
    pub session: ZCodeSessionInfo,
    /// The settings.
    pub settings: ZCodeSessionSettingsState,
    /// The projection.
    pub projection: ZCodeSessionProjection,
    /// The runtime state.
    pub runtime: ZCodeSessionRuntimeState,
    /// The messages.
    pub messages: Vec<ZCodeMessageWithParts>,
    /// The goal statistics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_stats: Option<ZCodeSessionGoalStats>,
    /// The todos.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub todos: Option<Vec<ZCodeSessionTodoItem>>,
    /// The todo groups.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub todo_groups: Option<Vec<ZCodeSessionTodoGroup>>,
    /// The slash commands.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slash_commands: Option<Vec<ZCodeSlashCommand>>,
}

/// The schema of the envelope of a session event.
pub fn zcode_event_envelope_schema() -> Schema {
    cached!(
        object([
            ("eventId", non_empty_string()),
            ("sessionId", non_empty_string()),
            ("turnId", non_empty_string().optional()),
            ("seq", number().int().nonnegative()),
            ("traceId", non_empty_string().optional()),
            ("timestamp", timestamp_ms_schema()),
            ("deliveryKind", zcode_delivery_kind_schema().optional()),
        ])
        .strict()
    )
}

fn zcode_computer_use_operation_event_base_schema() -> Schema {
    cached!(
        object([
            ("eventId", non_empty_string()),
            ("sequenceNumber", number().int().nonnegative()),
            ("sessionId", non_empty_string()),
            ("timestamp", timestamp_ms_schema()),
        ])
        .strict()
    )
}

fn zcode_computer_use_turn_event_schema(kind: &str) -> Schema {
    zcode_computer_use_operation_event_base_schema()
        .extend([("kind", literal(kind)), ("turnId", non_empty_string())])
}

fn zcode_computer_use_turn_started_event_schema() -> Schema {
    cached!(zcode_computer_use_turn_event_schema("turn-started"))
}

fn zcode_computer_use_turn_completed_event_schema() -> Schema {
    cached!(zcode_computer_use_turn_event_schema("turn-completed"))
}

fn zcode_computer_use_turn_failed_event_schema() -> Schema {
    cached!(zcode_computer_use_turn_event_schema("turn-failed"))
}

fn zcode_computer_use_tool_scheduled_event_schema() -> Schema {
    cached!(zcode_computer_use_operation_event_base_schema().extend([
        ("kind", literal("tool-scheduled")),
        ("turnId", non_empty_string()),
        ("toolCallId", non_empty_string()),
        ("toolName", non_empty_string()),
        // Whether this cell uses Computer Use. Only the boolean fact, no action name any more:
        // the old operationAction was extracted from the model source and broke as a whole
        // whenever the SDK surface changed (see usesComputerUse in
        // bootstrap/src/zcode-protocol/computer-use-operation-event.ts). Only on scheduled:
        // ToolCallStartedPayload has no input, the model source is gone by start.
        ("computerUse", literal(true).optional()),
    ]))
}

fn zcode_computer_use_tool_started_event_schema() -> Schema {
    cached!(zcode_computer_use_operation_event_base_schema().extend([
        ("kind", literal("tool-started")),
        ("turnId", non_empty_string().optional()),
        ("toolCallId", non_empty_string()),
        ("toolName", non_empty_string().optional()),
    ]))
}

fn zcode_computer_use_session_closed_event_schema() -> Schema {
    cached!(
        zcode_computer_use_operation_event_base_schema()
            .extend([("kind", literal("session-closed"))])
    )
}

/// The schema of a Computer Use operation event.
pub fn zcode_computer_use_operation_event_schema() -> Schema {
    cached!(discriminated_union(
        "kind",
        vec![
            zcode_computer_use_turn_started_event_schema(),
            zcode_computer_use_turn_completed_event_schema(),
            zcode_computer_use_turn_failed_event_schema(),
            zcode_computer_use_tool_scheduled_event_schema(),
            zcode_computer_use_tool_started_event_schema(),
            zcode_computer_use_session_closed_event_schema(),
        ],
    ))
}

crate::wire_string_enum! {
    /// The kinds of the turn events of Computer Use.
    pub enum ZCodeComputerUseTurnEventKind {
        /// The turn started.
        TurnStarted = "turn-started",
        /// The turn completed.
        TurnCompleted = "turn-completed",
        /// The turn failed.
        TurnFailed = "turn-failed",
    }
}

crate::wire_string_enum! {
    /// The `tool-scheduled` kind.
    pub enum ZCodeComputerUseToolScheduledKind {
        /// A tool call was scheduled.
        ToolScheduled = "tool-scheduled",
    }
}

crate::wire_string_enum! {
    /// The `tool-started` kind.
    pub enum ZCodeComputerUseToolStartedKind {
        /// A tool call started.
        ToolStarted = "tool-started",
    }
}

crate::wire_string_enum! {
    /// The `session-closed` kind.
    pub enum ZCodeComputerUseSessionClosedKind {
        /// The session closed.
        SessionClosed = "session-closed",
    }
}

/// A turn event of Computer Use (`turn-started`, `turn-completed` or `turn-failed`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeComputerUseTurnEvent {
    /// The event id.
    pub event_id: String,
    /// The sequence number.
    pub sequence_number: u64,
    /// The session.
    pub session_id: String,
    /// When it happened (milliseconds).
    pub timestamp: u64,
    /// The kind.
    pub kind: ZCodeComputerUseTurnEventKind,
    /// The turn.
    pub turn_id: String,
}

/// A `tool-scheduled` event of Computer Use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeComputerUseToolScheduledEvent {
    /// The event id.
    pub event_id: String,
    /// The sequence number.
    pub sequence_number: u64,
    /// The session.
    pub session_id: String,
    /// When it happened (milliseconds).
    pub timestamp: u64,
    /// The kind.
    pub kind: ZCodeComputerUseToolScheduledKind,
    /// The turn.
    pub turn_id: String,
    /// The tool call.
    pub tool_call_id: String,
    /// The tool.
    pub tool_name: String,
    /// Whether the cell uses Computer Use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer_use: Option<True>,
}

/// A `tool-started` event of Computer Use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeComputerUseToolStartedEvent {
    /// The event id.
    pub event_id: String,
    /// The sequence number.
    pub sequence_number: u64,
    /// The session.
    pub session_id: String,
    /// When it happened (milliseconds).
    pub timestamp: u64,
    /// The kind.
    pub kind: ZCodeComputerUseToolStartedKind,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The tool call.
    pub tool_call_id: String,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
}

/// A `session-closed` event of Computer Use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeComputerUseSessionClosedEvent {
    /// The event id.
    pub event_id: String,
    /// The sequence number.
    pub sequence_number: u64,
    /// The session.
    pub session_id: String,
    /// When it happened (milliseconds).
    pub timestamp: u64,
    /// The kind.
    pub kind: ZCodeComputerUseSessionClosedKind,
}

/// The type inferred from [`zcode_computer_use_operation_event_schema`] (discriminated by
/// `kind`, which follows the base keys). The three turn events share one shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeComputerUseOperationEvent {
    /// `turn-started`, `turn-completed` or `turn-failed`.
    Turn(ZCodeComputerUseTurnEvent),
    /// `tool-scheduled`.
    ToolScheduled(ZCodeComputerUseToolScheduledEvent),
    /// `tool-started`.
    ToolStarted(ZCodeComputerUseToolStartedEvent),
    /// `session-closed`.
    SessionClosed(ZCodeComputerUseSessionClosedEvent),
}

/// The schema of the event type of a session (the values of [`ZCodeSessionEventType`]).
pub fn zcode_session_event_type_schema() -> Schema {
    cached!(enum_(ZCodeSessionEventType::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_session_event_type_schema`].
    pub enum ZCodeSessionEventType {
        /// The session was created.
        SessionCreated = "session.created",
        /// The session was resumed.
        SessionResumed = "session.resumed",
        /// The session changed.
        SessionUpdated = "session.updated",
        /// The title changed.
        SessionTitleUpdated = "session.titleUpdated",
        /// The session was closed.
        SessionClosed = "session.closed",
        /// A turn started.
        TurnStarted = "turn.started",
        /// A steer input was queued.
        TurnSteerQueued = "turn.steerQueued",
        /// Queued steer inputs were drained into the turn.
        TurnSteerDrained = "turn.steerDrained",
        /// A turn completed.
        TurnCompleted = "turn.completed",
        /// A turn failed.
        TurnFailed = "turn.failed",
        /// A message was written.
        MessageUpserted = "message.upserted",
        /// A message was removed.
        MessageRemoved = "message.removed",
        /// A part started.
        PartStarted = "part.started",
        /// A part grew.
        PartDelta = "part.delta",
        /// A part was written.
        PartUpserted = "part.upserted",
        /// A part was removed.
        PartRemoved = "part.removed",
        /// A model streaming event.
        ModelStreaming = "model.streaming",
        /// A tool call changed.
        ToolUpdated = "tool.updated",
        /// Permission was requested.
        PermissionRequested = "permission.requested",
        /// A permission request was resolved.
        PermissionResolved = "permission.resolved",
        /// User input was requested.
        UserInputRequested = "userInput.requested",
        /// A user input request was resolved.
        UserInputResolved = "userInput.resolved",
        /// A checkpoint was created.
        CheckpointCreated = "checkpoint.created",
        /// A rewind was triggered.
        RewindTriggered = "rewind.triggered",
        /// The stream recovery state changed.
        StreamRecoveryUpdated = "streamRecovery.updated",
    }
}

/// The schema of the error detail of a protocol event.
pub fn zcode_protocol_error_detail_schema() -> Schema {
    cached!(
        object([
            ("type", non_empty_string()),
            ("message", non_empty_string()),
            ("stack", string().optional()),
            ("code", string().optional()),
            ("detail", string().optional()),
            ("underlyingErrorMessage", string().optional()),
            ("underlyingErrorDetail", string().optional()),
            ("attribution", error_attribution_schema().optional()),
            ("retryable", boolean().optional()),
            ("data", unknown().optional()),
        ])
        .strict()
    )
}

/// The schema of the payload of `session.created`.
pub fn zcode_session_created_event_payload_schema() -> Schema {
    cached!(
        object([
            ("mode", zcode_session_mode_schema()),
            ("contextWindow", number().int().nonnegative()),
        ])
        .strict()
    )
}

/// The schema of the payload of `session.resumed`.
pub fn zcode_session_resumed_event_payload_schema() -> Schema {
    let count = || number().int().nonnegative();
    cached!(
        object([
            ("directory", non_empty_string()),
            ("interruptedToolCount", count()),
            ("messageCount", count()),
            ("partCount", count()),
            ("recoveredCompactTimelineCount", count().optional()),
            ("recoveredSteerInputCount", count().optional()),
            ("resumedTodoCount", count().optional()),
        ])
        .strict()
    )
}

/// The schema of the payload of `session.titleUpdated`.
pub fn zcode_session_title_updated_event_payload_schema() -> Schema {
    cached!(
        object([
            ("messageID", non_empty_string().optional()),
            ("previousTitle", string()),
            (
                "source",
                enum_(&["default", "first_input", "generated", "custom"]),
            ),
            ("title", string()),
        ])
        .strict()
    )
}

/// The schema of the payload of `turn.started`.
pub fn zcode_turn_started_event_payload_schema() -> Schema {
    cached!(
        object([
            // The high-precision execution time of the CLI can have a fraction; leaving it
            // undeclared makes the strict check drop the whole start event, and the bot then
            // cannot clear the reply of the previous turn.
            ("executionStartedAt", number().nonnegative().optional()),
            ("turnNumber", number().int().nonnegative()),
            ("input", string()),
            ("inputId", non_empty_string().optional()),
            ("queryId", non_empty_string().optional()),
            ("inputSource", zcode_turn_input_source_schema().optional()),
            (
                "inputVisibility",
                zcode_message_visibility_schema().optional(),
            ),
            ("executionKind", enum_(&["agent", "controlOnly"]).optional()),
            ("targetId", non_empty_string().optional()),
            ("messageId", non_empty_string().optional()),
            ("foregroundExecutionId", non_empty_string().optional()),
            ("intent", json_object_schema().optional()),
            ("originMeta", json_object_schema().optional()),
            // The runtime passes the background wake-up source through; the strict schema must
            // declare it too so the whole event is not dropped.
            ("backgroundSource", enum_(&["bash", "subagent"]).optional()),
            ("attachments", array(json_object_schema()).optional()),
        ])
        .strict()
    )
}

fn zcode_turn_steer_source_schema() -> Schema {
    enum_(&["plan_approval_feedback", "workflow_refine_feedback"])
}

fn zcode_turn_steer_command_kind_schema() -> Schema {
    enum_(&["sendText", "sendGoalCommand", "compact"])
}

fn zcode_turn_steer_delivery_schema() -> Schema {
    enum_(&["queue", "guide"])
}

/// The schema of the payload of `turn.steerQueued`.
pub fn zcode_turn_steer_queued_event_payload_schema() -> Schema {
    cached!(
        object([
            ("pendingInputId", non_empty_string()),
            ("inputId", non_empty_string().optional()),
            ("queryId", non_empty_string().optional()),
            ("input", string()),
            ("inputPreview", string()),
            ("inputSize", number().int().nonnegative()),
            (
                "commandKind",
                zcode_turn_steer_command_kind_schema().optional()
            ),
            ("source", zcode_turn_steer_source_schema().optional()),
            ("toolDisallowlist", array(non_empty_string()).optional()),
            ("delivery", zcode_turn_steer_delivery_schema().optional()),
            ("targetTurnId", non_empty_string()),
            ("queueLength", number().int().nonnegative()),
            ("intent", json_object_schema().optional()),
        ])
        .strict()
    )
}

/// The schema of the payload of `turn.steerDrained`.
pub fn zcode_turn_steer_drained_event_payload_schema() -> Schema {
    cached!(
        object([
            ("pendingInputIds", array(non_empty_string())),
            ("queryIds", array(non_empty_string()).optional()),
            ("targetTurnId", non_empty_string()),
            ("injectedMessageIds", array(non_empty_string())),
            (
                "drainedInputs",
                array(
                    object([
                        ("pendingInputId", non_empty_string()),
                        ("messageId", non_empty_string()),
                        ("text", string()),
                        ("delivery", zcode_turn_steer_delivery_schema().optional()),
                        ("intent", json_object_schema().optional()),
                        ("toolDisallowlist", array(non_empty_string()).optional()),
                    ])
                    .strict(),
                )
                .optional(),
            ),
        ])
        .strict()
    )
}

/// The schema of the payload of `turn.completed`.
pub fn zcode_turn_completed_event_payload_schema() -> Schema {
    let count = || number().int().nonnegative();
    cached!(
        object([
            ("response", string()),
            ("tokenCount", count()),
            ("usage", unknown().optional()),
            ("toolCallCount", count()),
            ("historyRoundCount", count().optional()),
            ("duration", number().nonnegative()),
            // The runtime turn.completed carries cacheStats, which the protocol schema missed
            // before. A failed strict check made the desktop drop the final event: the message
            // was complete but the UI never showed a reply.
            (
                "cacheStats",
                object([
                    ("totalMessages", count()),
                    ("cachedMessages", count()),
                    ("lastCacheHit", boolean()),
                    ("cacheReadTokens", count().optional()),
                ])
                .strict()
                .optional(),
            ),
            ("inputId", non_empty_string().optional()),
            (
                "resultType",
                enum_(&[
                    "success",
                    // "cancelled": an interruption by the user is a normal end and is reported
                    // through turn.completed, so it is not mapped to turn.failed.
                    "cancelled",
                    "error_max_turns",
                    "error_max_budget",
                    "error_during_execution",
                    "error_max_tool_calls",
                ]),
            ),
            ("backgroundSubagentResultConsumed", boolean().optional()),
        ])
        .strict()
    )
}

/// The schema of the payload of `turn.failed`.
pub fn zcode_turn_failed_event_payload_schema() -> Schema {
    cached!(
        object([
            ("error", zcode_protocol_error_detail_schema()),
            ("turnPhase", string()),
            ("inputId", non_empty_string().optional()),
            ("backgroundSubagentResultConsumed", boolean().optional()),
        ])
        .strict()
    )
}

/// The schema of the payload of `message.upserted`.
pub fn zcode_message_upserted_event_payload_schema() -> Schema {
    cached!(
        object([
            ("content", string()),
            ("attachments", array(unknown()).optional()),
            ("toolCalls", array(unknown()).optional()),
            ("type", string().optional()),
            ("compactBoundary", unknown().optional()),
        ])
        .strict()
    )
}

/// The schema of the payload of `message.removed`.
pub fn zcode_message_removed_event_payload_schema() -> Schema {
    cached!(
        object([
            ("messageId", non_empty_string()),
            ("reason", string().optional()),
        ])
        .strict()
    )
}

/// The schema of the payload of `part.delta`.
pub fn zcode_message_part_delta_event_payload_schema() -> Schema {
    cached!(
        object([
            ("messageId", non_empty_string()),
            ("partId", non_empty_string()),
            (
                "field",
                enum_(&["text", "reasoning", "input", "output"]).optional(),
            ),
            ("delta", string()),
        ])
        .strict()
    )
}

/// The schema of the payload of `part.upserted`.
pub fn zcode_message_part_upserted_event_payload_schema() -> Schema {
    cached!(object([("part", zcode_message_part_schema())]).strict())
}

/// The schema of the payload of `part.removed`.
pub fn zcode_message_part_removed_event_payload_schema() -> Schema {
    cached!(
        object([
            ("messageId", non_empty_string()),
            ("partId", non_empty_string()),
            ("reason", string().optional()),
        ])
        .strict()
    )
}

fn zcode_tool_call_base_payload_schema() -> Schema {
    cached!(
        object([
            ("toolCallId", non_empty_string()),
            ("toolName", string().optional()),
            ("parentToolCallId", non_empty_string().optional()),
            ("source", enum_(&["subagent"]).optional()),
            ("agentId", non_empty_string().optional()),
            ("agentType", non_empty_string().optional()),
            // A subagent mirror carries the background attribution; a field missing from the
            // strict schema drops the whole session/event.
            ("background", boolean().optional()),
            ("childSessionId", non_empty_string().optional()),
            ("childToolCallId", non_empty_string().optional()),
            ("description", string().optional()),
        ])
        .strict()
    )
}

/// The schema of the payload of `tool.updated`.
pub fn zcode_tool_updated_event_payload_schema() -> Schema {
    let base = zcode_tool_call_base_payload_schema;
    let count = || number().int().nonnegative();
    cached!(discriminated_union(
        "kind",
        vec![
            base()
                .extend([
                    ("kind", literal("scheduled")),
                    // Fix: the CLI scheduling event already carries the id of its message;
                    // leaving it undeclared made the strict check drop the whole event.
                    ("assistantMessageId", non_empty_string().optional()),
                    ("toolName", non_empty_string()),
                    ("input", unknown().optional()),
                    ("inputByteLength", count().optional()),
                    ("inputOmitted", boolean().optional()),
                    ("inputRef", literal("model_stream").optional()),
                    ("dependencies", array(non_empty_string()).optional()),
                    ("parallelGroupIndex", count().optional()),
                    ("canRunParallel", boolean().optional()),
                    ("schedule", json_object_schema().optional()),
                ])
                .strict(),
            base()
                .extend([
                    ("kind", literal("started")),
                    ("startedAt", protocol_instant_schema()),
                ])
                .strict(),
            base()
                .extend([
                    ("kind", literal("progress")),
                    ("elapsedMs", number().nonnegative().optional()),
                    ("pid", number().int().optional()),
                    ("stdoutBytes", count().optional()),
                    ("stderrBytes", count().optional()),
                    ("outputBytes", count().optional()),
                    (
                        "outputPreview",
                        execution_output_preview_schema().optional()
                    ),
                    ("stdoutTail", string().optional()),
                    ("stderrTail", string().optional()),
                ])
                .strict(),
            base()
                .extend([
                    ("kind", literal("result")),
                    ("result", zcode_tool_result_object_schema()),
                    ("duration", number().nonnegative()),
                ])
                .strict(),
            base()
                .extend([
                    ("kind", literal("error")),
                    ("error", zcode_protocol_error_detail_schema()),
                ])
                .strict(),
            object([
                ("kind", literal("batch")),
                ("toolCallIds", array(non_empty_string())),
                ("successCount", count()),
                ("errorCount", count()),
            ])
            .strict(),
            base()
                .extend([("kind", literal("raw")), ("payload", json_object_schema())])
                .strict(),
        ],
    ))
}

/// The schema of the payload of `permission.requested`.
pub fn zcode_permission_requested_event_payload_schema() -> Schema {
    cached!(
        object([
            ("requestId", non_empty_string().optional()),
            ("toolCallId", non_empty_string()),
            ("toolName", non_empty_string()),
            ("riskLevel", enum_(ZCodePermissionRiskLevel::VALUES)),
            ("reason", string()),
            ("input", unknown()),
            (
                "suggestedPermissionUpdates",
                array(zcode_permission_update_schema()).optional(),
            ),
            ("approvalMode", literal("user-once").optional()),
            (
                "origin",
                zcode_interaction_request_origin_schema().optional()
            ),
            ("options", array(zcode_permission_option_schema()).min(1)),
            ("childSessionId", non_empty_string().optional()),
            ("background", boolean().optional()),
        ])
        .strict()
    )
}

/// The schema of the payload of `permission.resolved`.
pub fn zcode_permission_resolved_event_payload_schema() -> Schema {
    cached!(
        object([
            ("requestId", non_empty_string().optional()),
            ("toolCallId", non_empty_string()),
            ("toolName", non_empty_string().optional()),
            ("decision", zcode_permission_decision_schema().optional()),
            ("reason", string().optional()),
            ("modifiedInput", unknown().optional()),
            ("inputSummary", unknown().optional()),
            ("childSessionId", non_empty_string().optional()),
            ("background", boolean().optional()),
        ])
        .strict()
    )
}

/// The schema of the payload of `userInput.requested`.
pub fn zcode_user_input_requested_event_payload_schema() -> Schema {
    cached!(
        object([
            ("requestId", non_empty_string()),
            ("prompt", string()),
            (
                "inputType",
                enum_(&["text", "choice", "confirm"]).optional(),
            ),
            ("choices", array(string()).optional()),
        ])
        .strict()
    )
}

/// The schema of the payload of `userInput.resolved`.
pub fn zcode_user_input_resolved_event_payload_schema() -> Schema {
    cached!(
        object([
            ("requestId", non_empty_string()),
            ("value", unknown().optional()),
            ("cancelled", boolean().optional()),
        ])
        .strict()
    )
}

/// The schema of the payload of `session.closed`.
pub fn zcode_session_closed_event_payload_schema() -> Schema {
    cached!(object([("reason", string().optional())]).strict())
}

/// The envelope of one session event type with its payload schema.
fn zcode_session_event_envelope_for(type_: ZCodeSessionEventType, payload: Schema) -> Schema {
    zcode_event_envelope_schema().extend([
        ("type", literal(type_.as_str())),
        ("payload", payload.optional()),
    ])
}

/// The schema of a session event.
pub fn zcode_session_event_schema() -> Schema {
    use ZCodeSessionEventType as T;
    let envelope = zcode_session_event_envelope_for;
    cached!(discriminated_union(
        "type",
        vec![
            envelope(
                T::SessionCreated,
                zcode_session_created_event_payload_schema()
            ),
            envelope(
                T::SessionResumed,
                zcode_session_resumed_event_payload_schema()
            ),
            envelope(T::SessionUpdated, json_object_schema()),
            envelope(
                T::SessionTitleUpdated,
                zcode_session_title_updated_event_payload_schema(),
            ),
            envelope(
                T::SessionClosed,
                zcode_session_closed_event_payload_schema()
            ),
            envelope(T::TurnStarted, zcode_turn_started_event_payload_schema()),
            envelope(
                T::TurnSteerQueued,
                zcode_turn_steer_queued_event_payload_schema(),
            ),
            envelope(
                T::TurnSteerDrained,
                zcode_turn_steer_drained_event_payload_schema(),
            ),
            envelope(
                T::TurnCompleted,
                zcode_turn_completed_event_payload_schema()
            ),
            envelope(T::TurnFailed, zcode_turn_failed_event_payload_schema()),
            envelope(
                T::MessageUpserted,
                zcode_message_upserted_event_payload_schema(),
            ),
            envelope(
                T::MessageRemoved,
                zcode_message_removed_event_payload_schema()
            ),
            envelope(
                T::PartStarted,
                zcode_message_part_upserted_event_payload_schema(),
            ),
            envelope(
                T::PartDelta,
                zcode_message_part_delta_event_payload_schema()
            ),
            envelope(
                T::PartUpserted,
                zcode_message_part_upserted_event_payload_schema(),
            ),
            envelope(
                T::PartRemoved,
                zcode_message_part_removed_event_payload_schema(),
            ),
            envelope(
                T::ModelStreaming,
                zcode_model_streaming_event_payload_schema(),
            ),
            envelope(T::ToolUpdated, zcode_tool_updated_event_payload_schema()),
            envelope(
                T::PermissionRequested,
                zcode_permission_requested_event_payload_schema(),
            ),
            envelope(
                T::PermissionResolved,
                zcode_permission_resolved_event_payload_schema(),
            ),
            envelope(
                T::UserInputRequested,
                zcode_user_input_requested_event_payload_schema(),
            ),
            envelope(
                T::UserInputResolved,
                zcode_user_input_resolved_event_payload_schema(),
            ),
            envelope(T::CheckpointCreated, json_object_schema()),
            envelope(T::RewindTriggered, json_object_schema()),
            envelope(T::StreamRecoveryUpdated, json_object_schema()),
        ],
    ))
}

/// The type inferred from [`zcode_session_event_schema`]. The envelope keys come first, then
/// `type` and the payload, as on the wire. The payload is kept as JSON: its shape depends on
/// `type` and is checked by the schema (the TypeScript payload types have no names).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionEvent {
    /// The event id.
    pub event_id: String,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The sequence number.
    pub seq: u64,
    /// The trace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// When it happened (milliseconds).
    pub timestamp: u64,
    /// How the event is delivered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_kind: Option<ZCodeDeliveryKind>,
    /// The event type.
    #[serde(rename = "type")]
    pub type_: ZCodeSessionEventType,
    /// The payload of the type.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub payload: zc_json::Maybe<Value>,
}

/// The schema of the result of a session event read.
pub fn zcode_session_events_result_schema() -> Schema {
    cached!(object([("events", array(zcode_session_event_schema()))]).strict())
}

/// The schema of the result of a session message read.
pub fn zcode_session_messages_result_schema() -> Schema {
    cached!(object([("messages", array(zcode_message_with_parts_schema()))]).strict())
}

/// The schema of the `state.updated` notification.
pub fn zcode_state_updated_notification_schema() -> Schema {
    cached!(
        object([
            ("type", literal("state.updated")),
            ("scope", enum_(ZCodeStateUpdateScope::VALUES)),
            ("workspace", zcode_workspace_ref_schema().optional()),
            ("sessionId", non_empty_string().optional()),
            ("revision", number().int().nonnegative()),
            ("reason", string().optional()),
            ("patch", unknown()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The scope of a state update.
    pub enum ZCodeStateUpdateScope {
        /// The server.
        Server = "server",
        /// A workspace.
        Workspace = "workspace",
        /// A session.
        Session = "session",
    }
}

/// The type inferred from [`zcode_state_updated_notification_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename = "state.updated", rename_all = "camelCase")]
pub struct ZCodeStateUpdatedNotification {
    /// The scope.
    pub scope: ZCodeStateUpdateScope,
    /// The workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<ZCodeWorkspaceRef>,
    /// The session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The revision.
    pub revision: u64,
    /// Why the state changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The patch (`null` when the key is absent).
    #[serde(default)]
    pub patch: Value,
}

/// The schema of the parameters of a session subscription.
pub fn zcode_session_subscribe_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("deliveryKind", zcode_delivery_kind_schema()),
            ("afterSeq", number().int().nonnegative().optional()),
            ("includeSnapshot", boolean().default_(false)),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_subscribe_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionSubscribeParams {
    /// The session.
    pub session_id: String,
    /// How events are delivered.
    pub delivery_kind: ZCodeDeliveryKind,
    /// Only events after this sequence number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_seq: Option<u64>,
    /// Whether a snapshot is sent first (default false).
    #[serde(default)]
    pub include_snapshot: bool,
}

/// The schema of the result of a session subscription.
pub fn zcode_session_subscribe_result_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("eventSeq", number().int().nonnegative()),
            ("events", array(zcode_session_event_schema())),
            ("snapshot", zcode_session_state_snapshot_schema().optional(),),
        ])
        .strict()
    )
}

/// The schema of the result of a session list.
pub fn zcode_session_list_result_schema() -> Schema {
    cached!(object([("sessions", array(zcode_session_info_schema()))]).strict())
}

fn zcode_session_subagent_base_schema() -> Schema {
    cached!(
        object([
            ("childSessionId", non_empty_string()),
            ("agentId", non_empty_string().optional()),
            ("toolCallId", non_empty_string().optional()),
            ("subagentType", non_empty_string()),
            ("title", non_empty_string()),
            ("summary", string().optional()),
            ("startedAt", number().int().nonnegative().optional()),
            ("endedAt", number().int().nonnegative().optional()),
        ])
        .strict()
    )
}

/// The schema of a running subagent.
pub fn zcode_session_running_subagent_schema() -> Schema {
    cached!(
        zcode_session_subagent_base_schema()
            .extend([("status", enum_(ZCodeSessionRunningSubagentStatus::VALUES))])
    )
}

crate::wire_string_enum! {
    /// The state of a running subagent.
    pub enum ZCodeSessionRunningSubagentStatus {
        /// Running.
        Running = "running",
        /// Waiting.
        Waiting = "waiting",
        /// Blocked.
        Blocked = "blocked",
    }
}

/// A subagent of a session with the state type `S`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionSubagent<S> {
    /// The child session.
    pub child_session_id: String,
    /// The agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    /// The tool call that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The subagent type.
    pub subagent_type: String,
    /// The title.
    pub title: String,
    /// The summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// When it started (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<u64>,
    /// When it ended (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<u64>,
    /// The state.
    pub status: S,
}

/// The type inferred from [`zcode_session_running_subagent_schema`].
pub type ZCodeSessionRunningSubagent = ZCodeSessionSubagent<ZCodeSessionRunningSubagentStatus>;

/// The schema of an ended subagent.
pub fn zcode_session_ended_subagent_schema() -> Schema {
    cached!(
        zcode_session_subagent_base_schema()
            .extend([("status", enum_(ZCodeSessionEndedSubagentStatus::VALUES))])
    )
}

crate::wire_string_enum! {
    /// The state of an ended subagent.
    pub enum ZCodeSessionEndedSubagentStatus {
        /// It succeeded.
        Success = "success",
        /// It failed.
        Failed = "failed",
        /// It was cancelled.
        Cancelled = "cancelled",
        /// It was lost.
        Lost = "lost",
    }
}

/// The type inferred from [`zcode_session_ended_subagent_schema`].
pub type ZCodeSessionEndedSubagent = ZCodeSessionSubagent<ZCodeSessionEndedSubagentStatus>;

/// The schema of the subagents of a session.
pub fn zcode_session_subagents_result_schema() -> Schema {
    cached!(
        object([
            ("revision", number().int().nonnegative()),
            ("childSessionIds", array(non_empty_string())),
            ("running", array(zcode_session_running_subagent_schema())),
            (
                "ended",
                object([
                    ("total", number().int().nonnegative()),
                    ("items", array(zcode_session_ended_subagent_schema())),
                    ("nextCursor", non_empty_string().optional()),
                ])
                .strict(),
            ),
        ])
        .strict()
    )
}

/// The ended subagents of a session, one page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionEndedSubagents {
    /// All ended subagents.
    pub total: u64,
    /// This page.
    pub items: Vec<ZCodeSessionEndedSubagent>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// The type inferred from [`zcode_session_subagents_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionSubagentsResult {
    /// The revision.
    pub revision: u64,
    /// The child sessions.
    pub child_session_ids: Vec<String>,
    /// The running subagents.
    pub running: Vec<ZCodeSessionRunningSubagent>,
    /// The ended subagents.
    pub ended: ZCodeSessionEndedSubagents,
}

/// The zod form, in the protocol, of the value domain of the server feature key
/// (packages/shared/src/dynamic-workflow-feature.ts).
pub fn zcode_dynamic_workflow_mode_schema() -> Schema {
    cached!(enum_(
        &DYNAMIC_WORKFLOW_MODES.map(DynamicWorkflowMode::as_str)
    ))
}

/// The schema of the parameters of a session creation.
pub fn zcode_session_create_params_schema() -> Schema {
    cached!(
        object([
            (
                "additionalDirectories",
                array(non_empty_string()).max(256).optional(),
            ),
            ("sessionId", non_empty_string().optional()),
            ("workspace", zcode_workspace_ref_schema()),
            ("parentSessionId", non_empty_string().optional()),
            ("mode", zcode_session_mode_schema().optional()),
            ("model", model_selection_schema().optional()),
            ("persistence", zcode_session_persistence_schema().optional()),
            ("thoughtLevel", non_empty_string().optional()),
            ("titleGenerationEnabled", boolean().optional()),
            (
                "mcpServers",
                array(zcode_protocol_mcp_server_schema()).optional(),
            ),
            ("toolAllowlist", array(non_empty_string()).optional()),
            ("toolDenylist", array(non_empty_string()).optional()),
            (
                "importedHistory",
                zcode_session_import_history_schema().optional(),
            ),
            // The host decides whether to register the tool only from the local service
            // assembly / remote / client form and reads no gray release; absent = not
            // registered; the gray release and plan admission are checked by the Host handler
            // that actually creates.
            ("offPeakToolEnabled", boolean().optional()),
            // The gray release of dynamic workflows: the same pattern as offPeakToolEnabled,
            // sent after the host decides; absent = the workflow tool group is not registered
            // (fail-closed).
            ("dynamicWorkflowEnabled", boolean().optional()),
            // The gray release mode travels with the boolean (launch.md "On demand:
            // activation"): `onDemand` makes the CLI defer the ten tools until the first
            // `/workflow` of the session; absent = follow the boolean (alwaysOn), for older
            // Hosts.
            (
                "dynamicWorkflowMode",
                zcode_dynamic_workflow_mode_schema().optional(),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_create_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionCreateParams {
    /// Extra directories of the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_directories: Option<Vec<String>>,
    /// The session id to use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The parent session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    /// The mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ZCodeSessionMode>,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelSelection>,
    /// The persistence.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persistence: Option<ZCodeSessionPersistence>,
    /// The reasoning level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_level: Option<String>,
    /// Whether titles are generated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title_generation_enabled: Option<bool>,
    /// The MCP servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_servers: Option<Vec<ZCodeProtocolMcpServer>>,
    /// The tools allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_allowlist: Option<Vec<String>>,
    /// The tools denied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_denylist: Option<Vec<String>>,
    /// An imported history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub imported_history: Option<ZCodeSessionImportHistory>,
    /// Whether the Off-Peak tool is registered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_peak_tool_enabled: Option<bool>,
    /// Whether the workflow tool group is registered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_workflow_enabled: Option<bool>,
    /// The gray release mode of dynamic workflows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_workflow_mode: Option<DynamicWorkflowMode>,
}

/// The schema of the parameters of a session resume.
pub fn zcode_session_resume_params_schema() -> Schema {
    cached!(
        object([
            (
                "additionalDirectories",
                array(non_empty_string()).max(256).optional(),
            ),
            ("sessionId", non_empty_string()),
            ("workspace", zcode_workspace_ref_schema().optional()),
            // When an old session has no runtime/model_selection entry yet, the index metadata
            // of the same task provides the migration hint.
            ("thoughtLevel", non_empty_string().optional()),
            (
                "mcpServers",
                array(zcode_protocol_mcp_server_schema()).optional(),
            ),
            // A cold resume that rebuilds the runtime must keep the tool surface limits of
            // create (otherwise allow/deny are bypassed, CUA sessions above all).
            ("toolAllowlist", array(non_empty_string()).optional()),
            ("toolDenylist", array(non_empty_string()).optional()),
            // Same meaning as in create; a resume without it loses the Off-Peak tool surface on
            // a cold resume.
            ("offPeakToolEnabled", boolean().optional()),
            // Same meaning as in create; a resume without it loses the workflow tool group on a
            // cold resume.
            ("dynamicWorkflowEnabled", boolean().optional()),
            (
                "dynamicWorkflowMode",
                zcode_dynamic_workflow_mode_schema().optional(),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_resume_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionResumeParams {
    /// Extra directories of the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_directories: Option<Vec<String>>,
    /// The session.
    pub session_id: String,
    /// The workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<ZCodeWorkspaceRef>,
    /// The reasoning level hint for migration.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_level: Option<String>,
    /// The MCP servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp_servers: Option<Vec<ZCodeProtocolMcpServer>>,
    /// The tools allowed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_allowlist: Option<Vec<String>>,
    /// The tools denied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_denylist: Option<Vec<String>>,
    /// Whether the Off-Peak tool is registered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off_peak_tool_enabled: Option<bool>,
    /// Whether the workflow tool group is registered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_workflow_enabled: Option<bool>,
    /// The gray release mode of dynamic workflows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dynamic_workflow_mode: Option<DynamicWorkflowMode>,
}

/// The schema of the parameters of a session list.
pub fn zcode_session_list_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema().optional()),
            (
                "sessionIds",
                array(non_empty_string()).min(1).max(64).optional(),
            ),
            ("limit", number().int().positive().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_list_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionListParams {
    /// The workspace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<ZCodeWorkspaceRef>,
    /// Only these sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_ids: Option<Vec<String>>,
    /// The most sessions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// The schema of the parameters of the subagent list of a session.
pub fn zcode_session_subagents_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("endedCursor", non_empty_string().optional()),
            (
                "endedLimit",
                number().int().positive().max(100).default_(20),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_subagents_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionSubagentsParams {
    /// The session.
    pub session_id: String,
    /// The cursor of the ended page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_cursor: Option<String>,
    /// The size of the ended page (default 20).
    #[serde(default = "default_ended_limit")]
    pub ended_limit: u64,
}

fn default_ended_limit() -> u64 {
    20
}

/// The schema of the parameters of the usage statistics.
pub fn zcode_usage_stats_params_schema() -> Schema {
    cached!(
        object([
            ("range", enum_(&APP_USAGE_RANGES.map(AppUsageRange::as_str))),
            ("timeZone", string().optional()),
        ])
        .strict()
    )
}

/// The schema of the result of the usage statistics.
pub fn zcode_usage_stats_result_schema() -> Schema {
    app_usage_snapshot_schema()
}

/// The schema of the parameters of the token usage of a task.
pub fn zcode_task_token_usage_params_schema() -> Schema {
    cached!(object([("sessionId", non_empty_string())]).strict())
}

/// The schema of the token usage of a task.
pub fn zcode_task_token_usage_result_schema() -> Schema {
    let count = || number().int().nonnegative();
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("totalTokens", count()),
            ("inputTokens", count()),
            ("outputTokens", count()),
            ("reasoningTokens", count()),
            ("cacheCreationTokens", count()),
            ("cacheReadTokens", count()),
            ("modelRequestCount", count()),
            ("modelErrorCount", count()),
            ("inputBaselineBySource", record(string(), count())),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_task_token_usage_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeTaskTokenUsageResult {
    /// The session.
    pub session_id: String,
    /// Total tokens.
    pub total_tokens: u64,
    /// Input tokens.
    pub input_tokens: u64,
    /// Output tokens.
    pub output_tokens: u64,
    /// Reasoning tokens.
    pub reasoning_tokens: u64,
    /// Cache creation tokens.
    pub cache_creation_tokens: u64,
    /// Cache read tokens.
    pub cache_read_tokens: u64,
    /// Model requests.
    pub model_request_count: u64,
    /// Failed model requests.
    pub model_error_count: u64,
    /// The input baseline per source.
    pub input_baseline_by_source: WireRecord<u64>,
}

/// The schema of the parameters of a session read.
pub fn zcode_session_read_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("deliveryKind", zcode_delivery_kind_schema().optional()),
            ("messageLimit", number().int().positive().optional()),
            ("afterSeq", number().int().nonnegative().optional()),
            // "index": only for the task index resync; returns a snapshot of the same structure
            // with the large tool/reasoning/data URL payloads stripped, and the result must not
            // be written back into UI state; absent means "full".
            (
                "contentProfile",
                enum_(ZCodeSessionReadContentProfile::VALUES).optional(),
            ),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The content profile of a session read.
    pub enum ZCodeSessionReadContentProfile {
        /// Everything.
        Full = "full",
        /// The reduced snapshot of the task index resync.
        Index = "index",
    }
}

/// The type inferred from [`zcode_session_read_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionReadParams {
    /// The session.
    pub session_id: String,
    /// How events are delivered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_kind: Option<ZCodeDeliveryKind>,
    /// The most messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_limit: Option<u64>,
    /// Only events after this sequence number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_seq: Option<u64>,
    /// The content profile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_profile: Option<ZCodeSessionReadContentProfile>,
}

/// The schema of the parameters of a session message read.
pub fn zcode_session_messages_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("afterMessageId", non_empty_string().optional()),
            ("limit", number().int().positive().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_messages_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionMessagesParams {
    /// The session.
    pub session_id: String,
    /// Only messages after this one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_message_id: Option<String>,
    /// The most messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// The schema of the parameters of a session event read.
pub fn zcode_session_events_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("afterSeq", number().int().nonnegative().optional()),
            ("limit", number().int().positive().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_events_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionEventsParams {
    /// The session.
    pub session_id: String,
    /// Only events after this sequence number.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_seq: Option<u64>,
    /// The most events.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
}

/// The schema of the scope of a runtime preferences request.
pub fn zcode_session_runtime_preferences_scope_schema() -> Schema {
    cached!(enum_(ZCodeSessionRuntimePreferencesScope::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_session_runtime_preferences_scope_schema`].
    pub enum ZCodeSessionRuntimePreferencesScope {
        /// Materialising the runtime.
        RuntimeMaterialization = "runtime-materialization",
        /// Running a user request.
        UserExecution = "user-execution",
    }
}

// subagents/readRuntimeConfig returns the complete snapshot resolved by the Host or the
// explicit built-in fallback; no Markdown any more.
pub use crate::subagent_runtime_config::{SubagentRuntimeConfig, subagent_runtime_config_schema};

/// The schema of the parameters of the subagent runtime configuration read.
pub fn zcode_subagents_read_runtime_config_params_schema() -> Schema {
    cached!(object([("sessionId", non_empty_string())]).strict())
}

/// The timeout of a runtime preferences request.
pub const ZCODE_SESSION_RUNTIME_PREFERENCES_REQUEST_TIMEOUT_MS: u64 = 15_000;

/// The schema of the parameters of a runtime preferences request.
pub fn zcode_session_request_runtime_preferences_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("scope", zcode_session_runtime_preferences_scope_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_request_runtime_preferences_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionRequestRuntimePreferencesParams {
    /// The session.
    pub session_id: String,
    /// The scope.
    pub scope: ZCodeSessionRuntimePreferencesScope,
}

/// The default strategy of the model context budget.
pub const DEFAULT_ZCODE_MODEL_CONTEXT_BUDGET_STRATEGY: ZCodeModelContextBudgetStrategy =
    ZCodeModelContextBudgetStrategy::PreflightV1;

// 3.12.2: legacy is accepted only for the old protocol; the Runtime always normalises to the
// shared default strategy above.
/// The schema of the strategy of the model context budget.
pub fn zcode_model_context_budget_strategy_schema() -> Schema {
    cached!(enum_(ZCodeModelContextBudgetStrategy::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_model_context_budget_strategy_schema`].
    pub enum ZCodeModelContextBudgetStrategy {
        /// The legacy strategy.
        Legacy = "legacy",
        /// The preflight strategy.
        PreflightV1 = "preflight-v1",
    }
}

/// The schema of the runtime preferences of a session.
pub fn zcode_session_runtime_preferences_result_schema() -> Schema {
    cached!(
        object([
            (
                "additionalDirectories",
                array(non_empty_string()).max(256).optional(),
            ),
            ("nativeSearchEnhancementsEnabled", boolean()),
            (
                "toolSearchMode",
                app_tool_search_mode_schema().default_("off")
            ),
            ("subagentRuntimeConfigEnabled", boolean().optional()),
            ("memoryEnabled", boolean().default_(false)),
            (
                "askUserQuestionAutoResolutionEnabled",
                boolean().default_(true)
            ),
            (
                "integratedTerminalShell",
                integrated_terminal_shell_selection_schema().optional(),
            ),
            // Compatible with older Hosts: a missing field gets the current default strategy at
            // the protocol parse boundary.
            (
                "modelContextBudgetStrategy",
                zcode_model_context_budget_strategy_schema()
                    .default_(DEFAULT_ZCODE_MODEL_CONTEXT_BUDGET_STRATEGY.as_str()),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_runtime_preferences_result_schema`]. Fields with a
/// schema default are always present after a parse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionRuntimePreferencesResult {
    /// Extra directories of the session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub additional_directories: Option<Vec<String>>,
    /// Whether native search enhancements are on.
    pub native_search_enhancements_enabled: bool,
    /// The tool search mode (default `off`).
    pub tool_search_mode: AppToolSearchMode,
    /// Whether the subagent runtime configuration is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_runtime_config_enabled: Option<bool>,
    /// Whether memory is on (default false).
    #[serde(default)]
    pub memory_enabled: bool,
    /// Whether AskUserQuestion may resolve itself (default true).
    pub ask_user_question_auto_resolution_enabled: bool,
    /// The shell of the integrated terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integrated_terminal_shell: Option<IntegratedTerminalShellSelection>,
    /// The strategy of the model context budget (default `preflight-v1`).
    pub model_context_budget_strategy: ZCodeModelContextBudgetStrategy,
}

/// The visible state of the in-app browser, collected read-only by the App before a prompt is
/// submitted. Only for the provider-visible ambient context, never in the user-visible
/// transcript; bounded, and never page text or credentials.
pub fn zcode_browser_ambient_context_schema() -> Schema {
    cached!(
        object([
            ("tabCount", number().int().positive().max(100)),
            ("currentUrl", string().trim().min(1).max(4096).optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_browser_ambient_context_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeBrowserAmbientContext {
    /// Open tabs.
    pub tab_count: u64,
    /// The URL of the current tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_url: Option<String>,
}

/// The schema of the parameters of a prompt submission.
pub fn zcode_session_send_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("modelSelection", model_selection_schema().optional()),
            ("modelExecution", model_execution_schema().optional()),
            ("inputId", non_empty_string().optional()),
            ("queryId", non_empty_string().optional()),
            ("content", string()),
            ("attachments", array(json_object_schema()).optional()),
            (
                "browserAmbientContext",
                zcode_browser_ambient_context_schema().optional(),
            ),
            ("expectedRevision", number().int().nonnegative().optional()),
            ("expectedProviderRevision", non_empty_string().optional()),
            ("automationId", non_empty_string().optional()),
            ("offPeakTaskId", non_empty_string().optional()),
            ("offPeakRunType", enum_(&["init", "resume"]).optional()),
            (
                "botDeliveryTarget",
                zcode_automation_bot_delivery_target_schema().optional(),
            ),
            ("toolDenylist", array(non_empty_string()).optional()),
        ])
        .strict()
        .super_refine(check_session_send_params)
    )
}

/// A JavaScript truthiness check of an optional field (`payload.field` in a condition).
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Number(number)) => number.as_f64().is_some_and(|n| n != 0.0 && !n.is_nan()),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

fn check_session_send_params(payload: &Value, context: &mut RefineCtx) {
    if truthy(payload.get("automationId")) && truthy(payload.get("offPeakTaskId")) {
        context.add_issue(IssueSpec::custom(
            "automationId and offPeakTaskId are mutually exclusive",
        ));
    }
    if truthy(payload.get("offPeakRunType")) && !truthy(payload.get("offPeakTaskId")) {
        context.add_issue(
            IssueSpec::custom("offPeakRunType requires offPeakTaskId")
                .path(vec![PathSegment::Key("offPeakRunType".to_string())]),
        );
    }
    if truthy(payload.get("modelExecution")) && !truthy(payload.get("modelSelection")) {
        context.add_issue(
            IssueSpec::custom("modelExecution requires modelSelection")
                .path(vec![PathSegment::Key("modelExecution".to_string())]),
        );
    }
}

/// The schema of the result of a prompt submission.
pub fn zcode_session_send_result_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("accepted", literal(true)),
            ("stateRevision", number().int().nonnegative()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_send_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionSendResult {
    /// The session.
    pub session_id: String,
    /// Always true.
    pub accepted: True,
    /// The state revision.
    pub state_revision: u64,
}

/// The schema of a history target of a session.
pub fn zcode_session_history_target_schema() -> Schema {
    cached!(discriminated_union(
        "kind",
        vec![
            object([
                ("kind", literal("turn")),
                ("turnIndex", number().int().nonnegative()),
            ])
            .strict(),
            object([
                ("kind", literal("message")),
                ("messageId", non_empty_string()),
            ])
            .strict(),
            object([
                ("kind", literal("checkpoint")),
                ("checkpointId", non_empty_string()),
            ])
            .strict(),
            object([("kind", literal("latestCheckpoint"))]).strict(),
        ],
    ))
}

/// The type inferred from [`zcode_session_history_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all_fields = "camelCase")]
pub enum ZCodeSessionHistoryTarget {
    /// A turn by index.
    #[serde(rename = "turn")]
    Turn {
        /// The turn index.
        turn_index: u64,
    },
    /// A message.
    #[serde(rename = "message")]
    Message {
        /// The message.
        message_id: String,
    },
    /// A checkpoint.
    #[serde(rename = "checkpoint")]
    Checkpoint {
        /// The checkpoint.
        checkpoint_id: String,
    },
    /// The latest checkpoint.
    #[serde(rename = "latestCheckpoint")]
    LatestCheckpoint,
}

/// The schema of the parameters of a session fork.
pub fn zcode_session_fork_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            (
                "target",
                zcode_session_history_target_schema()
                    .default_(serde_json::json!({"kind": "latestCheckpoint"})),
            ),
            ("expectedRevision", number().int().nonnegative().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_fork_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionForkParams {
    /// The session.
    pub session_id: String,
    /// Where to fork (default: the latest checkpoint).
    pub target: ZCodeSessionHistoryTarget,
    /// The expected revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
}

/// The schema of the result of a session fork.
pub fn zcode_session_fork_result_schema() -> Schema {
    cached!(
        object([
            ("forkedSessionId", non_empty_string()),
            ("parentSessionId", non_empty_string().optional()),
            ("targetMessageId", non_empty_string().optional()),
            ("targetCheckpointId", non_empty_string().optional()),
            ("response", string()),
            ("snapshot", zcode_session_state_snapshot_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_fork_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionForkResult {
    /// The new session.
    pub forked_session_id: String,
    /// The parent session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    /// The message forked at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_message_id: Option<String>,
    /// The checkpoint forked at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_checkpoint_id: Option<String>,
    /// The response text.
    pub response: String,
    /// The snapshot of the new session.
    pub snapshot: ZCodeSessionStateSnapshot,
}

/// The schema of the parameters of a session compaction.
pub fn zcode_session_compact_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("inputId", non_empty_string().optional()),
            ("instructions", string().optional()),
            ("expectedRevision", number().int().nonnegative().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_compact_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionCompactParams {
    /// The session.
    pub session_id: String,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<String>,
    /// Instructions for the summary.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    /// The expected revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
}

/// The schema of the result of a session compaction.
pub fn zcode_session_compact_result_schema() -> Schema {
    cached!(
        object([
            ("response", string()),
            ("snapshot", zcode_session_state_snapshot_schema()),
            (
                "compact",
                object([
                    ("state", enum_(ZCodeSessionCompactState::VALUES)),
                    ("inputId", non_empty_string().optional()),
                    ("operationId", non_empty_string().optional()),
                ])
                .strict()
                .optional(),
            ),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The state of a compaction request.
    pub enum ZCodeSessionCompactState {
        /// Accepted.
        Accepted = "accepted",
        /// One is already running.
        AlreadyRunning = "already_running",
    }
}

/// The compaction state of a compaction result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionCompactInfo {
    /// The state.
    pub state: ZCodeSessionCompactState,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<String>,
    /// The operation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
}

/// The type inferred from [`zcode_session_compact_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeSessionCompactResult {
    /// The response text.
    pub response: String,
    /// The snapshot.
    pub snapshot: ZCodeSessionStateSnapshot,
    /// The compaction state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact: Option<ZCodeSessionCompactInfo>,
}

/// The schema of a goal action.
pub fn zcode_session_goal_action_schema() -> Schema {
    cached!(enum_(ZCodeSessionGoalAction::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_session_goal_action_schema`].
    pub enum ZCodeSessionGoalAction {
        /// Show the goal.
        Show = "show",
        /// Set a goal.
        Set = "set",
        /// Replace the goal.
        Replace = "replace",
        /// Pause the goal.
        Pause = "pause",
        /// Resume the goal.
        Resume = "resume",
        /// Clear the goal.
        Clear = "clear",
    }
}

/// The schema of the parameters of a goal action.
pub fn zcode_session_goal_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("inputId", non_empty_string().optional()),
            ("action", zcode_session_goal_action_schema()),
            ("objective", string().optional()),
            ("expectedRevision", number().int().nonnegative().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_goal_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionGoalParams {
    /// The session.
    pub session_id: String,
    /// The input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_id: Option<String>,
    /// The action.
    pub action: ZCodeSessionGoalAction,
    /// The objective.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub objective: Option<String>,
    /// The expected revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
}

/// The schema of the result of a goal action.
pub fn zcode_session_goal_result_schema() -> Schema {
    cached!(
        object([
            ("response", string()),
            ("snapshot", zcode_session_state_snapshot_schema()),
            ("startedTurn", boolean().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_goal_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionGoalResult {
    /// The response text.
    pub response: String,
    /// The snapshot.
    pub snapshot: ZCodeSessionStateSnapshot,
    /// Whether a turn was started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_turn: Option<bool>,
}

/// The schema of the parameters of a session stop.
pub fn zcode_session_stop_params_schema() -> Schema {
    cached!(object([("sessionId", non_empty_string())]).strict())
}

fn zcode_background_task_info_status_schema() -> Schema {
    enum_(ZCodeBackgroundTaskInfoStatus::VALUES)
}

crate::wire_string_enum! {
    /// The state of a background task.
    pub enum ZCodeBackgroundTaskInfoStatus {
        /// Running.
        Running = "running",
        /// Completed.
        Completed = "completed",
        /// Failed.
        Failed = "failed",
        /// Timed out.
        TimedOut = "timed_out",
        /// Cancelled.
        Cancelled = "cancelled",
        /// It could not be spawned.
        SpawnError = "spawn_error",
        /// It was lost.
        Lost = "lost",
    }
}

/// A protocol instant: milliseconds, or a non-empty string (a `Date` reaches JSON as its ISO
/// string).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeProtocolInstant {
    /// Milliseconds since the epoch.
    Ms(u64),
    /// A textual instant.
    Text(String),
}

/// The schema of the information about a background task.
pub fn zcode_background_task_info_schema() -> Schema {
    let bytes = || number().int().nonnegative().optional();
    cached!(
        object([
            ("taskId", non_empty_string()),
            ("toolCallId", non_empty_string().optional()),
            ("toolName", non_empty_string().optional()),
            (
                "taskKind",
                enum_(ZCodeBackgroundTaskKind::VALUES).optional()
            ),
            ("blocked", boolean().optional()),
            ("blockedReason", string().optional()),
            ("cancellable", boolean().optional()),
            ("cancelRequestedAt", protocol_instant_schema().optional()),
            ("command", string().optional()),
            ("description", string().optional()),
            ("status", zcode_background_task_info_status_schema()),
            ("pid", number().int().positive().optional()),
            ("startedAt", protocol_instant_schema().optional()),
            ("completedAt", protocol_instant_schema().optional()),
            ("outputPath", string().optional()),
            ("stderrPersistedOutputPath", string().optional()),
            ("stdoutPersistedOutputPath", string().optional()),
            ("outputBytes", bytes()),
            ("outputTruncated", boolean().optional()),
            ("outputTail", string().optional()),
            ("stderrBytes", bytes()),
            ("stderrTail", string().optional()),
            ("stdoutBytes", bytes()),
            ("stdoutTail", string().optional()),
            ("terminalId", non_empty_string().optional()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The kind of a background task.
    pub enum ZCodeBackgroundTaskKind {
        /// A Bash command.
        Bash = "bash",
        /// A subagent.
        Subagent = "subagent",
    }
}

/// The information about a background task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeBackgroundTaskInfo {
    /// The task.
    pub task_id: String,
    /// The tool call that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_kind: Option<ZCodeBackgroundTaskKind>,
    /// Whether it is blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked: Option<bool>,
    /// Why it is blocked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
    /// Whether it can be cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancellable: Option<bool>,
    /// When cancellation was requested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancel_requested_at: Option<ZCodeProtocolInstant>,
    /// The command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The state.
    pub status: ZCodeBackgroundTaskInfoStatus,
    /// The process id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u64>,
    /// When it started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<ZCodeProtocolInstant>,
    /// When it completed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub completed_at: Option<ZCodeProtocolInstant>,
    /// The output file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_path: Option<String>,
    /// The persisted stderr file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_persisted_output_path: Option<String>,
    /// The persisted stdout file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_persisted_output_path: Option<String>,
    /// Output bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_bytes: Option<u64>,
    /// Whether the output was cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_truncated: Option<bool>,
    /// The end of the output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tail: Option<String>,
    /// Stderr bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_bytes: Option<u64>,
    /// The end of stderr.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_tail: Option<String>,
    /// Stdout bytes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_bytes: Option<u64>,
    /// The end of stdout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stdout_tail: Option<String>,
    /// The terminal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terminal_id: Option<String>,
}

/// The schema of the parameters that cancel a background task.
pub fn zcode_session_cancel_background_task_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("taskId", non_empty_string()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_cancel_background_task_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionCancelBackgroundTaskParams {
    /// The session.
    pub session_id: String,
    /// The task.
    pub task_id: String,
}

/// The schema of the result of cancelling a background task.
pub fn zcode_session_cancel_background_task_result_schema() -> Schema {
    cached!(
        object([
            ("cancelled", boolean()),
            ("reason", string().optional()),
            ("snapshot", zcode_background_task_info_schema().optional()),
            ("status", zcode_background_task_info_status_schema()),
            ("taskId", non_empty_string()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_cancel_background_task_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionCancelBackgroundTaskResult {
    /// Whether the task was cancelled.
    pub cancelled: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The task after the request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<ZCodeBackgroundTaskInfo>,
    /// The state.
    pub status: ZCodeBackgroundTaskInfoStatus,
    /// The task.
    pub task_id: String,
}

fn default_true() -> bool {
    true
}

/// The schema of the parameters of a model change.
pub fn zcode_session_set_model_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("model", model_selection_schema()),
            ("expectedRevision", number().int().nonnegative().optional()),
            ("persistAsWorkspaceLastUsed", boolean().default_(true)),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_set_model_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionSetModelParams {
    /// The session.
    pub session_id: String,
    /// The model.
    pub model: ModelSelection,
    /// The expected revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
    /// Whether the model becomes the last used of the workspace (default true).
    #[serde(default = "default_true")]
    pub persist_as_workspace_last_used: bool,
}

/// The schema of the parameters of a reasoning level change.
pub fn zcode_session_set_thought_level_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("thoughtLevel", non_empty_string().optional()),
            ("expectedRevision", number().int().nonnegative().optional()),
            ("persistAsWorkspaceLastUsed", boolean().default_(true)),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_set_thought_level_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionSetThoughtLevelParams {
    /// The session.
    pub session_id: String,
    /// The level; absent clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_level: Option<String>,
    /// The expected revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
    /// Whether the level becomes the last used of the workspace (default true).
    #[serde(default = "default_true")]
    pub persist_as_workspace_last_used: bool,
}

/// The schema of the parameters of a mode change.
pub fn zcode_session_set_mode_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            ("mode", zcode_session_mode_schema()),
            ("expectedRevision", number().int().nonnegative().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_set_mode_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionSetModeParams {
    /// The session.
    pub session_id: String,
    /// The mode.
    pub mode: ZCodeSessionMode,
    /// The expected revision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_revision: Option<u64>,
}

/// The schema of the parameters of a session close.
pub fn zcode_session_close_params_schema() -> Schema {
    cached!(
        object([
            ("sessionId", non_empty_string()),
            (
                "expectedPersistence",
                zcode_session_persistence_schema().optional(),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_session_close_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSessionCloseParams {
    /// The session.
    pub session_id: String,
    /// The persistence the caller expects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_persistence: Option<ZCodeSessionPersistence>,
}

/// The schema of the result of a session close.
pub fn zcode_session_close_result_schema() -> Schema {
    cached!(object([("closed", boolean().optional())]).strict())
}

/// The type inferred from [`zcode_session_close_result_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ZCodeSessionCloseResult {
    /// Whether the session was closed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub closed: Option<bool>,
}

/// The schema of the parameters of a workspace presentation read.
pub fn zcode_workspace_read_presentation_params_schema() -> Schema {
    cached!(object([("workspace", zcode_workspace_ref_schema())]).strict())
}

/// The schema of the presentation of a workspace.
pub fn zcode_workspace_presentation_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("mode", zcode_session_mode_schema()),
            ("slashCommands", array(zcode_slash_command_schema())),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workspace_presentation_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspacePresentation {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The mode.
    pub mode: ZCodeSessionMode,
    /// The slash commands.
    pub slash_commands: Vec<ZCodeSlashCommand>,
}

fn workspace_hook_sha256_digest_schema() -> Schema {
    string().regex(js_regex("^[a-f0-9]{64}$", "u"))
}

/// The schema of the parameters of a workspace hook trust grant.
pub fn zcode_workspace_hook_trust_grant_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("bundleDigest", workspace_hook_sha256_digest_schema()),
            (
                "hookDeclarationDigest",
                workspace_hook_sha256_digest_schema()
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workspace_hook_trust_grant_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceHookTrustGrantParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The SHA-256 of the hook bundle.
    pub bundle_digest: String,
    /// The SHA-256 of the hook declarations.
    pub hook_declaration_digest: String,
}

/// The schema of the reason code of a refused workspace hook trust grant.
pub fn zcode_workspace_hook_trust_grant_reason_code_schema() -> Schema {
    cached!(enum_(ZCodeWorkspaceHookTrustGrantReasonCode::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_workspace_hook_trust_grant_reason_code_schema`].
    pub enum ZCodeWorkspaceHookTrustGrantReasonCode {
        /// The policy blocks workspace hooks.
        BlockedByPolicy = "workspace_hooks_blocked_by_policy",
        /// The hook bundle changed.
        BundleChanged = "workspace_hooks_bundle_changed",
        /// The snapshot does not match.
        SnapshotMismatch = "workspace_hooks_snapshot_mismatch",
        /// The policy requires trust in advance.
        PolicyRequiresPretrust = "workspace_hooks_policy_requires_pretrust",
        /// The trust store is corrupt.
        TrustStoreCorrupt = "workspace_hooks_trust_store_corrupt",
        /// The configuration cannot be read.
        ConfigUnreadable = "workspace_hooks_config_unreadable",
    }
}

/// The schema of the result of a workspace hook trust grant.
pub fn zcode_workspace_hook_trust_grant_result_schema() -> Schema {
    cached!(
        object([
            ("accepted", boolean()),
            (
                "reasonCode",
                zcode_workspace_hook_trust_grant_reason_code_schema().optional(),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workspace_hook_trust_grant_result_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceHookTrustGrantResult {
    /// Whether the grant was accepted.
    pub accepted: bool,
    /// Why it was refused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<ZCodeWorkspaceHookTrustGrantReasonCode>,
}

fn zcode_workspace_model_tool_call_schema() -> Schema {
    cached!(
        object([
            ("id", non_empty_string()),
            ("name", non_empty_string()),
            ("input", unknown()),
        ])
        .strict()
    )
}

/// A tool call of a workspace model message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeWorkspaceModelToolCall {
    /// The call id.
    pub id: String,
    /// The tool.
    pub name: String,
    /// The input (`null` when the key is absent).
    #[serde(default)]
    pub input: Value,
}

fn zcode_workspace_model_message_schema() -> Schema {
    cached!(discriminated_union(
        "role",
        vec![
            object([("role", literal("system")), ("content", string())]).strict(),
            object([("role", literal("user")), ("content", string())]).strict(),
            object([
                ("role", literal("assistant")),
                ("content", string()),
                (
                    "toolCalls",
                    array(zcode_workspace_model_tool_call_schema()).optional(),
                ),
            ])
            .strict(),
            object([
                ("role", literal("tool")),
                ("content", string()),
                ("toolCallId", non_empty_string()),
                ("toolName", non_empty_string()),
                ("isError", boolean().optional()),
            ])
            .strict(),
        ],
    ))
}

/// The type inferred from the message schema of a workspace text generation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "role",
    rename_all = "lowercase",
    rename_all_fields = "camelCase"
)]
pub enum ZCodeWorkspaceModelMessage {
    /// A system message.
    System {
        /// The text.
        content: String,
    },
    /// A user message.
    User {
        /// The text.
        content: String,
    },
    /// An assistant message.
    Assistant {
        /// The text.
        content: String,
        /// The tool calls.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_calls: Option<Vec<ZCodeWorkspaceModelToolCall>>,
    },
    /// A tool result.
    Tool {
        /// The text.
        content: String,
        /// The tool call answered.
        tool_call_id: String,
        /// The tool.
        tool_name: String,
        /// Whether the tool failed.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        is_error: Option<bool>,
    },
}

fn zcode_workspace_model_tool_schema() -> Schema {
    cached!(
        object([
            ("name", non_empty_string()),
            ("description", string().optional()),
            ("inputSchema", record(string(), unknown())),
        ])
        .strict()
    )
}

/// The type inferred from the tool schema of a workspace text generation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceModelTool {
    /// The tool.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The JSON Schema of the input.
    pub input_schema: Map<String, Value>,
}

/// The schema of the parameters of a workspace text generation.
pub fn zcode_workspace_generate_text_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("selection", model_selection_schema()),
            ("prompt", non_empty_string().optional()),
            (
                "messages",
                array(zcode_workspace_model_message_schema())
                    .min(1)
                    .optional(),
            ),
            (
                "tools",
                array(zcode_workspace_model_tool_schema()).optional()
            ),
            ("querySource", non_empty_string()),
            ("maxOutputTokens", number().int().positive().optional()),
            ("operationId", non_empty_string().optional()),
        ])
        .strict()
        .refine(
            |value| value.get("prompt").is_some() || value.get("messages").is_some(),
            "prompt 或 messages 至少需要提供一个",
        )
    )
}

/// The schema of the result of a workspace text generation.
pub fn zcode_workspace_generate_text_result_schema() -> Schema {
    let tokens = || number().nonnegative().optional();
    cached!(
        object([
            ("text", string()),
            ("selection", model_selection_schema()),
            (
                "toolCalls",
                array(zcode_workspace_model_tool_call_schema()).optional(),
            ),
            // Optional for compatibility with older app-servers still running; the new CLI
            // always returns a structured finish reason.
            ("finishReason", string().optional()),
            (
                "usage",
                object([
                    ("inputTokens", tokens()),
                    ("outputTokens", tokens()),
                    ("totalTokens", tokens()),
                    ("cacheReadTokens", tokens()),
                    ("cacheWriteTokens", tokens()),
                    ("reasoningTokens", tokens()),
                    (
                        "serverToolUse",
                        object([
                            ("webSearchRequests", tokens()),
                            ("webFetchRequests", tokens()),
                        ])
                        .strict()
                        .optional(),
                    ),
                ])
                .strict()
                .optional(),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workspace_generate_text_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceGenerateTextParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The model.
    pub selection: ModelSelection,
    /// A single prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// A conversation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<ZCodeWorkspaceModelMessage>>,
    /// The tools offered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<ZCodeWorkspaceModelTool>>,
    /// The query source.
    pub query_source: String,
    /// The output limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u64>,
    /// The operation, for cancellation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
}

/// The server tool use of a workspace text generation.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceServerToolUse {
    /// Web search requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_search_requests: Option<f64>,
    /// Web fetch requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_fetch_requests: Option<f64>,
}

/// The token usage of a workspace text generation.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceGenerateTextUsage {
    /// Input tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_tokens: Option<f64>,
    /// Output tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_tokens: Option<f64>,
    /// Total tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<f64>,
    /// Cache read tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_tokens: Option<f64>,
    /// Cache write tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_tokens: Option<f64>,
    /// Reasoning tokens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_tokens: Option<f64>,
    /// Server tool use.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server_tool_use: Option<ZCodeWorkspaceServerToolUse>,
}

/// The type inferred from [`zcode_workspace_generate_text_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceGenerateTextResult {
    /// The text.
    pub text: String,
    /// The model used.
    pub selection: ModelSelection,
    /// The tool calls.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<Vec<ZCodeWorkspaceModelToolCall>>,
    /// Why generation ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub finish_reason: Option<String>,
    /// The token usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<ZCodeWorkspaceGenerateTextUsage>,
}

/// The schema of the parameters that cancel a workspace text generation.
pub fn zcode_workspace_cancel_generate_text_params_schema() -> Schema {
    cached!(object([("operationId", non_empty_string())]).strict())
}

/// The schema of the result of cancelling a workspace text generation.
pub fn zcode_workspace_cancel_generate_text_result_schema() -> Schema {
    cached!(
        object([
            ("operationId", non_empty_string()),
            ("cancelled", boolean()),
        ])
        .strict()
    )
}

/// The schema of the parameters of a model connectivity test.
pub fn zcode_provider_test_model_connectivity_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("selection", model_selection_schema()),
        ])
        .strict()
    )
}

/// The schema of the result of a model connectivity test.
pub fn zcode_provider_test_model_connectivity_result_schema() -> Schema {
    cached!(object([("success", literal(true))]).strict())
}

/// The type inferred from [`zcode_provider_test_model_connectivity_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeProviderTestModelConnectivityParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The model.
    pub selection: ModelSelection,
}

/// The type inferred from [`zcode_provider_test_model_connectivity_result_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeProviderTestModelConnectivityResult {
    /// Always true.
    pub success: True,
}

/// The schema of the parameters of an account configuration update.
pub fn zcode_provider_update_account_config_params_schema() -> Schema {
    cached!(
        object([
            ("revision", non_empty_string()),
            ("basedOnZCodeBuiltinRevision", non_empty_string()),
            // The fields of a Provider Config are checked by @zcode/provider; the protocol only
            // bounds the transportable envelope.
            ("providers", record(string(), unknown())),
            // Account states travel with the overlay, otherwise the Worker loses the execution
            // gates of the plans that are not current.
            (
                "states",
                record(
                    string(),
                    object([
                        (
                            "availability",
                            enum_(&["available", "pending", "unavailable", "unknown"]),
                        ),
                        ("entitled", boolean()),
                        (
                            "unavailableReason",
                            account_provider_unavailable_reason_schema().optional(),
                        ),
                        ("current", boolean().optional()),
                        ("connectionKey", string().optional()),
                        ("effectiveAt", number().finite().optional()),
                    ])
                    .strict(),
                ),
            ),
        ])
        .strict()
    )
}

/// The schema of the result of an account configuration update.
pub fn zcode_provider_update_account_config_result_schema() -> Schema {
    cached!(
        object([
            // Receiving the account result does not mean the matching Built-in has arrived; the
            // applied version can only be read from the Registry snapshot.
            ("receivedRevision", non_empty_string()),
            ("providerCount", number().int().nonnegative()),
            (
                "status",
                enum_(ZCodeProviderUpdateAccountConfigStatus::VALUES)
            ),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// Whether an account configuration update changed anything.
    pub enum ZCodeProviderUpdateAccountConfigStatus {
        /// Received.
        Received = "received",
        /// Nothing changed.
        Unchanged = "unchanged",
    }
}

/// The type inferred from [`zcode_provider_update_account_config_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeProviderUpdateAccountConfigResult {
    /// The revision received.
    pub received_revision: String,
    /// Providers in the configuration.
    pub provider_count: u64,
    /// Whether anything changed.
    pub status: ZCodeProviderUpdateAccountConfigStatus,
}

/// The Worker rebuilds its in-process Provider Registry from the formal Config Store of its
/// Environment.
pub fn zcode_provider_refresh_registry_params_schema() -> Schema {
    cached!(object([("reason", non_empty_string())]).strict())
}

/// The schema of the result of a registry refresh.
pub fn zcode_provider_refresh_registry_result_schema() -> Schema {
    cached!(object([("refreshed", literal(true))]).strict())
}

/// The type inferred from [`zcode_provider_refresh_registry_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeProviderRefreshRegistryParams {
    /// Why the registry is refreshed.
    pub reason: String,
}

/// The type inferred from [`zcode_provider_refresh_registry_result_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeProviderRefreshRegistryResult {
    /// Always true.
    pub refreshed: True,
}

/// The schema of the interaction preferences.
pub fn zcode_interaction_preferences_schema() -> Schema {
    cached!(object([("askUserQuestionAutoResolutionEnabled", boolean())]).strict())
}

/// The type inferred from [`zcode_interaction_preferences_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeInteractionPreferences {
    /// Whether AskUserQuestion may resolve itself.
    pub ask_user_question_auto_resolution_enabled: bool,
}

/// The schema of the parameters of an interaction preferences update.
pub fn zcode_workspace_update_interaction_preferences_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("preferences", zcode_interaction_preferences_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workspace_update_interaction_preferences_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeWorkspaceUpdateInteractionPreferencesParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The preferences.
    pub preferences: ZCodeInteractionPreferences,
}

/// The schema of the result of an interaction preferences update.
pub fn zcode_workspace_update_interaction_preferences_result_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("askUserQuestionAutoResolutionEnabled", boolean()),
            ("snoozedInteractionCount", number().int().nonnegative()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workspace_update_interaction_preferences_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceUpdateInteractionPreferencesResult {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// Whether AskUserQuestion may resolve itself.
    pub ask_user_question_auto_resolution_enabled: bool,
    /// Interactions snoozed by the change.
    pub snoozed_interaction_count: u64,
}

/// The schema of the model I/O preferences.
pub fn zcode_model_io_preferences_schema() -> Schema {
    cached!(object([("fullRetentionEnabled", boolean())]).strict())
}

/// The type inferred from [`zcode_model_io_preferences_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeModelIoPreferences {
    /// Whether the full model I/O is retained.
    pub full_retention_enabled: bool,
}

/// The schema of the parameters of a model I/O preferences update.
pub fn zcode_workspace_update_model_io_preferences_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("preferences", zcode_model_io_preferences_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workspace_update_model_io_preferences_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeWorkspaceUpdateModelIoPreferencesParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The preferences.
    pub preferences: ZCodeModelIoPreferences,
}

/// The schema of the result of a model I/O preferences update.
pub fn zcode_workspace_update_model_io_preferences_result_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("fullRetentionEnabled", boolean()),
            ("updatedSessionCount", number().int().nonnegative()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workspace_update_model_io_preferences_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkspaceUpdateModelIoPreferencesResult {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// Whether the full model I/O is retained.
    pub full_retention_enabled: bool,
    /// Sessions updated.
    pub updated_session_count: u64,
}

/// The schema of the parameters of an Off-Peak tool policy update.
pub fn zcode_workspace_update_off_peak_tool_policy_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("enabled", boolean()),
        ])
        .strict()
    )
}

/// A workspace with an enabled flag: the parameters and results of the policy updates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeWorkspacePolicyToggle {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// Whether the policy is on.
    pub enabled: bool,
}

/// The type inferred from [`zcode_workspace_update_off_peak_tool_policy_params_schema`].
pub type ZCodeWorkspaceUpdateOffPeakToolPolicyParams = ZCodeWorkspacePolicyToggle;

/// The schema of the result of an Off-Peak tool policy update.
pub fn zcode_workspace_update_off_peak_tool_policy_result_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("enabled", boolean()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workspace_update_off_peak_tool_policy_result_schema`].
pub type ZCodeWorkspaceUpdateOffPeakToolPolicyResult = ZCodeWorkspacePolicyToggle;

// The gray release gate of dynamic workflows: a workspace-level fact, with the same host to CLI
// sync pattern as Off-Peak; an older CLI answers method-not-found and the host degrades by
// ignoring it.
/// The schema of the parameters of a dynamic workflow policy update.
pub fn zcode_workspace_update_dynamic_workflow_policy_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("enabled", boolean()),
            // launch.md "On demand: activation": the mode travels with the boolean; when
            // absent the CLI follows the boolean (alwaysOn).
            ("mode", zcode_dynamic_workflow_mode_schema().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workspace_update_dynamic_workflow_policy_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeWorkspaceUpdateDynamicWorkflowPolicyParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// Whether dynamic workflows are on.
    pub enabled: bool,
    /// The gray release mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<DynamicWorkflowMode>,
}

/// The schema of the result of a dynamic workflow policy update.
pub fn zcode_workspace_update_dynamic_workflow_policy_result_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("enabled", boolean()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workspace_update_dynamic_workflow_policy_result_schema`].
pub type ZCodeWorkspaceUpdateDynamicWorkflowPolicyResult = ZCodeWorkspacePolicyToggle;

/// The schema of the parameters of a permission request.
pub fn zcode_permission_request_params_schema() -> Schema {
    cached!(
        object([
            ("requestId", non_empty_string()),
            ("sessionId", non_empty_string()),
            ("turnId", non_empty_string().optional()),
            ("toolCallId", non_empty_string()),
            ("toolName", non_empty_string()),
            ("reason", string()),
            ("riskLevel", enum_(ZCodePermissionRiskLevel::VALUES)),
            ("input", unknown()),
            (
                "origin",
                zcode_interaction_request_origin_schema().optional()
            ),
            ("options", array(zcode_permission_option_schema()).min(1)),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_permission_request_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePermissionRequestParams {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The tool call.
    pub tool_call_id: String,
    /// The tool.
    pub tool_name: String,
    /// Why permission is needed.
    pub reason: String,
    /// The risk.
    pub risk_level: ZCodePermissionRiskLevel,
    /// The tool input (`null` when the key is absent).
    #[serde(default)]
    pub input: Value,
    /// Where the request comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ZCodeInteractionRequestOrigin>,
    /// The options.
    pub options: Vec<ZCodePermissionOption>,
}

/// The Agent asks the app to list the browser backends that are reachable from the current
/// workspace/session and have completed their handshake.
pub fn zcode_browser_list_params_schema() -> Schema {
    cached!(
        object([
            ("requestId", non_empty_string()),
            ("sessionId", non_empty_string()),
            ("turnId", non_empty_string().optional()),
            ("workspaceKey", non_empty_string()),
            ("workspacePath", non_empty_string()),
            ("workspaceIdentity", non_empty_string().optional()),
            ("remoteSessionId", non_empty_string().optional()),
            ("clientMode", browser_client_mode_schema()),
            ("sessionContext", browser_session_context_kind_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_browser_list_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeBrowserListParams {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The workspace key.
    pub workspace_key: String,
    /// The workspace path.
    pub workspace_path: String,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The client mode.
    pub client_mode: BrowserClientMode,
    /// The session context.
    pub session_context: BrowserSessionContextKind,
}

/// The schema of the result of a browser backend list.
pub fn zcode_browser_list_result_schema() -> Schema {
    browser_backend_list_result_schema()
}

/// The type inferred from [`zcode_browser_list_result_schema`].
pub type ZCodeBrowserListResult = BrowserBackendListResult;

/// The Agent sends one browser-use command to the app to run.
pub fn zcode_browser_execute_params_schema() -> Schema {
    cached!(
        object([
            ("requestId", non_empty_string()),
            ("sessionId", non_empty_string()),
            ("turnId", non_empty_string().optional()),
            ("browserId", non_empty_string().optional()),
            ("browserGeneration", number().int().nonnegative().optional()),
            ("workspaceKey", non_empty_string().optional()),
            ("workspacePath", non_empty_string().optional()),
            ("workspaceIdentity", non_empty_string().optional()),
            ("remoteSessionId", non_empty_string().optional()),
            ("clientMode", browser_client_mode_schema().optional()),
            (
                "sessionContext",
                browser_session_context_kind_schema().optional(),
            ),
            ("command", browser_command_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_browser_execute_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeBrowserExecuteParams {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_id: Option<String>,
    /// The generation of the browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_generation: Option<u64>,
    /// The workspace key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_key: Option<String>,
    /// The workspace path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    /// The workspace identity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_identity: Option<String>,
    /// The remote session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote_session_id: Option<String>,
    /// The client mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_mode: Option<BrowserClientMode>,
    /// The session context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_context: Option<BrowserSessionContextKind>,
    /// The command.
    pub command: BrowserCommand,
}

// The browser command result is the same-source protocol result of app and agent; its
// duplicate_request_id rejects correlation key conflicts at the boundary that really keeps the
// pending/running life cycle, instead of relying on the probability of upstream UUIDs.
/// The schema of the result of a browser command.
pub fn zcode_browser_execute_result_schema() -> Schema {
    browser_command_result_schema()
}

/// The type inferred from [`zcode_browser_execute_result_schema`].
pub type ZCodeBrowserExecuteResult = BrowserCommandResult;

/// The schema of one option of a user input question.
pub fn zcode_user_input_option_schema() -> Schema {
    cached!(
        object([
            ("value", non_empty_string()),
            ("label", non_empty_string()),
            ("description", string().optional()),
            ("preview", string().optional()),
        ])
        .strict()
    )
}

/// One option of a user input question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeUserInputOption {
    /// The value.
    pub value: String,
    /// The label.
    pub label: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// A preview.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

/// The schema of a user input question.
pub fn zcode_user_input_question_schema() -> Schema {
    cached!(
        object([
            ("question", non_empty_string()),
            ("header", non_empty_string()),
            ("options", array(zcode_user_input_option_schema()).min(1)),
            ("multiSelect", boolean().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_user_input_question_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeUserInputQuestion {
    /// The question.
    pub question: String,
    /// The short header.
    pub header: String,
    /// The options.
    pub options: Vec<ZCodeUserInputOption>,
    /// Whether several options may be chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multi_select: Option<bool>,
}

/// The schema of the parameters of a user input request.
pub fn zcode_user_input_request_params_schema() -> Schema {
    cached!(
        object([
            ("requestId", non_empty_string()),
            ("sessionId", non_empty_string()),
            ("turnId", non_empty_string().optional()),
            ("toolCallId", non_empty_string().optional()),
            ("toolName", non_empty_string().optional()),
            ("prompt", string().optional()),
            (
                "questions",
                array(zcode_user_input_question_schema()).min(1).optional(),
            ),
            ("input", unknown().optional()),
            (
                "origin",
                zcode_interaction_request_origin_schema().optional()
            ),
            ("schema", unknown().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_user_input_request_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeUserInputRequestParams {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The tool call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The tool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    /// The prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// The questions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<ZCodeUserInputQuestion>>,
    /// The tool input.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub input: zc_json::Maybe<Value>,
    /// Where the request comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ZCodeInteractionRequestOrigin>,
    /// The JSON Schema of the answer.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub schema: zc_json::Maybe<Value>,
}

/// The schema of the response to a user input request.
pub fn zcode_user_input_response_schema() -> Schema {
    cached!(
        object([
            ("action", enum_(ZCodeUserInputAction::VALUES)),
            ("content", json_object_schema().optional()),
            ("reason", string().optional()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The answer to a user input request.
    pub enum ZCodeUserInputAction {
        /// Accepted.
        Accept = "accept",
        /// Declined.
        Decline = "decline",
        /// Cancelled.
        Cancel = "cancel",
    }
}

/// The type inferred from [`zcode_user_input_response_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeUserInputResponse {
    /// The answer.
    pub action: ZCodeUserInputAction,
    /// The content.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content: Option<Map<String, Value>>,
    /// Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The schema of the reason of a provider runtime headers request.
pub fn zcode_provider_runtime_headers_request_reason_schema() -> Schema {
    cached!(enum_(
        &REQUEST_VERIFICATION_REASONS.map(RequestVerificationReason::as_str)
    ))
}

fn sha256_hex_schema() -> Schema {
    string().regex(js_regex("^[a-f0-9]{64}$", ""))
}

/// The schema of the parameters of a provider runtime headers request.
pub fn zcode_provider_runtime_headers_request_params_schema() -> Schema {
    cached!(
        object([
            ("requestId", non_empty_string()),
            ("sessionId", non_empty_string()),
            ("turnId", non_empty_string().optional()),
            ("workspace", zcode_workspace_ref_schema()),
            ("modelSelection", model_selection_schema()),
            ("providerId", non_empty_string()),
            (
                "accountAccess",
                zcode_provider_account_access_schema().optional(),
            ),
            ("expectedAccountScope", sha256_hex_schema().optional()),
            (
                "rejectedProjectTokenFingerprint",
                sha256_hex_schema().optional(),
            ),
            (
                "reason",
                zcode_provider_runtime_headers_request_reason_schema(),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_provider_runtime_headers_request_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeProviderRuntimeHeadersRequestParams {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
    /// The turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The model.
    pub model_selection: ModelSelection,
    /// The provider.
    pub provider_id: String,
    /// The account access category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_access: Option<ZCodeProviderAccountAccess>,
    /// The account scope the caller expects.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_account_scope: Option<String>,
    /// The fingerprint of a project token that was rejected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rejected_project_token_fingerprint: Option<String>,
    /// Why the headers are needed.
    pub reason: RequestVerificationReason,
}

/// A cancellation applies only to this one credential refresh of the same workspace/session.
pub fn zcode_provider_runtime_headers_cancelled_schema() -> Schema {
    cached!(
        object([
            ("requestId", non_empty_string()),
            ("sessionId", non_empty_string()),
            ("workspace", zcode_workspace_ref_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_provider_runtime_headers_cancelled_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeProviderRuntimeHeadersCancelled {
    /// The request.
    pub request_id: String,
    /// The session.
    pub session_id: String,
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
}

/// A `false` that is only ever present as `false` (`z.literal(false)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct False;

impl Serialize for False {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(false)
    }
}

impl<'de> Deserialize<'de> for False {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        if bool::deserialize(deserializer)? {
            Err(serde::de::Error::custom("expected the literal false"))
        } else {
            Ok(False)
        }
    }
}

/// The schema of the response to a provider runtime headers request.
pub fn zcode_provider_runtime_headers_response_schema() -> Schema {
    cached!(discriminated_union(
        "headersApplied",
        vec![
            object([
                ("headersApplied", literal(true)),
                // Merged reconnect: a success must carry the authentication material of the
                // current request and not rely on the old Registry having been written.
                (
                    "requestAuth",
                    object([
                        ("apiKey", non_empty_string().optional()),
                        ("apiKeyId", string().trim().min(1).optional()),
                        ("accountScope", sha256_hex_schema().optional()),
                        (
                            "headers",
                            record(non_empty_string(), non_empty_string()).optional(),
                        ),
                    ])
                    .strict(),
                ),
                ("errorMessage", non_empty_string().optional()),
            ])
            .strict(),
            object([
                ("headersApplied", literal(false)),
                ("errorMessage", non_empty_string().optional()),
            ])
            .strict(),
        ],
    ))
}

fn record_lengths(record: &WireRecord<String>) -> NamedLengths<'_> {
    let entries = record.0.iter();
    NamedLengths(
        entries
            .map(|(name, value)| (name.as_str(), Length(value.len())))
            .collect(),
    )
}

/// The authentication material of the current request. Its debug text says of the API key only
/// whether it is there, and names the values of the headers by their lengths.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeProviderRequestAuth {
    /// The API key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
    /// The id of the API key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_id: Option<String>,
    /// The account scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_scope: Option<String>,
    /// Extra headers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<WireRecord<String>>,
}

impl fmt::Debug for ZCodeProviderRequestAuth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZCodeProviderRequestAuth")
            .field("api_key", &presence(&self.api_key))
            .field("api_key_id", &self.api_key_id)
            .field("account_scope", &self.account_scope)
            .field("headers", &self.headers.as_ref().map(record_lengths))
            .finish()
    }
}

/// The applied branch of a provider runtime headers response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeProviderRuntimeHeadersApplied {
    /// Always true.
    pub headers_applied: True,
    /// The authentication material.
    pub request_auth: ZCodeProviderRequestAuth,
    /// A message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

/// The refused branch of a provider runtime headers response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeProviderRuntimeHeadersNotApplied {
    /// Always false.
    pub headers_applied: False,
    /// Why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

/// The type inferred from [`zcode_provider_runtime_headers_response_schema`] (discriminated by
/// the boolean `headersApplied`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeProviderRuntimeHeadersResponse {
    /// The headers were applied.
    Applied(ZCodeProviderRuntimeHeadersApplied),
    /// The headers were not applied.
    NotApplied(ZCodeProviderRuntimeHeadersNotApplied),
}

// Official Server MCP authentication: the Agent process is not the authority of the user
// identity. It reports (pluginId, mcpKey, targetOrigin) to the host, which resolves the
// current Coding Plan credential and returns the identity headers of this request. The request
// side carries no secret. The same class as interaction/requestProviderRuntimeHeaders: started
// by the Agent, answered by the host automatically, no UI.
/// The schema of the parameters of an official MCP authentication headers request.
pub fn zcode_official_mcp_auth_headers_request_params_schema() -> Schema {
    cached!(
        object([
            ("requestId", non_empty_string()),
            ("workspace", zcode_workspace_ref_schema()),
            ("pluginId", non_empty_string()),
            ("mcpKey", non_empty_string()),
            ("targetOrigin", non_empty_string()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_official_mcp_auth_headers_request_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeOfficialMcpAuthHeadersRequestParams {
    /// The request.
    pub request_id: String,
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The plugin.
    pub plugin_id: String,
    /// The MCP key.
    pub mcp_key: String,
    /// The origin the headers are for.
    pub target_origin: String,
}

/// The failure reasons must be enumerable so callers never branch on text; the response
/// therefore has no errorMessage.
///
/// `official_mcp_origin_untrusted` is the refusal of the second check on the host side:
/// `targetOrigin` is not the current ZCode API origin. Only the origin decides; `pluginId` /
/// `mcpKey` serve log attribution only. Keeping it apart from "not signed in / no credential"
/// tells "refused" from "no identity" when investigating.
pub fn zcode_official_mcp_auth_failure_reason_schema() -> Schema {
    cached!(enum_(
        &OFFICIAL_MCP_AUTH_PORT_FAILURE_REASONS.map(OfficialMcpAuthPortFailureReason::as_str)
    ))
}

/// The schema of the response to an official MCP authentication headers request.
pub fn zcode_official_mcp_auth_headers_response_schema() -> Schema {
    cached!(discriminated_union(
        "ok",
        vec![
            object([
                ("ok", literal(true)),
                ("headers", record(string(), string())),
            ])
            .strict(),
            object([
                ("ok", literal(false)),
                ("reason", zcode_official_mcp_auth_failure_reason_schema()),
            ])
            .strict(),
        ],
    ))
}

/// The success branch of an official MCP authentication headers response. Its debug text names the
/// values of the headers by their lengths.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeOfficialMcpAuthHeadersGranted {
    /// Always true.
    pub ok: True,
    /// The identity headers.
    pub headers: WireRecord<String>,
}

impl fmt::Debug for ZCodeOfficialMcpAuthHeadersGranted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZCodeOfficialMcpAuthHeadersGranted")
            .field("ok", &self.ok)
            .field("headers", &record_lengths(&self.headers))
            .finish()
    }
}

/// The failure branch of an official MCP authentication headers response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeOfficialMcpAuthHeadersRefused {
    /// Always false.
    pub ok: False,
    /// Why.
    pub reason: OfficialMcpAuthPortFailureReason,
}

/// The type inferred from [`zcode_official_mcp_auth_headers_response_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeOfficialMcpAuthHeadersResponse {
    /// The headers.
    Granted(ZCodeOfficialMcpAuthHeadersGranted),
    /// The refusal.
    Refused(ZCodeOfficialMcpAuthHeadersRefused),
}

// Plugin management (list + enable/disable): mirrors PluginMetadata of @zcode/contracts and
// keeps only the serialisable fields the UI needs.
/// The schema of a plugin option value.
pub fn zcode_plugin_option_value_schema() -> Schema {
    cached!(union(vec![string(), number(), boolean()]))
}

/// The type inferred from [`zcode_plugin_option_value_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodePluginOptionValue {
    /// A string.
    String(String),
    /// A number.
    Number(f64),
    /// A boolean.
    Bool(bool),
}

/// The schema of a plugin configuration scope.
pub fn zcode_plugin_scope_schema() -> Schema {
    cached!(enum_(ZCodePluginScope::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_plugin_scope_schema`].
    pub enum ZCodePluginScope {
        /// The user configuration.
        User = "user",
        /// The workspace configuration.
        Workspace = "workspace",
    }
}

/// The schema of the detail of a plugin hook.
pub fn zcode_plugin_hook_detail_schema() -> Schema {
    cached!(
        object([
            ("event", non_empty_string()),
            ("matcher", string().optional()),
            ("type", enum_(ZCodePluginHookType::VALUES)),
            ("command", non_empty_string()),
            ("args", array(string()).optional()),
            ("async", boolean().optional()),
            ("shell", union(vec![literal(true), string()]).optional()),
            ("timeout", number().positive().optional()),
            ("timeoutMs", number().int().positive().optional()),
            ("statusMessage", string().optional()),
            ("sourcePath", string()),
            ("runnable", boolean()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// How a plugin hook runs.
    pub enum ZCodePluginHookType {
        /// A shell command.
        Command = "command",
        /// A process.
        Process = "process",
    }
}

/// The shell of a plugin hook: `true` for the default shell, or a shell name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodePluginHookShell {
    /// The default shell.
    Default(True),
    /// A named shell.
    Named(String),
}

impl fmt::Debug for ZCodePluginHookDetail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ZCodePluginHookDetail")
            .field("event", &self.event)
            .field("matcher", &self.matcher)
            .field("type_", &self.type_)
            .field("command", &Length(self.command.len()))
            .field("args", &self.args.as_deref().map(ArgumentLengths))
            .field("async_", &self.async_)
            .field("shell", &self.shell)
            .field("timeout", &self.timeout)
            .field("timeout_ms", &self.timeout_ms)
            .field("status_message", &self.status_message)
            .field("source_path", &self.source_path)
            .field("runnable", &self.runnable)
            .finish()
    }
}

/// The detail of a plugin hook. Its debug text names the command and the arguments by their
/// lengths.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginHookDetail {
    /// The hook event.
    pub event: String,
    /// The matcher.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    /// How it runs.
    #[serde(rename = "type")]
    pub type_: ZCodePluginHookType,
    /// The command.
    pub command: String,
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    /// Whether it runs asynchronously.
    #[serde(rename = "async", default, skip_serializing_if = "Option::is_none")]
    pub async_: Option<bool>,
    /// The shell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shell: Option<ZCodePluginHookShell>,
    /// The timeout in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<f64>,
    /// The timeout in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// The status message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_message: Option<String>,
    /// The file that declares it.
    pub source_path: String,
    /// Whether it can run.
    pub runnable: bool,
}

/// The schema of a user configuration option of a plugin.
pub fn zcode_plugin_user_config_option_schema() -> Schema {
    cached!(
        object([
            ("default", zcode_plugin_option_value_schema().optional()),
            ("description", string().optional()),
            ("required", boolean().optional()),
            ("sensitive", boolean().optional()),
            ("title", string().optional()),
            (
                "type",
                enum_(ZCodePluginUserConfigOptionType::VALUES).optional()
            ),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The type of a plugin configuration option.
    pub enum ZCodePluginUserConfigOptionType {
        /// A string.
        String = "string",
        /// A number.
        Number = "number",
        /// A boolean.
        Boolean = "boolean",
        /// A directory.
        Directory = "directory",
        /// A file.
        File = "file",
    }
}

/// The type inferred from [`zcode_plugin_user_config_option_schema`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ZCodePluginUserConfigOption {
    /// The default value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<ZCodePluginOptionValue>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether a value is required.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    /// Whether the value is a secret.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitive: Option<bool>,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The type.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_: Option<ZCodePluginUserConfigOptionType>,
}

// The component kinds keep the group order shared by the detail dialog and the marketplace
// detail: agent / command / skill / hook / mcp. These three schemas must come before
// zcodePluginInfoSchema, whose (.strict()) components field refers to them.
/// The schema of a plugin component kind.
pub fn zcode_plugin_component_kind_schema() -> Schema {
    cached!(enum_(ZCodePluginComponentKind::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_plugin_component_kind_schema`].
    pub enum ZCodePluginComponentKind {
        /// Agents.
        Agent = "agent",
        /// Commands.
        Command = "command",
        /// Skills.
        Skill = "skill",
        /// Hooks.
        Hook = "hook",
        /// MCP servers.
        Mcp = "mcp",
    }
}

/// The schema of one plugin component.
pub fn zcode_plugin_component_item_schema() -> Schema {
    cached!(
        object([
            ("name", non_empty_string()),
            // The description comes from the frontmatter of the component (SKILL.md / command /
            // agent) or the manifest; left out when missing, never invented.
            ("description", string().optional()),
        ])
        .strict()
    )
}

/// One plugin component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodePluginComponentItem {
    /// The name.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// The schema of a group of plugin components.
pub fn zcode_plugin_component_group_schema() -> Schema {
    cached!(
        object([
            ("kind", zcode_plugin_component_kind_schema()),
            ("items", array(zcode_plugin_component_item_schema())),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_plugin_component_group_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodePluginComponentGroup {
    /// The kind.
    pub kind: ZCodePluginComponentKind,
    /// The components.
    pub items: Vec<ZCodePluginComponentItem>,
}

/// The schema of a UI surface of a plugin.
pub fn zcode_plugin_ui_surface_schema() -> Schema {
    cached!(
        object([
            ("pluginId", non_empty_string()),
            ("pluginName", non_empty_string()),
            ("id", non_empty_string().max(128)),
            (
                "title",
                union(vec![non_empty_string(), record(string(), string())]),
            ),
            ("icon", string().optional()),
            // The namespaced server name at run time (plugin:<name>:<server>), usable directly
            // with mcp/uiReadResource.
            ("server", non_empty_string()),
            ("resourceUri", non_empty_string().max(2048)),
            ("availability", literal("session")),
        ])
        .strict()
    )
}

/// A title: one string or localised strings by locale.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeLocalizedTitle {
    /// One title.
    Text(String),
    /// Titles by locale.
    Localized(WireRecord<String>),
}

crate::wire_string_enum! {
    /// The availability of a plugin UI surface (always `session`).
    pub enum ZCodePluginUiSurfaceAvailability {
        /// Within a session.
        Session = "session",
    }
}

/// The type inferred from [`zcode_plugin_ui_surface_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginUiSurface {
    /// The plugin.
    pub plugin_id: String,
    /// The plugin name.
    pub plugin_name: String,
    /// The surface id.
    pub id: String,
    /// The title.
    pub title: ZCodeLocalizedTitle,
    /// The icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The namespaced MCP server.
    pub server: String,
    /// The `ui://` resource.
    pub resource_uri: String,
    /// Always `session`.
    pub availability: ZCodePluginUiSurfaceAvailability,
}

/// The schema of the information about a plugin.
pub fn zcode_plugin_info_schema() -> Schema {
    cached!(
        object([
            ("id", non_empty_string()),
            ("name", non_empty_string()),
            ("description", string().optional()),
            ("version", string().optional()),
            ("enabled", boolean()),
            ("source", non_empty_string()),
            ("marketplace", non_empty_string()),
            // The author/homepage fallback fields of the manifest (plugin.json); the info area of
            // the detail page falls back to them when the store listing lacks them.
            ("author", string().optional()),
            ("authorUrl", string().optional()),
            ("homepage", string().optional()),
            ("skillCount", number().int().nonnegative().optional()),
            ("skillRootCount", number().int().nonnegative()),
            ("commandRootCount", number().int().nonnegative()),
            // The authoritative component list (names + optional descriptions), enumerated by the
            // CLI from the plugin root, independent of the enabled state. Shown directly by the
            // detail UI, replacing the fragile "counts from the protocol, names joined by the UI"
            // scheme. Optional for older payloads.
            (
                "components",
                array(zcode_plugin_component_group_schema()).optional(),
            ),
            (
                "uiSurfaces",
                array(zcode_plugin_ui_surface_schema()).optional()
            ),
            ("declaredMcpServerNames", array(string()).optional()),
            ("hostMcpServerNames", array(string()).optional()),
            ("mcpServerNames", array(string())),
            (
                "hookDetails",
                array(zcode_plugin_hook_detail_schema()).optional()
            ),
            ("rootPath", string()),
            (
                "userConfig",
                record(string(), zcode_plugin_user_config_option_schema()).optional(),
            ),
            (
                "configuredOptions",
                record(string(), zcode_plugin_option_value_schema()).optional(),
            ),
            // Absent means the package is usable; missing keeps configuration rows that are
            // declared but not yet materialised on the target Host.
            ("packageStatus", literal("missing").optional()),
            ("rootSource", zcode_plugin_scope_schema().optional()),
            ("enabledSource", zcode_plugin_scope_schema().optional()),
            (
                "optionSources",
                record(string(), zcode_plugin_scope_schema()).optional(),
            ),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The package state of a plugin (only `missing` is ever written).
    pub enum ZCodePluginPackageStatus {
        /// The package is not materialised.
        Missing = "missing",
    }
}

/// The type inferred from [`zcode_plugin_info_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginInfo {
    /// The plugin id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Whether it is enabled.
    pub enabled: bool,
    /// The source.
    pub source: String,
    /// The marketplace.
    pub marketplace: String,
    /// The author.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// The author URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_url: Option<String>,
    /// The homepage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    /// Skills.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_count: Option<u64>,
    /// Skill roots.
    pub skill_root_count: u64,
    /// Command roots.
    pub command_root_count: u64,
    /// The components.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub components: Option<Vec<ZCodePluginComponentGroup>>,
    /// The UI surfaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui_surfaces: Option<Vec<ZCodePluginUiSurface>>,
    /// The MCP servers the manifest declares.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub declared_mcp_server_names: Option<Vec<String>>,
    /// The MCP servers run by the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_mcp_server_names: Option<Vec<String>>,
    /// The MCP servers.
    pub mcp_server_names: Vec<String>,
    /// The hooks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_details: Option<Vec<ZCodePluginHookDetail>>,
    /// The plugin root.
    pub root_path: String,
    /// The user configuration options.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_config: Option<WireRecord<ZCodePluginUserConfigOption>>,
    /// The configured option values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configured_options: Option<WireRecord<ZCodePluginOptionValue>>,
    /// `missing` when the package is not materialised.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package_status: Option<ZCodePluginPackageStatus>,
    /// Where the root comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_source: Option<ZCodePluginScope>,
    /// Where the enabled state comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled_source: Option<ZCodePluginScope>,
    /// Where every option value comes from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option_sources: Option<WireRecord<ZCodePluginScope>>,
}

/// The schema of a plugin diagnostic.
pub fn zcode_plugin_diagnostic_schema() -> Schema {
    cached!(
        object([
            ("code", string()),
            ("message", string()),
            (
                "severity",
                enum_(ZCodePluginDiagnosticSeverity::VALUES).optional()
            ),
            ("pluginId", string().optional()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The severity of a plugin diagnostic.
    pub enum ZCodePluginDiagnosticSeverity {
        /// A warning.
        Warning = "warning",
        /// An error.
        Error = "error",
    }
}

/// The type inferred from [`zcode_plugin_diagnostic_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginDiagnostic {
    /// The code.
    pub code: String,
    /// The message.
    pub message: String,
    /// The severity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<ZCodePluginDiagnosticSeverity>,
    /// The plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_id: Option<String>,
}

/// The schema of the parameters of the plugin list.
pub fn zcode_plugins_list_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("configScope", zcode_plugin_scope_schema().optional()),
        ])
        .strict()
    )
}

/// The schema of the plugin list.
pub fn zcode_plugins_list_result_schema() -> Schema {
    cached!(
        object([
            ("plugins", array(zcode_plugin_info_schema())),
            ("diagnostics", array(zcode_plugin_diagnostic_schema())),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_plugins_list_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodePluginsListResult {
    /// The plugins.
    pub plugins: Vec<ZCodePluginInfo>,
    /// The diagnostics.
    pub diagnostics: Vec<ZCodePluginDiagnostic>,
}

// Plugin UI panel entries: a read-only workspace-level projection of the valid `ui.surfaces[]`
// entries of the enabled plugin manifests; the host fetches again after plugins are enabled or
// disabled.
/// The schema of the parameters of the plugin UI surface list.
pub fn zcode_plugins_list_ui_surfaces_params_schema() -> Schema {
    cached!(object([("workspace", zcode_workspace_ref_schema())]).strict())
}

/// The type inferred from [`zcode_plugins_list_ui_surfaces_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodePluginsListUiSurfacesParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
}

/// The schema of the plugin UI surface list.
pub fn zcode_plugins_list_ui_surfaces_result_schema() -> Schema {
    cached!(object([("surfaces", array(zcode_plugin_ui_surface_schema()))]).strict())
}

/// The type inferred from [`zcode_plugins_list_ui_surfaces_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodePluginsListUiSurfacesResult {
    /// The surfaces.
    pub surfaces: Vec<ZCodePluginUiSurface>,
}

// The plugin reference catalog of conversations (docs/plugin-reference-mention.md): a
// session-scoped read-only projection. With sessionId: the identity catalog frozen when that
// Session was created; without: the current catalog of the workspace (the picker of a new
// draft). Identity and capability fields stay identifiers-only, without rootPath/configuration;
// the optional icon/displayName(I18n)/description(I18n) are only for UI display and picker
// search and take no part in identity, permissions or runtime reminders.
/// The schema of one entry of the plugin reference catalog.
pub fn zcode_plugin_reference_catalog_entry_schema() -> Schema {
    cached!(
        object([
            // Only returned by referenceCatalogWithCategory; the old entry keeps its structure.
            ("category", non_empty_string().optional()),
            ("pluginId", non_empty_string()),
            ("name", non_empty_string()),
            ("marketplace", non_empty_string()),
            ("icon", string().optional()),
            // The display-only localised display name of the store listing (following the icon
            // precedent): lets the picker search and show the Chinese display name; the locale
            // resolution reuses the plugin-display-name helper of shared.
            ("displayName", string().optional()),
            ("displayNameI18n", record(string(), string()).optional()),
            // Only for the picker; never part of the capability identity or the model-only
            // reminder.
            ("description", string().optional()),
            ("descriptionI18n", record(string(), string()).optional()),
            ("enabled", boolean()),
            // Non-empty = a V1 fail-closed conflict of sharing the manifest name with other
            // enabled Plugins: the picker disables the entry and shows why, and runtime
            // resolution skips it as ambiguous.
            ("conflictingPluginIds", array(non_empty_string())),
            ("skillQualifiedNames", array(non_empty_string())),
            ("mcpServerNames", array(non_empty_string())),
            // Older Hosts that do not project the field read as an empty array; only new Agents
            // use it for the live intersection of reminders.
            (
                "subagentNames",
                array(non_empty_string()).default_(Value::Array(Vec::new())),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_plugin_reference_catalog_entry_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginReferenceCatalogEntry {
    /// The category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// The plugin.
    pub plugin_id: String,
    /// The name.
    pub name: String,
    /// The marketplace.
    pub marketplace: String,
    /// The icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// The display names by locale.
    #[serde(
        rename = "displayNameI18n",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub display_name_i18n: Option<WireRecord<String>>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The descriptions by locale.
    #[serde(
        rename = "descriptionI18n",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub description_i18n: Option<WireRecord<String>>,
    /// Whether the plugin is enabled.
    pub enabled: bool,
    /// The plugins whose manifest name conflicts with this one.
    pub conflicting_plugin_ids: Vec<String>,
    /// The qualified names of its skills.
    pub skill_qualified_names: Vec<String>,
    /// Its MCP servers.
    pub mcp_server_names: Vec<String>,
    /// Its subagents (default empty).
    #[serde(default)]
    pub subagent_names: Vec<String>,
}

/// The schema of the parameters of the plugin reference catalog.
pub fn zcode_plugins_reference_catalog_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            // The picker of an existing Session must pass sessionId to get the catalog the
            // session owns; an unknown session fails closed as a protocol error, never a silent
            // fall back to the workspace authority.
            ("sessionId", non_empty_string().optional()),
        ])
        .strict()
    )
}

/// The parameters of a reference catalog read: a workspace and an optional session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeReferenceCatalogParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The session whose frozen catalog is read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// The type inferred from [`zcode_plugins_reference_catalog_params_schema`].
pub type ZCodePluginsReferenceCatalogParams = ZCodeReferenceCatalogParams;

crate::wire_string_enum! {
    /// Whose catalog was read.
    pub enum ZCodeReferenceCatalogAuthority {
        /// The catalog frozen by the session.
        Session = "session",
        /// The current catalog of the workspace.
        Workspace = "workspace",
    }
}

/// The schema of the plugin reference catalog.
pub fn zcode_plugins_reference_catalog_result_schema() -> Schema {
    cached!(
        object([
            ("authority", enum_(ZCodeReferenceCatalogAuthority::VALUES)),
            (
                "plugins",
                array(zcode_plugin_reference_catalog_entry_schema()),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_plugins_reference_catalog_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodePluginsReferenceCatalogResult {
    /// Whose catalog was read.
    pub authority: ZCodeReferenceCatalogAuthority,
    /// The plugins.
    pub plugins: Vec<ZCodePluginReferenceCatalogEntry>,
}

// The skill reference catalog of conversations: a new draft reads the current directory of the
// workspace; an existing Session reads the discovery result frozen when the AgentRuntime first
// initialised its context. The protocol carries only the read-only reference projection of the
// Composer; it does not replace the skill management of Settings and persists no runtime
// snapshot.
/// The schema of one entry of the skill reference catalog.
pub fn zcode_skill_reference_catalog_entry_schema() -> Schema {
    cached!(
        object([
            ("id", non_empty_string()),
            ("name", non_empty_string()),
            ("description", string()),
            ("path", non_empty_string()),
            ("scope", enum_(ZCodeSkillReferenceScope::VALUES)),
            ("enabled", literal(true)),
            ("pluginName", non_empty_string().optional()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// Where a referenced skill lives.
    pub enum ZCodeSkillReferenceScope {
        /// The workspace.
        Workspace = "workspace",
        /// The user.
        User = "user",
        /// A plugin.
        Plugin = "plugin",
    }
}

/// The type inferred from [`zcode_skill_reference_catalog_entry_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSkillReferenceCatalogEntry {
    /// The skill id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The description.
    pub description: String,
    /// The path.
    pub path: String,
    /// Where it lives.
    pub scope: ZCodeSkillReferenceScope,
    /// Always true.
    pub enabled: True,
    /// The plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_name: Option<String>,
}

/// The schema of the parameters of the skill reference catalog.
pub fn zcode_skills_reference_catalog_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            // With sessionId the resident Session of this process must match; an unknown
            // Session fails closed, never falling back to the current workspace directory and
            // leaking new skills into an old conversation.
            ("sessionId", non_empty_string().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_skills_reference_catalog_params_schema`].
pub type ZCodeSkillsReferenceCatalogParams = ZCodeReferenceCatalogParams;

/// The schema of the skill reference catalog.
pub fn zcode_skills_reference_catalog_result_schema() -> Schema {
    cached!(
        object([
            ("authority", enum_(ZCodeReferenceCatalogAuthority::VALUES)),
            (
                "skills",
                array(zcode_skill_reference_catalog_entry_schema())
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_skills_reference_catalog_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeSkillsReferenceCatalogResult {
    /// Whose catalog was read.
    pub authority: ZCodeReferenceCatalogAuthority,
    /// The skills.
    pub skills: Vec<ZCodeSkillReferenceCatalogEntry>,
}

// The GUI hub of saved workflows: five workspace-level methods without a session, following
// the precedent of skills/referenceCatalog: every call scans `<cwd>/.zcode/workflows/` afresh
// (a snapshot taken at mount time misses hand-edited files). The shapes match saved-workflow.ts
// of @zcode/contracts word for word; the dependency direction is contracts -> shared, so the
// structure is declared again here instead of imported, and the protocol tests of bootstrap pin
// the strict shapes of both sides against each other.
/// The schema of the type of a saved workflow argument.
pub fn zcode_saved_workflow_arg_type_schema() -> Schema {
    cached!(enum_(ZCodeSavedWorkflowArgType::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_saved_workflow_arg_type_schema`].
    pub enum ZCodeSavedWorkflowArgType {
        /// A string.
        String = "string",
        /// A number.
        Number = "number",
        /// A boolean.
        Boolean = "boolean",
        /// Any JSON value.
        Json = "json",
    }
}

/// The schema of the declaration of a saved workflow argument.
pub fn zcode_saved_workflow_arg_declaration_schema() -> Schema {
    cached!(
        object([
            ("type", zcode_saved_workflow_arg_type_schema()),
            ("description", string().optional()),
            ("required", boolean().optional()),
            ("default", unknown().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_saved_workflow_arg_declaration_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeSavedWorkflowArgDeclaration {
    /// The type.
    #[serde(rename = "type")]
    pub type_: ZCodeSavedWorkflowArgType,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Whether the argument is required.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    /// The default value.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub default: zc_json::Maybe<Value>,
}

/// The schema of the argument declarations of a saved workflow.
pub fn zcode_saved_workflow_args_declaration_schema() -> Schema {
    cached!(record(
        string(),
        zcode_saved_workflow_arg_declaration_schema()
    ))
}

/// The type inferred from [`zcode_saved_workflow_args_declaration_schema`].
pub type ZCodeSavedWorkflowArgsDeclaration = WireRecord<ZCodeSavedWorkflowArgDeclaration>;

/// The schema of the metadata of a saved workflow.
pub fn zcode_saved_workflow_meta_schema() -> Schema {
    cached!(
        object([
            ("description", non_empty_string()),
            ("whenToUse", non_empty_string().optional()),
            (
                "args",
                zcode_saved_workflow_args_declaration_schema().optional(),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_saved_workflow_meta_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSavedWorkflowMeta {
    /// The description.
    pub description: String,
    /// When to use it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<ZCodeSavedWorkflowArgsDeclaration>,
}

// Two scopes: the project scope lives in `<cwd>/.zcode/workflows/`, the global scope in
// `~/.polybius/workflows/` of the agent machine. The scope follows from the directory of the
// file; the frontmatter stores no scope.
/// The schema of the scope of a saved workflow.
pub fn zcode_saved_workflow_scope_schema() -> Schema {
    cached!(enum_(ZCodeSavedWorkflowScope::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_saved_workflow_scope_schema`].
    pub enum ZCodeSavedWorkflowScope {
        /// The project.
        Project = "project",
        /// Global.
        Global = "global",
    }
}

/// The schema of a saved workflow entry.
pub fn zcode_saved_workflow_entry_schema() -> Schema {
    cached!(
        object([
            ("name", non_empty_string()),
            ("description", string()),
            ("whenToUse", string().optional()),
            (
                "args",
                zcode_saved_workflow_args_declaration_schema().optional(),
            ),
            ("scope", zcode_saved_workflow_scope_schema()),
            ("path", non_empty_string()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_saved_workflow_entry_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSavedWorkflowEntry {
    /// The name.
    pub name: String,
    /// The description.
    pub description: String,
    /// When to use it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<ZCodeSavedWorkflowArgsDeclaration>,
    /// The scope.
    pub scope: ZCodeSavedWorkflowScope,
    /// The file.
    pub path: String,
}

/// The schema of an invalid saved workflow file.
pub fn zcode_saved_workflow_invalid_entry_schema() -> Schema {
    cached!(object([("path", non_empty_string()), ("reason", non_empty_string())]).strict())
}

/// The type inferred from [`zcode_saved_workflow_invalid_entry_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeSavedWorkflowInvalidEntry {
    /// The file.
    pub path: String,
    /// Why it is invalid.
    pub reason: String,
}

/// Invalid name / not found / broken frontmatter / read error: word for word the four failure
/// states of the resolve of the core store.
pub fn zcode_saved_workflow_failure_reason_schema() -> Schema {
    cached!(enum_(ZCodeSavedWorkflowFailureReason::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_saved_workflow_failure_reason_schema`].
    pub enum ZCodeSavedWorkflowFailureReason {
        /// The name is invalid.
        InvalidName = "invalid_name",
        /// Not found.
        NotFound = "not_found",
        /// The frontmatter is broken.
        ParseError = "parse_error",
        /// Reading failed.
        ReadError = "read_error",
    }
}

fn zcode_saved_workflow_failure_schema() -> Schema {
    cached!(
        object([
            ("ok", literal(false)),
            ("reason", zcode_saved_workflow_failure_reason_schema()),
            ("detail", string().optional()),
        ])
        .strict()
    )
}

/// The failure of a saved workflow request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeSavedWorkflowFailure {
    /// Always false.
    pub ok: False,
    /// Why.
    pub reason: ZCodeSavedWorkflowFailureReason,
    /// Details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The schema of the parameters of the saved workflow list.
pub fn zcode_workflows_list_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            // Absent means `project` (this project). With `global` the local
            // `~/.zcode/workflows/` is scanned instead; `workspace` is still required but only
            // as the carrier runtime: the protocol handler does not read its path for the
            // global scope.
            ("scope", zcode_saved_workflow_scope_schema().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workflows_list_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeWorkflowsListParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The scope (default `project`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ZCodeSavedWorkflowScope>,
}

/// The schema of the saved workflow list.
pub fn zcode_workflows_list_result_schema() -> Schema {
    cached!(
        object([
            ("workflows", array(zcode_saved_workflow_entry_schema())),
            (
                "invalid",
                array(zcode_saved_workflow_invalid_entry_schema())
            ),
            // The scanned directory (a local absolute path), returned even when it does not
            // exist yet: the file watcher of the GUI watches it.
            ("dir", non_empty_string()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workflows_list_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeWorkflowsListResult {
    /// The workflows.
    pub workflows: Vec<ZCodeSavedWorkflowEntry>,
    /// The invalid files.
    pub invalid: Vec<ZCodeSavedWorkflowInvalidEntry>,
    /// The scanned directory.
    pub dir: String,
}

/// The schema of the parameters of a saved workflow read.
pub fn zcode_workflows_get_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("name", non_empty_string()),
            // Absent means `project`; `global` looks only in the local global root. `workspace`
            // means the same as for list (only the carrier for the global scope).
            ("scope", zcode_saved_workflow_scope_schema().optional()),
        ])
        .strict()
    )
}

/// The parameters that name one saved workflow in a scope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeSavedWorkflowNameParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The name.
    pub name: String,
    /// The scope (default `project`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ZCodeSavedWorkflowScope>,
}

/// The type inferred from [`zcode_workflows_get_params_schema`].
pub type ZCodeWorkflowsGetParams = ZCodeSavedWorkflowNameParams;

/// The schema of the result of a saved workflow read.
pub fn zcode_workflows_get_result_schema() -> Schema {
    cached!(union(vec![
        object([
            ("ok", literal(true)),
            ("name", non_empty_string()),
            ("path", non_empty_string()),
            ("scope", zcode_saved_workflow_scope_schema()),
            ("meta", zcode_saved_workflow_meta_schema()),
            // The script itself (byte for byte after the frontmatter), the copy that is type
            // checked and run.
            ("script", string()),
        ])
        .strict(),
        zcode_saved_workflow_failure_schema(),
    ]))
}

/// A saved workflow that was read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeSavedWorkflowRead {
    /// Always true.
    pub ok: True,
    /// The name.
    pub name: String,
    /// The file.
    pub path: String,
    /// The scope.
    pub scope: ZCodeSavedWorkflowScope,
    /// The metadata.
    pub meta: ZCodeSavedWorkflowMeta,
    /// The script.
    pub script: String,
}

/// The type inferred from [`zcode_workflows_get_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeWorkflowsGetResult {
    /// The workflow.
    Found(ZCodeSavedWorkflowRead),
    /// The failure.
    Failed(ZCodeSavedWorkflowFailure),
}

/// The schema of the parameters of a saved workflow metadata update.
pub fn zcode_workflows_update_meta_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("name", non_empty_string()),
            ("meta", zcode_saved_workflow_meta_schema()),
            // Absent means `project`; `global` writes only the copy in the local global root.
            // `workspace` means the same as for list.
            ("scope", zcode_saved_workflow_scope_schema().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workflows_update_meta_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeWorkflowsUpdateMetaParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The name.
    pub name: String,
    /// The new metadata.
    pub meta: ZCodeSavedWorkflowMeta,
    /// The scope (default `project`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ZCodeSavedWorkflowScope>,
}

fn zcode_saved_workflow_path_result_schema() -> Schema {
    union(vec![
        object([("ok", literal(true)), ("path", non_empty_string())]).strict(),
        zcode_saved_workflow_failure_schema(),
    ])
}

/// The schema of the result of a saved workflow metadata update.
pub fn zcode_workflows_update_meta_result_schema() -> Schema {
    cached!(zcode_saved_workflow_path_result_schema())
}

/// The success of a saved workflow write or delete.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeSavedWorkflowPathOk {
    /// Always true.
    pub ok: True,
    /// The file.
    pub path: String,
}

/// The result of a saved workflow write or delete: the file, or the failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeSavedWorkflowPathResult {
    /// The file.
    Ok(ZCodeSavedWorkflowPathOk),
    /// The failure.
    Failed(ZCodeSavedWorkflowFailure),
}

/// The type inferred from [`zcode_workflows_update_meta_result_schema`].
pub type ZCodeWorkflowsUpdateMetaResult = ZCodeSavedWorkflowPathResult;

/// The schema of the parameters of a saved workflow delete.
pub fn zcode_workflows_delete_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("name", non_empty_string()),
            // Absent means `project`; `global` picks the root to delete from by scope (no
            // longer hard-wired to roots[0]). `workspace` means the same as for list.
            ("scope", zcode_saved_workflow_scope_schema().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workflows_delete_params_schema`].
pub type ZCodeWorkflowsDeleteParams = ZCodeSavedWorkflowNameParams;

/// The schema of the result of a saved workflow delete.
pub fn zcode_workflows_delete_result_schema() -> Schema {
    cached!(zcode_saved_workflow_path_result_schema())
}

/// The type inferred from [`zcode_workflows_delete_result_schema`].
pub type ZCodeWorkflowsDeleteResult = ZCodeSavedWorkflowPathResult;

/// The most runs of one workflow run history page.
pub const ZCODE_WORKFLOWS_RUNS_MAX_LIMIT: u64 = 50;

/// The schema of the parameters of the run history of saved workflows.
pub fn zcode_workflows_runs_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            // Only the runs of this name (`dwf_run.name` equal to the letter); absent means all
            // runs of this project.
            ("name", non_empty_string().optional()),
            (
                "limit",
                number().int().min(1).max(ZCODE_WORKFLOWS_RUNS_MAX_LIMIT),
            ),
            // Absent means `project`: only runs with `dwf_run.cwd === workspacePath`. `global`
            // does NOT filter by cwd and takes the run history of the name across all projects
            // (a global workflow runs in any project, so its history spans cwds); result rows
            // carry `cwd` so the GUI can mark the project. `workspace` means the same as for
            // list (only the carrier for the global scope).
            ("scope", zcode_saved_workflow_scope_schema().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workflows_runs_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeWorkflowsRunsParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// Only runs of this name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The most runs.
    pub limit: u64,
    /// The scope (default `project`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ZCodeSavedWorkflowScope>,
}

// The vocabulary of the three end states: errored = the script's fault, stopped = stopped
// (resumable).
/// The schema of the state of a saved workflow run.
pub fn zcode_saved_workflow_run_status_schema() -> Schema {
    cached!(enum_(ZCodeSavedWorkflowRunStatus::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_saved_workflow_run_status_schema`].
    pub enum ZCodeSavedWorkflowRunStatus {
        /// Waiting.
        Pending = "pending",
        /// Running.
        Running = "running",
        /// Completed.
        Completed = "completed",
        /// The script failed.
        Errored = "errored",
        /// Stopped (resumable).
        Stopped = "stopped",
    }
}

/// The schema of the reason a saved workflow run stopped.
pub fn zcode_saved_workflow_run_stop_reason_schema() -> Schema {
    cached!(enum_(ZCodeSavedWorkflowRunStopReason::VALUES))
}

crate::wire_string_enum! {
    /// Why a saved workflow run stopped.
    pub enum ZCodeSavedWorkflowRunStopReason {
        /// The user stopped it.
        User = "user",
        /// The model stopped it.
        Model = "model",
        /// The provider stopped it.
        Provider = "provider",
        /// It was interrupted.
        Interrupted = "interrupted",
        /// A newer run replaced it.
        Superseded = "superseded",
    }
}

/// The schema of one saved workflow run.
pub fn zcode_saved_workflow_run_schema() -> Schema {
    cached!(
        object([
            ("runId", non_empty_string()),
            ("name", string().optional()),
            ("status", zcode_saved_workflow_run_status_schema()),
            // Present only when `status === "stopped"`.
            (
                "stopReason",
                zcode_saved_workflow_run_stop_reason_schema().optional(),
            ),
            ("createdAt", number()),
            ("updatedAt", number()),
            ("spentTokens", number()),
            // The session and CreateWorkflow tool call that started it: both are needed to open
            // the instance detail from the hub. Old rows may lack them.
            ("parentSessionId", string().optional()),
            ("toolCallId", string().optional()),
            ("args", record(string(), unknown()).optional()),
            // The project directory the run actually ran in (`dwf_run.cwd`). The global
            // `workflows/runs` query spans cwds and the GUI marks the project of every row with
            // it; in the project scope it always equals workspacePath and the GUI can ignore
            // it. Old rows may lack it.
            ("cwd", string().optional()),
            // The user-facing artifacts this run published: the run history rows of the hub
            // draw a row of kind chips after the status word, and the "latest artifacts" strip
            // of the detail header takes this list from the latest completed run. Terminology:
            // an artifact here is output the script published for the user through
            // `artifact.*`, not the top-level return value of the script. Only the fields a
            // chip can draw (at most 8 items, metadata of the latest version); bytes and
            // entries are read on demand through v4 queries. Optional, following the `cwd`
            // precedent above: an older CLI does not send it, and a missing key is a
            // degradation, not an error.
            (
                "artifacts",
                array(
                    object([
                        ("id", non_empty_string()),
                        ("kind", enum_(ZCodeSavedWorkflowArtifactKind::VALUES)),
                        ("title", string().optional()),
                        ("version", number()),
                        ("contentType", string().optional()),
                    ])
                    .strict(),
                )
                .max(8)
                .optional(),
            ),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The kind of an artifact published by a workflow run.
    pub enum ZCodeSavedWorkflowArtifactKind {
        /// A file.
        File = "file",
        /// Markdown.
        Markdown = "markdown",
        /// A chart.
        Chart = "chart",
        /// A table.
        Table = "table",
        /// Metrics.
        Metrics = "metrics",
        /// A board.
        Board = "board",
    }
}

/// An artifact chip of a saved workflow run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSavedWorkflowRunArtifact {
    /// The artifact.
    pub id: String,
    /// The kind.
    pub kind: ZCodeSavedWorkflowArtifactKind,
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The version.
    pub version: f64,
    /// The content type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
}

/// The type inferred from [`zcode_saved_workflow_run_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeSavedWorkflowRun {
    /// The run.
    pub run_id: String,
    /// The workflow name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The state.
    pub status: ZCodeSavedWorkflowRunStatus,
    /// Why it stopped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop_reason: Option<ZCodeSavedWorkflowRunStopReason>,
    /// When it was created (milliseconds).
    pub created_at: f64,
    /// When it changed (milliseconds).
    pub updated_at: f64,
    /// Tokens spent.
    pub spent_tokens: f64,
    /// The session that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    /// The CreateWorkflow tool call that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// The arguments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Map<String, Value>>,
    /// The project directory it ran in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// The artifacts it published.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifacts: Option<Vec<ZCodeSavedWorkflowRunArtifact>>,
}

/// The schema of the run history of saved workflows.
pub fn zcode_workflows_runs_result_schema() -> Schema {
    cached!(
        object([
            ("runs", array(zcode_saved_workflow_run_schema())),
            // Present only when true: more runs did not fit in this page (decided by fetching
            // one more, not by length === limit).
            ("truncated", literal(true).optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workflows_runs_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeWorkflowsRunsResult {
    /// The runs.
    pub runs: Vec<ZCodeSavedWorkflowRun>,
    /// Present when more runs exist.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub truncated: Option<True>,
}

// workflows/move: moves the file of the same name from the local global root to the project
// root of `workspace`. ONE direction only: project to global is not a file move but a summary
// by the model ("promote to global" opens a new session in that project and saves through
// SaveWorkflow), so there is no `to` parameter. Same machine and user: rename first, copy +
// unlink on EXDEV; moved byte for byte without changing content (the frontmatter stores no
// scope); `move` never overwrites: an existing target is refused (overwriting is an action of
// SaveWorkflow behind the confirmation dialog, invariant 7). `workspace` is both the carrier
// runtime and the target project.
/// The schema of the parameters of a saved workflow move.
pub fn zcode_workflows_move_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("name", non_empty_string()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workflows_move_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeWorkflowsMoveParams {
    /// The workspace (carrier and target project).
    pub workspace: ZCodeWorkspaceRef,
    /// The name.
    pub name: String,
}

/// The schema of the result of a saved workflow move.
pub fn zcode_workflows_move_result_schema() -> Schema {
    cached!(union(vec![
        object([
            ("ok", literal(true)),
            // Where the source was (the global root, before the move).
            ("from", non_empty_string()),
            // Where the target is (the project root, after the move).
            ("to", non_empty_string()),
        ])
        .strict(),
        object([
            ("ok", literal(false)),
            // target_exists: the target scope already has the name (move never overwrites);
            // not_found: the source scope does not have the name; read_error / write_error: an
            // I/O failure while moving; invalid_name: the name failed the precheck.
            ("reason", enum_(ZCodeWorkflowsMoveFailureReason::VALUES)),
            ("path", string().optional()),
            ("detail", string().optional()),
        ])
        .strict(),
    ]))
}

crate::wire_string_enum! {
    /// Why a saved workflow move failed.
    pub enum ZCodeWorkflowsMoveFailureReason {
        /// The name is invalid.
        InvalidName = "invalid_name",
        /// The source does not have the name.
        NotFound = "not_found",
        /// The target already has the name.
        TargetExists = "target_exists",
        /// Reading failed.
        ReadError = "read_error",
        /// Writing failed.
        WriteError = "write_error",
    }
}

/// A completed saved workflow move.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeWorkflowsMoved {
    /// Always true.
    pub ok: True,
    /// Where the source was.
    pub from: String,
    /// Where the target is.
    pub to: String,
}

/// A failed saved workflow move.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeWorkflowsMoveFailure {
    /// Always false.
    pub ok: False,
    /// Why.
    pub reason: ZCodeWorkflowsMoveFailureReason,
    /// The file involved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The type inferred from [`zcode_workflows_move_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeWorkflowsMoveResult {
    /// Moved.
    Moved(ZCodeWorkflowsMoved),
    /// The failure.
    Failed(ZCodeWorkflowsMoveFailure),
}

// Saving a workflow from a run (docs/dynamic-workflow/transcript-and-notifications.md "Saving
// the run, and running it again"): the "save directly" of the completion card goes here. It
// takes NO script, only the runId: the text to write is the script this run actually executed,
// read by the agent from the journal record (`scriptText`). Not taking the script through the
// GUI has two consequences worth writing down: a revised run saves the copy that SETTLED it,
// and old conversations whose tool row input was trimmed to a preview by the snapshot still
// save the same bytes. Name validity, overwriting, shadowing and the type check all reuse the
// one implementation of SaveWorkflow (invariant 3).
/// The other scope already has a definition of the same name (the shadowing fact); matches
/// SavedWorkflowShadowing of contracts word for word.
pub fn zcode_saved_workflow_shadowing_schema() -> Schema {
    cached!(enum_(ZCodeSavedWorkflowShadowing::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_saved_workflow_shadowing_schema`].
    pub enum ZCodeSavedWorkflowShadowing {
        /// The project definition hides a global one.
        HidesGlobal = "hides_global",
        /// A project definition hides this global one.
        HiddenByProject = "hidden_by_project",
    }
}

/// The schema of the parameters of saving a workflow from a run.
pub fn zcode_workflows_save_params_schema() -> Schema {
    cached!(
        object([
            // Two roles: the carrier runtime and the project of this run (the journal and the
            // project root are both there). The global scope carries it too (unlike the
            // "global is only the carrier" of list/get): the script must be read from the
            // journal of this agent.
            ("workspace", zcode_workspace_ref_schema()),
            ("runId", non_empty_string()),
            ("name", non_empty_string()),
            ("meta", zcode_saved_workflow_meta_schema()),
            // Absent means `project`.
            ("scope", zcode_saved_workflow_scope_schema().optional()),
            // True only when the GUI has already shown the overwrite warning to the user;
            // absent means "refuse when the target exists": overwriting is the decision of the
            // user, not a side effect of a save (the same discipline as `workflows/move`, which
            // never overwrites).
            ("overwrite", boolean().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workflows_save_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkflowsSaveParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The run.
    pub run_id: String,
    /// The name.
    pub name: String,
    /// The metadata.
    pub meta: ZCodeSavedWorkflowMeta,
    /// The scope (default `project`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ZCodeSavedWorkflowScope>,
    /// Whether an existing target may be overwritten.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overwrite: Option<bool>,
}

/// The schema of the result of saving a workflow from a run.
pub fn zcode_workflows_save_result_schema() -> Schema {
    cached!(union(vec![
        object([
            ("ok", literal(true)),
            ("name", non_empty_string()),
            ("scope", zcode_saved_workflow_scope_schema()),
            ("path", non_empty_string()),
            // Decided again at the moment of the write, not copied from the `overwrite` input
            // (the same source as `overwritten` of SaveWorkflow).
            ("overwritten", boolean()),
            (
                "shadowing",
                zcode_saved_workflow_shadowing_schema().optional()
            ),
        ])
        .strict(),
        object([
            ("ok", literal(false)),
            // run_not_found: the journal has no such run; script_missing: an old record did not
            // keep the script text; target_exists: the target exists and the caller did not
            // ask to overwrite; compile_failed: the type check failed and not one byte was
            // written.
            ("reason", enum_(ZCodeWorkflowsSaveFailureReason::VALUES)),
            ("path", string().optional()),
            ("detail", string().optional()),
        ])
        .strict(),
    ]))
}

crate::wire_string_enum! {
    /// Why saving a workflow from a run failed.
    pub enum ZCodeWorkflowsSaveFailureReason {
        /// The name is invalid.
        InvalidName = "invalid_name",
        /// The journal has no such run.
        RunNotFound = "run_not_found",
        /// The record has no script text.
        ScriptMissing = "script_missing",
        /// The target exists.
        TargetExists = "target_exists",
        /// The type check failed.
        CompileFailed = "compile_failed",
        /// Writing failed.
        WriteError = "write_error",
    }
}

/// A workflow saved from a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeWorkflowsSaved {
    /// Always true.
    pub ok: True,
    /// The name.
    pub name: String,
    /// The scope.
    pub scope: ZCodeSavedWorkflowScope,
    /// The file.
    pub path: String,
    /// Whether an existing file was overwritten.
    pub overwritten: bool,
    /// The shadowing fact.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadowing: Option<ZCodeSavedWorkflowShadowing>,
}

/// A failed save of a workflow from a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeWorkflowsSaveFailure {
    /// Always false.
    pub ok: False,
    /// Why.
    pub reason: ZCodeWorkflowsSaveFailureReason,
    /// The file involved.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// The type inferred from [`zcode_workflows_save_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeWorkflowsSaveResult {
    /// Saved.
    Saved(ZCodeWorkflowsSaved),
    /// The failure.
    Failed(ZCodeWorkflowsSaveFailure),
}

// Which saved workflow a run corresponds to: the "saved" chip and "run again" of the completion
// card both ask this one question, and the answer is DERIVED, not stored on the card: reopening
// the session, saving from another window and saving in the conversation all go through the
// same decision. The decision lives on the agent side, because both facts (the journal record of
// the run and the definition on disk) are there; it returns the resolved entry, so a copy the
// user later deleted automatically stops counting.
/// A candidate transcribed from the conversation: the model saved with `SaveWorkflow` and
/// claimed this run in its input.
pub fn zcode_workflows_for_run_candidate_schema() -> Schema {
    cached!(
        object([
            ("name", non_empty_string()),
            ("scope", zcode_saved_workflow_scope_schema().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workflows_for_run_candidate_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeWorkflowsForRunCandidate {
    /// The name.
    pub name: String,
    /// The scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ZCodeSavedWorkflowScope>,
}

/// The bound of the candidates: a run is saved far fewer times than this within one
/// conversation.
pub const ZCODE_WORKFLOWS_FOR_RUN_MAX_CANDIDATES: u64 = 8;

/// The schema of the parameters of the saved workflow lookup of a run.
pub fn zcode_workflows_for_run_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("runId", non_empty_string()),
            (
                "candidates",
                array(zcode_workflows_for_run_candidate_schema())
                    .max(ZCODE_WORKFLOWS_FOR_RUN_MAX_CANDIDATES)
                    .optional(),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_workflows_for_run_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkflowsForRunParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The run.
    pub run_id: String,
    /// The candidates from the conversation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Vec<ZCodeWorkflowsForRunCandidate>>,
}

/// The schema of the saved workflow lookup of a run.
pub fn zcode_workflows_for_run_result_schema() -> Schema {
    cached!(
        object([
            // The matching definition; absent means this run has no saved workflow yet.
            ("entry", zcode_saved_workflow_entry_schema().optional()),
            // Which rule matched (for diagnostics and tests; the UI only looks at whether entry
            // is there).
            ("match", enum_(ZCodeWorkflowsForRunMatch::VALUES).optional()),
            // The arguments the run used (as in the journal), to prefill the argument dialog of
            // "run again".
            ("runArgs", record(string(), unknown()).optional()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// Which rule matched a run to a saved workflow.
    pub enum ZCodeWorkflowsForRunMatch {
        /// A candidate from the conversation.
        Candidate = "candidate",
        /// The script text.
        Script = "script",
        /// The name.
        Name = "name",
    }
}

/// The type inferred from [`zcode_workflows_for_run_result_schema`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeWorkflowsForRunResult {
    /// The matching definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<ZCodeSavedWorkflowEntry>,
    /// Which rule matched.
    #[serde(rename = "match", default, skip_serializing_if = "Option::is_none")]
    pub match_: Option<ZCodeWorkflowsForRunMatch>,
    /// The arguments the run used.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_args: Option<Map<String, Value>>,
}

// The trusted plugin resolution of suggested prompts: the UI neither takes stableId apart nor
// infers installability from an old catalog snapshot.
/// The schema of the state of a suggested plugin reference.
pub fn zcode_plugin_suggested_reference_status_schema() -> Schema {
    cached!(enum_(ZCodePluginSuggestedReferenceStatus::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_plugin_suggested_reference_status_schema`].
    pub enum ZCodePluginSuggestedReferenceStatus {
        /// Ready.
        Ready = "ready",
        /// Disabled.
        Disabled = "disabled",
        /// Missing.
        Missing = "missing",
        /// In conflict.
        Conflict = "conflict",
        /// Unavailable.
        Unavailable = "unavailable",
    }
}

/// The schema of the state of a plugin operation.
pub fn zcode_plugin_operation_state_schema() -> Schema {
    cached!(enum_(ZCodePluginOperationState::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_plugin_operation_state_schema`].
    pub enum ZCodePluginOperationState {
        /// Checking.
        Checking = "checking",
        /// Refreshing.
        Refreshing = "refreshing",
        /// Installing.
        Installing = "installing",
        /// Enabling.
        Enabling = "enabling",
        /// Cancelling.
        Cancelling = "cancelling",
        /// Cancelled.
        Cancelled = "cancelled",
        /// Complete.
        Complete = "complete",
        /// Failed.
        Failed = "failed",
    }
}

/// The schema of the plugin operation progress notification.
pub fn zcode_plugin_operation_progress_notification_schema() -> Schema {
    cached!(
        object([
            ("operationId", non_empty_string()),
            ("state", literal("refreshing")),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The state of a plugin operation progress notification (always `refreshing`).
    pub enum ZCodePluginOperationProgressState {
        /// Refreshing.
        Refreshing = "refreshing",
    }
}

/// The type inferred from [`zcode_plugin_operation_progress_notification_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginOperationProgressNotification {
    /// The operation.
    pub operation_id: String,
    /// Always `refreshing`.
    pub state: ZCodePluginOperationProgressState,
}

/// The schema of the parameters of a suggested plugin reference resolution.
pub fn zcode_plugins_resolve_suggested_reference_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("stableId", non_empty_string()),
            ("operationId", non_empty_string()),
            ("clientMode", zcode_delivery_kind_schema()),
            ("deliveryKind", zcode_delivery_kind_schema()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_plugins_resolve_suggested_reference_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginsResolveSuggestedReferenceParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The stable id of the suggestion.
    pub stable_id: String,
    /// The operation.
    pub operation_id: String,
    /// The client mode.
    pub client_mode: ZCodeDeliveryKind,
    /// How results are delivered.
    pub delivery_kind: ZCodeDeliveryKind,
}

/// The schema of the parameters that enable or disable a plugin.
pub fn zcode_plugins_set_enabled_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("pluginId", non_empty_string()),
            ("enabled", boolean()),
            ("operationId", non_empty_string().optional()),
            ("scope", zcode_plugin_scope_schema().optional()),
        ])
        .strict()
    )
}

/// The schema of the result of enabling or disabling a plugin.
pub fn zcode_plugins_set_enabled_result_schema() -> Schema {
    cached!(
        object([
            ("plugin", zcode_plugin_info_schema()),
            ("enabled", boolean()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_plugins_set_enabled_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodePluginsSetEnabledResult {
    /// The plugin after the change.
    pub plugin: ZCodePluginInfo,
    /// Whether it is enabled.
    pub enabled: bool,
}

// The store listing: display metadata carried by catalog entries (display name / icon /
// category / author / links / hero / example prompts), all optional; the UI follows the
// degradation matrix when they are missing (letter avatar / hidden block / omitted info row).
// i18n uses `<field>I18n` maps, and the locale resolution reuses the plugin-display-name helper
// of shared.
/// The schema of the store listing of a plugin.
pub fn zcode_plugin_store_listing_schema() -> Schema {
    let i18n = || record(string(), string()).optional();
    cached!(
        object([
            ("displayName", string().optional()),
            ("displayNameI18n", i18n()),
            ("descriptionI18n", i18n()),
            ("icon", string().optional()),
            ("category", string().optional()),
            (
                "publisherType",
                enum_(ZCodePluginPublisherType::VALUES).optional(),
            ),
            ("author", string().optional()),
            ("authorUrl", string().optional()),
            ("homepage", string().optional()),
            ("privacyPolicy", string().optional()),
            ("termsOfService", string().optional()),
            ("heroImage", string().optional()),
            ("examplePrompts", array(string()).optional()),
            (
                "examplePromptsI18n",
                record(string(), array(string())).optional(),
            ),
            // A plugin that is only useful with a paid plan: the marketplace catalog entry
            // declares `requiresPaidPlan: true` and the UI shows a hint icon right of the title.
            // It describes a "condition of use", not "the plugin is a paid product": it takes no
            // part in install gates or billing, and the name binds no specific plan product.
            ("requiresPaidPlan", boolean().optional()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// Who publishes a plugin.
    pub enum ZCodePluginPublisherType {
        /// The official publisher.
        Official = "official",
        /// The community.
        Community = "community",
    }
}

/// The type inferred from [`zcode_plugin_store_listing_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginStoreListing {
    /// The display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// The display names by locale.
    #[serde(
        rename = "displayNameI18n",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub display_name_i18n: Option<WireRecord<String>>,
    /// The descriptions by locale.
    #[serde(
        rename = "descriptionI18n",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub description_i18n: Option<WireRecord<String>>,
    /// The icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Who publishes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher_type: Option<ZCodePluginPublisherType>,
    /// The author.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// The author URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_url: Option<String>,
    /// The homepage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    /// The privacy policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub privacy_policy: Option<String>,
    /// The terms of service.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terms_of_service: Option<String>,
    /// The hero image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hero_image: Option<String>,
    /// Example prompts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example_prompts: Option<Vec<String>>,
    /// Example prompts by locale.
    #[serde(
        rename = "examplePromptsI18n",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub example_prompts_i18n: Option<WireRecord<Vec<String>>>,
    /// Whether the plugin needs a paid plan to be useful.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_paid_plan: Option<bool>,
}

/// The schema of the result of a suggested plugin reference resolution.
pub fn zcode_plugins_resolve_suggested_reference_result_schema() -> Schema {
    cached!(
        object([
            ("stableId", non_empty_string()),
            ("status", zcode_plugin_suggested_reference_status_schema()),
            ("marketplace", non_empty_string().optional()),
            ("pluginName", non_empty_string().optional()),
            ("sourceTrust", literal("official").optional()),
            // The optional display projection of the official Marketplace listing; no part in
            // identity, installation or permission decisions.
            ("icon", string().optional()),
            ("listing", zcode_plugin_store_listing_schema().optional()),
            ("diagnostics", array(zcode_plugin_diagnostic_schema())),
        ])
        .strict()
        .super_refine(|value, context| {
            let status = value.get("status").and_then(Value::as_str);
            if !matches!(status, Some("ready" | "disabled" | "missing")) {
                return;
            }
            if !truthy(value.get("marketplace"))
                || !truthy(value.get("pluginName"))
                || value.get("sourceTrust").and_then(Value::as_str) != Some("official")
            {
                context.add_issue(IssueSpec::custom(
                    "actionable suggested Plugin results require trusted install identity",
                ));
            }
        })
    )
}

crate::wire_string_enum! {
    /// The trust of a suggested plugin source (always `official`).
    pub enum ZCodePluginSourceTrust {
        /// The official source.
        Official = "official",
    }
}

/// The type inferred from [`zcode_plugins_resolve_suggested_reference_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginsResolveSuggestedReferenceResult {
    /// The stable id of the suggestion.
    pub stable_id: String,
    /// The state.
    pub status: ZCodePluginSuggestedReferenceStatus,
    /// The marketplace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marketplace: Option<String>,
    /// The plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_name: Option<String>,
    /// The trust of the source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_trust: Option<ZCodePluginSourceTrust>,
    /// The icon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// The store listing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listing: Option<ZCodePluginStoreListing>,
    /// The diagnostics.
    pub diagnostics: Vec<ZCodePluginDiagnostic>,
}

/// The schema of the summary of a plugin marketplace.
pub fn zcode_plugin_marketplace_summary_schema() -> Schema {
    cached!(
        object([
            ("id", non_empty_string()),
            ("name", non_empty_string()),
            ("source", json_object_schema()),
            ("description", string().optional()),
            ("lastUpdated", string().optional()),
            ("pluginCount", number().int().nonnegative()),
            ("isOfficial", boolean().optional()),
            // The top-level featured list of the catalog (the Featured area of the "public"
            // section of the store).
            ("featured", array(string()).optional()),
            (
                "refreshFailure",
                object([
                    ("code", string()),
                    ("failedAt", string()),
                    ("message", string()),
                ])
                .strict()
                .optional(),
            ),
        ])
        .strict()
    )
}

/// The last failed refresh of a plugin marketplace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginMarketplaceRefreshFailure {
    /// The code.
    pub code: String,
    /// When it failed.
    pub failed_at: String,
    /// The message.
    pub message: String,
}

/// The type inferred from [`zcode_plugin_marketplace_summary_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginMarketplaceSummary {
    /// The marketplace id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The source.
    pub source: Map<String, Value>,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// When it was last updated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_updated: Option<String>,
    /// Plugins in it.
    pub plugin_count: u64,
    /// Whether it is the official marketplace.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_official: Option<bool>,
    /// The featured plugins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub featured: Option<Vec<String>>,
    /// The last failed refresh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_failure: Option<ZCodePluginMarketplaceRefreshFailure>,
}

/// The schema of the summary of an available plugin.
pub fn zcode_available_plugin_summary_schema() -> Schema {
    cached!(
        object([
            ("id", non_empty_string()),
            ("name", non_empty_string()),
            ("marketplace", non_empty_string()),
            ("description", string().optional()),
            ("version", string().optional()),
            ("installed", boolean()),
            ("componentTypes", array(string()).optional()),
            ("listing", zcode_plugin_store_listing_schema().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_available_plugin_summary_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAvailablePluginSummary {
    /// The plugin id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The marketplace.
    pub marketplace: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Whether it is installed.
    pub installed: bool,
    /// The component types.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_types: Option<Vec<String>>,
    /// The store listing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listing: Option<ZCodePluginStoreListing>,
}

/// The schema of the summary of an installed plugin.
pub fn zcode_installed_plugin_summary_schema() -> Schema {
    cached!(
        object([
            ("id", non_empty_string()),
            ("name", non_empty_string()),
            ("marketplace", non_empty_string()),
            ("description", string().optional()),
            ("version", string().optional()),
            ("enabled", boolean()),
            ("scope", zcode_plugin_scope_schema()),
            ("installPath", string().optional()),
            ("installedAt", string().optional()),
            ("componentTypes", array(string()).optional()),
            (
                "hookDetails",
                array(zcode_plugin_hook_detail_schema()).optional()
            ),
            (
                "updateStatus",
                enum_(ZCodePluginUpdateStatus::VALUES).optional(),
            ),
            ("latestVersion", string().optional()),
            ("listing", zcode_plugin_store_listing_schema().optional()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The update state of an installed plugin.
    pub enum ZCodePluginUpdateStatus {
        /// Up to date.
        None = "none",
        /// An update is available.
        UpdateAvailable = "update-available",
        /// The version changed.
        VersionChanged = "version-changed",
    }
}

/// The type inferred from [`zcode_installed_plugin_summary_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeInstalledPluginSummary {
    /// The plugin id.
    pub id: String,
    /// The name.
    pub name: String,
    /// The marketplace.
    pub marketplace: String,
    /// The description.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Whether it is enabled.
    pub enabled: bool,
    /// The configuration scope.
    pub scope: ZCodePluginScope,
    /// Where it is installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_path: Option<String>,
    /// When it was installed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub installed_at: Option<String>,
    /// The component types.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component_types: Option<Vec<String>>,
    /// The hooks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook_details: Option<Vec<ZCodePluginHookDetail>>,
    /// The update state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_status: Option<ZCodePluginUpdateStatus>,
    /// The latest version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<String>,
    /// The store listing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listing: Option<ZCodePluginStoreListing>,
}

/// The schema of the parameters of the plugin overview.
pub fn zcode_plugins_overview_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("configScope", zcode_plugin_scope_schema().optional()),
        ])
        .strict()
    )
}

/// The schema of the plugin overview.
pub fn zcode_plugins_overview_result_schema() -> Schema {
    cached!(
        object([
            (
                "marketplaces",
                array(zcode_plugin_marketplace_summary_schema()),
            ),
            (
                "availablePlugins",
                array(zcode_available_plugin_summary_schema()),
            ),
            (
                "installedPlugins",
                array(zcode_installed_plugin_summary_schema()),
            ),
            (
                "restorableBuiltins",
                array(zcode_available_plugin_summary_schema()),
            ),
            ("diagnostics", array(zcode_plugin_diagnostic_schema())),
            // The display state injected by the Host: whether the official plugin marketplace
            // switch is on. The agent does not return it; when off, the Host has already
            // filtered out the official marketplace and the official candidates, and the UI
            // shows the hint to turn it on in settings in the "public" section. Absent means
            // available (compatible with older clients).
            ("officialMarketplaceEnabled", boolean().optional()),
            (
                "capability",
                object([("supported", boolean()), ("reason", string().optional()),]).strict(),
            ),
        ])
        .strict()
    )
}

/// Whether plugin management is supported, and why not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodePluginsCapability {
    /// Whether it is supported.
    pub supported: bool,
    /// Why not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The type inferred from [`zcode_plugins_overview_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginsOverviewResult {
    /// The marketplaces.
    pub marketplaces: Vec<ZCodePluginMarketplaceSummary>,
    /// The available plugins.
    pub available_plugins: Vec<ZCodeAvailablePluginSummary>,
    /// The installed plugins.
    pub installed_plugins: Vec<ZCodeInstalledPluginSummary>,
    /// The built-in plugins that can be restored.
    pub restorable_builtins: Vec<ZCodeAvailablePluginSummary>,
    /// The diagnostics.
    pub diagnostics: Vec<ZCodePluginDiagnostic>,
    /// Whether the official marketplace is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub official_marketplace_enabled: Option<bool>,
    /// Whether plugin management is supported.
    pub capability: ZCodePluginsCapability,
}

/// The schema of the parameters that add a plugin marketplace.
pub fn zcode_plugins_marketplace_add_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("source", non_empty_string()),
            ("dryRun", boolean().optional()),
            ("operationId", non_empty_string().optional()),
        ])
        .strict()
    )
}

/// The schema of the parameters that remove a plugin marketplace.
pub fn zcode_plugins_marketplace_remove_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("marketplace", non_empty_string()),
        ])
        .strict()
    )
}

/// The schema of the parameters that update plugin marketplaces.
pub fn zcode_plugins_marketplace_update_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("marketplace", non_empty_string().optional()),
            ("operationId", non_empty_string().optional()),
        ])
        .strict()
    )
}

/// The schema of the result of a plugin marketplace change.
pub fn zcode_plugins_marketplace_mutation_result_schema() -> Schema {
    cached!(
        object([
            (
                "marketplace",
                zcode_plugin_marketplace_summary_schema().optional(),
            ),
            (
                "marketplaces",
                array(zcode_plugin_marketplace_summary_schema()).optional(),
            ),
            (
                "diagnostics",
                array(zcode_plugin_diagnostic_schema()).optional(),
            ),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_plugins_marketplace_mutation_result_schema`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ZCodePluginsMarketplaceMutationResult {
    /// The marketplace changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marketplace: Option<ZCodePluginMarketplaceSummary>,
    /// The marketplaces changed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marketplaces: Option<Vec<ZCodePluginMarketplaceSummary>>,
    /// The diagnostics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<Vec<ZCodePluginDiagnostic>>,
}

/// The schema of the parameters of a plugin install.
pub fn zcode_plugins_install_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("pluginName", non_empty_string()),
            ("marketplace", non_empty_string()),
            ("scope", zcode_plugin_scope_schema().optional()),
            ("dryRun", boolean().optional()),
            ("operationId", non_empty_string().optional()),
        ])
        .strict()
    )
}

/// The schema of the parameters that cancel a plugin operation.
pub fn zcode_plugins_cancel_operation_params_schema() -> Schema {
    cached!(object([("operationId", non_empty_string())]).strict())
}

/// The type inferred from [`zcode_plugins_cancel_operation_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginsCancelOperationParams {
    /// The operation.
    pub operation_id: String,
}

/// The schema of the result of cancelling a plugin operation.
pub fn zcode_plugins_cancel_operation_result_schema() -> Schema {
    cached!(
        object([
            ("operationId", non_empty_string()),
            ("cancelled", boolean()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_plugins_cancel_operation_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginsCancelOperationResult {
    /// The operation.
    pub operation_id: String,
    /// Whether it was cancelled.
    pub cancelled: bool,
}

/// The schema of the parameters of a plugin uninstall.
pub fn zcode_plugins_uninstall_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("pluginId", non_empty_string().optional()),
            ("pluginName", non_empty_string().optional()),
            ("marketplace", non_empty_string().optional()),
            ("removeCache", boolean().optional()),
        ])
        .strict()
    )
}

/// The schema of the result of a plugin install.
pub fn zcode_plugins_install_result_schema() -> Schema {
    cached!(
        object([
            (
                "installedPlugins",
                array(zcode_installed_plugin_summary_schema()),
            ),
            ("dependencyClosure", array(string())),
            ("diagnostics", array(zcode_plugin_diagnostic_schema())),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_plugins_install_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginsInstallResult {
    /// The installed plugins.
    pub installed_plugins: Vec<ZCodeInstalledPluginSummary>,
    /// The plugins installed as dependencies.
    pub dependency_closure: Vec<String>,
    /// The diagnostics.
    pub diagnostics: Vec<ZCodePluginDiagnostic>,
}

/// The schema of the result of a plugin uninstall.
pub fn zcode_plugins_uninstall_result_schema() -> Schema {
    cached!(
        object([
            (
                "removedPlugin",
                zcode_installed_plugin_summary_schema().optional(),
            ),
            ("diagnostics", array(zcode_plugin_diagnostic_schema())),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_plugins_uninstall_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginsUninstallResult {
    /// The removed plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed_plugin: Option<ZCodeInstalledPluginSummary>,
    /// The diagnostics.
    pub diagnostics: Vec<ZCodePluginDiagnostic>,
}

/// The schema of the parameters of a plugin update.
pub fn zcode_plugins_update_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("pluginId", non_empty_string().optional()),
            ("marketplace", non_empty_string().optional()),
        ])
        .strict()
    )
}

/// The schema of the parameters that restore a built-in plugin.
pub fn zcode_plugins_restore_builtin_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("pluginId", non_empty_string()),
        ])
        .strict()
    )
}

/// The schema of the result of restoring a built-in plugin.
pub fn zcode_plugins_restore_builtin_result_schema() -> Schema {
    cached!(
        object([
            ("pluginId", non_empty_string()),
            ("diagnostics", array(zcode_plugin_diagnostic_schema())),
        ])
        .strict()
    )
}

/// A plugin and the diagnostics of an operation on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginOperationOutcome {
    /// The plugin.
    pub plugin_id: String,
    /// The diagnostics.
    pub diagnostics: Vec<ZCodePluginDiagnostic>,
}

/// The type inferred from [`zcode_plugins_restore_builtin_result_schema`].
pub type ZCodePluginsRestoreBuiltinResult = ZCodePluginOperationOutcome;

/// The schema of the parameters of a plugin configuration.
pub fn zcode_plugins_configure_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("pluginId", non_empty_string()),
            ("options", json_object_schema()),
            ("clearOptionKeys", array(non_empty_string()).optional()),
            ("scope", zcode_plugin_scope_schema().optional()),
            ("dryRun", boolean().optional()),
        ])
        .strict()
    )
}

/// The schema of the result of a plugin configuration.
pub fn zcode_plugins_configure_result_schema() -> Schema {
    cached!(
        object([
            ("pluginId", non_empty_string()),
            ("diagnostics", array(zcode_plugin_diagnostic_schema())),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_plugins_configure_result_schema`].
pub type ZCodePluginsConfigureResult = ZCodePluginOperationOutcome;

/// The schema of the parameters that reset the configuration of a plugin.
pub fn zcode_plugins_reset_config_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("pluginId", non_empty_string()),
            ("scope", zcode_plugin_scope_schema().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_plugins_reset_config_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginsResetConfigParams {
    /// The workspace.
    pub workspace: ZCodeWorkspaceRef,
    /// The plugin.
    pub plugin_id: String,
    /// The configuration scope.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<ZCodePluginScope>,
}

/// The schema of the parameters of a plugin validation.
pub fn zcode_plugins_validate_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("pluginName", non_empty_string().optional()),
            ("marketplace", non_empty_string().optional()),
            ("source", non_empty_string().optional()),
        ])
        .strict()
    )
}

/// The schema of the result of a plugin validation.
pub fn zcode_plugins_validate_result_schema() -> Schema {
    cached!(
        object([
            ("ok", boolean()),
            ("diagnostics", array(zcode_plugin_diagnostic_schema())),
            (
                "compatibility",
                object([
                    ("runnable", array(string())),
                    ("diagnosticOnly", array(string())),
                    ("unsupported", array(string())),
                ])
                .strict(),
            ),
        ])
        .strict()
    )
}

/// The compatibility of the components of a validated plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginCompatibility {
    /// Components that run.
    pub runnable: Vec<String>,
    /// Components that only produce diagnostics.
    pub diagnostic_only: Vec<String>,
    /// Components that are not supported.
    pub unsupported: Vec<String>,
}

/// The type inferred from [`zcode_plugins_validate_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodePluginsValidateResult {
    /// Whether the plugin is valid.
    pub ok: bool,
    /// The diagnostics.
    pub diagnostics: Vec<ZCodePluginDiagnostic>,
    /// The compatibility.
    pub compatibility: ZCodePluginCompatibility,
}

// plugins/describe: enumerates the component "name + description" of one plugin on demand. An
// installed plugin reads the local cache directory; a candidate that is not installed resolves
// or temporarily clones its source, enumerates and cleans up.
/// The schema of the parameters of a plugin description.
pub fn zcode_plugins_describe_params_schema() -> Schema {
    cached!(
        object([
            ("workspace", zcode_workspace_ref_schema()),
            ("pluginName", non_empty_string()),
            ("marketplace", non_empty_string()),
        ])
        .strict()
    )
}

/// The schema of the description of a plugin.
pub fn zcode_plugins_describe_result_schema() -> Schema {
    cached!(
        object([
            ("components", array(zcode_plugin_component_group_schema())),
            (
                "diagnostics",
                array(zcode_plugin_diagnostic_schema()).optional(),
            ),
            // The display fallback fields of plugin.json in the package; the info area of the
            // detail page of an uninstalled candidate falls back to them when the store
            // listing lacks them.
            (
                "metadata",
                object([
                    ("author", string().optional()),
                    ("authorUrl", string().optional()),
                    ("homepage", string().optional()),
                    ("version", string().optional()),
                ])
                .strict()
                .optional(),
            ),
        ])
        .strict()
    )
}

/// The manifest metadata of a described plugin.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodePluginManifestMetadata {
    /// The author.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// The author URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_url: Option<String>,
    /// The homepage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    /// The version.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

/// The type inferred from [`zcode_plugins_describe_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodePluginsDescribeResult {
    /// The components.
    pub components: Vec<ZCodePluginComponentGroup>,
    /// The diagnostics.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<Vec<ZCodePluginDiagnostic>>,
    /// The manifest metadata.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<ZCodePluginManifestMetadata>,
}

/// The schema of the schedule rule of an automation.
pub fn zcode_automation_schedule_rule_schema() -> Schema {
    cached!(
        object([
            ("unit", zcode_automation_interval_unit_schema()),
            ("interval", number().int().positive()),
            ("hour", number().int().min(0).max(23)),
            ("minute", number().int().min(0).max(59)),
            ("anchorAt", number().int()),
            ("weekdays", array(number().int().min(0).max(6)).optional(),),
            ("monthDays", array(number().int().min(1).max(31)).optional(),),
            // For yearly: human months 1-12. When absent it falls back to the month of anchorAt
            // (compatible with old records without the field).
            ("months", array(number().int().min(1).max(12)).optional()),
            (
                "monthlyMode",
                enum_(ZCodeAutomationMonthlyMode::VALUES).optional(),
            ),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// How a monthly automation picks its day.
    pub enum ZCodeAutomationMonthlyMode {
        /// By date.
        Date = "date",
        /// By weekday.
        Weekday = "weekday",
    }
}

/// The type inferred from [`zcode_automation_schedule_rule_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomationScheduleRuleProtocol {
    /// The unit.
    pub unit: ZCodeAutomationIntervalUnit,
    /// Units between runs.
    pub interval: u64,
    /// The hour, 0 to 23.
    pub hour: u64,
    /// The minute, 0 to 59.
    pub minute: u64,
    /// The anchor (milliseconds).
    pub anchor_at: i64,
    /// The weekdays, 0 to 6.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weekdays: Option<Vec<u64>>,
    /// The days of the month, 1 to 31.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub month_days: Option<Vec<u64>>,
    /// The months, 1 to 12.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub months: Option<Vec<u64>>,
    /// How a monthly rule picks its day.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_mode: Option<ZCodeAutomationMonthlyMode>,
}

/// The unit of the long-interval period carrier of the session side (the same set as
/// scheduleRule.unit).
pub fn zcode_automation_interval_unit_schema() -> Schema {
    cached!(enum_(ZCodeAutomationIntervalUnit::VALUES))
}

crate::wire_string_enum! {
    /// The unit of an automation period.
    pub enum ZCodeAutomationIntervalUnit {
        /// Minutes.
        Minute = "minute",
        /// Hours.
        Hourly = "hourly",
        /// Days.
        Daily = "daily",
        /// Weeks.
        Weekly = "weekly",
        /// Months.
        Monthly = "monthly",
        /// Years.
        Yearly = "yearly",
    }
}

/// The schema of an automation.
pub fn zcode_automation_protocol_schema() -> Schema {
    cached!(
        object([
            ("automationId", non_empty_string()),
            ("title", string()),
            ("cronExpr", non_empty_string()),
            ("prompt", non_empty_string()),
            ("modelSelection", model_selection_schema().optional()),
            ("mode", zcode_task_mode_schema().optional()),
            ("targetTaskId", non_empty_string().optional()),
            ("enabled", boolean()),
            (
                "lifecycleStatus",
                enum_(ZCodeAutomationLifecycleStatus::VALUES),
            ),
            ("nextRunAt", timestamp_ms_schema().optional()),
            ("lastRunAt", timestamp_ms_schema().optional()),
            ("runCount", number().int().nonnegative()),
            ("recurring", boolean()),
            ("maxRuns", number().int().positive().optional()),
            // The custom repeat rule; when absent the scheduler falls back to parsing cronExpr.
            // The session card must read this field to show real intervals cron cannot express
            // (every 50 hours, every 40 days, with a compatibility cronExpr of 0 * * * *).
            (
                "scheduleRule",
                zcode_automation_schedule_rule_schema().optional(),
            ),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The life cycle state of an automation.
    pub enum ZCodeAutomationLifecycleStatus {
        /// Active.
        Active = "active",
        /// Completed.
        Completed = "completed",
        /// Failed.
        Failed = "failed",
        /// Paused.
        Paused = "paused",
    }
}

/// The type inferred from [`zcode_automation_protocol_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomationProtocol {
    /// The automation.
    pub automation_id: String,
    /// The title.
    pub title: String,
    /// The cron expression.
    pub cron_expr: String,
    /// The prompt.
    pub prompt: String,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The task mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ZCodeTaskMode>,
    /// The task it runs in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_task_id: Option<String>,
    /// Whether it is enabled.
    pub enabled: bool,
    /// The life cycle state.
    pub lifecycle_status: ZCodeAutomationLifecycleStatus,
    /// The next run (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_run_at: Option<u64>,
    /// The last run (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<u64>,
    /// Runs so far.
    pub run_count: u64,
    /// Whether it repeats.
    pub recurring: bool,
    /// The most runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_runs: Option<u64>,
    /// The custom repeat rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schedule_rule: Option<ZCodeAutomationScheduleRuleProtocol>,
}

fn key(name: &str) -> Vec<PathSegment> {
    vec![PathSegment::Key(name.to_string())]
}

/// The schema of the parameters of an automation creation.
pub fn zcode_automation_create_params_schema() -> Schema {
    use zc_schema::RefineParams;
    let absent = |value: &Value, name: &str| value.get(name).is_none();
    cached!(
        object([
            ("title", string().optional()),
            ("cronExpr", non_empty_string()),
            (
                "relativeDelayMinutes",
                number().int().positive().max(525_600).optional(),
            ),
            ("prompt", non_empty_string()),
            ("modelSelection", model_selection_schema().optional()),
            ("mode", zcode_task_mode_schema().optional()),
            ("targetTaskId", non_empty_string().optional()),
            (
                "botDeliveryTarget",
                zcode_automation_bot_delivery_target_schema().optional(),
            ),
            ("recurring", boolean().optional()),
            ("maxRuns", number().int().positive().optional()),
            // The custom repeat carrier of the session side: every N minutes / hours / days /
            // weeks / months / years is normalised through this field into the authoritative
            // scheduleRule; cronExpr is only a legal compatibility display.
            (
                "intervalUnit",
                zcode_automation_interval_unit_schema().optional(),
            ),
            ("interval", number().int().min(1).max(200).optional()),
        ])
        .strict()
        // intervalUnit and interval must be submitted as a pair (one alone cannot determine the
        // real interval).
        .refine(
            move |input| absent(input, "intervalUnit") == absent(input, "interval"),
            RefineParams::new()
                .message("intervalUnit and interval must be set together")
                .path(key("interval")),
        )
        // The period carrier conflicts with the one-time relative delay; both together are
        // forbidden.
        .refine(
            move |input| absent(input, "intervalUnit") || absent(input, "relativeDelayMinutes"),
            RefineParams::new()
                .message("intervalUnit cannot combine with a relative delayMinutes")
                .path(key("intervalUnit")),
        )
        .refine(
            move |input| {
                absent(input, "intervalUnit") || input.get("recurring") != Some(&Value::Bool(false))
            },
            RefineParams::new()
                .message(
                    "intervalUnit is a recurring carrier and cannot combine with recurring=false",
                )
                .path(key("recurring")),
        )
        .refine(
            move |input| absent(input, "intervalUnit") || absent(input, "maxRuns"),
            RefineParams::new()
                .message("intervalUnit is a recurring carrier and cannot combine with maxRuns")
                .path(key("maxRuns")),
        )
    )
}

/// The type inferred from [`zcode_automation_create_params_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomationCreateProtocolParams {
    /// The title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The cron expression.
    pub cron_expr: String,
    /// A one-time delay in minutes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_delay_minutes: Option<u64>,
    /// The prompt.
    pub prompt: String,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_selection: Option<ModelSelection>,
    /// The task mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<ZCodeTaskMode>,
    /// The task it runs in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_task_id: Option<String>,
    /// Where bot results are delivered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_delivery_target: Option<ZCodeAutomationBotDeliveryTarget>,
    /// Whether it repeats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurring: Option<bool>,
    /// The most runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_runs: Option<u64>,
    /// The unit of the period carrier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_unit: Option<ZCodeAutomationIntervalUnit>,
    /// The size of the period.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<u64>,
}

/// The schema of the result of an automation creation.
pub fn zcode_automation_create_result_schema() -> Schema {
    cached!(object([("automation", zcode_automation_protocol_schema())]).strict())
}

/// One automation, the result of a creation or update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeAutomationResult {
    /// The automation.
    pub automation: ZCodeAutomationProtocol,
}

/// The type inferred from [`zcode_automation_create_result_schema`].
pub type ZCodeAutomationCreateProtocolResult = ZCodeAutomationResult;

/// The schema of the parameters of an automation update.
pub fn zcode_automation_update_params_schema() -> Schema {
    use zc_schema::RefineParams;
    let absent = |value: &Value, name: &str| value.get(name).is_none();
    let recurring_true = |value: &Value| value.get("recurring") == Some(&Value::Bool(true));
    cached!(
        object([
            ("automationId", non_empty_string()),
            ("title", non_empty_string().optional()),
            ("cronExpr", non_empty_string().optional()),
            ("prompt", non_empty_string().optional()),
            ("recurring", boolean().optional()),
            ("maxRuns", number().int().positive().nullable().optional()),
            // The custom repeat carrier of the session side (same meaning as for create).
            (
                "intervalUnit",
                zcode_automation_interval_unit_schema().optional(),
            ),
            ("interval", number().int().min(1).max(200).optional()),
        ])
        .strict()
        .refine(
            move |input| {
                ["title", "cronExpr", "prompt", "recurring", "maxRuns", "intervalUnit"]
                    .iter()
                    .any(|name| !absent(input, name))
            },
            "automation update requires at least one field",
        )
        .refine(
            move |input| input.get("maxRuns") != Some(&Value::Null) || recurring_true(input),
            RefineParams::new()
                .message("clearing maxRuns requires recurring=true")
                .path(key("maxRuns")),
        )
        .refine(
            move |input| {
                !recurring_true(input) || !input.get("maxRuns").is_some_and(Value::is_number)
            },
            RefineParams::new()
                .message("recurring=true cannot be combined with a numeric maxRuns")
                .path(key("maxRuns")),
        )
        // intervalUnit and interval must be submitted as a pair (same meaning as for create).
        .refine(
            move |input| absent(input, "intervalUnit") == absent(input, "interval"),
            RefineParams::new()
                .message("intervalUnit and interval must be set together")
                .path(key("interval")),
        )
        .refine(
            move |input| {
                absent(input, "intervalUnit") || input.get("recurring") != Some(&Value::Bool(false))
            },
            RefineParams::new()
                .message(
                    "intervalUnit is a recurring carrier and cannot combine with recurring=false",
                )
                .path(key("recurring")),
        )
        .refine(
            move |input| {
                absent(input, "intervalUnit")
                    || absent(input, "maxRuns")
                    || (input.get("maxRuns") == Some(&Value::Null) && recurring_true(input))
            },
            RefineParams::new()
                .message(
                    "intervalUnit is a recurring carrier and only allows maxRuns=null with recurring=true",
                )
                .path(key("maxRuns")),
        )
    )
}

/// The type inferred from [`zcode_automation_update_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomationUpdateProtocolParams {
    /// The automation.
    pub automation_id: String,
    /// The new title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The new cron expression.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cron_expr: Option<String>,
    /// The new prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// Whether it repeats.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurring: Option<bool>,
    /// The most runs; `null` clears the limit.
    #[serde(default, skip_serializing_if = "zc_json::Maybe::is_absent")]
    pub max_runs: zc_json::Maybe<u64>,
    /// The unit of the period carrier.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval_unit: Option<ZCodeAutomationIntervalUnit>,
    /// The size of the period.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interval: Option<u64>,
}

/// The schema of the result of an automation update.
pub fn zcode_automation_update_result_schema() -> Schema {
    cached!(object([("automation", zcode_automation_protocol_schema())]).strict())
}

/// The type inferred from [`zcode_automation_update_result_schema`].
pub type ZCodeAutomationUpdateProtocolResult = ZCodeAutomationResult;

/// The schema of the parameters of the automation list.
pub fn zcode_automation_list_params_schema() -> Schema {
    cached!(object(Vec::<(&str, Schema)>::new()).strict())
}

/// An empty parameter object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ZCodeEmptyParams {}

/// The type inferred from [`zcode_automation_list_params_schema`].
pub type ZCodeAutomationListProtocolParams = ZCodeEmptyParams;

/// The schema of the automation list.
pub fn zcode_automation_list_result_schema() -> Schema {
    cached!(object([("automations", array(zcode_automation_protocol_schema()))]).strict())
}

/// The type inferred from [`zcode_automation_list_result_schema`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZCodeAutomationListProtocolResult {
    /// The automations.
    pub automations: Vec<ZCodeAutomationProtocol>,
}

/// The schema of the parameters of an automation task binding check.
pub fn zcode_automation_check_task_binding_params_schema() -> Schema {
    cached!(object([("targetTaskId", non_empty_string())]).strict())
}

/// The type inferred from [`zcode_automation_check_task_binding_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomationCheckTaskBindingProtocolParams {
    /// The task.
    pub target_task_id: String,
}

/// The schema of the result of an automation task binding check.
pub fn zcode_automation_check_task_binding_result_schema() -> Schema {
    cached!(object([("bound", boolean())]).strict())
}

/// The type inferred from [`zcode_automation_check_task_binding_result_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeAutomationCheckTaskBindingProtocolResult {
    /// Whether an automation is bound to the task.
    pub bound: bool,
}

/// The schema of the parameters of an automation deletion.
pub fn zcode_automation_delete_params_schema() -> Schema {
    cached!(object([("automationId", non_empty_string())]).strict())
}

/// The type inferred from [`zcode_automation_delete_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeAutomationDeleteProtocolParams {
    /// The automation.
    pub automation_id: String,
}

/// The schema of the result of an automation deletion.
pub fn zcode_automation_delete_result_schema() -> Schema {
    cached!(object([("deleted", boolean())]).strict())
}

/// The type inferred from [`zcode_automation_delete_result_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeAutomationDeleteProtocolResult {
    /// Whether it was deleted.
    pub deleted: bool,
}

// Off-Peak (idle-time tasks) creation within a session: a sibling of automation (an
// independent domain; marks and tables are never shared). The workspace is injected by the host
// from the current session and is not a protocol parameter (symmetric to automation/create).
// permissionMode offers only the four product levels (D29-4); defaults are resolved on the host
// (D49-4: yolo / last of allowed_models / highest reasoning level). Z.ai account feature: kept
// as data shapes only.
/// The schema of the permission mode of an Off-Peak task.
pub fn zcode_off_peak_permission_mode_schema() -> Schema {
    cached!(enum_(ZCodeOffPeakProtocolPermissionMode::VALUES))
}

crate::wire_string_enum! {
    /// The type inferred from [`zcode_off_peak_permission_mode_schema`].
    pub enum ZCodeOffPeakProtocolPermissionMode {
        /// Build.
        Build = "build",
        /// Edit.
        Edit = "edit",
        /// Plan.
        Plan = "plan",
        /// Everything allowed.
        Yolo = "yolo",
        /// Guarded.
        Guarded = "guarded",
    }
}

/// The schema of the parameters of an Off-Peak task creation.
pub fn zcode_off_peak_create_params_schema() -> Schema {
    cached!(
        object([
            ("title", non_empty_string()),
            ("prompt", non_empty_string()),
            (
                "permissionMode",
                zcode_off_peak_permission_mode_schema().optional(),
            ),
            ("model", non_empty_string().optional()),
            ("thoughtLevel", non_empty_string().optional()),
            // A creation within a session binds the current session (like targetTaskId of
            // automation/create); filled in by the CLI port.
            ("boundSessionId", non_empty_string().optional()),
        ])
        .strict()
    )
}

/// The type inferred from [`zcode_off_peak_create_params_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeOffPeakCreateProtocolParams {
    /// The title.
    pub title: String,
    /// The prompt.
    pub prompt: String,
    /// The permission mode.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<ZCodeOffPeakProtocolPermissionMode>,
    /// The model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The reasoning level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thought_level: Option<String>,
    /// The session the task is bound to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bound_session_id: Option<String>,
}

// The task snapshot of the protocol: the minimal field set of the turn-end card and OffPeakList.
// serverTicketId is not exposed (it must not cross the boundary).
/// The schema of the snapshot of an Off-Peak task.
pub fn zcode_off_peak_task_snapshot_schema() -> Schema {
    cached!(
        object([
            ("offPeakTaskId", non_empty_string()),
            ("title", string()),
            ("status", enum_(ZCodeOffPeakTaskStatus::VALUES)),
            ("queuePosition", number().int().positive().optional()),
            ("sessionId", non_empty_string().optional()),
            ("createdAt", number().int().nonnegative()),
        ])
        .strict()
    )
}

crate::wire_string_enum! {
    /// The state of an Off-Peak task.
    pub enum ZCodeOffPeakTaskStatus {
        /// Queued.
        Queued = "queued",
        /// Paused.
        Paused = "paused",
        /// Running.
        Running = "running",
        /// Completed.
        Completed = "completed",
        /// Failed.
        Failed = "failed",
        /// Cancelled.
        Cancelled = "cancelled",
    }
}

/// The type inferred from [`zcode_off_peak_task_snapshot_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeOffPeakTaskProtocolSnapshot {
    /// The task.
    pub off_peak_task_id: String,
    /// The title.
    pub title: String,
    /// The state.
    pub status: ZCodeOffPeakTaskStatus,
    /// The position in the queue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queue_position: Option<u64>,
    /// The session it runs in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// When it was created (milliseconds).
    pub created_at: u64,
}

// The failure classification is kept across the protocol (mirrors the discriminated union of
// OffPeakTaskCreateResult in shared; errors are never degraded to strings). A failed allow list
// precheck of the model reuses the client_validation class with errorCode "model_not_allowed"
// and does not extend the class enum.
/// The schema of the result of an Off-Peak task creation.
pub fn zcode_off_peak_create_result_schema() -> Schema {
    cached!(discriminated_union(
        "ok",
        vec![
            object([
                ("ok", literal(true)),
                ("task", zcode_off_peak_task_snapshot_schema()),
            ])
            .strict(),
            object([
                ("ok", literal(false)),
                ("failureStage", enum_(ZCodeOffPeakFailureStage::VALUES)),
                ("errorCategory", enum_(ZCodeOffPeakErrorCategory::VALUES)),
                ("errorCode", string()),
            ])
            .strict(),
        ],
    ))
}

crate::wire_string_enum! {
    /// Where an Off-Peak task creation failed.
    pub enum ZCodeOffPeakFailureStage {
        /// The client check.
        ClientValidation = "client_validation",
        /// The ticket request.
        TicketRequest = "ticket_request",
        /// The local write.
        LocalPersist = "local_persist",
    }
}

crate::wire_string_enum! {
    /// The class of an Off-Peak task creation failure.
    pub enum ZCodeOffPeakErrorCategory {
        /// The client check.
        ClientValidation = "client_validation",
        /// Not eligible (3101).
        Eligibility3101 = "eligibility_3101",
        /// Out of quota (3103).
        Quota3103 = "quota_3103",
        /// The network.
        Network = "network",
        /// An invalid response.
        InvalidResponse = "invalid_response",
        /// The local write.
        LocalPersist = "local_persist",
        /// Unknown.
        Unknown = "unknown",
    }
}

/// A created Off-Peak task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeOffPeakCreated {
    /// Always true.
    pub ok: True,
    /// The task.
    pub task: ZCodeOffPeakTaskProtocolSnapshot,
}

/// A failed Off-Peak task creation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeOffPeakCreateFailure {
    /// Always false.
    pub ok: False,
    /// Where it failed.
    pub failure_stage: ZCodeOffPeakFailureStage,
    /// The class of the failure.
    pub error_category: ZCodeOffPeakErrorCategory,
    /// The error code.
    pub error_code: String,
}

/// The type inferred from [`zcode_off_peak_create_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ZCodeOffPeakCreateProtocolResult {
    /// Created.
    Created(ZCodeOffPeakCreated),
    /// The failure.
    Failed(ZCodeOffPeakCreateFailure),
}

/// The schema of the parameters of the Off-Peak task list.
pub fn zcode_off_peak_list_params_schema() -> Schema {
    cached!(object(Vec::<(&str, Schema)>::new()).strict())
}

/// The type inferred from [`zcode_off_peak_list_params_schema`].
pub type ZCodeOffPeakListProtocolParams = ZCodeEmptyParams;

/// The schema of the Off-Peak task list.
pub fn zcode_off_peak_list_result_schema() -> Schema {
    cached!(object([("tasks", array(zcode_off_peak_task_snapshot_schema()))]).strict())
}

/// The type inferred from [`zcode_off_peak_list_result_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZCodeOffPeakListProtocolResult {
    /// The tasks.
    pub tasks: Vec<ZCodeOffPeakTaskProtocolSnapshot>,
}

/// Declares the method table once: the [`ZCodeProtocolMethod`] enum (one variant per method,
/// serialised as the method name), the [`ZCodeProtocolMethods`] struct (one field per TypeScript
/// key) and the [`ZCODE_PROTOCOL_METHODS`] constant that fills it.
macro_rules! protocol_methods {
    ($($(#[$meta:meta])* $field:ident: $variant:ident = $name:literal,)+) => {
        crate::wire_string_enum! {
            /// A method of the ZCode Protocol (`ZCodeProtocolMethod`, the values of
            /// `zcodeProtocolMethods`).
            pub enum ZCodeProtocolMethod {
                $($(#[$meta])* $variant = $name,)+
            }
        }

        /// The method table (`zcodeProtocolMethods`), keyed like the TypeScript object.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub struct ZCodeProtocolMethods {
            $($(#[$meta])* pub $field: ZCodeProtocolMethod,)+
        }

        /// The method table.
        pub const ZCODE_PROTOCOL_METHODS: ZCodeProtocolMethods = ZCodeProtocolMethods {
            $($field: ZCodeProtocolMethod::$variant,)+
        };
    };
}

protocol_methods! {
    /// The runtime capabilities.
    runtime_capabilities: RuntimeCapabilities = "runtime/capabilities",
    /// A Computer Use operation event.
    computer_use_operation_event: ComputerUseOperationEvent = "computer-use/operation-event",
    /// Create a session.
    session_create: SessionCreate = "session/create",
    /// Resume a session.
    session_resume: SessionResume = "session/resume",
    /// List sessions.
    session_list: SessionList = "session/list",
    /// List the subagents of a session.
    session_subagents: SessionSubagents = "session/subagents",
    /// Request the runtime preferences of a session.
    session_request_runtime_preferences: SessionRequestRuntimePreferences =
        "session/requestRuntimePreferences",
    /// Read the subagent runtime configuration.
    subagents_read_runtime_config: SubagentsReadRuntimeConfig = "subagents/readRuntimeConfig",
    /// Read a session.
    session_read: SessionRead = "session/read",
    /// Read the messages of a session.
    session_messages: SessionMessages = "session/messages",
    /// Read the events of a session.
    session_events: SessionEvents = "session/events",
    /// Debug a session.
    session_debug: SessionDebug = "session/debug",
    /// Subscribe to a session.
    session_subscribe: SessionSubscribe = "session/subscribe",
    /// Partly deprecated: the main send path moved to v4 sendText; only the attachment fallback
    /// branch of the adapter still uses it (the v4 attachmentRef upload/storage command surface
    /// is not modelled), to be removed once that command surface lands.
    session_send: SessionSend = "session/send",
    /// Deprecated: the host client method is deleted (stop moved to the v4 stop command). The
    /// wire case stays for compatibility (the transport bypass list still refers to it) and goes
    /// with the old vocabulary as a whole.
    session_stop: SessionStop = "session/stop",
    /// Deprecated: the host client method is deleted (moved to the v4 cancelBackgroundWork
    /// command). The wire case stays for compatibility and goes with the old vocabulary.
    session_cancel_background_task: SessionCancelBackgroundTask = "session/cancelBackgroundTask",
    /// Deprecated: the host client method is deleted (the native v4 forkAssistant handler calls
    /// the server-operations.forkSession op directly through the forkSessionAtMessage hook). The
    /// wire case and the fork params/result schemas stay as the live surface of the op; the fork
    /// record is rewritten natively in v4.
    session_fork: SessionFork = "session/fork",
    /// Compact a session.
    session_compact: SessionCompact = "session/compact",
    /// A goal action.
    session_goal: SessionGoal = "session/goal",
    /// Close a session.
    session_close: SessionClose = "session/close",
    /// setModel is still used by the old desktop path of zcodeSessionService; the replayable
    /// switchModelConfig resolves the Selection directly from the target Environment Registry.
    session_set_model: SessionSetModel = "session/setModel",
    /// The reasoning depth / mode of the replayable facade moved to v4 switchModelConfig /
    /// switchCollaborationMode; what is left is zcodeSessionService (the old desktop path,
    /// cleared when the desktop v4 UI closes) and the auto value of setMode (the v4 value domain
    /// deliberately excludes auto).
    session_set_thought_level: SessionSetThoughtLevel = "session/setThoughtLevel",
    /// Change the mode of a session.
    session_set_mode: SessionSetMode = "session/setMode",
    /// Read the presentation of a workspace.
    workspace_read_presentation: WorkspaceReadPresentation = "workspace/readPresentation",
    /// Grant trust to workspace hooks.
    workspace_hook_trust_grant: WorkspaceHookTrustGrant = "workspace/hooks/trustGrant",
    /// The process-level Account Provider Config, kept apart from the workspace run directory.
    provider_update_account_config: ProviderUpdateAccountConfig = "provider/updateAccountConfig",
    /// Refresh the provider registry.
    provider_refresh_registry: ProviderRefreshRegistry = "provider/refreshRegistry",
    /// Update the interaction preferences.
    workspace_update_interaction_preferences: WorkspaceUpdateInteractionPreferences =
        "workspace/updateInteractionPreferences",
    /// Update the model I/O preferences.
    workspace_update_model_io_preferences: WorkspaceUpdateModelIoPreferences =
        "workspace/updateModelIoPreferences",
    /// The Off-Peak tool surface gate is a workspace-level fact (gray release + local/remote),
    /// synced by the host when the agent is ready; the CLI reads it for legacy create/resume and
    /// v4 cold resume alike. An older CLI answers method-not-found and the host ignores it.
    workspace_update_off_peak_tool_policy: WorkspaceUpdateOffPeakToolPolicy =
        "workspace/updateOffPeakToolPolicy",
    /// The gray release gate of dynamic workflows: the same sync pattern as Off-Peak.
    workspace_update_dynamic_workflow_policy: WorkspaceUpdateDynamicWorkflowPolicy =
        "workspace/updateDynamicWorkflowPolicy",
    /// The LLM execution surface is in the CLI and a direct connection is not possible; only
    /// used inside services (commit messages), to be removed once the v4 workspace query /
    /// command surface covers it.
    workspace_generate_text: WorkspaceGenerateText = "workspace/generateText",
    /// Cancel a workspace text generation.
    workspace_cancel_generate_text: WorkspaceCancelGenerateText = "workspace/cancelGenerateText",
    /// Test the connectivity of a model.
    provider_test_model_connectivity: ProviderTestModelConnectivity =
        "provider/testModelConnectivity",
    /// List MCP servers.
    mcp_list: McpList = "mcp/list",
    /// Read an MCP resource.
    mcp_read_resource: McpReadResource = "mcp/readResource",
    /// Open an MCP app instance.
    mcp_ui_open_instance: McpUiOpenInstance = "mcp/uiOpenInstance",
    /// Close an MCP app instance.
    mcp_ui_close_instance: McpUiCloseInstance = "mcp/uiCloseInstance",
    /// Validate an MCP app instance.
    mcp_ui_validate_instance: McpUiValidateInstance = "mcp/uiValidateInstance",
    /// A sampling request of a plugin page.
    mcp_ui_sampling: McpUiSampling = "mcp/uiSampling",
    /// Cancel a sampling request of a plugin page.
    mcp_ui_cancel_sampling: McpUiCancelSampling = "mcp/uiCancelSampling",
    /// A tool call of a plugin page.
    mcp_ui_call_tool: McpUiCallTool = "mcp/uiCallTool",
    /// Cancel a tool call of a plugin page.
    mcp_ui_cancel_call: McpUiCancelCall = "mcp/uiCancelCall",
    /// A resource read of a plugin page.
    mcp_ui_read_resource: McpUiReadResource = "mcp/uiReadResource",
    /// A resource list of a plugin page.
    mcp_ui_list_resources: McpUiListResources = "mcp/uiListResources",
    /// A resource template list of a plugin page.
    mcp_ui_list_resource_templates: McpUiListResourceTemplates = "mcp/uiListResourceTemplates",
    /// Subscribe to a resource.
    mcp_ui_subscribe_resource: McpUiSubscribeResource = "mcp/uiSubscribeResource",
    /// Unsubscribe from a resource.
    mcp_ui_unsubscribe_resource: McpUiUnsubscribeResource = "mcp/uiUnsubscribeResource",
    /// App-Provided Tools: page tool registration / unregistration, and claiming / resolving the
    /// calls of the model (mailbox delivery goes through v4 live deltas).
    mcp_ui_register_app_tools: McpUiRegisterAppTools = "mcp/uiRegisterAppTools",
    /// Unregister app tools.
    mcp_ui_unregister_app_tools: McpUiUnregisterAppTools = "mcp/uiUnregisterAppTools",
    /// Claim an app tool call.
    mcp_ui_claim_app_tool_call: McpUiClaimAppToolCall = "mcp/uiClaimAppToolCall",
    /// Resolve an app tool call.
    mcp_ui_resolve_app_tool_call: McpUiResolveAppToolCall = "mcp/uiResolveAppToolCall",
    /// List plugins.
    plugins_list: PluginsList = "plugins/list",
    /// The plugin reference catalog.
    plugins_reference_catalog: PluginsReferenceCatalog = "plugins/referenceCatalog",
    /// List plugin UI surfaces.
    plugins_list_ui_surfaces: PluginsListUiSurfaces = "plugins/listUiSurfaces",
    /// The plugin reference catalog with categories.
    plugins_reference_catalog_with_category: PluginsReferenceCatalogWithCategory =
        "plugins/referenceCatalogWithCategory",
    /// The skill reference catalog.
    skills_reference_catalog: SkillsReferenceCatalog = "skills/referenceCatalog",
    /// The GUI hub of saved workflows: workspace-level, without a session.
    workflows_list: WorkflowsList = "workflows/list",
    /// Read a saved workflow.
    workflows_get: WorkflowsGet = "workflows/get",
    /// Update the metadata of a saved workflow.
    workflows_update_meta: WorkflowsUpdateMeta = "workflows/updateMeta",
    /// Delete a saved workflow.
    workflows_delete: WorkflowsDelete = "workflows/delete",
    /// The run history of saved workflows.
    workflows_runs: WorkflowsRuns = "workflows/runs",
    /// Move the file of the same name between the project and the global scope.
    workflows_move: WorkflowsMove = "workflows/move",
    /// The "save directly" and "saved" decision of the completion card
    /// (docs/dynamic-workflow/transcript-and-notifications.md): the first writes the script
    /// taken from the journal by runId, the second answers "which saved workflow this run
    /// corresponds to".
    workflows_save: WorkflowsSave = "workflows/save",
    /// Which saved workflow a run corresponds to.
    workflows_for_run: WorkflowsForRun = "workflows/forRun",
    /// Resolve a suggested plugin reference.
    plugins_resolve_suggested_reference: PluginsResolveSuggestedReference =
        "plugins/resolveSuggestedReference",
    /// Enable or disable a plugin.
    plugins_set_enabled: PluginsSetEnabled = "plugins/setEnabled",
    /// The plugin overview.
    plugins_overview: PluginsOverview = "plugins/overview",
    /// Add a plugin marketplace.
    plugins_marketplace_add: PluginsMarketplaceAdd = "plugins/marketplace/add",
    /// Remove a plugin marketplace.
    plugins_marketplace_remove: PluginsMarketplaceRemove = "plugins/marketplace/remove",
    /// Update plugin marketplaces.
    plugins_marketplace_update: PluginsMarketplaceUpdate = "plugins/marketplace/update",
    /// Install a plugin.
    plugins_install: PluginsInstall = "plugins/install",
    /// Cancel a plugin operation.
    plugins_cancel_operation: PluginsCancelOperation = "plugins/cancelOperation",
    /// Uninstall a plugin.
    plugins_uninstall: PluginsUninstall = "plugins/uninstall",
    /// Update a plugin.
    plugins_update: PluginsUpdate = "plugins/update",
    /// Restore a built-in plugin.
    plugins_restore_builtin: PluginsRestoreBuiltin = "plugins/restoreBuiltin",
    /// Configure a plugin.
    plugins_configure: PluginsConfigure = "plugins/configure",
    /// Reset the configuration of a plugin.
    plugins_reset_config: PluginsResetConfig = "plugins/resetConfig",
    /// Validate a plugin.
    plugins_validate: PluginsValidate = "plugins/validate",
    /// Describe a plugin.
    plugins_describe: PluginsDescribe = "plugins/describe",
    /// Create an automation.
    automation_create: AutomationCreate = "automation/create",
    /// Read a topic resource.
    topic_resource_read: TopicResourceRead = "topic/resource/read",
    /// A bot channel reply.
    channel_reply: ChannelReply = "bot/channel/reply",
    /// Cancel a topic resource read.
    topic_resource_cancel: TopicResourceCancel = "topic/resource/cancel",
    /// Update an automation.
    automation_update: AutomationUpdate = "automation/update",
    /// Check the automation binding of a task.
    automation_check_task_binding: AutomationCheckTaskBinding = "automation/checkTaskBinding",
    /// List automations.
    automation_list: AutomationList = "automation/list",
    /// Delete an automation.
    automation_delete: AutomationDelete = "automation/delete",
    /// Off-Peak creation within a session: an independent method family beside automation.
    off_peak_create: OffPeakCreate = "offPeak/create",
    /// List Off-Peak tasks.
    off_peak_list: OffPeakList = "offPeak/list",
    /// Deprecated: no host consumer is left (zcodeAgentService moved to v4/usage/stats); only
    /// the wire compatibility case of the CLI server remains, removed with the old vocabulary.
    usage_stats: UsageStats = "usage/stats",
    /// The ZCode Protocol exposes only session-first methods to the agent; a task is a UI
    /// projection concept and must not leak into method names. Deprecated: the host moved to
    /// v4/conversation/usage; removed later together with usage/stats.
    session_usage: SessionUsage = "session/usage",
    /// The resource manager: the CLI reports the pids and plugin ownership of its MCP child
    /// processes (memory only, no I/O); sampling happens on the Host.
    process_child_processes: ProcessChildProcesses = "process/childProcesses",
    /// Network capture of a process.
    process_network_capture: ProcessNetworkCapture = "process/networkCapture",
    /// Request a permission.
    interaction_request_permission: InteractionRequestPermission =
        "interaction/requestPermission",
    /// Request user input.
    interaction_request_user_input: InteractionRequestUserInput = "interaction/requestUserInput",
    /// Request the provider runtime headers.
    interaction_request_provider_runtime_headers: InteractionRequestProviderRuntimeHeaders =
        "interaction/requestProviderRuntimeHeaders",
    /// Request the official MCP authentication headers.
    interaction_request_official_mcp_auth_headers: InteractionRequestOfficialMcpAuthHeaders =
        "interaction/requestOfficialMcpAuthHeaders",
    /// Browser-use reverse requests are started by the agent; the host forwards them to the CDP
    /// executor in main.
    interaction_browser_list: InteractionBrowserList = "interaction/browserList",
    /// Run a browser-use command.
    interaction_browser_execute: InteractionBrowserExecute = "interaction/browserExecute",
}

/// The schema of an empty result.
pub fn zcode_protocol_empty_result_schema() -> Schema {
    cached!(object(Vec::<(&str, Schema)>::new()).strict())
}

/// The parameter and result schemas of one method (`ZCodeProtocolSessionMethodContract`).
#[derive(Debug, Clone, Copy)]
pub struct ZCodeProtocolSessionMethodContract {
    /// The schema of the parameters.
    pub params: fn() -> Schema,
    /// The schema of the result.
    pub result: fn() -> Schema,
}

const fn contract(
    params: fn() -> Schema,
    result: fn() -> Schema,
) -> ZCodeProtocolSessionMethodContract {
    ZCodeProtocolSessionMethodContract { params, result }
}

// The latest V4 main chain no longer depends on the old full method table; only the minimal
// contract set still used by compatibility tests and the browser broker is kept here, so that
// removed legacy methods are not brought back.
/// The method contracts (`zcodeProtocolSessionMethodContracts`), in TypeScript key order.
pub const ZCODE_PROTOCOL_SESSION_METHOD_CONTRACTS: &[(
    ZCodeProtocolMethod,
    ZCodeProtocolSessionMethodContract,
)] = {
    use ZCodeProtocolMethod as M;
    &[
        (
            M::McpUiOpenInstance,
            contract(
                zcode_mcp_ui_open_instance_params_schema,
                zcode_mcp_ui_open_instance_result_schema,
            ),
        ),
        (
            M::McpUiCloseInstance,
            contract(
                zcode_mcp_ui_close_instance_params_schema,
                zcode_mcp_ui_close_instance_result_schema,
            ),
        ),
        (
            M::McpUiValidateInstance,
            contract(
                zcode_mcp_ui_close_instance_params_schema,
                zcode_mcp_ui_resource_subscription_result_schema,
            ),
        ),
        (
            M::WorkspaceHookTrustGrant,
            contract(
                zcode_workspace_hook_trust_grant_params_schema,
                zcode_workspace_hook_trust_grant_result_schema,
            ),
        ),
        (
            M::McpList,
            contract(zcode_mcp_list_params_schema, zcode_mcp_list_result_schema),
        ),
        (
            M::McpReadResource,
            contract(
                zcode_mcp_read_resource_params_schema,
                zcode_mcp_read_resource_result_schema,
            ),
        ),
        (
            M::McpUiSampling,
            contract(
                zcode_mcp_ui_sampling_params_schema,
                zcode_mcp_ui_sampling_result_schema,
            ),
        ),
        (
            M::McpUiCancelSampling,
            contract(
                zcode_mcp_ui_cancel_sampling_params_schema,
                zcode_mcp_ui_cancel_call_result_schema,
            ),
        ),
        (
            M::McpUiCallTool,
            contract(
                zcode_mcp_ui_call_tool_params_schema,
                zcode_mcp_ui_call_tool_result_schema,
            ),
        ),
        (
            M::McpUiCancelCall,
            contract(
                zcode_mcp_ui_cancel_call_params_schema,
                zcode_mcp_ui_cancel_call_result_schema,
            ),
        ),
        (
            M::McpUiReadResource,
            contract(
                zcode_mcp_ui_read_resource_params_schema,
                zcode_mcp_ui_read_resource_result_schema,
            ),
        ),
        (
            M::McpUiListResources,
            contract(
                zcode_mcp_ui_list_resources_params_schema,
                zcode_mcp_ui_list_resources_result_schema,
            ),
        ),
        (
            M::McpUiListResourceTemplates,
            contract(
                zcode_mcp_ui_list_resources_params_schema,
                zcode_mcp_ui_list_resource_templates_result_schema,
            ),
        ),
        (
            M::McpUiSubscribeResource,
            contract(
                zcode_mcp_ui_resource_subscription_params_schema,
                zcode_mcp_ui_resource_subscription_result_schema,
            ),
        ),
        (
            M::McpUiUnsubscribeResource,
            contract(
                zcode_mcp_ui_resource_subscription_params_schema,
                zcode_mcp_ui_resource_subscription_result_schema,
            ),
        ),
        (
            M::McpUiRegisterAppTools,
            contract(
                zcode_mcp_ui_register_app_tools_params_schema,
                zcode_mcp_ui_register_app_tools_result_schema,
            ),
        ),
        (
            M::McpUiUnregisterAppTools,
            contract(
                zcode_mcp_ui_unregister_app_tools_params_schema,
                zcode_mcp_ui_unregister_app_tools_result_schema,
            ),
        ),
        (
            M::McpUiClaimAppToolCall,
            contract(
                zcode_mcp_ui_claim_app_tool_call_params_schema,
                zcode_mcp_ui_app_tool_accepted_result_schema,
            ),
        ),
        (
            M::McpUiResolveAppToolCall,
            contract(
                zcode_mcp_ui_resolve_app_tool_call_params_schema,
                zcode_mcp_ui_app_tool_accepted_result_schema,
            ),
        ),
        (
            M::InteractionBrowserList,
            contract(
                zcode_browser_list_params_schema,
                zcode_browser_list_result_schema,
            ),
        ),
        (
            M::InteractionBrowserExecute,
            contract(
                zcode_browser_execute_params_schema,
                zcode_browser_execute_result_schema,
            ),
        ),
    ]
};

// The independent storage command of the startup entry and its strict result schema, one
// contract shared with the CLI.
pub use crate::sqlite_migrations::contract::{
    STORAGE_MIGRATION_COMMAND, storage_migration_report_schema,
};

/// The private control frames of the storage preparation child process only; raw paths never
/// enter business events or telemetry.
pub fn zcode_storage_preparation_frame_schema() -> Schema {
    cached!(discriminated_union(
        "method",
        vec![
            object([
                ("method", literal("startup/storagePath")),
                (
                    "params",
                    object([("path", string().min(1).max(32768))]).strict(),
                ),
            ])
            .strict(),
            object([
                ("method", literal("startup/storagePrepared")),
                ("params", object(Vec::<(&str, Schema)>::new()).strict()),
            ])
            .strict(),
            object([
                ("method", literal("startup/storageState")),
                ("params", zcode_storage_startup_state_schema()),
            ])
            .strict(),
        ],
    ))
}

/// The frame that reports a ready storage path.
pub fn zcode_storage_path_ready_schema() -> Schema {
    cached!(
        object([
            ("method", literal("startup/storagePathReady")),
            ("reuse", boolean().optional()),
        ])
        .strict()
    )
}

// The group source is injected by a trusted Host; V4 commands and persisted input use the same
// run-time validation.
pub use crate::bots::{
    BotGroupInputSource, BotTopicHistoryBatch, BotTopicMessage, bot_group_input_source_schema,
    bot_identity_schema, bot_topic_context_schema, bot_topic_input_message_schema,
    bot_topic_message_schema,
};

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// The output of a parse that must succeed, printed in JavaScript key order.
    fn accept(schema: &Schema, input: Value) -> String {
        let parsed = schema
            .parse(&input)
            .expect("the reference accepts this input");
        zc_json::stringify::to_string(&parsed)
    }

    /// The issues of a parse that must fail, printed like `JSON.stringify(error.issues)`.
    fn reject(schema: &Schema, input: Value) -> String {
        let error = schema
            .parse(&input)
            .expect_err("the reference rejects this input");
        zc_json::stringify::to_string(&error.issues_json())
    }

    fn workspace() -> Value {
        json!({"workspacePath": "/w", "workspaceKey": "k"})
    }

    // Every expected string below was printed by lanes/o3/protocol_probe.ts under `./x js`.

    #[test]
    fn envelopes_match_the_reference() {
        assert_eq!(
            accept(
                &zcode_protocol_request_schema(),
                json!({"id": 1, "method": "session/read", "params": {"a": 1}})
            ),
            r#"{"id":1,"method":"session/read","params":{"a":1}}"#
        );
        assert_eq!(
            reject(
                &zcode_protocol_request_schema(),
                json!({"id": "x", "method": "  "})
            ),
            r#"[{"origin":"string","code":"too_small","minimum":1,"inclusive":true,"path":["method"],"message":"Too small: expected string to have >=1 characters"}]"#
        );
        assert_eq!(
            reject(
                &zcode_protocol_request_schema(),
                json!({"id": 1, "method": "m", "extra": true})
            ),
            r#"[{"code":"unrecognized_keys","keys":["extra"],"path":[],"message":"Unrecognized key: \"extra\""}]"#
        );
        assert_eq!(
            reject(
                &zcode_protocol_request_schema(),
                json!({"id": 1.5, "method": "m"})
            ),
            r#"[{"code":"invalid_union","errors":[[{"expected":"string","code":"invalid_type","path":[],"message":"Invalid input: expected string, received number"}],[{"expected":"int","format":"safeint","code":"invalid_type","path":[],"message":"Invalid input: expected int, received number"}]],"path":["id"],"message":"Invalid input"}]"#
        );
        assert_eq!(
            accept(
                &zcode_protocol_message_schema(),
                json!({"id": 2, "result": null})
            ),
            r#"{"id":2,"result":null}"#
        );
        assert_eq!(
            accept(
                &zcode_protocol_message_schema(),
                json!({"id": 2, "error": {"code": -32004, "message": "gone"}})
            ),
            r#"{"id":2,"error":{"code":-32004,"message":"gone"}}"#
        );
        assert_eq!(
            reject(&zcode_protocol_message_schema(), json!({"id": 2})),
            r#"[{"code":"invalid_union","errors":[[{"expected":"string","code":"invalid_type","path":["method"],"message":"Invalid input: expected string, received undefined"}],[{"expected":"string","code":"invalid_type","path":["method"],"message":"Invalid input: expected string, received undefined"},{"code":"unrecognized_keys","keys":["id"],"path":[],"message":"Unrecognized key: \"id\""}],[{"code":"invalid_type","expected":"nonoptional","path":["result"],"message":"Invalid input: expected nonoptional, received undefined"}],[{"expected":"object","code":"invalid_type","path":["error"],"message":"Invalid input: expected object, received undefined"}]],"path":[],"message":"Invalid input"}]"#
        );
    }

    #[test]
    fn envelope_types_round_trip_in_key_order() {
        let input = json!({"id": "r1", "method": "session/read", "params": null});
        let message: ZCodeProtocolMessage =
            zc_schema::typed::parse_as(&zcode_protocol_message_schema(), &input)
                .expect("a request");
        assert!(matches!(message, ZCodeProtocolMessage::Request(_)));
        assert_eq!(
            serde_json::to_string(&message).expect("serialises"),
            r#"{"id":"r1","method":"session/read","params":null}"#
        );
        let error = json!({"id": 3, "error": {"code": -32004, "message": "gone"}});
        let message: ZCodeProtocolMessage = serde_json::from_value(error).expect("an error");
        assert!(matches!(message, ZCodeProtocolMessage::Error(_)));
        assert_eq!(
            ZCODE_PROTOCOL_ERROR_CODES.session_unavailable, -32004,
            "the session-unavailable code"
        );
    }

    #[test]
    fn defaults_are_applied_like_the_reference() {
        assert_eq!(
            accept(
                &zcode_mcp_list_params_schema(),
                json!({"workspace": workspace()})
            ),
            r#"{"workspace":{"workspacePath":"/w","workspaceKey":"k"},"mode":"connect"}"#
        );
        assert_eq!(
            accept(
                &zcode_session_subscribe_params_schema(),
                json!({"sessionId": "s", "deliveryKind": "desktop-continuous"})
            ),
            r#"{"sessionId":"s","deliveryKind":"desktop-continuous","includeSnapshot":false}"#
        );
        assert_eq!(
            accept(
                &zcode_session_subagents_params_schema(),
                json!({"sessionId": "s"})
            ),
            r#"{"sessionId":"s","endedLimit":20}"#
        );
        assert_eq!(
            accept(
                &zcode_session_fork_params_schema(),
                json!({"sessionId": "s"})
            ),
            r#"{"sessionId":"s","target":{"kind":"latestCheckpoint"}}"#
        );
        assert_eq!(
            accept(
                &zcode_session_runtime_preferences_result_schema(),
                json!({"nativeSearchEnhancementsEnabled": true})
            ),
            r#"{"nativeSearchEnhancementsEnabled":true,"toolSearchMode":"off","memoryEnabled":false,"askUserQuestionAutoResolutionEnabled":true,"modelContextBudgetStrategy":"preflight-v1"}"#
        );
        assert_eq!(
            accept(
                &zcode_plugin_reference_catalog_entry_schema(),
                json!({
                    "pluginId": "p", "name": "n", "marketplace": "m", "enabled": true,
                    "conflictingPluginIds": [], "skillQualifiedNames": [], "mcpServerNames": []
                })
            ),
            r#"{"pluginId":"p","name":"n","marketplace":"m","enabled":true,"conflictingPluginIds":[],"skillQualifiedNames":[],"mcpServerNames":[],"subagentNames":[]}"#
        );
    }

    #[test]
    fn refinements_match_the_reference() {
        assert_eq!(
            reject(
                &zcode_session_send_params_schema(),
                json!({"sessionId": "s", "content": "hi", "automationId": "a", "offPeakTaskId": "o"})
            ),
            r#"[{"code":"custom","message":"automationId and offPeakTaskId are mutually exclusive","path":[]}]"#
        );
        assert_eq!(
            reject(
                &zcode_session_send_params_schema(),
                json!({"sessionId": "s", "content": "hi", "offPeakRunType": "init"})
            ),
            r#"[{"code":"custom","message":"offPeakRunType requires offPeakTaskId","path":["offPeakRunType"]}]"#
        );
        assert_eq!(
            reject(
                &zcode_automation_create_params_schema(),
                json!({"cronExpr": "* * * * *", "prompt": "p", "intervalUnit": "daily"})
            ),
            r#"[{"code":"custom","path":["interval"],"message":"intervalUnit and interval must be set together"}]"#
        );
        assert_eq!(
            reject(
                &zcode_automation_update_params_schema(),
                json!({"automationId": "a"})
            ),
            r#"[{"code":"custom","path":[],"message":"automation update requires at least one field"}]"#
        );
        assert_eq!(
            reject(
                &zcode_automation_update_params_schema(),
                json!({"automationId": "a", "maxRuns": null})
            ),
            r#"[{"code":"custom","path":["maxRuns"],"message":"clearing maxRuns requires recurring=true"}]"#
        );
        assert_eq!(
            reject(
                &zcode_workspace_generate_text_params_schema(),
                json!({
                    "workspace": workspace(),
                    "selection": {"providerId": "p", "modelId": "m"},
                    "querySource": "q"
                })
            ),
            r#"[{"code":"custom","path":[],"message":"prompt 或 messages 至少需要提供一个"}]"#
        );
        assert_eq!(
            reject(
                &zcode_plugins_resolve_suggested_reference_result_schema(),
                json!({"stableId": "s", "status": "ready", "diagnostics": []})
            ),
            r#"[{"code":"custom","message":"actionable suggested Plugin results require trusted install identity","path":[]}]"#
        );
        assert_eq!(
            reject(
                &zcode_storage_startup_state_schema(),
                json!({
                    "schemaVersion": 1, "attemptId": "a", "sequence": 1, "databaseId": "d",
                    "databaseKind": "session", "phase": "failed", "elapsedMs": 3
                })
            ),
            r#"[{"code":"custom","message":"failed requires errorCode","path":[]}]"#
        );
        assert_eq!(
            reject(
                &zcode_tool_updated_event_payload_schema(),
                json!({
                    "toolCallId": "t", "kind": "result", "duration": 1,
                    "result": {"display": {"kind": "bash_output", "output": 1, "truncated": false}}
                })
            ),
            r#"[{"expected":"string","code":"invalid_type","path":["result","display","output"],"message":"Invalid input: expected string, received number"}]"#
        );
        assert_eq!(
            reject(
                &zcode_topic_resource_relay_metadata_schema(),
                json!({
                    "fileName": "f", "mime": "m", "bytes": 0, "totalChunks": 1000,
                    "checksum": format!("sha256:{}", "a".repeat(64))
                })
            ),
            r#"[{"origin":"number","code":"too_big","maximum":54,"inclusive":true,"path":["totalChunks"],"message":"Too big: expected number to be <=54"}]"#
        );
    }

    #[test]
    fn discriminated_unions_keep_their_key_order() {
        let team = json!({
            "type": "zhipu-account", "family": "zai", "planKind": "team-coding-plan",
            "productId": "p", "organizationId": "o", "projectId": "j"
        });
        assert_eq!(
            accept(&zcode_account_access_schema(), team.clone()),
            r#"{"type":"zhipu-account","family":"zai","planKind":"team-coding-plan","productId":"p","organizationId":"o","projectId":"j"}"#
        );
        let typed: ZCodeAccountAccess = serde_json::from_value(team.clone()).expect("team access");
        assert!(matches!(typed, ZCodeAccountAccess::TeamCodingPlan(_)));
        assert_eq!(
            serde_json::to_value(&typed)
                .expect("serialises")
                .to_string(),
            team.to_string()
        );
        assert_eq!(
            reject(
                &zcode_account_access_schema(),
                json!({"type": "zhipu-account", "family": "zai", "planKind": "x"})
            ),
            r#"[{"code":"invalid_union","errors":[],"note":"No matching discriminator","discriminator":"planKind","options":["start-plan","individual-coding-plan","team-coding-plan"],"path":["planKind"],"message":"Invalid discriminator value. Expected 'start-plan' | 'individual-coding-plan' | 'team-coding-plan'"}]"#
        );
        let crash = json!({
            "arch": "x64", "occurredAt": 1, "platform": "linux", "kind": "process_crash",
            "mcpId": "custom:0123456789ab", "mcpInstanceId": "i", "mcpIsolation": "session",
            "mcpSource": "custom", "affectedSessionCount": 0, "exitCode": null, "signal": null,
            "uptimeMs": 5
        });
        assert_eq!(
            accept(&zcode_mcp_telemetry_event_schema(), crash.clone()),
            r#"{"arch":"x64","occurredAt":1,"platform":"linux","kind":"process_crash","mcpId":"custom:0123456789ab","mcpInstanceId":"i","mcpIsolation":"session","mcpSource":"custom","affectedSessionCount":0,"exitCode":null,"signal":null,"uptimeMs":5}"#
        );
        let event: ZCodeMcpTelemetryEvent = serde_json::from_value(crash.clone()).expect("crash");
        assert!(matches!(event, ZCodeMcpTelemetryEvent::ProcessCrash(_)));
        assert_eq!(
            serde_json::to_value(&event)
                .expect("serialises")
                .to_string(),
            crash.to_string()
        );
        let failure = json!({"ok": false, "reason": "not_found"});
        assert_eq!(
            accept(&zcode_workflows_get_result_schema(), failure.clone()),
            r#"{"ok":false,"reason":"not_found"}"#
        );
        let typed: ZCodeWorkflowsGetResult = serde_json::from_value(failure).expect("failure");
        assert!(matches!(typed, ZCodeWorkflowsGetResult::Failed(_)));
    }

    #[test]
    fn method_tables_match_the_reference() {
        assert_eq!(ZCodeProtocolMethod::ALL.len(), 100);
        assert_eq!(ZCODE_PROTOCOL_SESSION_METHOD_CONTRACTS.len(), 21);
        assert_eq!(
            ZCODE_PROTOCOL_METHODS.channel_reply.as_str(),
            "bot/channel/reply"
        );
        assert_eq!(
            serde_json::to_value(ZCodeProtocolMethod::WorkspaceHookTrustGrant).expect("serialises"),
            json!("workspace/hooks/trustGrant")
        );
        let mut names: Vec<&str> = ZCodeProtocolMethod::VALUES.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 100, "method names are unique");
        assert_eq!(
            ZCODE_PROTOCOL_NOTIFICATIONS.storage_startup,
            "startup/storageState"
        );
    }

    #[test]
    fn wire_record_keeps_input_order() {
        let input = json!({"b": 1, "a": 2});
        let record: WireRecord<u64> = serde_json::from_value(input).expect("a record");
        assert_eq!(record.get("a"), Some(&2));
        assert_eq!(
            serde_json::to_string(&record).expect("serialises"),
            r#"{"b":1,"a":2}"#
        );
        assert!(serde_json::from_value::<True>(json!(false)).is_err());
        assert!(serde_json::from_value::<False>(json!(false)).is_ok());
        assert!(serde_json::from_value::<One>(json!(2)).is_err());
    }

    fn debug_of<T: fmt::Debug + for<'de> Deserialize<'de>>(value: Value) -> String {
        format!("{:?}", serde_json::from_value::<T>(value).expect("a value"))
    }

    #[test]
    fn the_debug_texts_of_wire_types_hold_no_secret() {
        let secret = "invented-secret-0123";
        let entries = json!([{ "name": "KEY", "value": secret }]);
        let named = "{\"KEY\": 20 bytes}";
        let stdio = |command: &str, args: Value, env: Value| json!({ "name": "s", "command": command, "args": args, "env": env });
        let remote = |url: &str, headers: Value, oauth: Value| {
            json!({
                "name": "r", "type": "http", "url": url, "headers": headers, "oauth": oauth,
            })
        };
        let hook = |command: &str, args: Value| {
            json!({
                "event": "Stop", "type": "command", "command": command, "args": args,
                "sourcePath": "hooks.json", "runnable": true,
            })
        };
        let client = json!({
            "type": "client_credentials", "clientId": "id", "clientSecret": secret,
        });
        let address = format!("https://example.com/{secret}/mcp");
        let cases = [
            (
                "ZCodeProtocolMcpEntry.value",
                debug_of::<ZCodeProtocolMcpEntry>(entries[0].clone()),
                "name: \"KEY\", value: 20 bytes".to_string(),
            ),
            (
                "ZCodeProtocolMcpOAuth::ClientCredentials.client_secret",
                debug_of::<ZCodeProtocolMcpOAuth>(client.clone()),
                "client_id: \"id\", client_secret: \"present\"".to_string(),
            ),
            (
                "ZCodeProtocolMcpOAuth::AuthorizationCode.client_secret",
                debug_of::<ZCodeProtocolMcpOAuth>(json!({
                    "type": "authorization_code", "clientSecret": secret,
                })),
                "client_id: None, client_secret: \"present\"".to_string(),
            ),
            (
                "ZCodeProtocolMcpOAuth::AuthorizationCode.redirect_path",
                debug_of::<ZCodeProtocolMcpOAuth>(json!({
                    "type": "authorization_code", "redirectPath": secret,
                })),
                "client_secret: \"absent\", client_name: None, redirect_path: Some(20 bytes)"
                    .to_string(),
            ),
            (
                "ZCodeProtocolMcpStdioServer.command",
                debug_of::<ZCodeProtocolMcpStdioServer>(stdio(secret, json!([]), json!([]))),
                "command: 20 bytes, args: 0 []".to_string(),
            ),
            (
                "ZCodeProtocolMcpStdioServer.args",
                debug_of::<ZCodeProtocolMcpStdioServer>(stdio(
                    "c",
                    json!(["-k", secret]),
                    json!([]),
                )),
                "args: 2 [2 bytes, 20 bytes]".to_string(),
            ),
            (
                "ZCodeProtocolMcpStdioServer.env",
                debug_of::<ZCodeProtocolMcpStdioServer>(stdio("c", json!([]), entries.clone())),
                format!("env: {named}"),
            ),
            (
                "ZCodeProtocolMcpRemoteServer.url",
                debug_of::<ZCodeProtocolMcpRemoteServer>(remote(&address, json!([]), Value::Null)),
                "url: 44 bytes, headers: {}, oauth: None".to_string(),
            ),
            (
                "ZCodeProtocolMcpRemoteServer.headers",
                debug_of::<ZCodeProtocolMcpRemoteServer>(remote("u", entries.clone(), Value::Null)),
                format!("url: 1 bytes, headers: {named}"),
            ),
            (
                "ZCodeProtocolMcpRemoteServer.oauth",
                debug_of::<ZCodeProtocolMcpRemoteServer>(remote("u", json!([]), client)),
                "client_secret: \"present\"".to_string(),
            ),
            (
                "ZCodeProtocolMcpServer, a local server",
                debug_of::<ZCodeProtocolMcpServer>(stdio(secret, json!([secret]), entries.clone())),
                format!("command: 20 bytes, args: 1 [20 bytes], env: {named}"),
            ),
            (
                "ZCodeProtocolMcpServer, a remote server",
                debug_of::<ZCodeProtocolMcpServer>(remote(&address, entries, Value::Null)),
                format!("url: 44 bytes, headers: {named}"),
            ),
            (
                "ZCodeProviderRequestAuth.api_key",
                debug_of::<ZCodeProviderRequestAuth>(json!({ "apiKey": secret, "apiKeyId": "i" })),
                "api_key: \"present\", api_key_id: Some(\"i\")".to_string(),
            ),
            (
                "ZCodeProviderRequestAuth.headers",
                debug_of::<ZCodeProviderRequestAuth>(json!({ "headers": { "KEY": secret } })),
                format!("headers: Some({named})"),
            ),
            (
                "ZCodeProviderRuntimeHeadersApplied, the holder",
                debug_of::<ZCodeProviderRuntimeHeadersApplied>(json!({
                    "headersApplied": true,
                    "requestAuth": { "apiKey": secret, "headers": { "KEY": secret } },
                })),
                "api_key: \"present\"".to_string(),
            ),
            (
                "ZCodeOfficialMcpAuthHeadersGranted.headers",
                debug_of::<ZCodeOfficialMcpAuthHeadersGranted>(json!({
                    "ok": true, "headers": { "KEY": secret },
                })),
                format!("headers: {named}"),
            ),
            (
                "ZCodePluginHookDetail.command",
                debug_of::<ZCodePluginHookDetail>(hook(secret, Value::Null)),
                "command: 20 bytes, args: None".to_string(),
            ),
            (
                "ZCodePluginHookDetail.args",
                debug_of::<ZCodePluginHookDetail>(hook("c", json!([secret]))),
                "command: 1 bytes, args: Some(1 [20 bytes])".to_string(),
            ),
        ];
        let failed: Vec<&str> = cases
            .iter()
            .filter(|(_, text, part)| text.contains(secret) || !text.contains(part.as_str()))
            .map(|(name, _, _)| *name)
            .collect();
        assert!(
            failed.is_empty(),
            "{} of {} cases failed: {failed:#?}",
            failed.len(),
            cases.len()
        );
    }

    #[test]
    fn the_debug_text_of_a_relay_request_hides_its_authorization() {
        let id = "invented-authorization-0123";
        let cases = [
            ("an id", id, Value::Null, "present", "None"),
            (
                "an id and a trace",
                id,
                json!({ "traceId": "x" }),
                "present",
                "Some(ZCodeProtocolTrace { trace_id: Some(\"x\"), parent_id: None, \
                 span_id: None, traceparent: None })",
            ),
            ("an empty id", "", Value::Null, "absent", "None"),
        ];
        let mut failed = Vec::new();
        for (name, authorization, trace, shown, trace_text) in cases {
            let text = debug_of::<ZCodeTopicResourceRelayRequest>(json!({
                "requestId": "r",
                "taskId": "t",
                "inputId": "i",
                "authorizationId": authorization,
                "messageId": "m",
                "resourceIndex": 3,
                "workspacePath": "/work",
                "workspaceIdentity": "ssh://host/work",
                "remoteSessionId": "remote",
                "trace": trace,
            }));
            if text.contains(id) {
                failed.push((name, "holds the id"));
            }
            let whole = format!(
                "ZCodeTopicResourceRelayRequest {{ request_id: \"r\", task_id: \"t\", \
                 input_id: \"i\", authorization_id: \"{shown}\", message_id: \"m\", \
                 resource_index: 3, workspace_path: \"/work\", \
                 workspace_identity: \"ssh://host/work\", remote_session_id: \"remote\", \
                 trace: {trace_text} }}"
            );
            if text != whole {
                failed.push((name, "is another text"));
            }
        }
        assert!(failed.is_empty(), "failed: {failed:#?}");
    }
}
