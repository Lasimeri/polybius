//! Port of `packages/shared/src/conversation-share.ts`: the conversation share API contract
//! (share links, capabilities, preparation, upload, confirm, preview, continuation, errors).
//!
//! Each zod schema is a function returning a fresh `zc_schema::Schema`; the inferred types are
//! written out as serde structs. Inbound (non-strict) objects drop unknown keys on parse, as zod
//! does; outbound objects are `.strict()` and their structs deny unknown fields.
//! `.optional().catch(undefined)` is `.optional().catch_(null)` and the typed structs read that
//! `null` as an absent field (the crate convention, see zcode_protocol_v4/workflow_row_meta.rs).
//! `z.record(z.string(), ...)` keeps its key order as a JSON object map.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_net::url::Url;
use zc_regex::JsRegex;
use zc_schema::object::record;
use zc_schema::schema::{Schema, array, literal, number, object, string, union, unknown};

use crate::conversation_share_content::{
    ConversationShareContentBlock, SHARE_CONTENT_LIMITS, conversation_share_content_block_schema,
};
use crate::protocol::Locale;
use crate::zcode_protocol::index::True;
use crate::zcode_protocol_v4::rows::{
    ConversationArtifactType, ConversationRow, conversation_artifact_type_schema,
    conversation_row_schema,
};
use crate::zcode_task_types_core::literal_tag;

/// The share site splits by language: the Chinese site carries a `/cn` prefix, the English
/// site is a bare `/share`. Web routing, publish link rewriting and import link rewriting share
/// this one definition instead of writing the prefix three times.
fn conversation_share_locale_path_prefix(locale: Locale) -> &'static str {
    match locale {
        Locale::ZhCn => "/cn",
        Locale::EnUs | Locale::FaIr => "",
    }
}

fn conversation_share_pathname_re() -> JsRegex {
    JsRegex::new(r"^\/(cn\/)?share\/([^/]+)\/?$", "u").expect("the constant pathname pattern")
}

/// A parsed share pathname.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedConversationSharePathname {
    /// The undecoded code segment.
    pub raw_code: String,
    /// The language of the path.
    pub locale: Locale,
}

/// Parses a share page pathname into the undecoded code segment and the path's language. Only
/// `/share/<code>` and `/cn/share/<code>` are recognized; decoding and validating the code is
/// the caller's job.
pub fn parse_conversation_share_pathname(
    pathname: &str,
) -> Option<ParsedConversationSharePathname> {
    let captures = conversation_share_pathname_re().captures(pathname)?;
    let raw_code = captures.get(2)?.as_str().to_owned();
    let locale = if captures.get(1).is_some() {
        Locale::ZhCn
    } else {
        Locale::EnUs
    };
    Some(ParsedConversationSharePathname { raw_code, locale })
}

/// Rewrites a share link to the site of the target language.
///
/// Only rewrites when the pathname exactly matches a known share shape, and only replaces the
/// language prefix, never the code segment (a decode / encode round trip could change the
/// code). Any other shape is returned unchanged: if the server ever moves to another URL shape
/// or its own domain, this quietly does nothing instead of rewriting wrongly.
pub fn localize_conversation_share_url(share_url: &str, locale: Locale) -> String {
    let Ok(mut url) = Url::parse(share_url) else {
        return share_url.to_owned();
    };
    let Some(parsed) = parse_conversation_share_pathname(url.pathname()) else {
        return share_url.to_owned();
    };
    url.set_path(&format!(
        "{}/share/{}",
        conversation_share_locale_path_prefix(locale),
        parsed.raw_code
    ));
    url.href()
}

/// `conversationShareAccessModeSchema`.
pub fn conversation_share_access_mode_schema() -> Schema {
    zc_schema::schema::enum_(&["private", "public_readonly", "public_importable"])
}

/// Who can open a share.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationShareAccessMode {
    /// `"private"`
    Private,
    /// `"public_readonly"`
    PublicReadonly,
    /// `"public_importable"`
    PublicImportable,
}

/// The share payload version this client produces and understands.
///
/// Bumped only when the semantics of rows change in a way that cannot be skipped (a new row kind
/// or enum value does not count: decodeConversationShareRows degrades those row by row). One
/// bump makes every existing client and every deployed landing page mirror unable to open new
/// shares at once, so check the share of existing versions before bumping.
pub const CONVERSATION_SHARE_SCHEMA_VERSION: u64 = 1;

/// Inbound schema_version is always accepted as a number first and judged by
/// [`is_conversation_share_schema_version_supported`]. A `z.literal` would squeeze "version too
/// new" and "wrong response shape" into the same invalid_contract, and the user would see
/// "invalid share format" instead of "please update ZCode".
fn conversation_share_schema_version_schema() -> Schema {
    number().int().positive()
}

/// A version newer than this client is not guessed at: the caller must turn it into "please
/// update" rather than a generic contract error.
pub fn is_conversation_share_schema_version_supported(version: f64) -> bool {
    version <= CONVERSATION_SHARE_SCHEMA_VERSION as f64
}

/// The decoded rows of a share.
#[derive(Debug, Clone, PartialEq)]
pub struct DecodedConversationShareRows {
    /// The rows this client understands.
    pub rows: Vec<ConversationRow>,
    /// How many rows were skipped.
    pub unsupported_count: usize,
    /// The distinct kinds of the skipped rows.
    pub unsupported_kinds: Vec<String>,
}

/// Decodes the public projection rows one by one, skipping and counting rows it does not
/// recognize.
///
/// The transport deliberately does not understand row semantics (rows are `unknown[]` on the
/// wire): a whole share must not fail to open because one row uses a new kind, a new enum value
/// or a new timelineMarker type. One mechanism covers all three, so no enum needs a
/// `.catch(fallback)`: guessing an enum's meaning wrongly is far more dangerous than dropping a
/// row.
///
/// The render chain already tolerates unknowns (buildConversationTurnRenderUnits files unknown
/// kinds under assistantWork, ConversationShareReadonlyTimeline's switch renders nothing for
/// them), so this only has to not throw. The count goes to the caller to become the soft "some
/// content needs a newer ZCode" hint; it must not be silent.
pub fn decode_conversation_share_rows(rows: &[Value]) -> DecodedConversationShareRows {
    let schema = conversation_row_schema();
    let mut decoded: Vec<ConversationRow> = Vec::new();
    let mut unsupported_kinds: Vec<String> = Vec::new();
    let mut unsupported_count = 0;
    for row in rows {
        let parsed = schema.safe_parse(row);
        if let Some(row) = parsed
            .data
            .filter(|_| parsed.success)
            .and_then(|data| zc_schema::typed::from_value::<ConversationRow>(data).ok())
        {
            decoded.push(row);
            continue;
        }
        unsupported_count += 1;
        let label = row
            .get("kind")
            .and_then(Value::as_str)
            .map(|kind| kind.trim_matches(zc_json::number::is_js_whitespace))
            .filter(|kind| !kind.is_empty())
            .unwrap_or("unknown");
        if !unsupported_kinds.iter().any(|kind| kind == label) {
            unsupported_kinds.push(label.to_owned());
        }
    }
    DecodedConversationShareRows {
        rows: decoded,
        unsupported_count,
        unsupported_kinds,
    }
}

/// `conversationShareSha256Schema`.
pub fn conversation_share_sha256_schema() -> Schema {
    string().regex(JsRegex::new("^[0-9a-f]{64}$", "u").expect("the constant sha256 pattern"))
}

fn trimmed_non_empty() -> Schema {
    string().trim().min(1)
}

