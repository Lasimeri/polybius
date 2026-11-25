//! Port of `packages/shared/src/zcode-protocol-v4/core.ts`: the core shapes, delivery profiles
//! and limits of ZCode Protocol v4 (a data model draft, not frozen; the golden tests decide the
//! final schemas). The package rule: only schema types and pure functions, no runtime, I/O or
//! transport logic.
//!
//! The `as const` objects are structs held in constants. `Record<StreamablePath, boolean>` is
//! the struct [`DeliveryStreamPaths`]. `PROTOCOL_V4_LIMITS` uses `VIDEO_INPUT_MAX_BYTES` of
//! `zcode_media_policy` (another lane; coded against the predicted name and cast to `u64`).

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, enum_, number, object, string};

use super::super::zcode_media_policy::VIDEO_INPUT_MAX_BYTES;

/// The V4 physical wire protocol version; the projection snapshot keeps using
/// protocolVersion=1 on its own.
pub const V4_WIRE_PROTOCOL_VERSION: i64 = 3;

/// The V3 row target: a display row and its stable entity must be committed as a pair and
/// checked by the same authoritative projection.
pub fn conversation_row_target_schema() -> Schema {
    object([
        ("rowId", number().int().nonnegative()),
        ("entityId", string().trim().min(1)),
    ])
    .strict()
}

/// The type inferred from [`conversation_row_target_schema`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationRowTarget {
    /// The display row.
    pub row_id: u64,
    /// The stable entity.
    pub entity_id: String,
}

/// Clock rule: Unix ms, always the CLI clock; clients must never subtract a protocol timestamp
/// from their local clock.
pub fn timestamp_schema() -> Schema {
    number()
}

/// The type inferred from [`timestamp_schema`].
pub type Timestamp = f64;

/// The paths that stream. Delivery profiles exist only as the parameter table of the CLI flush
/// pipeline; client code must never contain a profile variable.
pub fn streamable_path_schema() -> Schema {
    enum_(&["text", "inputText", "output.text", "summaryText"])
}

/// The type inferred from [`streamable_path_schema`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StreamablePath {
    /// `"text"`
    #[serde(rename = "text")]
    Text,
    /// `"inputText"`
    #[serde(rename = "inputText")]
    InputText,
    /// `"output.text"`
    #[serde(rename = "output.text")]
    OutputText,
    /// `"summaryText"`
    #[serde(rename = "summaryText")]
    SummaryText,
}

/// Which paths stream under a profile (`Record<StreamablePath, boolean>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeliveryStreamPaths {
    /// `text`
    pub text: bool,
    /// `inputText`
    #[serde(rename = "inputText")]
    pub input_text: bool,
    /// `output.text`
    #[serde(rename = "output.text")]
    pub output_text: bool,
    /// `summaryText`
    #[serde(rename = "summaryText")]
    pub summary_text: bool,
}

impl DeliveryStreamPaths {
    /// Whether `path` streams.
    pub fn get(&self, path: StreamablePath) -> bool {
        match path {
            StreamablePath::Text => self.text,
            StreamablePath::InputText => self.input_text,
            StreamablePath::OutputText => self.output_text,
            StreamablePath::SummaryText => self.summary_text,
        }
    }
}

/// One delivery profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliveryProfile {
    /// Whether desktop-only rows are delivered.
    pub desktop_only_rows: bool,
    /// The flush window.
    pub flush_window_ms: u64,
    /// Which paths stream.
    pub stream_paths: DeliveryStreamPaths,
    /// The cap of streamed output.
    pub stream_output_cap_bytes: u64,
    /// Whether tool progress is delivered.
    pub tool_progress: bool,
}

/// The two delivery profiles (`DELIVERY_PROFILES`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeliveryProfiles {
    /// The desktop continuous profile.
    pub continuous: DeliveryProfile,
    /// The replayable (phone) profile.
    pub replayable: DeliveryProfile,
}

impl DeliveryProfiles {
    /// The profile with this name.
    pub fn get(&self, name: DeliveryProfileName) -> &DeliveryProfile {
        match name {
            DeliveryProfileName::Continuous => &self.continuous,
            DeliveryProfileName::Replayable => &self.replayable,
        }
    }
}

