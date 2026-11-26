//! Port of `apps/zcode-cli/packages/contracts/src/index.ts`: the public surface of
//! `@zcode/contracts`.
//!
//! Differences from the TypeScript: the barrel lines become glob re-exports of the module files
//! (a directory barrel `x/index.ts` is `x::index`); the named re-exports of `@zcode/shared` are
//! named `pub use`s of `zc_shared::zcode_media_policy` and `zc_shared::local_ttft`.

// ============================================================
// Interfaces (ports)
// ============================================================
pub use super::interfaces::automation_port::*;
pub use super::interfaces::browser_control_port::*;
pub use super::interfaces::context_source_port::*;
pub use super::interfaces::coordinator_response_port::*;
pub use super::interfaces::dynamic_workflow_run_port::*;
pub use super::interfaces::dynamic_workflow_snippet_port::*;
pub use super::interfaces::execution_port::*;
pub use super::interfaces::file_system_port::*;
pub use super::interfaces::http_client_port::*;
pub use super::interfaces::image_processor_port::*;
pub use super::interfaces::input_history_port::*;
pub use super::interfaces::mcp_port::*;
pub use super::interfaces::model_catalog_port::*;
pub use super::interfaces::off_peak_port::*;
pub use super::interfaces::pdf_document_port::*;
pub use super::interfaces::permission_port::*;
pub use super::interfaces::provider_endpoint_routing_port::*;
pub use super::interfaces::runtime_input_presentation::*;
pub use super::interfaces::session_mailbox_port::*;
pub use super::interfaces::session_port::*;
pub use super::interfaces::session_store_port::*;
pub use super::interfaces::shared::*;
pub use super::interfaces::subagent_port::*;
pub use super::interfaces::tool_artifact_store_port::*;
pub use super::interfaces::topic_resource_port::*;
pub use super::interfaces::workflow_escalate_port::*;
pub use super::interfaces::workflow_port::*;
pub use super::interfaces::workflow_submit_port::*;

// ============================================================
// Events
// ============================================================
pub use super::events::event_reducer::*;
pub use super::events::in_memory_session_event_store::*;
pub use super::events::session_event_retention::*;
pub use super::events::session_events::*;
pub use super::events::stream_recovery_events::*;

// ============================================================
// Compact, rewind, model, telemetry, errors, configuration
// ============================================================
pub use super::commands::index::*;
pub use super::compact::index::*;
pub use super::config::index::*;
pub use super::errors::index::*;
pub use super::hooks::index::*;
pub use super::logging::logger::*;
pub use super::model::image_media::*;
pub use super::model::index::*;
pub use super::model::media_policy::*;
pub use super::network::public_egress_ip::*;
pub use super::path::index::*;
pub use super::plugins::index::*;
pub use super::rewind::index::*;
pub use super::skills::index::*;
pub use super::telemetry::index::*;
pub use super::time::local_date::*;
pub use super::tracing::tracer::*;
pub use super::workflow::index::*;

// ============================================================
// Tools
// ============================================================
pub use super::tools::index::*;
pub use super::tools::websearch::*;

pub use super::interfaces::permission_full_access::*;
pub use super::tracing::local_turn_preparation::*;
pub use zc_shared::local_ttft::LocalTtftDetail;
pub use zc_shared::zcode_media_policy::{
    MEDIA_BUDGET_CURRENT_ATTACHMENT_TOO_LARGE_ERROR_CODE,
    MEDIA_BUDGET_CURRENT_IMAGE_TOO_LARGE_ERROR_CODE,
    MEDIA_BUDGET_CURRENT_VIDEO_TOO_LARGE_ERROR_CODE, VIDEO_INPUT_MAX_BYTES,
};