fn conversation_share_artifact_descriptor_fields() -> Vec<(&'static str, Schema)> {
    vec![
        ("artifact_id", trimmed_non_empty()),
        ("logical_artifact_key", trimmed_non_empty()),
        ("producer_product_turn_id", trimmed_non_empty()),
        ("artifact_version", number().int().positive()),
        ("state", literal("current")),
        (
            "ref",
            string().regex(
                JsRegex::new("^zcode-artifact:\\/\\/share\\/[A-Za-z0-9._~-]+$", "u")
                    .expect("the constant ref pattern"),
            ),
        ),
        ("artifact_type", conversation_artifact_type_schema()),
        ("display_name", trimmed_non_empty()),
        ("original_path", string().min(1).optional()),
        ("extension", trimmed_non_empty()),
        ("mime_type", trimmed_non_empty()),
        ("size_bytes", number().int().nonnegative()),
        ("sha256", conversation_share_sha256_schema()),
    ]
}

/// The outbound descriptor (upload / confirm): strict, to catch this client's own bugs.
///
/// Strict outbound and tolerant inbound is the general rule of this contract: an extra field in
/// what we send is our bug, an extra field in what the server returns is its freedom.
pub fn conversation_share_artifact_descriptor_schema() -> Schema {
    object(conversation_share_artifact_descriptor_fields()).strict()
}

/// The inbound descriptor (preview / continuation echo): the server may add fields.
pub fn conversation_share_inbound_artifact_descriptor_schema() -> Schema {
    object(conversation_share_artifact_descriptor_fields())
}

literal_tag!(
    /// `state: "current"`.
    ConversationShareArtifactCurrent => "current"
);

/// An artifact descriptor (`ConversationShareArtifactDescriptor`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationShareArtifactDescriptor {
    /// The artifact id.
    pub artifact_id: String,
    /// The logical artifact key.
    pub logical_artifact_key: String,
    /// The product turn that produced it.
    pub producer_product_turn_id: String,
    /// The artifact version.
    pub artifact_version: u64,
    /// `"current"`
    pub state: ConversationShareArtifactCurrent,
    /// The `zcode-artifact://share/...` reference.
    #[serde(rename = "ref")]
    pub reference: String,
    /// The artifact type.
    pub artifact_type: ConversationArtifactType,
    /// The display name.
    pub display_name: String,
    /// The original path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_path: Option<String>,
    /// The extension.
    pub extension: String,
    /// The MIME type.
    pub mime_type: String,
    /// The size in bytes.
    pub size_bytes: u64,
    /// The SHA-256.
    pub sha256: String,
}

fn conversation_share_allowed_artifact_shape_schema() -> Schema {
    object([
        // Deliberately not the artifact type enum: capabilities are the server's capability
        // discovery list, and a new artifact type on the backend must not fail the whole
        // response and kill publishing (including publishes without any artifact). Unknown
        // types are dropped when narrowing: the client cannot produce them, so they take part
        // in no allow decision.
        ("type", trimmed_non_empty()),
        ("extensions", array(trimmed_non_empty())),
        ("mime_types", array(trimmed_non_empty())),
    ])
}

fn conversation_share_capabilities_base_fields() -> Vec<(&'static str, Schema)> {
    vec![
        (
            "content_block_versions",
            record(string(), number().int().positive()).optional(),
        ),
        ("ttl_ms", number().int().positive()),
        ("max_rows", number().int().positive()),
        ("max_payload_bytes", number().int().positive()),
        ("max_artifact_count", number().int().nonnegative()),
        ("max_artifact_bytes", number().int().positive()),
        ("max_total_artifact_bytes", number().int().positive()),
    ]
}

/// The wire response shape: not strict, and the type / access mode values are forward
/// compatible.
///
/// access_modes is like allowed_artifacts: a new access mode on the backend must not kill an
/// old client's capability discovery (that is, the whole publish entry). Unknown values are
/// dropped when narrowing: the client cannot pick a mode it does not know.
pub fn conversation_share_capabilities_wire_schema() -> Schema {
    let mut fields = conversation_share_capabilities_base_fields();
    fields.extend([
        ("schema_version", conversation_share_schema_version_schema()),
        ("access_modes", array(trimmed_non_empty())),
        (
            "allowed_artifacts",
            array(conversation_share_allowed_artifact_shape_schema()),
        ),
    ]);
    object(fields)
}

/// The internal shape after narrowing: values narrowed to the enums this client knows, so it
/// can be strict again.
pub fn conversation_share_capabilities_data_schema() -> Schema {
    let mut fields = conversation_share_capabilities_base_fields();
    fields.extend([
        ("schema_version", conversation_share_schema_version_schema()),
        (
            "access_modes",
            array(conversation_share_access_mode_schema()),
        ),
        (
            "allowed_artifacts",
            array(
                object([
                    ("type", conversation_artifact_type_schema()),
                    ("extensions", array(trimmed_non_empty())),
                    ("mime_types", array(trimmed_non_empty())),
                ])
                .strict(),
            ),
        ),
    ]);
    object(fields).strict()
}

/// An allowed artifact shape as the server sent it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationShareAllowedArtifactWire {
    /// The artifact type (any string).
    #[serde(rename = "type")]
    pub artifact_type: String,
    /// The extensions.
    pub extensions: Vec<String>,
    /// The MIME types.
    pub mime_types: Vec<String>,
}

/// An allowed artifact shape narrowed to a known type.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversationShareAllowedArtifact {
    /// The artifact type.
    #[serde(rename = "type")]
    pub artifact_type: ConversationArtifactType,
    /// The extensions.
    pub extensions: Vec<String>,
    /// The MIME types.
    pub mime_types: Vec<String>,
}

/// The capabilities as the server sent them (`ConversationShareCapabilitiesWire`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationShareCapabilitiesWire {
    /// The content block versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_block_versions: Option<Map<String, Value>>,
    /// The share lifetime.
    pub ttl_ms: u64,
    /// The most rows.
    pub max_rows: u64,
    /// The largest payload.
    pub max_payload_bytes: u64,
    /// The most artifacts.
    pub max_artifact_count: u64,
    /// The largest artifact.
    pub max_artifact_bytes: u64,
    /// The largest artifact total.
    pub max_total_artifact_bytes: u64,
    /// The schema version.
    pub schema_version: u64,
    /// The access modes (any strings).
    pub access_modes: Vec<String>,
    /// The allowed artifact shapes.
    pub allowed_artifacts: Vec<ConversationShareAllowedArtifactWire>,
}

/// The narrowed capabilities (`ConversationShareCapabilities`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversationShareCapabilities {
    /// The content block versions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_block_versions: Option<Map<String, Value>>,
    /// The share lifetime.
    pub ttl_ms: u64,
    /// The most rows.
    pub max_rows: u64,
    /// The largest payload.
    pub max_payload_bytes: u64,
    /// The most artifacts.
    pub max_artifact_count: u64,
    /// The largest artifact.
    pub max_artifact_bytes: u64,
    /// The largest artifact total.
    pub max_total_artifact_bytes: u64,
    /// The schema version.
    pub schema_version: u64,
    /// The access modes.
    pub access_modes: Vec<ConversationShareAccessMode>,
    /// The allowed artifact shapes.
    pub allowed_artifacts: Vec<ConversationShareAllowedArtifact>,
}

/// The result of [`narrow_conversation_share_capabilities`].
#[derive(Debug, Clone, PartialEq)]
pub struct NarrowedConversationShareCapabilities {
    /// The narrowed capabilities.
    pub capabilities: ConversationShareCapabilities,
    /// The artifact types that were dropped.
    pub unsupported_artifact_types: Vec<String>,
    /// The access modes that were dropped.
    pub unsupported_access_modes: Vec<String>,
}

