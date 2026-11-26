//! Port of `packages/shared/src/zcode-protocol-v4/index.ts`: the barrel of ZCode Protocol v4, the
//! data model draft.
//!
//! The discipline of this package: only schema types and pure functions (coalesce / conflation /
//! apply); the runtime (channel-layer buffers, the subscription registry, scheduling) never
//! enters it. It coexists with the old packages/shared/src/zcode-protocol.

pub use super::apply::*;
pub use super::attachment_faults::*;
pub use super::attachment_ref::*;
pub use super::coalesce::*;
pub use super::command::*;
pub use super::controller::*;
pub use super::core::*;
pub use super::create_workflow_display::*;
pub use super::cua_permission::*;
pub use super::delta::*;
pub use super::fork::*;
pub use super::input_intent::*;
pub use super::profiles::*;
pub use super::rows::*;
pub use super::sessions_index::*;
pub use super::sessions_index_workflow_activity::*;
pub use super::shared_context_import::*;
pub use super::shared_context_ref::*;
pub use super::snapshot::*;
pub use super::submission::*;
pub use super::telemetry::*;
pub use super::tool_display::*;
pub use super::transport::*;
pub use super::wire::*;
pub use super::wire_assembler::*;
pub use super::wire_codec::*;
pub use super::wire_fault::*;
pub use super::wire_reassembly::*;
pub use super::workflow_artifact::*;
// Only one letter apart from the previous line, and the two artifacts mean different things:
// singular = the serialization of the engine-internal "script top-level return value"; plural =
// the outputs the script publishes for the user through `artifact.*`. See the file header of
// workflow-artifacts.ts.
pub use super::workflow_artifacts::*;
pub use super::workflow_observation_display::*;
pub use super::workflow_run_settings_command::*;
pub use super::workflow_runs::*;
// The traces bounds leave: refused instance counters, the entry budget, how steps are read; making
// room when a table is full; and the clipping for old consumers.
pub use super::workflow_runs_caps::*;
// The key-level increments of workflowRuns (diff / apply / canonical key order); the ops
// themselves are in delta.rs.
pub use super::workflow_runs_delta::*;
pub use super::workflow_runs_eviction::*;
pub use super::workflow_runs_holes::*;
pub use super::workflow_runs_legacy::*;
pub use super::workflow_runs_reducer::*;
pub use super::workflow_runs_tables::*;
// The workspace transcript (the replay of files.* / git.* / world.run).
pub use super::workflow_workspace::*;
pub use super::workspace_config::*;
pub use super::workspace_hook_review::*;
pub use crate::background_bash_output::*;
pub use crate::local_ttft::*;

// Both workflow-runs.rs and workflow-observation-display.rs name their stop reason enum
// `WorkflowRunStopReason` (the TypeScript exports neither name); the barrel exports the one of the
// run state.
pub use super::workflow_runs::WorkflowRunStopReason;

pub use crate::bash_output_display::bash_output_display_schema;
pub use crate::execution_output_preview::{
    ExecutionOutputPreview, execution_output_preview_schema,
};
pub use crate::model_selection::{ModelSelection, model_selection_schema};