/// The delivery profiles.
pub const DELIVERY_PROFILES: DeliveryProfiles = DeliveryProfiles {
    continuous: DeliveryProfile {
        desktop_only_rows: true,
        flush_window_ms: 30,
        stream_paths: DeliveryStreamPaths {
            text: true,
            input_text: true,
            output_text: true,
            summary_text: true,
        },
        stream_output_cap_bytes: 262144,
        tool_progress: false,
    },
    replayable: DeliveryProfile {
        desktop_only_rows: false,
        flush_window_ms: 150,
        stream_paths: DeliveryStreamPaths {
            text: true,
            input_text: false,
            output_text: false,
            summary_text: false,
        },
        stream_output_cap_bytes: 0,
        tool_progress: true,
    },
};

/// A key of [`DELIVERY_PROFILES`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeliveryProfileName {
    /// `"continuous"`
    Continuous,
    /// `"replayable"`
    Replayable,
}

/// The limits of protocol v4 (`PROTOCOL_V4_LIMITS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProtocolV4Limits {
    /// `maxFrameBytes`
    pub max_frame_bytes: u64,
    /// `logicalFrameAssemblyMaxBytes`
    pub logical_frame_assembly_max_bytes: u64,
    /// `logicalFrameAssemblyMaxFragments`
    pub logical_frame_assembly_max_fragments: u64,
    /// `logicalFrameAssemblyMaxConcurrent`
    pub logical_frame_assembly_max_concurrent: u64,
    /// `logicalFrameAssemblyMaxStagedBytes`
    pub logical_frame_assembly_max_staged_bytes: u64,
    /// `logicalFrameAssemblyTimeoutMs`
    pub logical_frame_assembly_timeout_ms: u64,
    /// `transportEnvelopeIdMaxChars`
    pub transport_envelope_id_max_chars: u64,
    /// `subscriberBufferMaxOps`
    pub subscriber_buffer_max_ops: u64,
    /// `subscriberBufferMaxBytes`
    pub subscriber_buffer_max_bytes: u64,
    /// `eventRetentionPerSession`
    pub event_retention_per_session: u64,
    /// `snapshotTailWindowRows`
    pub snapshot_tail_window_rows: u64,
    /// `rowsRangeMaxLimit`
    pub rows_range_max_limit: u64,
    /// `toolOutputFinalHeadBytes`
    pub tool_output_final_head_bytes: u64,
    /// `toolOutputFinalTailBytes`
    pub tool_output_final_tail_bytes: u64,
    /// `goalVerificationsRetained`
    pub goal_verifications_retained: u64,
    /// `pendingCommandsDisplayMax`
    pub pending_commands_display_max: u64,
    /// `commandPendingTtlMs`
    pub command_pending_ttl_ms: u64,
    /// `idempotencyTablePerSession`
    pub idempotency_table_per_session: u64,
    /// `conversationQueryTimeoutMs`
    pub conversation_query_timeout_ms: u64,
    /// `attachmentMaxBytes`
    pub attachment_max_bytes: u64,
    /// `attachmentChunkMaxBytes`
    pub attachment_chunk_max_bytes: u64,
    /// `attachmentPreviewMaxBytes`
    pub attachment_preview_max_bytes: u64,
    /// `attachmentStatMaxBytes`: the metadata-only stat of the share selection phase once reused
    /// attachmentPreviewMaxBytes (30 MiB) as the totalBytes limit, so attachments above it threw
    /// in schema validation, and "capacity exceeded", which should block deterministically, was
    /// demoted to deferred and silently dropped content. A stat moves no bytes and only needs an
    /// upper bound large enough for real file sizes.
    pub attachment_stat_max_bytes: u64,
    /// `attachmentPreviewMaxChunks`
    pub attachment_preview_max_chunks: u64,
    /// `attachmentReadCacheMaxBytes`
    pub attachment_read_cache_max_bytes: u64,
    /// `attachmentReadCacheTtlMs`
    pub attachment_read_cache_ttl_ms: u64,
    /// `attachmentUploadMaxChunks`
    pub attachment_upload_max_chunks: u64,
    /// `attachmentUploadMaxConcurrent`
    pub attachment_upload_max_concurrent: u64,
    /// `attachmentUploadMaxStagedBytes`
    pub attachment_upload_max_staged_bytes: u64,
    /// `attachmentUploadTtlMs`
    pub attachment_upload_ttl_ms: u64,
    /// `attachmentUnreferencedTtlMs`
    pub attachment_unreferenced_ttl_ms: u64,
}