/// Drops the artifact types and access modes the client does not know and reports the dropped
/// values to the caller for logging.
///
/// Dropping is lossless only for values the client really cannot produce or pick. Once the
/// client can extract an uploadable extension as a preview candidate (see PREVIEW_FILE_TYPES in
/// conversation-preview-artifacts) without adding the type to conversationArtifactTypeSchema,
/// this would cut a type the server allows and then use the cut allow list to tell the user
/// "this type is not supported"; md was once misjudged exactly like that. video / audio are the
/// explicit exception used only for internal preview warnings and must not join the uploadable
/// artifact enum.
pub fn narrow_conversation_share_capabilities(
    wire: &ConversationShareCapabilitiesWire,
) -> NarrowedConversationShareCapabilities {
    let mut supported: Vec<ConversationShareAllowedArtifact> = Vec::new();
    let mut unsupported_artifact_types: Vec<String> = Vec::new();
    for entry in &wire.allowed_artifacts {
        match serde_json::from_value::<ConversationArtifactType>(Value::String(
            entry.artifact_type.clone(),
        )) {
            Ok(artifact_type) => supported.push(ConversationShareAllowedArtifact {
                artifact_type,
                extensions: entry.extensions.clone(),
                mime_types: entry.mime_types.clone(),
            }),
            Err(_) => {
                if !unsupported_artifact_types.contains(&entry.artifact_type) {
                    unsupported_artifact_types.push(entry.artifact_type.clone());
                }
            }
        }
    }
    let mut access_modes: Vec<ConversationShareAccessMode> = Vec::new();
    let mut unsupported_access_modes: Vec<String> = Vec::new();
    for mode in &wire.access_modes {
        match serde_json::from_value::<ConversationShareAccessMode>(Value::String(mode.clone())) {
            Ok(parsed) => access_modes.push(parsed),
            Err(_) => {
                if !unsupported_access_modes.contains(mode) {
                    unsupported_access_modes.push(mode.clone());
                }
            }
        }
    }
    NarrowedConversationShareCapabilities {
        capabilities: ConversationShareCapabilities {
            content_block_versions: wire.content_block_versions.clone(),
            ttl_ms: wire.ttl_ms,
            max_rows: wire.max_rows,
            max_payload_bytes: wire.max_payload_bytes,
            max_artifact_count: wire.max_artifact_count,
            max_artifact_bytes: wire.max_artifact_bytes,
            max_total_artifact_bytes: wire.max_total_artifact_bytes,
            schema_version: wire.schema_version,
            access_modes,
            allowed_artifacts: supported,
        },
        unsupported_artifact_types,
        unsupported_access_modes,
    }
}

/// `conversationShareConfirmDataSchema`.
pub fn conversation_share_confirm_data_schema() -> Schema {
    object([
        ("share_code", trimmed_non_empty()),
        ("share_url", string().url()),
        ("access_mode", conversation_share_access_mode_schema()),
        ("expires_at", number().int().nonnegative()),
    ])
}

/// A confirmed share (`ConversationShareRecord`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationShareRecord {
    /// The share code.
    pub share_code: String,
    /// The share URL.
    pub share_url: String,
    /// The access mode.
    pub access_mode: ConversationShareAccessMode,
    /// When it expires.
    pub expires_at: i64,
}

/// The outbound preparation request: strict; schema_version is this client's constant, an
/// extra field is our own bug.
pub fn conversation_share_preparation_request_schema() -> Schema {
    object([
        ("client_request_id", trimmed_non_empty()),
        ("title", trimmed_non_empty()),
        ("schema_version", literal(CONVERSATION_SHARE_SCHEMA_VERSION)),
        ("access_mode", conversation_share_access_mode_schema()),
        ("payload_sha256", conversation_share_sha256_schema()),
        ("artifact_count", number().int().nonnegative()),
    ])
    .strict()
}

/// A preparation request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversationSharePreparationRequest {
    /// The client request id.
    pub client_request_id: String,
    /// The title.
    pub title: String,
    /// Always [`CONVERSATION_SHARE_SCHEMA_VERSION`].
    pub schema_version: u64,
    /// The access mode.
    pub access_mode: ConversationShareAccessMode,
    /// The payload SHA-256.
    pub payload_sha256: String,
    /// The artifact count.
    pub artifact_count: u64,
}

fn conversation_share_preparation_base_fields() -> Vec<(&'static str, Schema)> {
    vec![
        ("preparation_id", trimmed_non_empty()),
        ("access_mode", conversation_share_access_mode_schema()),
        ("expires_at", number().int().nonnegative()),
    ]
}

/// `conversationSharePreparationDataSchema`.
pub fn conversation_share_preparation_data_schema() -> Schema {
    let mut preparing = conversation_share_preparation_base_fields();
    preparing.push(("status", literal("preparing")));
    let mut confirmed = conversation_share_preparation_base_fields();
    confirmed.push(("status", literal("confirmed")));
    confirmed.push(("share", conversation_share_confirm_data_schema()));
    zc_schema::discriminated_union("status", vec![object(preparing), object(confirmed)])
}

literal_tag!(
    /// `status: "preparing"`.
    ConversationSharePreparingStatus => "preparing"
);

literal_tag!(
    /// `status: "confirmed"`.
    ConversationShareConfirmedStatus => "confirmed"
);

/// A preparation still preparing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationSharePreparationPreparing {
    /// The preparation id.
    pub preparation_id: String,
    /// The access mode.
    pub access_mode: ConversationShareAccessMode,
    /// When it expires.
    pub expires_at: i64,
    /// `"preparing"`
    pub status: ConversationSharePreparingStatus,
}

/// A confirmed preparation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationSharePreparationConfirmed {
    /// The preparation id.
    pub preparation_id: String,
    /// The access mode.
    pub access_mode: ConversationShareAccessMode,
    /// When it expires.
    pub expires_at: i64,
    /// `"confirmed"`
    pub status: ConversationShareConfirmedStatus,
    /// The share.
    pub share: ConversationShareRecord,
}

crate::zcode_task_types_core::tagged_union! {
    /// A preparation (`ConversationSharePreparation`).
    pub enum ConversationSharePreparation("status") {
        /// `status: "preparing"`
        Preparing(ConversationSharePreparationPreparing) = "preparing",
        /// `status: "confirmed"`
        Confirmed(ConversationSharePreparationConfirmed) = "confirmed",
    }
}

/// `conversationShareArtifactUploadDataSchema`.
pub fn conversation_share_artifact_upload_data_schema() -> Schema {
    object([
        ("artifact_id", trimmed_non_empty()),
        ("size_bytes", number().int().nonnegative()),
        ("sha256", conversation_share_sha256_schema()),
        ("status", literal("uploaded")),
        ("safety_status", trimmed_non_empty()),
    ])
}

literal_tag!(
    /// `status: "uploaded"`.
    ConversationShareUploadedStatus => "uploaded"
);

/// An uploaded artifact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationShareArtifactUpload {
    /// The artifact id.
    pub artifact_id: String,
    /// The size in bytes.
    pub size_bytes: u64,
    /// The SHA-256.
    pub sha256: String,
    /// `"uploaded"`
    pub status: ConversationShareUploadedStatus,
    /// The safety scan status.
    pub safety_status: String,
}

fn conversation_share_integrity_fields() -> Vec<(&'static str, Schema)> {
    vec![
        (
            "content_blocks_sha256",
            conversation_share_sha256_schema().optional(),
        ),
        ("projection_sha256", conversation_share_sha256_schema()),
        ("artifact_set_sha256", conversation_share_sha256_schema()),
    ]
}

/// Inbound integrity: not strict, an extra digest field from the server must not kill the
/// response.
pub fn conversation_share_integrity_schema() -> Schema {
    object(conversation_share_integrity_fields())
}

/// Outbound integrity: strict. Confirm submits only the two digests (not payload_sha256); an
/// extra field is this client's bug and must blow up on the spot instead of going online.
fn conversation_share_outbound_integrity_schema() -> Schema {
    object(conversation_share_integrity_fields()).strict()
}

/// The digests of a share (`ConversationShareIntegrity`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationShareIntegrity {
    /// The content blocks digest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_blocks_sha256: Option<String>,
    /// The projection digest.
    pub projection_sha256: String,
    /// The artifact set digest.
    pub artifact_set_sha256: String,
}

/// The outbound confirm request: rows use the formal row schema and everything is strict; the
/// projection we send must be something we fully understand.
pub fn conversation_share_confirm_request_schema() -> Schema {
    object([
        (
            "selected_product_turn_ids",
            array(trimmed_non_empty()).min(1),
        ),
        (
            "projection",
            object([
                ("rows", array(conversation_row_schema()).min(1)),
                (
                    "content_blocks",
                    array(conversation_share_content_block_schema())
                        .min(1)
                        .max(SHARE_CONTENT_LIMITS.blocks)
                        .optional(),
                ),
            ])
            .strict(),
        ),
        ("integrity", conversation_share_outbound_integrity_schema()),
        (
            "disclosure_confirmation",
            object([
                ("version", literal(1)),
                ("accepted_at", number().int().nonnegative()),
                ("acknowledged_no_secret_detection", literal(true)),
            ])
            .strict(),
        ),
    ])
    .strict()
}

/// The projection of a confirm request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversationShareConfirmProjection {
    /// The rows.
    pub rows: Vec<ConversationRow>,
    /// The content blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_blocks: Option<Vec<ConversationShareContentBlock>>,
}

/// The disclosure confirmation of a confirm request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversationShareDisclosureConfirmation {
    /// Always 1.
    pub version: u64,
    /// When it was accepted.
    pub accepted_at: i64,
    /// `true`
    pub acknowledged_no_secret_detection: True,
}

/// A confirm request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversationShareConfirmRequest {
    /// The selected product turns.
    pub selected_product_turn_ids: Vec<String>,
    /// The projection.
    pub projection: ConversationShareConfirmProjection,
    /// The digests.
    pub integrity: ConversationShareIntegrity,
    /// The disclosure confirmation.
    pub disclosure_confirmation: ConversationShareDisclosureConfirmation,
}

fn conversation_share_public_metadata_fields() -> Vec<(&'static str, Schema)> {
    vec![
        ("title", string()),
        ("access_mode", conversation_share_access_mode_schema()),
        ("created_at", number().int().nonnegative()),
        ("expires_at", number().int().nonnegative()),
    ]
}

/// The public metadata of a share.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationSharePublicMetadata {
    /// The title.
    pub title: String,
    /// The access mode.
    pub access_mode: ConversationShareAccessMode,
    /// When it was created.
    pub created_at: i64,
    /// When it expires.
    pub expires_at: i64,
}

/// Whether a URL starts with `http://` or `https://` (`/^https?:\/\//iu`).
fn is_http_url(value: &Value) -> bool {
    value.as_str().is_some_and(|url| {
        let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
        lower.starts_with("http://") || lower.starts_with("https://")
    })
}

fn public_http_url_schema() -> Schema {
    // Public URLs go into links, media and fetch; an API response must not start another
    // protocol.
    string().url().refine(is_http_url, None::<&str>)
}

/// `conversationSharePreviewArtifactSchema`.
pub fn conversation_share_preview_artifact_schema() -> Schema {
    conversation_share_inbound_artifact_descriptor_schema().extend([
        ("url", public_http_url_schema()),
        ("url_expires_at", number().int().nonnegative()),
    ])
}

/// An artifact of a preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationSharePreviewArtifact {
    /// The descriptor.
    #[serde(flatten)]
    pub descriptor: ConversationShareArtifactDescriptor,
    /// The public URL.
    pub url: String,
    /// When the URL expires.
    pub url_expires_at: i64,
}

/// The inbound wire shape: rows are `unknown[]`, degraded row by row by
/// [`decode_conversation_share_rows`].
///
/// The transport not understanding row semantics is deliberate: otherwise an old client facing
/// one row of a new kind could not open the share at all. The public type
/// [`ConversationSharePreview`] is the decoded shape, not inferred from this schema.
pub fn conversation_share_preview_data_schema() -> Schema {
    object([
        ("schema_version", conversation_share_schema_version_schema()),
        ("share", object(conversation_share_public_metadata_fields())),
        ("rows", array(unknown())),
        ("content_blocks", array(unknown()).optional()),
        (
            "artifacts",
            array(conversation_share_preview_artifact_schema()),
        ),
        ("integrity", conversation_share_integrity_schema()),
    ])
}

/// A preview as received (`ConversationSharePreviewWire`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationSharePreviewWire {
    /// The schema version.
    pub schema_version: u64,
    /// The metadata.
    pub share: ConversationSharePublicMetadata,
    /// The raw rows.
    pub rows: Vec<Value>,
    /// The raw content blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_blocks: Option<Vec<Value>>,
    /// The artifacts.
    pub artifacts: Vec<ConversationSharePreviewArtifact>,
    /// The digests.
    pub integrity: ConversationShareIntegrity,
}

/// A decoded preview (`ConversationSharePreview`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationSharePreview {
    /// The schema version.
    pub schema_version: u64,
    /// The metadata.
    pub share: ConversationSharePublicMetadata,
    /// The raw content blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_blocks: Option<Vec<Value>>,
    /// The artifacts.
    pub artifacts: Vec<ConversationSharePreviewArtifact>,
    /// The digests.
    pub integrity: ConversationShareIntegrity,
    /// The decoded rows.
    pub rows: Vec<ConversationRow>,
    /// How many rows this client did not recognize and skipped; above 0 the UI must show the
    /// soft "some content needs a newer ZCode" hint.
    #[serde(rename = "unsupportedRowCount")]
    pub unsupported_row_count: usize,
}

/// `conversationShareContinuationRequestSchema`.
pub fn conversation_share_continuation_request_schema() -> Schema {
    object([
        ("schema_version", literal(CONVERSATION_SHARE_SCHEMA_VERSION)),
        ("client_request_id", trimmed_non_empty()),
    ])
    .strict()
}

/// A continuation request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversationShareContinuationRequest {
    /// Always [`CONVERSATION_SHARE_SCHEMA_VERSION`].
    pub schema_version: u64,
    /// The client request id.
    pub client_request_id: String,
}

/// `conversationShareContinuationArtifactSchema` (the download URL reuses the preview URL's
/// public protocol boundary).
pub fn conversation_share_continuation_artifact_schema() -> Schema {
    conversation_share_inbound_artifact_descriptor_schema().extend([
        ("download_url", public_http_url_schema()),
        ("download_url_expires_at", number().int().nonnegative()),
    ])
}

/// An artifact of a continuation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationShareContinuationArtifact {
    /// The descriptor.
    #[serde(flatten)]
    pub descriptor: ConversationShareArtifactDescriptor,
    /// The download URL.
    pub download_url: String,
    /// When the download URL expires.
    pub download_url_expires_at: i64,
}

/// `conversationShareContinuationDataSchema`.
pub fn conversation_share_continuation_data_schema() -> Schema {
    let mut share = conversation_share_public_metadata_fields();
    share.push(("share_id", trimmed_non_empty()));
    object([
        ("schema_version", conversation_share_schema_version_schema()),
        ("import_grant_id", trimmed_non_empty()),
        ("import_grant_expires_at", number().int().nonnegative()),
        ("share", object(share)),
        ("rows", array(unknown())),
        ("content_blocks", array(unknown()).optional()),
        (
            "artifacts",
            array(conversation_share_continuation_artifact_schema()),
        ),
        ("integrity", conversation_share_integrity_schema()),
    ])
}