const VIDEO_INPUT_MAX: u64 = VIDEO_INPUT_MAX_BYTES as u64;

/// The constants and limits of protocol v4 (initial values, tuned by measurement).
pub const PROTOCOL_V4_LIMITS: ProtocolV4Limits = ProtocolV4Limits {
    max_frame_bytes: 1024 * 1024,
    logical_frame_assembly_max_bytes: 16 * 1024 * 1024,
    logical_frame_assembly_max_fragments: 1024,
    logical_frame_assembly_max_concurrent: 32,
    logical_frame_assembly_max_staged_bytes: 32 * 1024 * 1024,
    logical_frame_assembly_timeout_ms: 30_000,
    transport_envelope_id_max_chars: 256,
    subscriber_buffer_max_ops: 500,
    subscriber_buffer_max_bytes: 1024 * 1024,
    event_retention_per_session: 2000,
    snapshot_tail_window_rows: 60,
    rows_range_max_limit: 200,
    tool_output_final_head_bytes: 32 * 1024,
    tool_output_final_tail_bytes: 32 * 1024,
    goal_verifications_retained: 20,
    pending_commands_display_max: 32,
    command_pending_ttl_ms: 24 * 60 * 60 * 1000,
    idempotency_table_per_session: 512,
    conversation_query_timeout_ms: 10_000,
    attachment_max_bytes: 20 * 1024 * 1024,
    attachment_chunk_max_bytes: 512 * 1024,
    attachment_preview_max_bytes: VIDEO_INPUT_MAX,
    attachment_stat_max_bytes: 2 * 1024 * 1024 * 1024,
    attachment_preview_max_chunks: VIDEO_INPUT_MAX / (512 * 1024),
    attachment_read_cache_max_bytes: VIDEO_INPUT_MAX,
    attachment_read_cache_ttl_ms: 30_000,
    attachment_upload_max_chunks: 64,
    attachment_upload_max_concurrent: 16,
    attachment_upload_max_staged_bytes: 64 * 1024 * 1024,
    attachment_upload_ttl_ms: 5 * 60_000,
    attachment_unreferenced_ttl_ms: 24 * 60 * 60 * 1000,
};

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn row_target_round_trips_and_trims() {
        let parsed = conversation_row_target_schema()
            .parse(&json!({"rowId": 3, "entityId": " e "}))
            .expect("valid");
        assert_eq!(parsed, json!({"rowId": 3, "entityId": "e"}));
        let typed: ConversationRowTarget =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        assert_eq!(serde_json::to_value(&typed).expect("serializes"), parsed);
        assert!(
            !conversation_row_target_schema()
                .safe_parse(&json!({"rowId": -1, "entityId": "e"}))
                .success
        );
    }

    #[test]
    fn profiles_and_limits() {
        let continuous = DELIVERY_PROFILES.get(DeliveryProfileName::Continuous);
        assert!(continuous.stream_paths.get(StreamablePath::OutputText));
        assert!(
            !DELIVERY_PROFILES
                .get(DeliveryProfileName::Replayable)
                .stream_paths
                .get(StreamablePath::InputText)
        );
        assert_eq!(
            serde_json::to_value(continuous.stream_paths).expect("serializes"),
            json!({"text": true, "inputText": true, "output.text": true, "summaryText": true})
        );
        assert_eq!(
            PROTOCOL_V4_LIMITS.attachment_preview_max_bytes,
            30 * 1024 * 1024
        );
        assert_eq!(PROTOCOL_V4_LIMITS.attachment_preview_max_chunks, 60);
        assert_eq!(PROTOCOL_V4_LIMITS.attachment_stat_max_bytes, 2_147_483_648);
    }
}