/// The metadata of a continuation (the public metadata plus the share id).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationShareContinuationMetadata {
    /// The title.
    pub title: String,
    /// The access mode.
    pub access_mode: ConversationShareAccessMode,
    /// When it was created.
    pub created_at: i64,
    /// When it expires.
    pub expires_at: i64,
    /// The internal share id.
    pub share_id: String,
}

/// A continuation as received (`ConversationShareContinuationWire`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationShareContinuationWire {
    /// The schema version.
    pub schema_version: u64,
    /// The import grant.
    pub import_grant_id: String,
    /// When the grant expires.
    pub import_grant_expires_at: i64,
    /// The metadata.
    pub share: ConversationShareContinuationMetadata,
    /// The raw rows.
    pub rows: Vec<Value>,
    /// The raw content blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_blocks: Option<Vec<Value>>,
    /// The artifacts.
    pub artifacts: Vec<ConversationShareContinuationArtifact>,
    /// The digests.
    pub integrity: ConversationShareIntegrity,
}

/// A decoded continuation (`ConversationShareContinuation`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationShareContinuation {
    /// The schema version.
    pub schema_version: u64,
    /// The import grant.
    pub import_grant_id: String,
    /// When the grant expires.
    pub import_grant_expires_at: i64,
    /// The metadata.
    pub share: ConversationShareContinuationMetadata,
    /// The raw content blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_blocks: Option<Vec<Value>>,
    /// The artifacts.
    pub artifacts: Vec<ConversationShareContinuationArtifact>,
    /// The digests.
    pub integrity: ConversationShareIntegrity,
    /// The decoded rows.
    pub rows: Vec<ConversationRow>,
    /// The raw rows: the read-only copy written to disk keeps them as received, so unknown
    /// fields are never erased for good by this client.
    #[serde(rename = "rawRows")]
    pub raw_rows: Vec<Value>,
    /// How many rows this client did not recognize and skipped; above 0 the UI must show the
    /// soft "some content needs a newer ZCode" hint.
    #[serde(rename = "unsupportedRowCount")]
    pub unsupported_row_count: usize,
}

/// The business error codes this client knows; the wire does not validate them as an enum,
/// unknown codes keep the server msg and land on unknown.
pub const CONVERSATION_SHARE_KNOWN_ERROR_CODES: [u16; 19] = [
    3001, 3002, 3200, 3201, 3203, 3204, 3205, 3206, 3207, 3208, 3209, 3210, 3211, 3212, 3213, 3214,
    3215, 3216, 3217,
];

/// `conversationShareKnownErrorCodeSchema`.
pub fn conversation_share_known_error_code_schema() -> Schema {
    union(
        CONVERSATION_SHARE_KNOWN_ERROR_CODES
            .iter()
            .map(|code| literal(*code))
            .collect(),
    )
}

/// A known business error code (`ConversationShareApiErrorCode`).
pub type ConversationShareApiErrorCode = u16;

/// The kind of a share error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationShareErrorKind {
    /// `"invalid_contract"`
    InvalidContract,
    /// `"rate_limited"`
    RateLimited,
    /// `"feature_disabled"`
    FeatureDisabled,
    /// `"authentication_required"`
    AuthenticationRequired,
    /// `"unsupported_schema_version"`
    UnsupportedSchemaVersion,
    /// `"invalid_conversation"`
    InvalidConversation,
    /// `"disclosure_required"`
    DisclosureRequired,
    /// `"unsafe_structure"`
    UnsafeStructure,
    /// `"artifact_not_allowed"`
    ArtifactNotAllowed,
    /// `"limit_exceeded"`
    LimitExceeded,
    /// `"upload_incomplete"`
    UploadIncomplete,
    /// `"not_found"`
    NotFound,
    /// `"expired"`
    Expired,
    /// `"import_not_allowed"`
    ImportNotAllowed,
    /// `"safety_check_pending"`
    SafetyCheckPending,
    /// `"safety_check_rejected"`
    SafetyCheckRejected,
    /// `"safety_check_unavailable"`
    SafetyCheckUnavailable,
    /// `"service_unavailable"`
    ServiceUnavailable,
    /// `"network"`
    Network,
    /// `"unknown"`
    Unknown,
}

/// `SHARE_ERROR_KIND_BY_CODE`.
fn share_error_kind_by_code(code: f64) -> Option<ConversationShareErrorKind> {
    use ConversationShareErrorKind as K;
    let kinds = [
        K::InvalidContract,
        K::RateLimited,
        K::FeatureDisabled,
        K::AuthenticationRequired,
        K::UnsupportedSchemaVersion,
        K::InvalidContract,
        K::InvalidConversation,
        K::DisclosureRequired,
        K::UnsafeStructure,
        K::ArtifactNotAllowed,
        K::LimitExceeded,
        K::UploadIncomplete,
        K::NotFound,
        K::Expired,
        K::AuthenticationRequired,
        K::ImportNotAllowed,
        K::SafetyCheckPending,
        K::SafetyCheckRejected,
        K::SafetyCheckUnavailable,
    ];
    CONVERSATION_SHARE_KNOWN_ERROR_CODES
        .iter()
        .position(|known| f64::from(*known) == code)
        .map(|index| kinds[index])
}

/// The classification shared by desktop and web; the error code carries the business meaning,
/// unknown codes still judge service failures by HTTP status.
pub fn classify_conversation_share_error(
    status: u16,
    code: Option<f64>,
) -> ConversationShareErrorKind {
    use ConversationShareErrorKind as K;
    if let Some(kind) = code.and_then(share_error_kind_by_code) {
        return kind;
    }
    match status {
        401 => K::AuthenticationRequired,
        429 => K::RateLimited,
        500.. => K::ServiceUnavailable,
        403 | 404 => K::NotFound,
        410 => K::Expired,
        413 => K::LimitExceeded,
        // HTTP refusals stay apart from a broken response contract; only a success response
        // without the contract is invalid_contract.
        200..=299 if code.is_none() => K::InvalidContract,
        _ => K::Unknown,
    }
}

fn rejection_coordinate_schema() -> Schema {
    string().min(1).max(65).regex(
        JsRegex::new(r"^[A-Za-z0-9_.[\]~-]+$", "u").expect("the constant coordinate pattern"),
    )
}

/// `conversationShareRejectionSchema`.
pub fn conversation_share_rejection_schema() -> Schema {
    object([
        (
            "rule",
            string()
                .min(1)
                .max(64)
                .regex(JsRegex::new("^[a-z][a-z0-9_]*$", "u").expect("the constant rule pattern")),
        ),
        (
            "path",
            rejection_coordinate_schema().optional().catch_(Value::Null),
        ),
        (
            "field",
            rejection_coordinate_schema().optional().catch_(Value::Null),
        ),
        (
            "row_index",
            number()
                .int()
                .min(0)
                .max(9_007_199_254_740_991_f64)
                .optional()
                .catch_(Value::Null),
        ),
        (
            "row_kind",
            rejection_coordinate_schema().optional().catch_(Value::Null),
        ),
    ])
}

/// The rejection detail of a share error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationShareRejection {
    /// The rule.
    pub rule: String,
    /// The path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// The field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// The row index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_index: Option<u64>,
    /// The row kind.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_kind: Option<String>,
}

/// `conversationShareRequestIdSchema`.
pub fn conversation_share_request_id_schema() -> Schema {
    string().trim().regex(
        JsRegex::new("^[A-Za-z0-9._:-]{1,128}$", "u").expect("the constant request id pattern"),
    )
}

/// The error envelope sets no enum on code: when the backend ships a new business code, an old
/// client should still get the server msg, not fail the whole envelope and degrade to a
/// context-free "HTTP 4xx".
pub fn conversation_share_error_envelope_schema() -> Schema {
    object([
        ("code", number().int()),
        ("msg", string()),
        (
            "logid",
            conversation_share_request_id_schema()
                .optional()
                .catch_(Value::Null),
        ),
        (
            "data",
            conversation_share_rejection_schema()
                .optional()
                .catch_(Value::Null),
        ),
    ])
}

/// An error envelope (`ConversationShareErrorEnvelope`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConversationShareErrorEnvelope {
    /// The business code.
    #[serde(with = "crate::zcode_task_types_core::js_number")]
    pub code: f64,
    /// The server message.
    pub msg: String,
    /// The request id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub logid: Option<String>,
    /// The rejection detail.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<ConversationShareRejection>,
}

/// The success envelope around `data_schema`. msg was once `z.literal("")`: the day the backend
/// answered "ok" every success response would have been judged a contract error.
pub fn create_conversation_share_success_envelope_schema(data_schema: Schema) -> Schema {
    object([
        ("code", literal(0)),
        ("msg", string()),
        ("data", data_schema),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const SHA: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn completed_rows() -> Value {
        json!([
            {"rowId": 1, "turnId": "turn-1", "productTurnId": "product-turn-1",
             "createdAt": 1_788_415_000_000_i64, "createdAtSeq": 1, "kind": "turnHeader",
             "origin": "userInput", "state": "completedSuccess",
             "startedAt": 1_788_415_000_000_i64, "endedAt": 1_788_415_001_000_i64},
            {"rowId": 2, "turnId": "turn-1", "productTurnId": "product-turn-1",
             "createdAt": 1_788_415_000_100_i64, "createdAtSeq": 2, "kind": "assistantText",
             "text": "已完成", "state": "complete"}
        ])
    }

    fn artifact_descriptor() -> Value {
        json!({
            "artifact_id": "artifact-public-id", "logical_artifact_key": "report",
            "producer_product_turn_id": "product-turn-1", "artifact_version": 1,
            "state": "current", "ref": "zcode-artifact://share/artifact-public-id",
            "artifact_type": "pptx", "display_name": "季度报告.pptx",
            "original_path": "/workspace/output/季度报告.pptx", "extension": "pptx",
            "mime_type": "application/vnd.openxmlformats-officedocument.presentationml.presentation",
            "size_bytes": 102_400, "sha256": SHA
        })
    }

    fn with(base: Value, extra: Value) -> Value {
        let mut map = base.as_object().cloned().expect("an object");
        for (key, value) in extra.as_object().cloned().expect("an object") {
            map.insert(key, value);
        }
        Value::Object(map)
    }

    fn integrity() -> Value {
        json!({"projection_sha256": SHA, "artifact_set_sha256": SHA})
    }

    fn disclosure() -> Value {
        json!({"version": 1, "accepted_at": 1_788_415_002_000_i64,
            "acknowledged_no_secret_detection": true})
    }

    // From test/conversationShareContract.test.ts.
    #[test]
    fn pathnames_and_localized_urls() {
        assert_eq!(
            parse_conversation_share_pathname("/cn/share/abc"),
            Some(ParsedConversationSharePathname {
                raw_code: "abc".into(),
                locale: Locale::ZhCn
            })
        );
        assert_eq!(
            parse_conversation_share_pathname("/share/abc"),
            Some(ParsedConversationSharePathname {
                raw_code: "abc".into(),
                locale: Locale::EnUs
            })
        );
        for bad in ["/share/abc/extra", "/cn/shared/abc", "/share"] {
            assert_eq!(parse_conversation_share_pathname(bad), None, "{bad}");
        }
        assert_eq!(
            localize_conversation_share_url("https://zcode.z.ai/cn/share/abc", Locale::EnUs),
            "https://zcode.z.ai/share/abc"
        );
        assert_eq!(
            localize_conversation_share_url("https://zcode.z.ai/share/abc", Locale::ZhCn),
            "https://zcode.z.ai/cn/share/abc"
        );
        assert_eq!(
            localize_conversation_share_url(
                "https://zcode.z.ai:8443/cn/share/a.b~c?x=1",
                Locale::ZhCn
            ),
            "https://zcode.z.ai:8443/cn/share/a.b~c?x=1"
        );
        for url in [
            "https://zcode.z.ai/s/abc",
            "https://zcode.z.ai/cn/share/abc/extra",
            "https://zcode.z.ai/cn/share",
            "not-a-url",
            "",
        ] {
            assert_eq!(localize_conversation_share_url(url, Locale::EnUs), url);
        }
    }

    fn capabilities(access_modes: Value, allowed: Value) -> Value {
        json!({"schema_version": 1, "ttl_ms": 604_800_000, "access_modes": access_modes,
            "max_rows": 500, "max_payload_bytes": 4_194_304, "max_artifact_count": 20,
            "max_artifact_bytes": 20_971_520, "max_total_artifact_bytes": 104_857_600,
            "allowed_artifacts": allowed})
    }

    fn narrow(input: &Value) -> NarrowedConversationShareCapabilities {
        let parsed = conversation_share_capabilities_wire_schema()
            .parse(input)
            .expect("wire capabilities");
        let wire: ConversationShareCapabilitiesWire =
            zc_schema::typed::from_value(parsed).expect("typed");
        narrow_conversation_share_capabilities(&wire)
    }

    #[test]
    fn capabilities_parse_and_narrow() {
        let data = capabilities(
            json!(["private", "public_readonly", "public_importable"]),
            json!([{"type": "image", "extensions": ["png", "jpg", "jpeg", "webp"],
                "mime_types": ["image/png", "image/jpeg", "image/webp"]}]),
        );
        let parsed = conversation_share_capabilities_data_schema()
            .parse(&data)
            .expect("data");
        assert_eq!(
            parsed["access_modes"],
            json!(["private", "public_readonly", "public_importable"])
        );
        let narrowed = narrow(&capabilities(
            json!(["private"]),
            json!([{"type": "pdf", "extensions": ["pdf"], "mime_types": ["application/pdf"]},
                {"type": "some-future-type", "extensions": ["fut"],
                 "mime_types": ["application/x-future"]}]),
        ));
        assert_eq!(narrowed.capabilities.allowed_artifacts.len(), 1);
        assert_eq!(
            narrowed.capabilities.allowed_artifacts[0].artifact_type,
            ConversationArtifactType::Pdf
        );
        assert_eq!(
            narrowed.unsupported_artifact_types,
            vec!["some-future-type"]
        );
        let narrowed = narrow(&capabilities(
            json!(["private"]),
            json!([{"type": "md", "extensions": ["md"], "mime_types": ["text/markdown"]},
                {"type": "html", "extensions": ["html", "htm"], "mime_types": ["text/html"]},
                {"type": "text", "extensions": ["txt"], "mime_types": ["text/plain"]}]),
        ));
        let types: Vec<ConversationArtifactType> = narrowed
            .capabilities
            .allowed_artifacts
            .iter()
            .map(|entry| entry.artifact_type)
            .collect();
        assert_eq!(
            types,
            vec![
                ConversationArtifactType::Md,
                ConversationArtifactType::Html,
                ConversationArtifactType::Text
            ]
        );
        assert!(narrowed.unsupported_artifact_types.is_empty());
        let mut future = capabilities(
            json!([
                "private",
                "public_readonly",
                "public_importable",
                "public_team"
            ]),
            json!([]),
        );
        future["max_title_length"] = json!(100);
        let narrowed = narrow(&future);
        assert_eq!(
            narrowed.capabilities.access_modes,
            vec![
                ConversationShareAccessMode::Private,
                ConversationShareAccessMode::PublicReadonly,
                ConversationShareAccessMode::PublicImportable
            ]
        );
        assert_eq!(narrowed.unsupported_access_modes, vec!["public_team"]);
        let mut strict = capabilities(json!(["private"]), json!([]));
        strict["unexpected"] = json!(true);
        assert!(
            conversation_share_capabilities_data_schema()
                .parse(&strict)
                .is_err()
        );
    }

    #[test]
    fn preparation_upload_and_confirm() {
        let request = conversation_share_preparation_request_schema()
            .parse(
                &json!({"client_request_id": "request-uuid", "title": "分享标题",
                "schema_version": 1, "access_mode": "public_readonly", "payload_sha256": SHA,
                "artifact_count": 0}),
            )
            .expect("request");
        assert_eq!(request["access_mode"], json!("public_readonly"));
        let preparation = conversation_share_preparation_data_schema()
            .parse(
                &json!({"preparation_id": "preparation-id", "status": "confirmed",
                "access_mode": "public_readonly", "expires_at": 1_789_020_800_000_i64,
                "share": {"share_code": "base64url-hmac-code",
                    "share_url": "https://example.com/share/base64url-hmac-code",
                    "access_mode": "public_readonly", "expires_at": 1_789_020_800_000_i64}}),
            )
            .expect("preparation");
        let typed: ConversationSharePreparation =
            zc_schema::typed::from_value(preparation).expect("typed");
        assert!(matches!(typed, ConversationSharePreparation::Confirmed(_)));
        let upload = json!({"artifact_id": "artifact-public-id", "size_bytes": 102_400,
            "sha256": SHA, "status": "uploaded", "safety_status": "pending"});
        assert_eq!(
            conversation_share_artifact_upload_data_schema()
                .parse(&upload)
                .expect("upload"),
            upload
        );
        for safety in [None, Some(""), Some("   ")] {
            let mut input = upload.clone();
            match safety {
                None => {
                    input
                        .as_object_mut()
                        .expect("object")
                        .remove("safety_status");
                }
                Some(text) => input["safety_status"] = json!(text),
            }
            assert!(
                conversation_share_artifact_upload_data_schema()
                    .parse(&input)
                    .is_err()
            );
        }
        let confirm = json!({"selected_product_turn_ids": ["product-turn-1"],
            "projection": {"rows": completed_rows()}, "integrity": integrity(),
            "disclosure_confirmation": disclosure()});
        let parsed = conversation_share_confirm_request_schema()
            .parse(&confirm)
            .expect("confirm");
        let keys: Vec<&String> = parsed.as_object().expect("object").keys().collect();
        assert_eq!(
            keys,
            [
                "selected_product_turn_ids",
                "projection",
                "integrity",
                "disclosure_confirmation"
            ]
        );
        assert_eq!(parsed["projection"]["rows"][0]["kind"], json!("turnHeader"));
        let typed: ConversationShareConfirmRequest =
            zc_schema::typed::from_value(parsed).expect("typed confirm");
        assert_eq!(typed.projection.rows.len(), 2);
        let mut legacy = confirm.clone();
        legacy["integrity"]["payload_sha256"] = json!(SHA);
        assert!(
            conversation_share_confirm_request_schema()
                .parse(&legacy)
                .is_err()
        );
        let record = conversation_share_confirm_data_schema()
            .parse(&json!({"share_code": "base64url-hmac-code",
                "share_url": "https://example.com/share/base64url-hmac-code",
                "access_mode": "private", "expires_at": 1_789_020_800_000_i64}))
            .expect("record");
        assert_eq!(record["share_code"], json!("base64url-hmac-code"));
    }

    #[test]
    fn artifact_rows_and_broken_rows() {
        let artifact_row = json!({"rowId": 3, "turnId": "turn-1",
            "productTurnId": "product-turn-1", "createdAt": 1_788_415_000_200_i64,
            "createdAtSeq": 3, "kind": "artifact", "artifactVersionId": "artifact-public-id",
            "logicalArtifactKey": "report", "displayName": "季度报告.pdf", "artifactType": "pdf",
            "mimeType": "application/pdf", "sizeBytes": 102_400, "sha256": SHA,
            "ref": "zcode-artifact://share/artifact-public-id", "state": "current"});
        let mut rows = completed_rows();
        rows.as_array_mut()
            .expect("rows")
            .push(artifact_row.clone());
        let parsed = conversation_share_confirm_request_schema()
            .parse(&json!({"selected_product_turn_ids": ["product-turn-1"],
                "projection": {"rows": rows}, "integrity": integrity(),
                "disclosure_confirmation": disclosure()}))
            .expect("confirm");
        assert_eq!(parsed["projection"]["rows"][2], artifact_row);
        let preview = conversation_share_preview_data_schema()
            .parse(&json!({"schema_version": 1, "share": {"title": "分享标题",
                "access_mode": "public_readonly", "created_at": 1, "expires_at": 2},
                "rows": [{"rowId": 1, "turnId": "turn-1", "productTurnId": "product-turn-1",
                    "createdAt": 1, "createdAtSeq": 1, "kind": "artifact",
                    "artifactVersionId": "artifact-public-id"}],
                "artifacts": [], "integrity": integrity()}))
            .expect("preview");
        let decoded = decode_conversation_share_rows(preview["rows"].as_array().expect("rows"));
        assert!(decoded.rows.is_empty());
        assert_eq!(decoded.unsupported_count, 1);
        assert_eq!(decoded.unsupported_kinds, vec!["artifact"]);
    }

    #[test]
    fn preview_and_continuation_urls_stay_distinct() {
        let preview = conversation_share_preview_data_schema()
            .parse(&json!({"schema_version": 1, "share": {"title": "分享标题",
                "access_mode": "public_importable", "created_at": 1_788_415_002_000_i64,
                "expires_at": 1_789_020_800_000_i64}, "rows": completed_rows(),
                "artifacts": [with(artifact_descriptor(), json!({
                    "url": "https://signed.example.com/preview",
                    "url_expires_at": 1_788_415_600_000_i64}))],
                "integrity": integrity()}))
            .expect("preview");
        let typed: ConversationSharePreviewWire =
            zc_schema::typed::from_value(preview).expect("typed preview");
        assert!(typed.artifacts[0].url.contains("/preview"));
        let continuation = conversation_share_continuation_data_schema()
            .parse(
                &json!({"schema_version": 1, "import_grant_id": "deterministic-grant-id",
                "import_grant_expires_at": 1_788_415_600_000_i64,
                "share": {"share_id": "internal-share-id", "title": "分享标题",
                    "access_mode": "public_importable", "created_at": 1_788_415_002_000_i64,
                    "expires_at": 1_789_020_800_000_i64},
                "rows": completed_rows(),
                "artifacts": [with(artifact_descriptor(), json!({
                    "download_url": "https://signed.example.com/download",
                    "download_url_expires_at": 1_788_415_600_000_i64}))],
                "integrity": integrity()}),
            )
            .expect("continuation");
        let typed: ConversationShareContinuationWire =
            zc_schema::typed::from_value(continuation).expect("typed continuation");
        assert!(typed.artifacts[0].download_url.contains("/download"));
        let request = conversation_share_continuation_request_schema()
            .parse(&json!({"schema_version": 1, "client_request_id": "import-request-uuid"}))
            .expect("request");
        assert_eq!(request["schema_version"], json!(1));
        assert!(
            conversation_share_continuation_request_schema()
                .parse(
                    &json!({"schema_version": 1, "client_request_id": "request-1",
                "unexpected": true})
                )
                .is_err()
        );
    }

    fn assistant_row() -> Value {
        json!({"rowId": 10, "turnId": "turn-1", "createdAt": 1, "createdAtSeq": 1,
            "kind": "assistantText", "text": "hi", "state": "complete"})
    }

    fn preview_of(overrides: Value) -> Value {
        with(
            json!({"schema_version": 1, "share": {"title": "分享标题",
                "access_mode": "public_readonly", "created_at": 1, "expires_at": 2},
                "rows": [assistant_row()], "artifacts": [], "integrity": integrity()}),
            overrides,
        )
    }

    #[test]
    fn forward_compatibility() {
        let schema = conversation_share_preview_data_schema();
        assert!(schema.parse(&preview_of(json!({"view_count": 3}))).is_ok());
        assert!(
            schema
                .parse(&preview_of(
                    json!({"share": {"title": "分享标题", "access_mode": "public_readonly",
                "created_at": 1, "expires_at": 2, "owner_display_name": "someone"}})
                ))
                .is_ok()
        );
        let artifact = json!({"artifact_id": "artifact-1", "logical_artifact_key": "report",
            "producer_product_turn_id": "product-turn-1", "artifact_version": 1,
            "state": "current", "ref": "zcode-artifact://share/artifact-1", "artifact_type": "md",
            "display_name": "report.md", "extension": "md", "mime_type": "text/markdown",
            "size_bytes": 1, "sha256": SHA, "url": "https://example.com/a", "url_expires_at": 3,
            "virus_scan": "clean"});
        assert!(
            schema
                .parse(&preview_of(json!({"artifacts": [artifact]})))
                .is_ok()
        );
        let envelope = conversation_share_error_envelope_schema()
            .parse(&json!({"code": 3299, "msg": "新错误"}))
            .expect("envelope");
        let typed: ConversationShareErrorEnvelope =
            zc_schema::typed::from_value(envelope).expect("typed");
        assert_eq!(
            serde_json::to_value(&typed).expect("serializes"),
            json!({"code": 3299, "msg": "新错误"})
        );
        assert!(
            create_conversation_share_success_envelope_schema(
                conversation_share_preview_data_schema()
            )
            .parse(&json!({"code": 0, "msg": "ok", "data": preview_of(json!({}))}))
            .is_ok()
        );
        let mut future_row = assistant_row();
        future_row["futureField"] = json!("x");
        let parsed = schema
            .parse(&preview_of(json!({"rows": [future_row.clone()]})))
            .expect("preview");
        assert_eq!(parsed["rows"][0], future_row);
        let decoded = decode_conversation_share_rows(parsed["rows"].as_array().expect("rows"));
        assert_eq!(decoded.unsupported_count, 0);
        assert_eq!(decoded.rows.len(), 1);
        let parsed = schema
            .parse(&preview_of(json!({"schema_version": 2})))
            .expect("v2");
        assert_eq!(parsed["schema_version"], json!(2));
        assert!(!is_conversation_share_schema_version_supported(2.0));
        assert!(is_conversation_share_schema_version_supported(1.0));
    }

    #[test]
    fn unknown_rows_drop_alone() {
        let mut new_kind = assistant_row();
        new_kind["kind"] = json!("videoClip");
        let mut new_state = assistant_row();
        new_state["state"] = json!("aborted");
        let marker = json!({"rowId": 11, "turnId": "turn-1", "createdAt": 1, "createdAtSeq": 2,
            "kind": "timelineMarker", "marker": {"type": "brandNewMarker", "detail": "x"}});
        let artifact = json!({"rowId": 12, "turnId": "turn-1", "createdAt": 1,
            "createdAtSeq": 3, "kind": "artifact", "artifactVersionId": "a",
            "logicalArtifactKey": "k", "displayName": "data.csv", "artifactType": "csv",
            "mimeType": "text/csv", "sizeBytes": 1, "sha256": SHA,
            "ref": "zcode-artifact://share/a", "state": "current"});
        for (row, kind) in [
            (new_kind, "videoClip"),
            (new_state, "assistantText"),
            (marker, "timelineMarker"),
            (artifact, "artifact"),
        ] {
            let parsed = conversation_share_preview_data_schema()
                .parse(&preview_of(json!({"rows": [assistant_row(), row]})))
                .expect("preview");
            let decoded = decode_conversation_share_rows(parsed["rows"].as_array().expect("rows"));
            assert_eq!(decoded.rows.len(), 1, "{kind}");
            assert_eq!(decoded.unsupported_count, 1, "{kind}");
            assert_eq!(decoded.unsupported_kinds, vec![kind]);
        }
    }

    #[test]
    fn error_contract() {
        let cases = [
            (3200, ConversationShareErrorKind::FeatureDisabled),
            (3201, ConversationShareErrorKind::AuthenticationRequired),
            (3203, ConversationShareErrorKind::UnsupportedSchemaVersion),
            (3204, ConversationShareErrorKind::InvalidContract),
            (3205, ConversationShareErrorKind::InvalidConversation),
            (3206, ConversationShareErrorKind::DisclosureRequired),
            (3207, ConversationShareErrorKind::UnsafeStructure),
            (3208, ConversationShareErrorKind::ArtifactNotAllowed),
            (3209, ConversationShareErrorKind::LimitExceeded),
            (3210, ConversationShareErrorKind::UploadIncomplete),
            (3211, ConversationShareErrorKind::NotFound),
            (3212, ConversationShareErrorKind::Expired),
            (3213, ConversationShareErrorKind::AuthenticationRequired),
            (3214, ConversationShareErrorKind::ImportNotAllowed),
            (3215, ConversationShareErrorKind::SafetyCheckPending),
            (3216, ConversationShareErrorKind::SafetyCheckRejected),
            (3217, ConversationShareErrorKind::SafetyCheckUnavailable),
        ];
        for (code, kind) in cases {
            assert_eq!(
                classify_conversation_share_error(400, Some(f64::from(code))),
                kind
            );
        }
        assert_eq!(
            classify_conversation_share_error(200, None),
            ConversationShareErrorKind::InvalidContract
        );
        assert_eq!(
            classify_conversation_share_error(200, Some(1.0)),
            ConversationShareErrorKind::Unknown
        );
        assert_eq!(
            classify_conversation_share_error(503, Some(9999.0)),
            ConversationShareErrorKind::ServiceUnavailable
        );
        let parsed = conversation_share_error_envelope_schema()
            .parse(
                &json!({"code": 3205, "msg": "invalid", "logid": "https://secret",
                "data": {"rule": "field_type", "row_index": -1, "field": "a".repeat(1000),
                    "path": "/private/file", "row_kind": "assistantText", "contents": "secret"}}),
            )
            .expect("envelope");
        let typed: ConversationShareErrorEnvelope =
            zc_schema::typed::from_value(parsed).expect("typed");
        let data = typed.data.clone().expect("data");
        assert_eq!(data.rule, "field_type");
        assert_eq!(data.row_kind.as_deref(), Some("assistantText"));
        assert_eq!((data.path, data.field, data.row_index), (None, None, None));
        assert_eq!(typed.logid, None);
        assert!(
            !serde_json::to_string(&typed)
                .expect("serializes")
                .contains("secret")
        );
    }

    #[test]
    fn public_urls_must_be_http() {
        for url in [
            "javascript:alert(1)",
            "data:text/html,test",
            "file:///workspace/report.pdf",
            "custom://host/file",
        ] {
            let input = with(
                artifact_descriptor(),
                json!({"url": url, "url_expires_at": 2000}),
            );
            assert!(
                !conversation_share_preview_artifact_schema()
                    .safe_parse(&input)
                    .success,
                "{url}"
            );
        }
        for url in [
            "https://files.example.com/report.pdf",
            "http://localhost:8080/report.pdf",
        ] {
            let input = with(
                artifact_descriptor(),
                json!({"url": url, "url_expires_at": 2000}),
            );
            assert!(
                conversation_share_preview_artifact_schema()
                    .safe_parse(&input)
                    .success,
                "{url}"
            );
        }
        for download_url in [
            "javascript:alert(1)",
            "file:///workspace/report.pdf",
            "not a url",
        ] {
            let input = with(
                artifact_descriptor(),
                json!({"download_url": download_url,
                "download_url_expires_at": 2000}),
            );
            assert!(
                !conversation_share_continuation_artifact_schema()
                    .safe_parse(&input)
                    .success
            );
        }
    }
}
